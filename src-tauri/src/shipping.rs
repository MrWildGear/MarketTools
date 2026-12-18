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
    /// Used for stations that no route lists as a destination.
    #[serde(default)]
    pub is_default: bool,
}

/// Why a route was picked for a location.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum RouteSource {
    /// The route lists the location as a destination.
    Destination,
    /// No route lists it; this is the default route.
    Default,
    /// Chosen by hand in the UI.
    Manual,
}

/// The route that lists `location_id` as a destination, else the default route.
pub fn route_for_location(
    routes: &[ShippingRoute],
    location_id: i64,
) -> Option<(&ShippingRoute, RouteSource)> {
    routes
        .iter()
        .find(|r| r.destination_ids.contains(&location_id))
        .map(|r| (r, RouteSource::Destination))
        .or_else(|| {
            routes
                .iter()
                .find(|r| r.is_default)
                .map(|r| (r, RouteSource::Default))
        })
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

/// "Sell it here, or haul it to Jita?" for one unit you already hold.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportCalc {
    /// What one unit nets listed here at `local_sell`, after fees.
    pub here_net: f64,
    /// Shipping one unit to Jita (minimum fee spread over `quantity`).
    pub ship_cost_per_unit: f64,
    /// Price you would list at in Jita: one tick under the best sell, or -1.
    pub jita_list: f64,
    /// Listed in Jita at `jita_list`, after fees and shipping.
    pub jita_net: f64,
    /// `jita_net - here_net`; positive means Jita pays more.
    pub diff: f64,
    /// `diff` as a percent of `here_net`.
    pub diff_pct: f64,
    /// Sold straight into the best Jita buy order (sales tax only), after
    /// shipping, or 0 when Jita has no buy orders.
    pub instant_net: f64,
    pub instant_diff: f64,
    pub instant_diff_pct: f64,
    /// False when there is not enough data to compare.
    pub valid: bool,
}

/// Compare listing `quantity` units here at `local_sell` with hauling them to
/// Jita on `route` (rates assumed the same in both directions). Collateral is
/// charged on the Jita sell value. `local` holds the fees here, `jita` the fees
/// in Jita.
#[allow(clippy::too_many_arguments)]
pub fn calculate_export(
    local_sell: f64,
    jita_sell: f64,
    jita_buy: f64,
    volume_m3: f64,
    quantity: f64,
    route: &ShippingRoute,
    local: &Profile,
    jita: &Profile,
) -> ExportCalc {
    let jita_list = if jita_sell > 0.0 {
        pricing::undercut(jita_sell).unwrap_or(-1.0)
    } else {
        -1.0
    };
    if local_sell <= 0.0 || jita_list <= 0.0 || quantity <= 0.0 {
        return ExportCalc::default();
    }
    let here_net = local_sell * (1.0 - pricing::sell_broker_fee(local) - pricing::sales_tax(local));

    let per_unit_raw = volume_m3 * route.isk_per_m3 + jita_sell * route.collateral_pct;
    let ship_cost_per_unit = (per_unit_raw * quantity).max(route.min_fee) / quantity;

    let jita_net = jita_list * (1.0 - pricing::sell_broker_fee(jita) - pricing::sales_tax(jita))
        - ship_cost_per_unit;
    let pct = |d: f64| if here_net > 0.0 { 100.0 * d / here_net } else { 0.0 };
    let diff = jita_net - here_net;

    let (instant_net, instant_diff) = if jita_buy > 0.0 {
        let net = jita_buy * (1.0 - pricing::sales_tax(jita)) - ship_cost_per_unit;
        (net, net - here_net)
    } else {
        (0.0, 0.0)
    };

    ExportCalc {
        here_net,
        ship_cost_per_unit,
        jita_list,
        jita_net,
        diff,
        diff_pct: pct(diff),
        instant_net,
        instant_diff,
        instant_diff_pct: if jita_buy > 0.0 { pct(instant_diff) } else { 0.0 },
        valid: true,
    }
}

