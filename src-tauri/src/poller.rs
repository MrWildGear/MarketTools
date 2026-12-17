//! Background loop that checks each logged-in character's orders and contracts
//! and raises alerts. ESI responses are cached until their Expires header, so
//! polling every minute only hits the network when ESI has fresh data.

use crate::alerts::{self, format_isk, Alert, AlertKind, AlertSettings};
use crate::contracts::{Contract, ContractEvent, ContractSnapshot};
use crate::esi::auth::Character;
use crate::market_source::MarketServices;
use crate::sales::{HistoryOrder, Order, OrderEvent, OrderSnapshot};
use anyhow::Result;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter};

const POLL_EVERY: Duration = Duration::from_secs(60);

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn state_path(dir: &Path, name: &str) -> PathBuf {
    dir.join("alert_state").join(name)
}

fn load_state<T: DeserializeOwned + Default>(path: &Path) -> T {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_state<T: Serialize>(path: &Path, value: &T) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string(value) {
        let _ = std::fs::write(path, json);
    }
}

#[derive(Deserialize)]
struct Named {
    name: String,
}

#[derive(Deserialize)]
struct ContractItem {
    type_id: i64,
    quantity: i64,
    #[serde(default)]
    is_included: bool,
}

#[derive(Deserialize)]
struct MarketPrice {
    type_id: i64,
    #[serde(default)]
    average_price: Option<f64>,
}

pub struct Poller {
    app: AppHandle,
    services: Arc<MarketServices>,
    dir: PathBuf,
    http: reqwest::Client,
}

impl Poller {
    pub fn new(app: AppHandle, services: Arc<MarketServices>, dir: PathBuf) -> Self {
        Self {
            app,
            services,
            dir,
            http: reqwest::Client::new(),
        }
    }

    pub async fn run(self) {
        loop {
            let settings = AlertSettings::load(&self.dir);
            for character in self.services.auth.characters().await {
                if settings.sales {
                    if let Err(e) = self.poll_orders(&character).await {
                        self.report_error(&character, "orders", e);
                    }
                }
                if settings.contracts {
                    if let Err(e) = self.poll_contracts(&character).await {
                        self.report_error(&character, "contracts", e);
                    }
                }
            }
            tokio::time::sleep(POLL_EVERY).await;
        }
    }

    fn report_error(&self, c: &Character, what: &str, e: anyhow::Error) {
        eprintln!("Polling {what} for {} failed: {e:#}", c.name);
        self.app
            .emit("status-update", format!("{} {what} check failed: {e}", c.name))
            .ok();
    }

    async fn send(&self, alert: Alert) {
        alerts::dispatch(&self.app, &self.dir, &self.http, alert).await;
    }

    async fn type_name(&self, type_id: i64) -> String {
        self.services
            .universe
            .type_info(&self.services.esi, type_id)
            .await
            .map(|t| t.name)
            .unwrap_or_else(|_| format!("Type {type_id}"))
    }

    async fn location_name(&self, id: Option<i64>) -> String {
        match id {
            Some(id) => self
                .services
                .location(id)
                .await
                .map(|l| l.name)
                .unwrap_or_else(|_| format!("Location {id}")),
            None => "?".into(),
        }
    }

    async fn character_name(&self, id: i64) -> String {
        self.services
            .esi
            .get::<Named>(&format!("/characters/{id}/"), None)
            .await
            .map(|n| n.name)
            .unwrap_or_else(|_| format!("Character {id}"))
    }

    async fn poll_orders(&self, c: &Character) -> Result<()> {
        let token = self.services.auth.access_token(c.character_id).await?;
        let esi = &self.services.esi;
        let orders: Vec<Order> = esi
            .get(&format!("/characters/{}/orders/", c.character_id), Some(&token))
            .await?;

        let path = state_path(&self.dir, &format!("{}_orders.json", c.character_id));
        let mut snap: OrderSnapshot = load_state(&path);
        let history: HashMap<i64, HistoryOrder> = if snap.has_pending() {
            esi.get_all_pages::<HistoryOrder>(
                &format!("/characters/{}/orders/history/", c.character_id),
                Some(&token),
            )
            .await?
            .into_iter()
            .map(|h| (h.order_id, h))
            .collect()
        } else {
            HashMap::new()
        };

        let events = snap.diff(orders, &history, now());
        save_state(&path, &snap);

        for event in events {
            let alert = match event {
                OrderEvent::Traded { order, quantity, remaining } => {
                    let name = self.type_name(order.type_id).await;
                    let place = self.location_name(Some(order.location_id)).await;
                    let verb = if order.is_buy_order { "Bought" } else { "Sold" };
                    let left = if remaining > 0 {
                        format!("{remaining} left on the order")
                    } else {
                        "Order complete".into()
                    };
                    Alert::new(
                        AlertKind::OrderTraded,
                        &c.name,
                        format!("{verb} {quantity}× {name}"),
                        format!(
                            "{} each, {} total\n{left}\n{place}",
                            format_isk(order.price),
                            format_isk(order.price * quantity as f64)
                        ),
                    )
                }
                OrderEvent::Expired { order } => {
                    let name = self.type_name(order.type_id).await;
                    Alert::new(
                        AlertKind::OrderExpired,
                        &c.name,
                        format!("Order expired: {name}"),
                        format!(
                            "{} unsold at {}",
                            order.volume_remain,
                            format_isk(order.price)
                        ),
                    )
                }
                OrderEvent::ClosedUnknown { order } => {
                    let name = self.type_name(order.type_id).await;
                    Alert::new(
                        AlertKind::OrderTraded,
                        &c.name,
                        format!("Order closed: {name}"),
                        format!(
                            "{} were left at {}. It sold out or was cancelled.",
                            order.volume_remain,
                            format_isk(order.price)
                        ),
                    )
                }
            };
            self.send(alert).await;
        }
        Ok(())
    }

