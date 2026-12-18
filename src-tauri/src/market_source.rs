//! Order books pulled from ESI for a single location (Jita or wherever you sell).

use crate::esi::auth::Auth;
use crate::esi::universe::{StationInfo, Universe};
use crate::esi::EsiClient;
use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};

pub const JITA_4_4: i64 = 60003760;

/// Player structure IDs are far above the NPC station range.
pub fn is_structure(location_id: i64) -> bool {
    location_id > 1_000_000_000_000
}

#[derive(Debug, Clone, Deserialize)]
pub struct EsiOrder {
    #[serde(default)]
    pub order_id: i64,
    pub type_id: i64,
    pub location_id: i64,
    pub price: f64,
    pub volume_remain: i64,
    pub is_buy_order: bool,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BookSummary {
    pub location_id: i64,
    pub location_name: String,
    /// Lowest sell price, -1 if none.
    pub best_sell: f64,
    /// Second-lowest distinct sell price, -1 if none.
    pub second_sell: f64,
    /// Highest buy price, -1 if none.
    pub best_buy: f64,
    pub sell_count: usize,
    pub buy_count: usize,
    pub sell_volume: i64,
    pub buy_volume: i64,
}

/// Summarise the orders for one type at one location.
pub fn summarize(orders: &[EsiOrder], type_id: i64, location_id: i64) -> BookSummary {
    let mut sells: Vec<&EsiOrder> = orders
        .iter()
        .filter(|o| o.type_id == type_id && o.location_id == location_id && !o.is_buy_order)
        .collect();
    let buys: Vec<&EsiOrder> = orders
        .iter()
        .filter(|o| o.type_id == type_id && o.location_id == location_id && o.is_buy_order)
        .collect();
    sells.sort_by(|a, b| a.price.total_cmp(&b.price));

    let best_sell = sells.first().map(|o| o.price).unwrap_or(-1.0);
    let second_sell = sells
        .iter()
        .map(|o| o.price)
        .find(|&p| p > best_sell)
        .unwrap_or(-1.0);
    let best_buy = buys
        .iter()
        .map(|o| o.price)
        .max_by(|a, b| a.total_cmp(b))
        .unwrap_or(-1.0);

    BookSummary {
        location_id,
        location_name: String::new(),
        best_sell,
        second_sell,
        best_buy,
        sell_count: sells.len(),
        buy_count: buys.len(),
        sell_volume: sells.iter().map(|o| o.volume_remain).sum(),
        buy_volume: buys.iter().map(|o| o.volume_remain).sum(),
    }
}

/// Fetch the order book for `type_id` at an NPC station.
pub async fn fetch_book(
    esi: &EsiClient,
    universe: &Universe,
    location_id: i64,
    type_id: i64,
) -> Result<BookSummary> {
    if is_structure(location_id) {
        return Err(anyhow!("structure markets need an EVE login"));
    }
    let station = universe.station(esi, location_id).await?;
    let orders: Vec<EsiOrder> = esi
        .get_all_pages(
            &format!(
                "/markets/{}/orders/?order_type=all&type_id={type_id}",
                station.region_id
            ),
            None,
        )
        .await?;
    let mut book = summarize(&orders, type_id, location_id);
    book.location_name = station.name;
    Ok(book)
}

/// Shared ESI state, managed by Tauri.
pub struct MarketServices {
    pub esi: EsiClient,
    pub universe: Universe,
    pub auth: Auth,
}

impl MarketServices {
    /// Access token of the first logged-in character, if any.
    pub async fn any_token(&self) -> Option<String> {
        for c in self.auth.characters().await {
            match self.auth.access_token(c.character_id).await {
                Ok(t) => return Some(t),
                Err(e) => eprintln!("Token for {} failed: {e}", c.name),
            }
        }
        None
    }

