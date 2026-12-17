//! Hauling routes and "is it worth importing from Jita?" math.

use crate::pricing;
use crate::profile::Profile;
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShippingRoute {
    pub name: String,
    /// Station or structure IDs this route delivers to (from Jita).
    #[serde(default)]
    pub destination_ids: Vec<i64>,
    /// Display names for `destination_ids`, same order.
    #[serde(default)]
    pub destination_names: Vec<String>,
    pub isk_per_m3: f64,
    /// Collateral fee as a fraction of the Jita value (0.01 = 1%).
    pub collateral_pct: f64,
    /// Minimum fee per contract.
    pub min_fee: f64,
}

fn routes_path(app_data_dir: &Path) -> std::path::PathBuf {
    app_data_dir.join("shipping_routes.json")
}

pub fn load_routes(app_data_dir: &Path) -> anyhow::Result<Vec<ShippingRoute>> {
    let path = routes_path(app_data_dir);
    if !path.exists() {
        return Ok(Vec::new());
    }
    Ok(serde_json::from_str(&std::fs::read_to_string(path)?)?)
}

pub fn save_routes(app_data_dir: &Path, routes: &[ShippingRoute]) -> anyhow::Result<()> {
    std::fs::write(routes_path(app_data_dir), serde_json::to_string_pretty(routes)?)?;
    Ok(())
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportCalc {
    /// Shipping cost for one unit (minimum fee spread over `quantity`).
    pub ship_cost_per_unit: f64,
    /// Shipping cost for the whole contract.
    pub ship_cost_total: f64,
    /// Jita sell price + shipping, per unit.
    pub landed_cost: f64,
    /// What one unit nets after broker fee and sales tax at `local_sell`.
    pub revenue: f64,
    pub profit_per_unit: f64,
    pub profit_total: f64,
    /// Profit / revenue, in percent.
    pub margin: f64,
    /// Lowest local sell price that still breaks even after fees.
    pub break_even_sell: f64,
}

/// Cost of buying `quantity` units from Jita sell orders, hauling them on
/// `route`, and listing them locally at `local_sell`.
pub fn calculate_import(
    jita_sell: f64,
    volume_m3: f64,
    local_sell: f64,
    quantity: f64,
    route: &ShippingRoute,
    profile: &Profile,
) -> ImportCalc {
    if jita_sell <= 0.0 || quantity <= 0.0 {
        return ImportCalc::default();
    }
    let per_unit_raw = volume_m3 * route.isk_per_m3 + jita_sell * route.collateral_pct;
    let ship_cost_total = (per_unit_raw * quantity).max(route.min_fee);
    let ship_cost_per_unit = ship_cost_total / quantity;
    let landed_cost = jita_sell + ship_cost_per_unit;

    let fee_rate = pricing::sell_broker_fee(profile) + pricing::sales_tax(profile);
    let revenue = if local_sell > 0.0 {
        local_sell * (1.0 - fee_rate)
    } else {
        0.0
    };
    let profit_per_unit = if local_sell > 0.0 {
        revenue - landed_cost
    } else {
        0.0
    };

    ImportCalc {
        ship_cost_per_unit,
        ship_cost_total,
        landed_cost,
        revenue,
        profit_per_unit,
        profit_total: profit_per_unit * quantity,
        margin: if revenue > 0.0 {
            100.0 * profit_per_unit / revenue
        } else {
            0.0
        },
        break_even_sell: if fee_rate < 1.0 {
            landed_cost / (1.0 - fee_rate)
        } else {
            f64::INFINITY
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn route() -> ShippingRoute {
        ShippingRoute {
            name: "JF".into(),
            destination_ids: vec![],
            destination_names: vec![],
            isk_per_m3: 1000.0,
            collateral_pct: 0.01,
            min_fee: 0.0,
        }
    }

    fn zero_fee_profile() -> Profile {
        let mut p = Profile::default("t".into());
        p.use_sell_custom_broker = true;
        p.sell_custom_broker = 0.0;
        p.sales_tax_base = 0.0;
        p
    }

    #[test]
    fn per_unit_shipping() {
        // 10 m3 * 1000 + 1% of 1,000,000 = 20,000 per unit
        let c = calculate_import(1_000_000.0, 10.0, 1_100_000.0, 5.0, &route(), &zero_fee_profile());
        assert!((c.ship_cost_per_unit - 20_000.0).abs() < 1e-6);
        assert!((c.landed_cost - 1_020_000.0).abs() < 1e-6);
        assert!((c.profit_per_unit - 80_000.0).abs() < 1e-6);
        assert!((c.profit_total - 400_000.0).abs() < 1e-6);
        assert!((c.break_even_sell - 1_020_000.0).abs() < 1e-6);
    }

    #[test]
    fn minimum_fee_spread_over_quantity() {
        let mut r = route();
        r.min_fee = 1_000_000.0;
        let c = calculate_import(100.0, 0.01, 200.0, 10.0, &r, &zero_fee_profile());
        assert!((c.ship_cost_total - 1_000_000.0).abs() < 1e-6);
        assert!((c.ship_cost_per_unit - 100_000.0).abs() < 1e-6);
        assert!(c.profit_per_unit < 0.0);
    }

    #[test]
    fn fees_raise_break_even() {
        let p = Profile::default("t".into()); // 1.5% broker + 3.375% tax at V/V
        let c = calculate_import(100.0, 0.0, 0.0, 1.0, &route(), &p);
        let fee = 0.015 + 0.03375;
        assert!((c.break_even_sell - 101.0 / (1.0 - fee)).abs() < 1e-9);
        assert_eq!(c.profit_per_unit, 0.0); // no local price given
    }
}
