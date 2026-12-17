//! Flags for an underpriced lowest sell order (firesale / dump), replacing the
//! old 95% confidence-interval approach.

use crate::pricing;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FiresaleInput {
    /// Lowest local sell price (-1 if none).
    pub best_sell: f64,
    /// Second-lowest distinct local sell price (-1 if none).
    pub second_sell: f64,
    /// Jita 4-4 highest buy (-1 if unknown).
    pub jita_buy: f64,
    /// Jita sell + shipping per unit (-1 if unknown / no route).
    pub landed_cost: f64,
    /// Flag when the lowest sell is this fraction under the next (0.2 = 20%).
    pub gap_threshold: f64,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FiresaleFlags {
    /// Lowest sell is under the Jita buy: buy it and sell it to Jita buy orders.
    pub below_jita_buy: bool,
    /// Lowest sell is under what it costs to import: undercutting it loses
    /// money compared with hauling from Jita.
    pub below_import_cost: bool,
    /// Lowest sell is far under the next order: probably a dump.
    pub big_gap: bool,
    /// How far under the next order the lowest sell is (0.25 = 25%).
    pub gap_pct: f64,
    /// Lowest sell looks like a one-off (below Jita buy or a big gap), so the
    /// suggestion skips it.
    pub skip_lowest: bool,
    /// Undercut of the next real order when `skip_lowest`, else -1.
    pub suggested_sell_skipping: f64,
}

pub fn detect(input: &FiresaleInput) -> FiresaleFlags {
    let mut f = FiresaleFlags {
        suggested_sell_skipping: -1.0,
        ..Default::default()
    };
    if input.best_sell <= 0.0 {
        return f;
    }

    f.below_jita_buy = input.jita_buy > 0.0 && input.best_sell < input.jita_buy;
    f.below_import_cost = input.landed_cost > 0.0 && input.best_sell < input.landed_cost;
    if input.second_sell > input.best_sell {
        f.gap_pct = (input.second_sell - input.best_sell) / input.second_sell;
        f.big_gap = input.gap_threshold > 0.0 && f.gap_pct >= input.gap_threshold;
    }

    f.skip_lowest = (f.below_jita_buy || f.big_gap) && input.second_sell > 0.0;
    if f.skip_lowest {
        f.suggested_sell_skipping = pricing::undercut(input.second_sell).unwrap_or(-1.0);
    }
    f
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(best: f64, second: f64) -> FiresaleInput {
        FiresaleInput {
            best_sell: best,
            second_sell: second,
            jita_buy: -1.0,
            landed_cost: -1.0,
            gap_threshold: 0.2,
        }
    }

    #[test]
    fn normal_market_has_no_flags() {
        let f = detect(&input(100.0, 101.0));
        assert!(!f.big_gap && !f.below_jita_buy && !f.below_import_cost && !f.skip_lowest);
        assert_eq!(f.suggested_sell_skipping, -1.0);
    }

    #[test]
    fn big_gap_skips_to_next_order() {
        let f = detect(&input(70.0, 100.0));
        assert!(f.big_gap);
        assert!((f.gap_pct - 0.3).abs() < 1e-12);
        assert!(f.skip_lowest);
        assert_eq!(f.suggested_sell_skipping, 99.99);
    }

    #[test]
    fn below_jita_buy() {
        let mut i = input(95.0, 100.0);
        i.jita_buy = 96.0;
        let f = detect(&i);
        assert!(f.below_jita_buy && !f.big_gap && f.skip_lowest);
    }

    #[test]
    fn below_import_cost_is_a_warning_not_a_skip() {
        let mut i = input(95.0, 96.0);
        i.landed_cost = 97.0;
        let f = detect(&i);
        assert!(f.below_import_cost && !f.skip_lowest);
    }

    #[test]
    fn only_one_order_cannot_skip() {
        let mut i = input(95.0, -1.0);
        i.jita_buy = 96.0;
        let f = detect(&i);
        assert!(f.below_jita_buy && !f.skip_lowest);
    }
}