/// One of your orders, to be scored against Jita.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JitaCompareInput {
    pub order_id: i64,
    pub is_buy_order: bool,
    pub price: f64,
    pub jita_sell: f64,
    pub jita_buy: f64,
    pub volume: f64,
    pub quantity: f64,
    /// Route serving the order's location; None compares without shipping.
    pub route: Option<ShippingRoute>,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct JitaCompare {
    pub order_id: i64,
    /// How much better (+) or worse (-) your order is than the Jita option, in percent.
    /// Sell: what you net here vs shipping it to Jita and listing there.
    /// Buy: what you pay here (with broker fee) vs buying in Jita and shipping it here.
    pub pct: f64,
    /// True when shipping was included (a route serves this location).
    pub shipped: bool,
    pub valid: bool,
}

pub fn compare_with_jita(input: &JitaCompareInput, profile: &Profile) -> JitaCompare {
    let invalid = JitaCompare {
        order_id: input.order_id,
        ..Default::default()
    };
    let free = ShippingRoute {
        name: String::new(),
        destination_ids: vec![],
        destination_names: vec![],
        isk_per_m3: 0.0,
        collateral_pct: 0.0,
        min_fee: 0.0,
        is_default: false,
    };
    let route = input.route.as_ref().unwrap_or(&free);
    let volume = input.volume.max(0.0);
    let qty = input.quantity.max(1.0);
    if input.price <= 0.0 || input.jita_sell <= 0.0 {
        return invalid;
    }

    let pct = if input.is_buy_order {
        let import = calculate_import(input.jita_sell, volume, 0.0, qty, route, profile);
        let cost = input.price * (1.0 + pricing::buy_broker_fee(profile));
        100.0 * (import.landed_cost - cost) / import.landed_cost
    } else {
        let c = calculate_export(
            input.price, input.jita_sell, input.jita_buy, volume, qty, route, profile, profile,
        );
        if !c.valid || c.jita_net <= 0.0 {
            return invalid;
        }
        // Here vs Jita, as a share of what Jita would net.
        100.0 * (c.here_net - c.jita_net) / c.jita_net
    };
    JitaCompare {
        order_id: input.order_id,
        pct,
        shipped: input.route.is_some(),
        valid: true,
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
            is_default: false,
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
    fn export_compares_with_here() {
        let p = zero_fee_profile();
        // Here 1,000,000. Jita list 1,099,000 minus 20,000 shipping = 1,079,000.
        let c = calculate_export(1_000_000.0, 1_100_000.0, 900_000.0, 10.0, 1.0, &route(), &p, &p);
        assert!(c.valid);
        assert!((c.jita_list - 1_099_000.0).abs() < 1e-6);
        assert!((c.ship_cost_per_unit - 21_000.0).abs() < 1e-6); // 10,000 + 1% of 1.1M
        assert!((c.jita_net - 1_078_000.0).abs() < 1e-6);
        assert!((c.diff_pct - 7.8).abs() < 1e-9);
        assert!((c.instant_net - 879_000.0).abs() < 1e-6);
        assert!(c.instant_diff < 0.0);
        assert!(!calculate_export(-1.0, 1.0, 1.0, 1.0, 1.0, &route(), &p, &p).valid);
    }

    #[test]
    fn compare_orders_with_jita() {
        let p = zero_fee_profile();
        let input = |is_buy_order: bool, price: f64| JitaCompareInput {
            order_id: 1,
            is_buy_order,
            price,
            jita_sell: 1_100_000.0,
            jita_buy: 900_000.0,
            volume: 10.0,
            quantity: 1.0,
            route: Some(route()),
        };
        // Jita nets 1,078,000 after shipping (see export test).
        let c = compare_with_jita(&input(false, 1_200_000.0), &p);
        assert!(c.valid && c.shipped && c.pct > 0.0);
        let c = compare_with_jita(&input(false, 1_000_000.0), &p);
        assert!(c.pct < 0.0);
        // Import lands at 1,121,000; buying here costs 1,000,000 plus broker fee.
        let c = compare_with_jita(&input(true, 1_000_000.0), &p);
        let cost = 1_000_000.0 * (1.0 + pricing::buy_broker_fee(&p));
        assert!((c.pct - 100.0 * (1_121_000.0 - cost) / 1_121_000.0).abs() < 1e-9);
        let mut none = input(false, 1.0);
        none.jita_sell = -1.0;
        assert!(!compare_with_jita(&none, &p).valid);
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
