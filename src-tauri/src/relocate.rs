//! "Should I take this sell order down and sell the stock somewhere else?"
//!
//! Compares keeping a sell order where it is with cancelling it, hauling the
//! stock to another market (Jita, or anywhere else you trade) and listing it
//! there one tick under the best sell. The broker fee already paid on the
//! current order is sunk, so keeping it only costs sales tax; listing
//! elsewhere pays a new broker fee, sales tax and shipping.

use crate::market_source::JITA_4_4;
use crate::pricing;
use crate::profile::Profile;
use crate::shipping::{self, ShippingRoute};
use serde::Serialize;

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

/// The sell order being judged.
#[derive(Debug, Clone)]
pub struct HeldOrder {
    pub location_id: i64,
    pub system_id: i64,
    /// Price it would sell at if kept (your price, or the retake price when beaten).
    pub keep_price: f64,
    pub quantity: f64,
    /// Packaged m3 per unit, -1 if unknown.
    pub volume: f64,
    /// Jita sell, used as the collateral value; -1 if unknown.
    pub jita_sell: f64,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MarketOption {
    pub location_id: i64,
    pub location_name: String,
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

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Relocation {
    pub keep_price: f64,
    /// What one unit nets if you keep the order (sales tax only).
    pub keep_net: f64,
    /// Every market that could be priced, best first.
    pub options: Vec<MarketOption>,
    /// The best option, when it beats keeping the order.
    pub best_move: Option<MarketOption>,
}

/// Route for hauling from `from` to `to`: to Jita uses the route serving
/// where the stock is; elsewhere uses the route serving the destination.
fn route_between(routes: &[ShippingRoute], from: i64, to: i64) -> Option<&ShippingRoute> {
    let serving = if to == JITA_4_4 { from } else { to };
    shipping::route_for_location(routes, serving).map(|(r, _)| r)
}

pub fn evaluate(
    order: &HeldOrder,
    quotes: &[MarketQuote],
    routes: &[ShippingRoute],
    profile: &Profile,
) -> Option<Relocation> {
    if order.keep_price <= 0.0 || order.volume < 0.0 {
        return None;
    }
    let qty = order.quantity.max(1.0);
    let keep_net = order.keep_price * (1.0 - pricing::sales_tax(profile));
    let list_fees = pricing::sell_broker_fee(profile) + pricing::sales_tax(profile);

    let mut options: Vec<MarketOption> = quotes
        .iter()
        .filter(|q| q.location_id != order.location_id && q.best_sell > 0.0)
        .filter_map(|q| {
            let list_price = pricing::undercut(q.best_sell)?;
            let same_system = q.system_id != 0 && q.system_id == order.system_id;
            let ship_per_unit = if same_system {
                0.0
            } else {
                let r = route_between(routes, order.location_id, q.location_id)?;
                let value = if order.jita_sell > 0.0 { order.jita_sell } else { list_price };
                let per_unit = order.volume * r.isk_per_m3 + value * r.collateral_pct;
                (per_unit * qty).max(r.min_fee) / qty
            };
            let net_per_unit = list_price * (1.0 - list_fees) - ship_per_unit;
            let gain_per_unit = net_per_unit - keep_net;
            Some(MarketOption {
                location_id: q.location_id,
                location_name: q.location_name.clone(),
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
    let best_move = options
        .first()
        .filter(|o| o.gain_per_unit > 0.0 && o.gain_pct >= profile.move_min_gain)
        .cloned();

    Some(Relocation {
        keep_price: order.keep_price,
        keep_net,
        options,
        best_move,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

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

    fn default_route() -> ShippingRoute {
        ShippingRoute {
            name: "JF".into(),
            destination_ids: vec![],
            destination_names: vec![],
            isk_per_m3: 100.0,
            collateral_pct: 0.0,
            min_fee: 0.0,
            is_default: true,
        }
    }

    fn held(keep_price: f64) -> HeldOrder {
        HeldOrder {
            location_id: HERE,
            system_id: 1,
            keep_price,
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
    fn needs_a_price_and_volume() {
        let mut h = held(10_000.0);
        h.volume = -1.0;
        assert!(evaluate(&h, &[], &[], &zero_fees()).is_none());
        assert!(evaluate(&held(-1.0), &[], &[], &zero_fees()).is_none());
    }
}