    /// Every order for the given types at a station or structure. Structure
    /// markets need a logged-in character with docking access; the whole
    /// structure book is fetched once (ESI caches it ~5 min) then filtered.
    pub async fn orders_at(&self, location_id: i64, type_ids: &[i64]) -> Result<Vec<EsiOrder>> {
        let mut out = Vec::new();
        if is_structure(location_id) {
            let token = self
                .any_token()
                .await
                .ok_or_else(|| anyhow!("log in to EVE to read structure markets"))?;
            let all: Vec<EsiOrder> = self
                .esi
                .get_all_pages(&format!("/markets/structures/{location_id}/"), Some(&token))
                .await?;
            out.extend(all.into_iter().filter(|o| type_ids.contains(&o.type_id)));
        } else {
            // One request per type, 8 at a time. A type that fails is skipped
            // (it just has no prices) unless every type fails.
            use futures::stream::{self, StreamExt};
            let region = self.universe.station(&self.esi, location_id).await?.region_id;
            let results: Vec<Result<Vec<EsiOrder>>> = stream::iter(type_ids.iter().copied())
                .map(|type_id| async move {
                    self.esi
                        .get_all_pages(
                            &format!("/markets/{region}/orders/?order_type=all&type_id={type_id}"),
                            None,
                        )
                        .await
                })
                .buffer_unordered(8)
                .collect()
                .await;
            let mut last_error = None;
            let mut failed = 0;
            for r in results {
                match r {
                    Ok(orders) => out.extend(orders),
                    Err(e) => {
                        failed += 1;
                        last_error = Some(e);
                    }
                }
            }
            if let Some(e) = last_error {
                if failed == type_ids.len() {
                    return Err(e);
                }
                eprintln!("Market at {location_id}: {failed} of {} types failed: {e}", type_ids.len());
            }
        }
        out.retain(|o| o.location_id == location_id);
        Ok(out)
    }

    /// Station or structure info (structures need a logged-in character).
    pub async fn location(&self, location_id: i64) -> Result<StationInfo> {
        if is_structure(location_id) {
            let token = self
                .any_token()
                .await
                .ok_or_else(|| anyhow!("log in to EVE to look up structures"))?;
            self.universe
                .structure(&self.esi, location_id, &token)
                .await
        } else {
            self.universe.station(&self.esi, location_id).await
        }
    }
}

/// Jita prices and item volume for one type, sent to the UI after an export.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReferencePrices {
    pub type_id: i64,
    pub jita: Option<BookSummary>,
    /// Packaged volume in m3.
    pub volume: Option<f64>,
    pub errors: Vec<String>,
}

pub async fn fetch_reference(services: &MarketServices, type_id: i64) -> ReferencePrices {
    let (jita, info) = tokio::join!(
        fetch_book(&services.esi, &services.universe, JITA_4_4, type_id),
        services.universe.type_info(&services.esi, type_id)
    );
    let mut out = ReferencePrices {
        type_id,
        ..Default::default()
    };
    match jita {
        Ok(b) => out.jita = Some(b),
        Err(e) => out.errors.push(format!("Jita prices: {e}")),
    }
    match info {
        Ok(t) => out.volume = Some(t.volume),
        Err(e) => out.errors.push(format!("Item volume: {e}")),
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn o(price: f64, buy: bool, loc: i64) -> EsiOrder {
        EsiOrder {
            order_id: 0,
            type_id: 34,
            location_id: loc,
            price,
            volume_remain: 10,
            is_buy_order: buy,
        }
    }

    #[test]
    fn summarizes_one_station() {
        let orders = vec![
            o(5.0, false, JITA_4_4),
            o(5.0, false, JITA_4_4),
            o(6.0, false, JITA_4_4),
            o(1.0, false, 123), // other station
            o(4.0, true, JITA_4_4),
            o(4.5, true, JITA_4_4),
        ];
        let b = summarize(&orders, 34, JITA_4_4);
        assert_eq!(b.best_sell, 5.0);
        assert_eq!(b.second_sell, 6.0);
        assert_eq!(b.best_buy, 4.5);
        assert_eq!(b.sell_count, 3);
        assert_eq!(b.sell_volume, 30);
    }

    #[test]
    fn empty_book() {
        let b = summarize(&[], 34, JITA_4_4);
        assert_eq!(b.best_sell, -1.0);
        assert_eq!(b.second_sell, -1.0);
        assert_eq!(b.best_buy, -1.0);
    }

    /// Live call to ESI. Run with `cargo test -- --ignored live_jita`.
    #[tokio::test]
    #[ignore]
    async fn live_jita_tritanium() {
        let dir = std::env::temp_dir().join("market_toolbox_test");
        std::fs::create_dir_all(&dir).unwrap();
        let services = MarketServices {
            esi: EsiClient::new().unwrap(),
            universe: Universe::load(&dir),
            auth: Auth::load(&dir, reqwest::Client::new()),
        };
        let r = fetch_reference(&services, 34).await;
        println!("{r:#?}");
        assert!(r.errors.is_empty(), "{:?}", r.errors);
        let jita = r.jita.unwrap();
        assert!(jita.best_sell > 0.0 && jita.best_buy > 0.0);
        assert!(jita.best_buy < jita.best_sell);
        assert_eq!(r.volume, Some(0.01));
    }
}
