//! Background loop that checks each logged-in character's orders and contracts
//! and raises alerts. ESI responses are cached until their Expires header, so
//! polling every minute only hits the network when ESI has fresh data.

use crate::alerts::{self, format_isk, Alert, AlertKind, AlertSettings};
use crate::contracts::{Contract, ContractEvent, ContractSnapshot};
use crate::esi::auth::Character;
use crate::market_source::{MarketServices, JITA_4_4};
use crate::relocate;
use crate::sales::{trade_message, HistoryOrder, Order, OrderEvent, OrderSnapshot};
use crate::watch::{self, Standing, WatchState, WatchedOrder};
use anyhow::Result;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter};
use tokio::sync::RwLock;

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

/// Sold-out orders stay on My Orders this long (about two market refreshes),
/// so you can open the market and relist.
const SOLD_OUT_KEEP_SECS: u64 = 10 * 60;

/// Use a location's last good market book for this long when ESI fails.
const KEEP_BOOK_SECS: u64 = 30 * 60;

/// The last market book that loaded for a location.
struct LastBook {
    orders: Vec<crate::market_source::EsiOrder>,
    /// Types the book was fetched for (others are not in it).
    types: HashSet<i64>,
    at: u64,
}

/// Latest watch list, shared with the `get_watch_list` command.
pub type WatchList = Arc<RwLock<Vec<WatchedOrder>>>;

/// Unix seconds of the saved list shown since start-up; 0 once a live check
/// has replaced it. Shared with the `watch_list_saved_at` command.
pub type WatchListSavedAt = Arc<std::sync::atomic::AtomicU64>;

const SAVED_LIST: &str = "watch_list.json";

/// The last published watch list, kept so a restart shows it straight away.
#[derive(Default, Serialize, Deserialize)]
pub struct SavedWatchList {
    pub saved_at: u64,
    pub orders: Vec<WatchedOrder>,
}

pub fn load_saved_watch_list(dir: &Path) -> SavedWatchList {
    let mut saved: SavedWatchList = load_state(&state_path(dir, SAVED_LIST));
    // Sold-out orders past their 10 minutes are not worth showing again.
    saved
        .orders
        .retain(|w| w.sold_out_at == 0 || now().saturating_sub(w.sold_out_at) < SOLD_OUT_KEEP_SECS);
    saved
}

/// Order slot use per character, shared with the `get_order_slots` command.
pub type SlotList = Arc<RwLock<Vec<crate::slots::OrderSlots>>>;

pub struct Poller {
    app: AppHandle,
    services: Arc<MarketServices>,
    dir: PathBuf,
    http: reqwest::Client,
    watch_list: WatchList,
    slot_list: SlotList,
    last_books: std::sync::Mutex<HashMap<i64, LastBook>>,
    /// Orders that sold out recently, as last shown.
    sold_out: std::sync::Mutex<Vec<WatchedOrder>>,
    /// Orders already shown as closed, so a late confirmation (after their
    /// 10 minutes) doesn't list them again.
    closed_seen: std::sync::Mutex<HashSet<i64>>,
    /// Favourites already alerted as sold out when they left your orders, so
    /// the later confirmation doesn't alert twice.
    early_sold_alerts: std::sync::Mutex<HashSet<i64>>,
    saved_at: WatchListSavedAt,
}

impl Poller {
    pub fn new(
        app: AppHandle,
        services: Arc<MarketServices>,
        dir: PathBuf,
        watch_list: WatchList,
        slot_list: SlotList,
        saved: &SavedWatchList,
        saved_at: WatchListSavedAt,
    ) -> Self {
        Self {
            app,
            services,
            dir,
            http: reqwest::Client::new(),
            watch_list,
            slot_list,
            last_books: Default::default(),
            // Recently sold-out orders carry over a restart too.
            sold_out: std::sync::Mutex::new(
                saved.orders.iter().filter(|w| w.sold_out_at > 0).cloned().collect(),
            ),
            closed_seen: std::sync::Mutex::new(
                saved.orders.iter().filter(|w| w.sold_out_at > 0).map(|w| w.order_id).collect(),
            ),
            early_sold_alerts: Default::default(),
            saved_at,
        }
    }

