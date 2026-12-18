//! Items you want to hear about no matter what: their sales and undercuts
//! alert even when those alerts are off, marked with a star.

use crate::alerts::{Alert, AlertKind};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

fn yes() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackedItem {
    pub type_id: i64,
    pub name: String,
    /// Alert on every sale (and sold out).
    #[serde(default = "yes")]
    pub sales: bool,
    /// Alert when undercut or outbid.
    #[serde(default = "yes")]
    pub undercuts: bool,
    /// Add @here to the Discord message so it pings.
    #[serde(default)]
    pub discord_ping: bool,
    #[serde(default)]
    pub note: String,
}

impl TrackedItem {
    pub fn new(type_id: i64, name: &str) -> Self {
        TrackedItem {
            type_id,
            name: name.to_string(),
            sales: true,
            undercuts: true,
            discord_ping: false,
            note: String::new(),
        }
    }

    fn wants(&self, kind: AlertKind) -> bool {
        match kind {
            AlertKind::OrderTraded | AlertKind::OrderFilled => self.sales,
            AlertKind::Undercut => self.undercuts,
            _ => false,
        }
    }
}

/// The tracked entry for `type_id` if it wants sale alerts.
pub fn wants_sales(items: &[TrackedItem], type_id: i64) -> Option<&TrackedItem> {
    items.iter().find(|i| i.type_id == type_id && i.sales)
}

/// Title and body for a favourite leaving your open orders: the price it was
/// listed at, the total, and the best other price there at the last check.
pub fn sold_out_message(
    type_name: &str,
    quantity: i64,
    price: f64,
    best_other: f64,
    place: &str,
    isk: impl Fn(f64) -> String,
) -> (String, String) {
    let mut body = format!(
        "{quantity}× at {} = {}",
        isk(price),
        isk(price * quantity as f64)
    );
    if best_other > 0.0 {
        body.push_str(&format!("\nNext cheapest there: {}", isk(best_other)));
    }
    body.push_str(&format!("\n{place}\nJust left your open orders; order history will confirm the sale."));
    (format!("★ Sold out: {quantity}× {type_name}"), body)
}

fn path(dir: &Path) -> PathBuf {
    dir.join("tracked_items.json")
}

/// The saved list; the first time, it starts with the Hulk.
pub fn load(dir: &Path) -> Vec<TrackedItem> {
    match std::fs::read_to_string(path(dir)) {
        Ok(s) => serde_json::from_str(&s).unwrap_or_default(),
        Err(_) => vec![TrackedItem::new(22544, "Hulk")],
    }
}

pub fn save(dir: &Path, items: &[TrackedItem]) -> anyhow::Result<()> {
    std::fs::write(path(dir), serde_json::to_string_pretty(items)?)?;
    Ok(())
}

/// Marks an alert about `type_id` as tracked when the item's settings ask for
/// that kind: a star on the title, sent even if the kind is switched off.
pub fn mark(alert: &mut Alert, items: &[TrackedItem], type_id: i64) {
    if let Some(item) = items.iter().find(|i| i.type_id == type_id && i.wants(alert.kind)) {
        alert.tracked = true;
        alert.ping = item.discord_ping;
        alert.title = format!("★ {}", alert.title);
        if !item.note.trim().is_empty() {
            alert.body = format!("{}\n{}", alert.body, item.note.trim());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn alert(kind: AlertKind) -> Alert {
        Alert::new(kind, "C", "Sold 1 of 2× Hulk".into(), "body".into())
    }

    #[test]
    fn marks_only_tracked_items_and_wanted_kinds() {
        let mut hulk = TrackedItem::new(22544, "Hulk");
        hulk.undercuts = false;
        hulk.discord_ping = true;
        hulk.note = "Sell above 200M".into();
        let items = [hulk];

        let mut a = alert(AlertKind::OrderTraded);
        mark(&mut a, &items, 22544);
        assert!(a.tracked && a.ping);
        assert_eq!(a.title, "★ Sold 1 of 2× Hulk");
        assert!(a.body.ends_with("Sell above 200M"));

        let mut a = alert(AlertKind::Undercut);
        mark(&mut a, &items, 22544);
        assert!(!a.tracked);

        let mut a = alert(AlertKind::OrderTraded);
        mark(&mut a, &items, 1);
        assert!(!a.tracked && !a.title.starts_with('★'));
    }

    #[test]
    fn favourite_sold_out_shows_price_and_total() {
        let isk = |v: f64| format!("{v}");
        let (t, b) = sold_out_message("Hulk", 2, 194_100_000.0, 190_000_000.0, "C-J6MT", isk);
        assert_eq!(t, "★ Sold out: 2× Hulk");
        assert!(b.starts_with("2× at 194100000 = 388200000"));
        assert!(b.contains("Next cheapest there: 190000000"));
        let (_, b) = sold_out_message("Hulk", 1, 5.0, -1.0, "Jita", isk);
        assert!(!b.contains("Next cheapest"));
    }

    #[test]
    fn starts_with_the_hulk() {
        let dir = std::env::temp_dir().join(format!("mt_tracked_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(load(&dir), vec![TrackedItem::new(22544, "Hulk")]);
        save(&dir, &[]).unwrap();
        assert!(load(&dir).is_empty());
        std::fs::remove_dir_all(&dir).ok();
    }
}