    /// Rough value of a contract's included items at EVE average prices.
    async fn contract_value(&self, c: &Character, token: &str, contract_id: i64) -> Option<f64> {
        let esi = &self.services.esi;
        let items: Vec<ContractItem> = esi
            .get(
                &format!("/characters/{}/contracts/{contract_id}/items/", c.character_id),
                Some(token),
            )
            .await
            .ok()?;
        let prices: Vec<MarketPrice> = esi.get("/markets/prices/", None).await.ok()?;
        let prices: HashMap<i64, f64> = prices
            .into_iter()
            .filter_map(|p| Some((p.type_id, p.average_price?)))
            .collect();
        Some(
            items
                .iter()
                .filter(|i| i.is_included)
                .map(|i| prices.get(&i.type_id).copied().unwrap_or(0.0) * i.quantity as f64)
                .sum(),
        )
    }

    async fn describe(&self, c: &Character, token: &str, k: &Contract) -> String {
        let mut lines = Vec::new();
        if !k.title.is_empty() {
            lines.push(format!("\"{}\"", k.title));
        }
        if k.is_courier() {
            lines.push(format!(
                "{} → {}",
                self.location_name(k.start_location_id).await,
                self.location_name(k.end_location_id).await
            ));
            lines.push(format!(
                "Reward {} · Collateral {} · {:.0} m³",
                format_isk(k.reward),
                format_isk(k.collateral),
                k.volume
            ));
        } else {
            if k.price > 0.0 {
                lines.push(format!("Price {}", format_isk(k.price)));
            }
            if k.reward > 0.0 {
                lines.push(format!("Reward {}", format_isk(k.reward)));
            }
            lines.push(self.location_name(k.start_location_id).await);
        }
        if let Some(v) = self.contract_value(c, token, k.contract_id).await {
            if v > 0.0 {
                lines.push(format!("Items worth about {} (EVE average)", format_isk(v)));
            }
        }
        lines.join("\n")
    }

    async fn poll_contracts(&self, c: &Character) -> Result<()> {
        let token = self.services.auth.access_token(c.character_id).await?;
        let list: Vec<Contract> = self
            .services
            .esi
            .get_all_pages(&format!("/characters/{}/contracts/", c.character_id), Some(&token))
            .await?;

        let path = state_path(&self.dir, &format!("{}_contracts.json", c.character_id));
        let mut snap: ContractSnapshot = load_state(&path);
        let events = snap.diff(list, c.character_id);
        save_state(&path, &snap);

        for event in events {
            let alert = match event {
                ContractEvent::New(k) => {
                    let from = self.character_name(k.issuer_id).await;
                    Alert::new(
                        AlertKind::ContractNew,
                        &c.name,
                        format!("New {} contract from {from}", k.kind_label().to_lowercase()),
                        self.describe(c, &token, &k).await,
                    )
                }
                ContractEvent::Accepted(k) => {
                    let by = self.character_name(k.acceptor_id).await;
                    Alert::new(
                        AlertKind::ContractAccepted,
                        &c.name,
                        format!("{} contract accepted by {by}", k.kind_label()),
                        self.describe(c, &token, &k).await,
                    )
                }
                ContractEvent::Delivered(k) => Alert::new(
                    AlertKind::ContractFinished,
                    &c.name,
                    "Courier contract delivered".into(),
                    self.describe(c, &token, &k).await,
                ),
                ContractEvent::Failed(k) => Alert::new(
                    AlertKind::ContractFailed,
                    &c.name,
                    format!("{} contract {}", k.kind_label(), k.status),
                    self.describe(c, &token, &k).await,
                ),
            };
            self.send(alert).await;
        }
        Ok(())
    }
}