    pub async fn run(self) {
        let mut slot_tracker = crate::slots::SlotTracker::default();
        loop {
            let settings = AlertSettings::load(&self.dir);
            let mut all_orders: Vec<(Character, Vec<Order>)> = Vec::new();
            let mut slots = Vec::new();
            for character in self.services.auth.characters().await {
                // Orders are always read: the watch list needs them even when
                // sale alerts are off (dispatch filters the alerts).
                match self.poll_orders(&character).await {
                    Ok(orders) => {
                        if let Some(s) = self
                            .check_slots(&character, orders.len() as u32, &mut slot_tracker)
                            .await
                        {
                            slots.push(s);
                        }
                        all_orders.push((character.clone(), orders));
                    }
                    Err(e) => self.report_error(&character, "orders", e),
                }
                if settings.contracts {
                    if let Err(e) = self.poll_contracts(&character).await {
                        self.report_error(&character, "contracts", e);
                    }
                }
            }
            if !all_orders.is_empty() {
                self.update_watch_list(&all_orders).await;
            }
            *self.slot_list.write().await = slots.clone();
            self.app.emit("order-slots", &slots).ok();
            tokio::time::sleep(POLL_EVERY).await;
        }
    }

    /// Slot use from the character's trade skills; alerts when slots free up.
    /// None if the skills can't be read (then no slot alerts for them).
    async fn check_slots(
        &self,
        c: &Character,
        used: u32,
        tracker: &mut crate::slots::SlotTracker,
    ) -> Option<crate::slots::OrderSlots> {
        #[derive(Deserialize)]
        struct Skill {
            skill_id: i64,
            active_skill_level: u8,
        }
        #[derive(Deserialize)]
        struct Skills {
            skills: Vec<Skill>,
        }
        let token = self.services.auth.access_token(c.character_id).await.ok()?;
        let skills: Skills = match self
            .services
            .esi
            .get(
                &format!("/characters/{}/skills/", c.character_id),
                Some(&token),
            )
            .await
        {
            Ok(s) => s,
            Err(e) => {
                eprintln!("Order slots for {}: {e:#}", c.name);
                return None;
            }
        };
        let max = crate::slots::max_orders(|id| {
            skills
                .skills
                .iter()
                .find(|s| s.skill_id == id)
                .map_or(0, |s| s.active_skill_level)
        });
        if let Some(opened) = tracker.update(c.character_id, used) {
            let (title, body) = crate::slots::slot_message(opened, used, max);
            self.send(Alert::new(AlertKind::OrderSlotOpen, &c.name, title, body))
                .await;
        }
        Some(crate::slots::OrderSlots {
            character_name: c.name.clone(),
            used,
            max,
        })
    }

    fn report_error(&self, c: &Character, what: &str, e: anyhow::Error) {
        eprintln!("Polling {what} for {} failed: {e:#}", c.name);
        self.app
            .emit(
                "status-update",
                format!("{} {what} check failed: {e}", c.name),
            )
            .ok();
    }

    async fn send(&self, alert: Alert) {
        alerts::dispatch(&self.app, &self.dir, &self.http, alert).await;
    }

    /// List a closed order under "Recently sold out" for a while, as it last
    /// looked. `confirmed` is false when it just left your open orders and
    /// history hasn't said yet whether it sold.
    async fn remember_closed(
        &self,
        character: &str,
        order: &Order,
        type_name: &str,
        place: &str,
        confirmed: bool,
    ) {
        {
            let mut list = self.sold_out.lock().unwrap();
            if let Some(w) = list.iter_mut().find(|w| w.order_id == order.order_id) {
                w.closing &= !confirmed;
                return;
            }
            // Shown already and its time is up: don't list it again.
            if self.closed_seen.lock().unwrap().contains(&order.order_id) {
                return;
            }
        }
        let last = self
            .watch_list
            .read()
            .await
            .iter()
            .find(|w| w.order_id == order.order_id)
            .cloned();
        let mut w = last.unwrap_or_else(|| WatchedOrder {
            order_id: order.order_id,
            character_name: character.to_string(),
            type_id: order.type_id,
            type_name: type_name.to_string(),
            location_id: order.location_id,
            location_name: place.to_string(),
            is_buy_order: order.is_buy_order,
            price: order.price,
            volume_remain: 0,
            volume_total: order.volume_total,
            best_competitor: -1.0,
            standing: Standing::Unknown,
            suggested: -1.0,
            error: None,
            previous_standing: None,
            status_changed_at: 0,
            jita_sell: -1.0,
            jita_buy: -1.0,
            vs_jita: None,
            relocation: None,
            volume: -1.0,
            prices_from: 0,
            sold_out_at: 0,
            closing: false,
            units_ahead: 0,
        });
        w.volume_remain = 0;
        w.sold_out_at = now();
        w.closing = !confirmed;
        self.closed_seen.lock().unwrap().insert(w.order_id);
        let mut list = self.sold_out.lock().unwrap();
        list.retain(|x| x.order_id != w.order_id);
        list.push(w);
    }

