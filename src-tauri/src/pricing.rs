//! Price and fee math. All tick math is done in integer cents so that
//! floating point never pushes a suggested price onto the wrong tick.

use crate::profile::Profile;
use serde::Serialize;

/// EVE allows at most this many significant digits in an order price.
const SIG_DIGITS: u32 = 4;

fn to_cents(price: f64) -> i64 {
    (price * 100.0).round() as i64
}

fn from_cents(cents: i64) -> f64 {
    cents as f64 / 100.0
}

fn digit_count(cents: i64) -> u32 {
    if cents <= 0 {
        1
    } else {
        cents.ilog10() + 1
    }
}

/// Size of one price tick (in cents) for a price of `cents`.
fn tick_cents(cents: i64) -> i64 {
    let digits = digit_count(cents);
    if digits <= SIG_DIGITS {
        1
    } else {
        10_i64.pow(digits - SIG_DIGITS)
    }
}

fn floor_to_tick(cents: i64) -> i64 {
    let t = tick_cents(cents);
    cents / t * t
}

fn ceil_to_tick(cents: i64) -> i64 {
    let t = tick_cents(cents);
    (cents + t - 1) / t * t
}

/// Highest valid price strictly below `top_sell`: the price that undercuts it
/// by the smallest possible amount.
pub fn undercut(top_sell: f64) -> Option<f64> {
    let c = to_cents(top_sell);
    if c <= 1 {
        return None;
    }
    Some(from_cents(floor_to_tick(c - 1)))
}

/// Lowest valid price strictly above `top_buy`: the price that outbids it
/// by the smallest possible amount.
pub fn overbid(top_buy: f64) -> Option<f64> {
    let c = to_cents(top_buy);
    if c < 0 {
        return None;
    }
    Some(from_cents(ceil_to_tick(c + 1)))
}

/// Lowest valid order price at or above `price`.
pub fn at_least(price: f64) -> f64 {
    if price <= 0.0 || !price.is_finite() {
        return price;
    }
    from_cents(ceil_to_tick((price * 100.0).ceil() as i64))
}

/// Price as you'd type it into the EVE client (no separators).
pub fn format_order_price(price: f64) -> String {
    let s = format!("{price:.2}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    s.to_string()
}

pub fn npc_broker_fee(profile: &Profile) -> f64 {
    (profile.broker_fee_base
        - (profile.broker_relations as f64 * 0.3
            + profile.faction_standing * 0.03
            + profile.corp_standing * 0.02))
        .max(0.0)
        / 100.0
}

pub fn buy_broker_fee(profile: &Profile) -> f64 {
    if profile.use_buy_custom_broker {
        profile.buy_custom_broker
    } else {
        npc_broker_fee(profile)
    }
}

pub fn sell_broker_fee(profile: &Profile) -> f64 {
    if profile.use_sell_custom_broker {
        profile.sell_custom_broker
    } else {
        npc_broker_fee(profile)
    }
}

pub fn sales_tax(profile: &Profile) -> f64 {
    profile.sales_tax_base / 100.0 * (1.0 - profile.accounting as f64 * 0.11)
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TradeCalc {
    pub revenue: f64,
    pub cost_of_sales: f64,
    pub profit: f64,
    pub margin: f64,
    pub markup: f64,
    pub buy_order_cost: f64,
    pub sell_order_cost: f64,
}

/// Profit for one unit bought at `buy_price` (via buy order) and sold at
/// `sell_price` (via sell order). Prices are the prices you would list at.
pub fn calculate_trade(sell_price: f64, buy_price: f64, profile: &Profile) -> TradeCalc {
    if sell_price <= 0.0 || buy_price <= 0.0 {
        return TradeCalc::default();
    }
    let buy_fee = buy_broker_fee(profile);
    let sell_fee = sell_broker_fee(profile);
    let tax = sales_tax(profile);

    let buy_order_cost = buy_price * buy_fee;
    let sell_order_cost = sell_price * (sell_fee + tax);
    let revenue = sell_price - sell_order_cost;
    let cost_of_sales = buy_price + buy_order_cost;
    let profit = revenue - cost_of_sales;

    TradeCalc {
        revenue,
        cost_of_sales,
        profit,
        margin: if revenue != 0.0 { 100.0 * profit / revenue } else { 0.0 },
        markup: if cost_of_sales != 0.0 { 100.0 * profit / cost_of_sales } else { 0.0 },
        buy_order_cost,
        sell_order_cost,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valid(price: f64) -> bool {
        let c = to_cents(price);
        c == floor_to_tick(c)
    }

    #[test]
    fn undercut_small_prices() {
        assert_eq!(undercut(12.36), Some(12.35));
        assert_eq!(undercut(0.02), Some(0.01));
        assert_eq!(undercut(0.01), None);
        assert_eq!(undercut(10.0), Some(9.99));
    }

    #[test]
    fn undercut_crosses_magnitude() {
        // 1000.00 -> 999.9 is the highest 4-sig-fig price below it
        assert_eq!(undercut(1000.0), Some(999.9));
        assert_eq!(undercut(1_000_000.0), Some(999_900.0));
    }

    #[test]
    fn undercut_large_prices() {
        assert_eq!(undercut(1_234_000.0), Some(1_233_000.0));
        // top order not on our grid (placed before the rule or by modify)
        assert_eq!(undercut(1_234_567.89), Some(1_234_000.0));
        assert_eq!(undercut(12_350_000_000.0), Some(12_340_000_000.0));
    }

    #[test]
    fn overbid_prices() {
        assert_eq!(overbid(12.35), Some(12.36));
        assert_eq!(overbid(999.9), Some(1000.0));
        assert_eq!(overbid(1_234_000.0), Some(1_235_000.0));
        assert_eq!(overbid(1_234_567.89), Some(1_235_000.0));
        assert_eq!(overbid(9_999_000.0), Some(10_000_000.0));
    }

    #[test]
    fn always_strictly_beats_and_valid_across_magnitudes() {
        let mut p = 0.02_f64;
        while p < 1e11 {
            for mult in [1.0, 1.2345, 3.3333, 9.99] {
                let price = (p * mult * 100.0).round() / 100.0;
                if let Some(u) = undercut(price) {
                    assert!(u < price, "undercut {u} !< {price}");
                    assert!(valid(u), "undercut {u} invalid");
                }
                let o = overbid(price).unwrap();
                assert!(o > price, "overbid {o} !> {price}");
                assert!(valid(o), "overbid {o} invalid");
            }
            p *= 10.0;
        }
    }

    #[test]
    fn trade_math() {
        let mut p = Profile::default("t".into());
        p.accounting = 5;
        p.broker_relations = 5;
        // base 3% - 1.5% = 1.5%; tax 7.5% * 0.45 = 3.375%
        assert!((npc_broker_fee(&p) - 0.015).abs() < 1e-12);
        assert!((sales_tax(&p) - 0.03375).abs() < 1e-12);
        let t = calculate_trade(100.0, 80.0, &p);
        assert!((t.revenue - (100.0 - 1.5 - 3.375)).abs() < 1e-9);
        assert!((t.cost_of_sales - 81.2).abs() < 1e-9);
        assert!(t.profit > 0.0);
        assert_eq!(calculate_trade(-1.0, 80.0, &p).profit, 0.0);
    }
}
