//! Shared alert dispatcher: Windows toast, Discord webhook, and the in-app
//! log (the UI plays a sound when it receives an `alert` event).

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter};
use tauri_plugin_notification::NotificationExt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AlertKind {
    /// One of your orders traded (partly or fully).
    OrderTraded,
    /// The last of an order's stack sold (or the buy order filled).
    OrderFilled,
    /// One of your orders expired with stock left.
    OrderExpired,
    /// Someone undercut your sell order or outbid your buy order.
    Undercut,
    /// A character's open order count dropped, freeing market order slots.
    OrderSlotOpen,
    /// A contract was assigned to you.
    ContractNew,
    /// A contract you issued was accepted.
    ContractAccepted,
    /// A courier contract was delivered (or another contract finished).
    ContractFinished,
    /// A contract failed, was rejected or was deleted.
    ContractFailed,
    /// Sent from the settings page to check the channels.
    Test,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Alert {
    pub kind: AlertKind,
    pub title: String,
    pub body: String,
    pub character_name: String,
    /// Unix seconds.
    pub time: u64,
    /// About an item on your tracked list: sent even if this kind is off.
    #[serde(default)]
    pub tracked: bool,
    /// Ping @here on Discord.
    #[serde(default)]
    pub ping: bool,
}

impl Alert {
    pub fn new(kind: AlertKind, character_name: &str, title: String, body: String) -> Self {
        Self {
            kind,
            title,
            body,
            character_name: character_name.to_string(),
            time: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs(),
            tracked: false,
            ping: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AlertSettings {
    pub toast: bool,
    pub sound: bool,
    pub discord: bool,
    pub discord_webhook: String,
    pub sales: bool,
    pub contracts: bool,
    pub undercuts: bool,
    pub slots: bool,
}

impl Default for AlertSettings {
    fn default() -> Self {
        Self {
            toast: true,
            sound: true,
            discord: false,
            discord_webhook: String::new(),
            sales: true,
            contracts: true,
            undercuts: true,
            slots: true,
        }
    }
}

impl AlertSettings {
    fn path(dir: &Path) -> PathBuf {
        dir.join("alert_settings.json")
    }

    pub fn load(dir: &Path) -> Self {
        std::fs::read_to_string(Self::path(dir))
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, dir: &Path) -> anyhow::Result<()> {
        std::fs::write(Self::path(dir), serde_json::to_string_pretty(self)?)?;
        Ok(())
    }

    fn wants(&self, kind: AlertKind) -> bool {
        match kind {
            AlertKind::OrderTraded | AlertKind::OrderFilled | AlertKind::OrderExpired => self.sales,
            AlertKind::Undercut => self.undercuts,
            AlertKind::OrderSlotOpen => self.slots,
            AlertKind::ContractNew
            | AlertKind::ContractAccepted
            | AlertKind::ContractFinished
            | AlertKind::ContractFailed => self.contracts,
            AlertKind::Test => true,
        }
    }
}

const LOG_FILE: &str = "alerts_log.jsonl";
const LOG_KEEP: usize = 500;

/// Most recent alerts, newest first.
pub fn load_log(dir: &Path) -> Vec<Alert> {
    let mut alerts: Vec<Alert> = std::fs::read_to_string(dir.join(LOG_FILE))
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect();
    alerts.reverse();
    alerts.truncate(LOG_KEEP);
    alerts
}

fn append_log(dir: &Path, alert: &Alert) {
    use std::io::Write;
    let path = dir.join(LOG_FILE);
    let line = match serde_json::to_string(alert) {
        Ok(l) => l,
        Err(_) => return,
    };
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        let _ = writeln!(f, "{line}");
    }
    // Trim now and then so the file doesn't grow forever.
    if let Ok(meta) = std::fs::metadata(&path) {
        if meta.len() > 512 * 1024 {
            let mut keep = load_log(dir);
            keep.reverse();
            let text: String = keep
                .iter()
                .filter_map(|a| serde_json::to_string(a).ok())
                .map(|l| l + "\n")
                .collect();
            let _ = std::fs::write(&path, text);
        }
    }
}

const GREEN: u32 = 0x2ECC71;
const RED: u32 = 0xE74C3C;
const ORANGE: u32 = 0xE67E22;
const BLUE: u32 = 0x3498DB;
const GREY: u32 = 0x95A5A6;

/// Colour of the stripe down the side of a Discord message.
fn discord_color(kind: AlertKind) -> u32 {
    match kind {
        AlertKind::OrderTraded | AlertKind::OrderFilled | AlertKind::OrderSlotOpen => GREEN,
        AlertKind::Undercut => RED,
        AlertKind::OrderExpired | AlertKind::ContractFailed => ORANGE,
        AlertKind::ContractNew | AlertKind::ContractAccepted | AlertKind::ContractFinished => BLUE,
        AlertKind::Test => GREY,
    }
}

async fn post_discord(http: &reqwest::Client, webhook: &str, alert: &Alert) -> anyhow::Result<()> {
    let mut body = serde_json::json!({
        "username": "Market Toolbox",
        "embeds": [{
            "color": discord_color(alert.kind),
            "title": alert.title,
            "description": alert.body,
            "footer": { "text": alert.character_name },
        }]
    });
    if alert.ping {
        body["content"] = "@here".into();
        body["allowed_mentions"] = serde_json::json!({ "parse": ["everyone"] });
    }
    let resp = http.post(webhook).json(&body).send().await?;
    if !resp.status().is_success() {
        anyhow::bail!("Discord webhook returned {}", resp.status());
    }
    Ok(())
}

/// Send an alert to every enabled channel.
pub async fn dispatch(app: &AppHandle, data_dir: &Path, http: &reqwest::Client, alert: Alert) {
    let settings = AlertSettings::load(data_dir);
    if !settings.wants(alert.kind) && !alert.tracked {
        return;
    }

    append_log(data_dir, &alert);
    // The UI adds it to the log and plays the sound if enabled.
    app.emit("alert", (&alert, settings.sound)).ok();

    if settings.toast {
        if let Err(e) = app
            .notification()
            .builder()
            .title(&alert.title)
            .body(&alert.body)
            .show()
        {
            eprintln!("Toast failed: {e}");
        }
    }

    if settings.discord && !settings.discord_webhook.trim().is_empty() {
        if let Err(e) = post_discord(http, settings.discord_webhook.trim(), &alert).await {
            eprintln!("{e}");
            app.emit("status-update", format!("Discord alert failed: {e}"))
                .ok();
        }
    }
}

pub fn format_isk(v: f64) -> String {
    let whole = v.round() as i64;
    let s = whole.abs().to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    format!("{}{out} ISK", if whole < 0 { "-" } else { "" })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn isk_formatting() {
        assert_eq!(format_isk(279_300_000.0), "279,300,000 ISK");
        assert_eq!(format_isk(999.4), "999 ISK");
        assert_eq!(format_isk(-1234.0), "-1,234 ISK");
    }

    #[test]
    fn settings_filter() {
        let mut s = AlertSettings::default();
        s.contracts = false;
        assert!(s.wants(AlertKind::OrderTraded));
        assert!(!s.wants(AlertKind::ContractNew));
        assert!(s.wants(AlertKind::Test));
    }

    #[test]
    fn discord_colors() {
        assert_eq!(discord_color(AlertKind::OrderTraded), GREEN);
        assert_eq!(discord_color(AlertKind::OrderFilled), GREEN);
        assert_eq!(discord_color(AlertKind::OrderSlotOpen), GREEN);
        assert_eq!(discord_color(AlertKind::Undercut), RED);
    }
}
