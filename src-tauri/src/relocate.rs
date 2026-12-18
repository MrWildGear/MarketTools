//! "Sell this stock where it is, or haul it to another market?"
//!
//! Works for stock already on a sell order and for stock sitting in a hangar.
//! Every other market is priced one tick under its best sell, after a new
//! broker fee, sales tax and shipping. Keeping stock that is already listed
//! only costs sales tax (the broker fee is paid); keeping hangar stock means
//! listing it here, which pays both.

use crate::pricing;
use crate::profile::Profile;
use crate::shipping::{self, Place, ShippingRoute};
use serde::{Deserialize, Serialize};

/// Best price from other people at one market.
#[derive(Debug, Clone)]
pub struct MarketQuote {
    pub location_id: i64,
    pub location_name: String,
    /// Solar system, to make moves inside one system free. 0 if unknown.
    pub system_id: i64,
    /// Lowest sell from others, -1 if none.
    pub best_sell: f64,
}

/// The stock being judged.
#[derive(Debug, Clone)]
pub struct Stock {
    pub location_id: i64,
    pub system_id: i64,
    /// Some(price) when it is on a sell order (your price, or the retake price
    /// when beaten); None when it sits in a hangar.
    pub listed_price: Option<f64>,
    pub quantity: f64,
    /// Packaged m3 per unit, -1 if unknown.
    pub volume: f64,
    /// Jita sell, used as the collateral value; -1 if unknown.
    pub jita_sell: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MarketOption {
    pub location_id: i64,
    pub location_name: String,
    pub system_id: i64,
    /// Price you would list at there.
    pub list_price: f64,
    pub ship_per_unit: f64,
    /// What one unit nets there after broker fee, sales tax and shipping.
    pub net_per_unit: f64,
    /// `net_per_unit` minus what keeping the order nets.
    pub gain_per_unit: f64,
    /// Gain as a percent of what keeping the order nets.
    pub gain_pct: f64,
    pub gain_total: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Relocation {
    /// Price it sells at if kept here, -1 when there is no market here.
    pub keep_price: f64,
    /// What one unit nets if kept here (0 when there is no market here).
    pub keep_net: f64,
    /// False when hangar stock has no market where it is.
    pub keep_available: bool,
    /// Every market that could be priced, best first.
    pub options: Vec<MarketOption>,
    /// The best option, when it beats keeping the order.
    pub best_move: Option<MarketOption>,
}

pub fn evaluate(
    order: &Stock,
    quotes: &[MarketQuote],
    routes: &[ShippingRoute],
    profile: &Profile,
) -> Option<Relocation> {
    if order.volume < 0.0 || order.listed_price.is_some_and(|p| p <= 0.0) {
        return None;
    }
    let qty = order.quantity.max(1.0);
    let list_fees = pricing::sell_broker_fee(profile) + pricing::sales_tax(profile);
    let (keep_price, keep_net) = match order.listed_price {
        Some(p) => (p, p * (1.0 - pricing::sales_tax(profile))),
        None => quotes
            .iter()
            .find(|q| q.location_id == order.location_id && q.best_sell > 0.0)
            .and_then(|q| pricing::undercut(q.best_sell))
            .map_or((-1.0, 0.0), |p| (p, p * (1.0 - list_fees))),
    };
    let keep_available = keep_price > 0.0;

    let mut options: Vec<MarketOption> = quotes
        .iter()
        .filter(|q| q.location_id != order.location_id && q.best_sell > 0.0)
        .filter_map(|q| {
            let list_price = pricing::undercut(q.best_sell)?;
            let here = Place { location_id: order.location_id, system_id: order.system_id };
            let there = Place { location_id: q.location_id, system_id: q.system_id };
            // Only paths a shipping route runs, or free moves inside one system.
            let ship_per_unit = if here.same_system(there) {
                0.0
            } else {
                let r = shipping::route_between(routes, here, there)?;
                let value = if order.jita_sell > 0.0 { order.jita_sell } else { list_price };
                let per_unit = order.volume * r.isk_per_m3 + value * r.collateral_pct;
                (per_unit * qty).max(r.min_fee) / qty
            };
            let net_per_unit = list_price * (1.0 - list_fees) - ship_per_unit;
            let gain_per_unit = net_per_unit - keep_net;
            Some(MarketOption {
                location_id: q.location_id,
                location_name: q.location_name.clone(),
                system_id: q.system_id,
                list_price,
                ship_per_unit,
                net_per_unit,
                gain_per_unit,
                gain_pct: if keep_net > 0.0 { 100.0 * gain_per_unit / keep_net } else { 0.0 },
                gain_total: gain_per_unit * qty,
            })
        })
        .collect();
    options.sort_by(|a, b| b.net_per_unit.total_cmp(&a.net_per_unit));
    // Only worth the hassle when it beats keeping by the profile's margin.
    // With no market here any profitable market beats keeping.
    let best_move = options
        .first()
        .filter(|o| {
            if keep_available {
                o.gain_per_unit > 0.0 && o.gain_pct >= profile.move_min_gain
            } else {
                o.net_per_unit > 0.0
            }
        })
        .cloned();

    Some(Relocation {
        keep_price,
        keep_net,
        keep_available,
        options,
        best_move,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::market_source::JITA_4_4;

    const HERE: i64 = 1_000_000_000_001; // a structure
    const OTHER: i64 = 60008494;

    fn zero_fees() -> Profile {
        let mut p = Profile::default("t".into());
        p.move_min_gain = 0.0;
        p.use_sell_custom_broker = true;
        p.sell_custom_broker = 0.0;
        p.sales_tax_base = 0.0;
        p
    }

    /// Runs from HERE (system 1) to Jita and to OTHER.
    fn default_route() -> ShippingRoute {
        let end = |location_id, system_id| crate::shipping::RouteEnd {
            location_id,
            name: String::new(),
            system_id,
        };
        ShippingRoute {
            name: "JF".into(),
            from: vec![end(HERE, 1)],
            to: vec![end(JITA_4_4, 2), end(OTHER, 3)],
            isk_per_m3: 100.0,
            ..Default::default()
        }
    }

    #[test]
    fn markets_without_a_route_are_not_options() {
        // Only Jita is on the route; Amarr (system 4) is not.
        let mut r = default_route();
        r.to.truncate(1);
        let quotes = [quote(JITA_4_4, 2, 12_000.0), quote(OTHER, 4, 15_000.0)];
        let rel = evaluate(&held(10_000.0), &quotes, &[r], &zero_fees()).unwrap();
        assert_eq!(rel.options.len(), 1);
        assert_eq!(rel.options[0].location_id, JITA_4_4);
    }

    fn held(keep_price: f64) -> Stock {
        Stock {
            location_id: HERE,
            system_id: 1,
            listed_price: Some(keep_price),
            quantity: 10.0,
            volume: 10.0, // 1,000 ISK per unit to ship
            jita_sell: -1.0,
        }
    }

    fn quote(location_id: i64, system_id: i64, best_sell: f64) -> MarketQuote {
        MarketQuote {
            location_id,
            location_name: format!("{location_id}"),
            system_id,
            best_sell,
        }
    }

    #[test]
    fn recommends_the_best_market_after_shipping() {
        let quotes = [quote(JITA_4_4, 2, 12_000.0), quote(OTHER, 3, 15_000.0)];
        let r = evaluate(&held(10_000.0), &quotes, &[default_route()], &zero_fees()).unwrap();
        let best = r.best_move.unwrap();
        assert_eq!(best.location_id, OTHER);
        // Lists at 14,990, minus 1,000 shipping.
        assert!((best.net_per_unit - 13_990.0).abs() < 1e-9);
        assert!((best.gain_pct - 39.9).abs() < 1e-9);
        assert!((best.gain_total - 39_900.0).abs() < 1e-9);
        assert_eq!(r.options.len(), 2);
    }

    #[test]
    fn keeps_when_nothing_beats_it() {
        let quotes = [quote(JITA_4_4, 2, 10_500.0)]; // 10,490 - 1,000 < 10,000
        let r = evaluate(&held(10_000.0), &quotes, &[default_route()], &zero_fees()).unwrap();
        assert!(r.best_move.is_none());
        assert!(r.options[0].gain_per_unit < 0.0);
    }

    #[test]
    fn same_system_is_free_and_no_route_skips() {
        let quotes = [quote(OTHER, 1, 10_500.0)];
        let r = evaluate(&held(10_000.0), &quotes, &[], &zero_fees()).unwrap();
        assert_eq!(r.options[0].ship_per_unit, 0.0);
        // Another system with no route at all cannot be priced.
        let quotes = [quote(OTHER, 9, 10_500.0)];
        assert!(evaluate(&held(10_000.0), &quotes, &[], &zero_fees()).unwrap().options.is_empty());
    }

    #[test]
    fn sunk_broker_fee_favours_keeping() {
        // Same price elsewhere in the same system: relisting pays a new broker fee.
        let mut p = zero_fees();
        p.sell_custom_broker = 0.02;
        let quotes = [quote(OTHER, 1, 10_000.0 + 10.0)];
        let r = evaluate(&held(10_000.0), &quotes, &[], &p).unwrap();
        assert!(r.best_move.is_none());
    }

    #[test]
    fn small_gains_below_the_setting_are_not_suggested() {
        // Nets 10,490 vs 10,000 kept: +4.9%.
        let quotes = [quote(OTHER, 1, 10_500.0)];
        let mut p = zero_fees();
        p.move_min_gain = 5.0;
        let r = evaluate(&held(10_000.0), &quotes, &[], &p).unwrap();
        assert!(r.best_move.is_none());
        p.move_min_gain = 4.0;
        assert!(evaluate(&held(10_000.0), &quotes, &[], &p).unwrap().best_move.is_some());
    }

    #[test]
    fn hangar_stock_pays_fees_to_list_here() {
        let mut p = zero_fees();
        p.sell_custom_broker = 0.02;
        let mut h = held(0.0);
        h.listed_price = None;
        // Here sells at 10,000 (lists at 9,999); same price in the same system elsewhere.
        let quotes = [quote(HERE, 1, 10_000.0), quote(OTHER, 1, 10_000.0)];
        let r = evaluate(&h, &quotes, &[], &p).unwrap();
        assert!(r.keep_available);
        assert!((r.keep_net - 9_999.0 * 0.98).abs() < 1e-9);
        // Both pay the same broker fee, so there is nothing to gain.
        assert!(r.best_move.is_none());
        assert_eq!(r.options.len(), 1);
    }

    #[test]
    fn hangar_with_no_market_moves_to_the_best_market() {
        let mut h = held(0.0);
        h.listed_price = None;
        let quotes = [quote(JITA_4_4, 2, 12_000.0), quote(OTHER, 3, 15_000.0)];
        let r = evaluate(&h, &quotes, &[default_route()], &zero_fees()).unwrap();
        assert!(!r.keep_available);
        assert_eq!(r.best_move.unwrap().location_id, OTHER);
    }

    #[test]
    fn needs_a_price_and_volume() {
        let mut h = held(10_000.0);
        h.volume = -1.0;
        assert!(evaluate(&h, &[], &[], &zero_fees()).is_none());
        assert!(evaluate(&held(-1.0), &[], &[], &zero_fees()).is_none());
    }
}