    /// It was cancelled or expired after all: take it off "Recently sold out".
    fn forget_closed(&self, order_id: i64) {
        self.sold_out.lock().unwrap().retain(|w| w.order_id != order_id);
    }

    /// Send an alert about one item, starred if it is on your tracked list.
    async fn send_about(&self, type_id: i64, mut alert: Alert) {
        crate::tracked::mark(&mut alert, &crate::tracked::load(&self.dir), type_id);
        self.send(alert).await;
    }

    /// The profile selected in the app (as last loaded or saved).
    async fn current_profile(&self) -> crate::profile::Profile {
        use tauri::Manager;
        match self.app.try_state::<Arc<RwLock<crate::profile::Profile>>>() {
            Some(p) => p.read().await.clone(),
            None => crate::profile::Profile::default("Default".into()),
        }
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

    async fn poll_orders(&self, c: &Character) -> Result<Vec<Order>> {
        let token = self.services.auth.access_token(c.character_id).await?;
        let esi = &self.services.esi;
        let orders: Vec<Order> = esi
            .get(
                &format!("/characters/{}/orders/", c.character_id),
                Some(&token),
            )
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

        let events = snap.diff(orders.clone(), &history, now());
        save_state(&path, &snap);

        for event in events {
            let alert = match event {
                OrderEvent::Traded {
                    order,
                    quantity,
                    remaining,
                } => {
                    let name = self.type_name(order.type_id).await;
                    let place = self.location_name(Some(order.location_id)).await;
                    let (title, body, filled) =
                        trade_message(&order, quantity, remaining, &name, &place, format_isk);
                    let kind = if filled {
                        self.remember_closed(&c.name, &order, &name, &place, true).await;
                        if self.early_sold_alerts.lock().unwrap().remove(&order.order_id) {
                            continue; // already alerted when it left your orders
                        }
                        AlertKind::OrderFilled
                    } else {
                        AlertKind::OrderTraded
                    };
                    self.send_about(order.type_id, Alert::new(kind, &c.name, title, body))
                        .await;
                    continue;
                }
                OrderEvent::Vanished { order } => {
                    let name = self.type_name(order.type_id).await;
                    let place = self.location_name(Some(order.location_id)).await;
                    self.remember_closed(&c.name, &order, &name, &place, false).await;
                    // Favourites alert straight away, with the price.
                    let tracked = crate::tracked::load(&self.dir);
                    if let Some(item) = crate::tracked::wants_sales(&tracked, order.type_id) {
                        let best_other = self
                            .watch_list
                            .read()
                            .await
                            .iter()
                            .find(|w| w.order_id == order.order_id)
                            .map_or(-1.0, |w| w.best_competitor);
                        let (title, mut body) = crate::tracked::sold_out_message(
                            &name,
                            order.volume_remain,
                            order.price,
                            best_other,
                            &place,
                            format_isk,
                        );
                        if !item.note.trim().is_empty() {
                            body = format!("{body}\n{}", item.note.trim());
                        }
                        let mut alert = Alert::new(
                            AlertKind::OrderFilled,
                            &c.name,
                            title,
                            body,
                        );
                        alert.tracked = true;
                        alert.ping = item.discord_ping;
                        self.early_sold_alerts.lock().unwrap().insert(order.order_id);
                        self.send(alert).await;
                    }
                    continue;
                }
                OrderEvent::Cancelled { order } => {
                    self.early_sold_alerts.lock().unwrap().remove(&order.order_id);
                    self.forget_closed(order.order_id);
                    continue;
                }
                OrderEvent::Expired { order } => {
                    self.forget_closed(order.order_id);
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
        Ok(orders)
    }

    /// Compare every open order with its live market book, publish the watch
    /// list to the UI, and alert on new undercuts.
    async fn update_watch_list(&self, all: &[(Character, Vec<Order>)]) {
        let mine: HashSet<i64> = all
            .iter()
            .flat_map(|(_, orders)| orders.iter().map(|o| o.order_id))
            .collect();

        // One book fetch per location covering all its types.
        let mut by_location: HashMap<i64, Vec<i64>> = HashMap::new();
        for (_, orders) in all {
            for o in orders {
                let types = by_location.entry(o.location_id).or_default();
                if !types.contains(&o.type_id) {
                    types.push(o.type_id);
                }
            }
        }
        let mut all_types: Vec<i64> = by_location.values().flatten().copied().collect();
        all_types.sort_unstable();
        all_types.dedup();

        // Markets to compare against: Jita, everywhere you have orders, and
        // every shipping route destination. Each book covers all your types.
        let routes = crate::shipping::load_routes(&self.dir).unwrap_or_default();
        let profile = self.current_profile().await;
        let mut markets: Vec<i64> = by_location.keys().copied().collect();
        markets.push(JITA_4_4);
        markets.extend(routes.iter().flat_map(|r| r.end_ids()));
        markets.sort_unstable();
        markets.dedup();

        let mut books = HashMap::new();
        // Locations shown from their last good book: when it was read, and
        // the types it covers.
        let mut stale: HashMap<i64, (u64, HashSet<i64>)> = HashMap::new();
        let mut places = HashMap::new();
        for m in &markets {
            let book = match self.services.orders_at(*m, &all_types).await {
                Ok(orders) => {
                    self.last_books.lock().unwrap().insert(
                        *m,
                        LastBook {
                            orders: orders.clone(),
                            types: all_types.iter().copied().collect(),
                            at: now(),
                        },
                    );
                    Ok(orders)
                }
                Err(e) => {
                    let last = self.last_books.lock().unwrap();
                    match last.get(m).filter(|b| now() - b.at <= KEEP_BOOK_SECS) {
                        Some(b) => {
                            eprintln!(
                                "Watch list: using prices from {}s ago at {m}: {e}",
                                now() - b.at
                            );
                            stale.insert(*m, (b.at, b.types.clone()));
                            Ok(b.orders.clone())
                        }
                        None => {
                            if !by_location.contains_key(m) {
                                eprintln!("Watch list: no prices at {m}: {e}");
                            }
                            Err(e)
                        }
                    }
                }
            };
            books.insert(*m, book);
            let (name, system) = match self.services.location(*m).await {
                Ok(s) => (s.name, s.system_id),
                Err(_) => (format!("Location {m}"), 0),
            };
            places.insert(*m, (name, system));
        }
        let quotes_for = |type_id: i64| -> Vec<relocate::MarketQuote> {
            markets
                .iter()
                .filter_map(|m| {
                    let book = books.get(m)?.as_ref().ok()?;
                    let (name, system) = places.get(m)?;
                    Some(relocate::MarketQuote {
                        location_id: *m,
                        location_name: name.clone(),
                        system_id: *system,
                        best_sell: watch::best_prices(book, type_id, &mine).0,
                    })
                })
                .collect()
        };

        let mut volumes = HashMap::new();
        for t in &all_types {
            if let Ok(info) = self
                .services
                .universe
                .type_info(&self.services.esi, *t)
                .await
            {
                volumes.insert(*t, info.volume);
            }
        }

        let mut list = Vec::new();
        for (c, orders) in all {
            for o in orders {
                let type_name = self.type_name(o.type_id).await;
                let location_name = self.location_name(Some(o.location_id)).await;
                let mut w = WatchedOrder {
                    order_id: o.order_id,
                    character_name: c.name.clone(),
                    type_id: o.type_id,
                    type_name,
                    location_id: o.location_id,
                    location_name,
                    is_buy_order: o.is_buy_order,
                    price: o.price,
                    volume_remain: o.volume_remain,
                    volume_total: o.volume_total,
                    best_competitor: -1.0,
                    standing: Standing::Unknown,
                    suggested: -1.0,
                    error: None,
                    previous_standing: None,
                    status_changed_at: 0,
                    jita_sell: -1.0,
                    jita_buy: -1.0,
                    vs_jita: None,
                    relocation: None,
                    volume: volumes.get(&o.type_id).copied().unwrap_or(-1.0),
                    prices_from: 0,
                    sold_out_at: 0,
            closing: false,
                    units_ahead: 0,
                };
                let old = stale.get(&o.location_id);
                if let Some((at, _)) = old {
                    w.prices_from = *at;
                }
                if let Some(Ok(jb)) = books.get(&JITA_4_4) {
                    (w.jita_sell, w.jita_buy) = watch::best_prices(jb, o.type_id, &mine);
                }
                match books.get(&o.location_id) {
                    // An older book from before this item was listed doesn't have it.
                    Some(Ok(_)) if old.is_some_and(|(_, types)| !types.contains(&o.type_id)) => {
                        w.error = Some("ESI did not answer; no earlier prices for this item".into());
                    }
                    Some(Ok(book)) => {
                        let (price, best, standing, suggested) = watch::evaluate(o, book, &mine);
                        w.units_ahead = watch::units_ahead(o, book, &mine, price);
                        w.price = price;
                        w.best_competitor = best;
                        w.standing = standing;
                        w.suggested = suggested;
                    }
                    Some(Err(e)) => w.error = Some(format!("{e}")),
                    None => {}
                }
                let here_route = crate::shipping::route_for_location(
                    &routes,
                    crate::shipping::Place {
                        location_id: o.location_id,
                        system_id: places.get(&o.location_id).map_or(0, |p| p.1),
                    },
                );
                if w.is_buy_order {
                    let c = crate::shipping::compare_with_jita(
                        &crate::shipping::JitaCompareInput {
                            order_id: w.order_id,
                            is_buy_order: true,
                            price: w.price,
                            jita_sell: w.jita_sell,
                            jita_buy: w.jita_buy,
                            volume: w.volume,
                            quantity: w.volume_remain as f64,
                            route: here_route.map(|(r, _)| r.clone()),
                        },
                        &profile,
                    );
                    w.vs_jita = (c.valid && o.location_id != JITA_4_4).then_some(c);
                } else {
                    let keep_price = if w.standing.is_beaten() && w.suggested > 0.0 {
                        w.suggested
                    } else {
                        w.price
                    };
                    let held = relocate::Stock {
                        location_id: o.location_id,
                        system_id: places.get(&o.location_id).map_or(0, |p| p.1),
                        listed_price: Some(keep_price),
                        quantity: w.volume_remain as f64,
                        volume: w.volume,
                        jita_sell: w.jita_sell,
                    };
                    w.relocation =
                        relocate::evaluate(&held, &quotes_for(o.type_id), &routes, &profile);
                }
                list.push(w);
            }
        }
        list.sort_by(|a, b| {
            (!a.standing.is_beaten())
                .cmp(&!b.standing.is_beaten())
                .then(a.type_name.cmp(&b.type_name))
        });

        let path = state_path(&self.dir, "watch.json");
        let mut state: WatchState = load_state(&path);
        state.track_status(&mut list, now());
        let fresh: Vec<WatchedOrder> = state.newly_beaten(&list).into_iter().cloned().collect();
        save_state(&path, &state);

        eprintln!(
            "Watch list: {} orders, {} beaten, {} without market data, {} sells with move advice ({} worth moving)",
            list.len(),
            list.iter().filter(|w| w.standing.is_beaten()).count(),
            list.iter().filter(|w| w.error.is_some()).count(),
            list.iter().filter(|w| w.relocation.is_some()).count(),
            list.iter()
                .filter(|w| w.relocation.as_ref().is_some_and(|r| r.best_move.is_some()))
                .count()
        );
        for w in list.iter().filter(|w| w.error.is_some()) {
            eprintln!(
                "  {} @ {}: {}",
                w.type_name,
                w.location_name,
                w.error.as_deref().unwrap_or("")
            );
        }
        // Recently sold out orders ride along (not part of status tracking).
        {
            let mut sold = self.sold_out.lock().unwrap();
            sold.retain(|w| now().saturating_sub(w.sold_out_at) < SOLD_OUT_KEEP_SECS);
            list.extend(sold.iter().cloned());
        }
        *self.watch_list.write().await = list.clone();
        self.saved_at.store(0, std::sync::atomic::Ordering::Relaxed);
        self.app.emit("watch-list", &list).ok();
        save_state(
            &state_path(&self.dir, SAVED_LIST),
            &SavedWatchList {
                saved_at: now(),
                orders: list.clone(),
            },
        );

        for w in fresh {
            let (verb, what) = if w.is_buy_order {
                ("Outbid", "buy")
            } else {
                ("Undercut", "sell")
            };
            let bigger = w.standing == Standing::QtyUndercut;
            let title = if bigger {
                format!("{verb} by a bigger stack: {}", w.type_name)
            } else {
                format!("{verb}: {}", w.type_name)
            };
            self.send_about(w.type_id, Alert::new(
                AlertKind::Undercut,
                &w.character_name,
                title,
                format!(
                    "Your {what} at {} vs {}\n{} ahead of you, you have {} left\nRetake top at {}\n{}",
                    format_isk(w.price),
                    format_isk(w.best_competitor),
                    w.units_ahead,
                    w.volume_remain,
                    crate::pricing::format_order_price(w.suggested),
                    w.location_name
                ),
            ))
            .await;
        }
    }

    /// Rough value of a contract's included items at EVE average prices.
    async fn contract_value(&self, c: &Character, token: &str, contract_id: i64) -> Option<f64> {
        let esi = &self.services.esi;
        let items: Vec<ContractItem> = esi
            .get(
                &format!(
                    "/characters/{}/contracts/{contract_id}/items/",
                    c.character_id
                ),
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
            .get_all_pages(
                &format!("/characters/{}/contracts/", c.character_id),
                Some(&token),
            )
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
