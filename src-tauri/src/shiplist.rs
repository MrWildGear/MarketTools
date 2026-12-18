//! The ship list: which hangar stock is worth hauling to another market, grouped
//! by route (from → to), with volume, shipping and expected gain.

use crate::profile::Profile;
use crate::relocate::{self, MarketQuote, Stock};
use crate::shipping::{self, Place, ShippingRoute};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// A stack of stock with the details needed to price and ship it.
#[derive(Debug, Clone)]
pub struct StockItem {
    pub owner: String,
    pub type_id: i64,
    pub type_name: String,
    pub quantity: i64,
    pub location_id: i64,
    pub location_name: String,
    pub system_id: i64,
    /// Packaged m3 per unit, -1 if unknown.
    pub volume: f64,
    /// Jita sell (collateral value), -1 if unknown.
    pub jita_sell: f64,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ShipFilter {
    /// Case-insensitive part of the item name.
    pub search: String,
    pub excluded_type_ids: Vec<i64>,
    /// Stock locations to include; None means all.
    pub locations: Option<Vec<i64>>,
    /// Cargo per route in m3; None means no limit.
    pub cargo_m3: Option<f64>,
    /// Only the route to this market; None means every destination.
    pub to: Option<i64>,
}

/// A valid way to move stock: a shipping route runs between the two, or
/// they are in the same system.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShipPath {
    pub from_id: i64,
    pub to_id: i64,
    pub to_name: String,
    /// Items worth moving on this path (before the `to` filter).
    pub items: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShipLine {
    pub owner: String,
    pub type_id: i64,
    pub type_name: String,
    pub quantity: i64,
    pub m3: f64,
    /// Per unit if sold where it is; 0 when there is no market there.
    pub keep_net: f64,
    pub keep_available: bool,
    pub list_price: f64,
    /// Per unit at the destination after fees and shipping.
    pub net_there: f64,
    pub gain_total: f64,
    pub gain_pct: f64,
    /// Gain per m3 hauled; 0 when the volume is unknown or zero.
    pub gain_per_m3: f64,
    /// False when the route's cargo limit is already full.
    pub fits: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShipRoute {
    pub from_id: i64,
    pub from_name: String,
    pub to_id: i64,
    pub to_name: String,
    /// Best gain per m3 first.
    pub lines: Vec<ShipLine>,
    /// Totals over the lines that fit.
    pub m3: f64,
    pub items: usize,
    /// One contract for the fitting lines: max(minimum fee, sum of rates).
    pub ship_cost: f64,
    pub gain_total: f64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StockLocation {
    pub location_id: i64,
    pub location_name: String,
    pub stacks: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShipList {
    /// Most gain first.
    pub routes: Vec<ShipRoute>,
    /// Every location holding stock, for the "from" picker.
    pub stock_locations: Vec<StockLocation>,
    /// Valid paths from each stock location, for the "to" picker.
    pub paths: Vec<ShipPath>,
    /// Stacks checked after filters.
    pub checked: usize,
    /// Stacks that could not be priced (no volume or no market anywhere).
    pub unpriced: usize,
    pub warnings: Vec<String>,
    /// Seconds since assets and prices were read; set by the caller.
    pub data_age_secs: u64,
}

/// Route being assembled: both ends, and lines with their per-unit shipping.
struct RouteDraft {
    from: (Place, String),
    to: (Place, String),
    lines: Vec<(ShipLine, f64)>,
}

pub fn build(
    stock: &[StockItem],
    quotes: &HashMap<i64, Vec<MarketQuote>>,
    routes: &[ShippingRoute],
    profile: &Profile,
    filter: &ShipFilter,
) -> ShipList {
    let mut locations: HashMap<i64, StockLocation> = HashMap::new();
    for s in stock {
        locations
            .entry(s.location_id)
            .or_insert_with(|| StockLocation {
                location_id: s.location_id,
                location_name: s.location_name.clone(),
                stacks: 0,
            })
            .stacks += 1;
    }

    // Judge each line on rates alone; the minimum fee is paid once per route below.
    let rate_routes: Vec<ShippingRoute> = routes
        .iter()
        .cloned()
        .map(|mut r| {
            r.min_fee = 0.0;
            r
        })
        .collect();
    let search = filter.search.trim().to_lowercase();
    let mut checked = 0;
    let mut unpriced = 0;
    let mut grouped: HashMap<(i64, i64), RouteDraft> = HashMap::new();

    for s in stock {
        if filter.excluded_type_ids.contains(&s.type_id)
            || filter.locations.as_ref().is_some_and(|l| !l.contains(&s.location_id))
            || (!search.is_empty() && !s.type_name.to_lowercase().contains(&search))
        {
            continue;
        }
        checked += 1;
        let held = Stock {
            location_id: s.location_id,
            system_id: s.system_id,
            listed_price: None,
            quantity: s.quantity as f64,
            volume: s.volume,
            jita_sell: s.jita_sell,
        };
        let empty = Vec::new();
        let Some(r) = relocate::evaluate(&held, quotes.get(&s.type_id).unwrap_or(&empty), &rate_routes, profile)
        else {
            unpriced += 1;
            continue;
        };
        if r.options.is_empty() && !r.keep_available {
            unpriced += 1;
        }
        let Some(best) = r.best_move else { continue };

        let m3 = s.volume.max(0.0) * s.quantity as f64;
        let line = ShipLine {
            owner: s.owner.clone(),
            type_id: s.type_id,
            type_name: s.type_name.clone(),
            quantity: s.quantity,
            m3,
            keep_net: r.keep_net,
            keep_available: r.keep_available,
            list_price: best.list_price,
            net_there: best.net_per_unit,
            gain_total: best.gain_total,
            gain_pct: best.gain_pct,
            gain_per_m3: if m3 > 0.0 { best.gain_total / m3 } else { 0.0 },
            fits: true,
        };
        grouped
            .entry((s.location_id, best.location_id))
            .or_insert_with(|| RouteDraft {
                from: (Place { location_id: s.location_id, system_id: s.system_id }, s.location_name.clone()),
                to: (
                    Place { location_id: best.location_id, system_id: best.system_id },
                    best.location_name.clone(),
                ),
                lines: Vec::new(),
            })
            .lines
            .push((line, best.ship_per_unit));
    }

    let mut out_routes: Vec<ShipRoute> = grouped
        .into_values()
        .map(|draft| {
            let RouteDraft { from: (from, from_name), to: (to, to_name), mut lines } = draft;
            // Zero-volume lines first, then best gain per m3.
            lines.sort_by(|(a, _), (b, _)| {
                (b.m3 == 0.0)
                    .cmp(&(a.m3 == 0.0))
                    .then(b.gain_per_m3.total_cmp(&a.gain_per_m3))
                    .then(b.gain_total.total_cmp(&a.gain_total))
            });
            let mut m3 = 0.0;
            let mut ship_rates = 0.0;
            let mut gain_before_ship = 0.0;
            for (line, ship_per_unit) in lines.iter_mut() {
                if filter.cargo_m3.is_some_and(|cap| m3 + line.m3 > cap) {
                    line.fits = false;
                    continue;
                }
                m3 += line.m3;
                let ship = *ship_per_unit * line.quantity as f64;
                ship_rates += ship;
                gain_before_ship += line.gain_total + ship;
            }
            let items = lines.iter().filter(|(l, _)| l.fits).count();
            let min_fee = shipping::route_between(routes, from, to)
                .filter(|_| ship_rates > 0.0 && !from.same_system(to))
                .map_or(0.0, |r| r.min_fee);
            let ship_cost = if items > 0 { ship_rates.max(min_fee) } else { 0.0 };
            ShipRoute {
                from_id: from.location_id,
                from_name,
                to_id: to.location_id,
                to_name,
                lines: lines.into_iter().map(|(l, _)| l).collect(),
                m3,
                items,
                ship_cost,
                gain_total: gain_before_ship - ship_cost,
            }
        })
        .collect();
    out_routes.sort_by(|a, b| b.gain_total.total_cmp(&a.gain_total));

    // Valid paths: from each stock location to every priced market reachable by
    // a route or inside the same system.
    let mut markets: HashMap<i64, (Place, String)> = HashMap::new();
    for q in quotes.values().flatten() {
        markets.entry(q.location_id).or_insert_with(|| {
            (Place { location_id: q.location_id, system_id: q.system_id }, q.location_name.clone())
        });
    }
    let mut froms: HashMap<i64, Place> = HashMap::new();
    for s in stock {
        froms.insert(s.location_id, Place { location_id: s.location_id, system_id: s.system_id });
    }
    let mut paths: Vec<ShipPath> = froms
        .values()
        .flat_map(|from| {
            markets.values().filter_map(move |(to, name)| {
                let valid = to.location_id != from.location_id
                    && (from.same_system(*to) || shipping::route_between(routes, *from, *to).is_some());
                valid.then(|| ShipPath {
                    from_id: from.location_id,
                    to_id: to.location_id,
                    to_name: name.clone(),
                    items: 0,
                })
            })
        })
        .collect();
    for p in &mut paths {
        p.items = out_routes
            .iter()
            .find(|r| r.from_id == p.from_id && r.to_id == p.to_id)
            .map_or(0, |r| r.items);
    }
    paths.sort_by(|a, b| b.items.cmp(&a.items).then(a.to_name.cmp(&b.to_name)));
    if let Some(to) = filter.to {
        out_routes.retain(|r| r.to_id == to);
    }

    let mut stock_locations: Vec<StockLocation> = locations.into_values().collect();
    stock_locations.sort_by(|a, b| a.location_name.cmp(&b.location_name));

    ShipList {
        routes: out_routes,
        stock_locations,
        paths,
        checked,
        unpriced,
        warnings: Vec::new(),
        data_age_secs: 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::market_source::JITA_4_4;

    const HERE: i64 = 1_000_000_000_001;
    const OTHER: i64 = 60008494;

    fn profile() -> Profile {
        let mut p = Profile::default("t".into());
        p.use_sell_custom_broker = true;
        p.sell_custom_broker = 0.0;
        p.sales_tax_base = 0.0;
        p.move_min_gain = 5.0;
        p
    }

    /// Runs between HERE (system 1) and Jita.
    fn route(min_fee: f64) -> ShippingRoute {
        let end = |location_id, system_id| crate::shipping::RouteEnd {
            location_id,
            name: String::new(),
            system_id,
        };
        ShippingRoute {
            name: "JF".into(),
            from: vec![end(HERE, 1)],
            to: vec![end(JITA_4_4, 2)],
            isk_per_m3: 100.0,
            min_fee,
            ..Default::default()
        }
    }

    fn item(type_id: i64, name: &str, qty: i64, volume: f64) -> StockItem {
        StockItem {
            owner: "Me".into(),
            type_id,
            type_name: name.into(),
            quantity: qty,
            location_id: HERE,
            location_name: "Here".into(),
            system_id: 1,
            volume,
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

    /// Type 1: here 1,000, Jita 2,000 (worth moving). Type 2: here 1,000,
    /// Jita 1,010 (not worth it). Type 3: only sells in Jita.
    fn quotes() -> HashMap<i64, Vec<MarketQuote>> {
        HashMap::from([
            (1, vec![quote(HERE, 1, 1_000.0), quote(JITA_4_4, 2, 2_000.0)]),
            (2, vec![quote(HERE, 1, 1_000.0), quote(JITA_4_4, 2, 1_010.0)]),
            (3, vec![quote(JITA_4_4, 2, 500.0)]),
        ])
    }

    #[test]
    fn groups_worthwhile_moves_by_route() {
        let stock = [item(1, "Alpha", 10, 1.0), item(2, "Beta", 10, 1.0), item(3, "Gamma", 4, 1.0)];
        let l = build(&stock, &quotes(), &[route(0.0)], &profile(), &ShipFilter::default());
        assert_eq!(l.checked, 3);
        assert_eq!(l.routes.len(), 1);
        let r = &l.routes[0];
        assert_eq!((r.from_id, r.to_id), (HERE, JITA_4_4));
        let names: Vec<&str> = r.lines.iter().map(|l| l.type_name.as_str()).collect();
        assert_eq!(names.len(), 2);
        assert!(names.contains(&"Alpha") && names.contains(&"Gamma"));
        assert!((r.m3 - 14.0).abs() < 1e-9);
        assert!((r.ship_cost - 1_400.0).abs() < 1e-9);
        assert!(!r.lines.iter().find(|l| l.type_name == "Gamma").unwrap().keep_available);
    }

    #[test]
    fn minimum_fee_is_per_contract() {
        let stock = [item(1, "Alpha", 10, 1.0), item(3, "Gamma", 4, 1.0)];
        let l = build(&stock, &quotes(), &[route(50_000.0)], &profile(), &ShipFilter::default());
        // Lines are judged on rates; the contract then pays the fee once.
        let r = &l.routes[0];
        assert_eq!(r.items, 2);
        assert!((r.ship_cost - 50_000.0).abs() < 1e-9);
        // Line gains already include the 1,400 in rates; the contract swaps
        // those rates for the 50k minimum fee.
        let lines: f64 = r.lines.iter().map(|l| l.gain_total).sum();
        assert!((r.gain_total - (lines + 1_400.0 - 50_000.0)).abs() < 1e-6);
    }

    #[test]
    fn cargo_limit_takes_best_gain_per_m3_first() {
        // Alpha gains ~1,000 per m3; Delta gains ~100 per m3 on 10 m3 units.
        let mut q = quotes();
        q.insert(4, vec![quote(HERE, 1, 1_000.0), quote(JITA_4_4, 2, 3_000.0)]);
        let stock = [item(1, "Alpha", 10, 1.0), item(4, "Delta", 1, 10.0)];
        let filter = ShipFilter { cargo_m3: Some(12.0), ..Default::default() };
        let l = build(&stock, &q, &[route(0.0)], &profile(), &filter);
        let r = &l.routes[0];
        assert_eq!(r.lines[0].type_name, "Alpha");
        assert!(r.lines[0].fits && !r.lines[1].fits);
        assert_eq!(r.items, 1);
        assert!((r.m3 - 10.0).abs() < 1e-9);
    }

    #[test]
    fn filters_search_exclude_and_location() {
        let stock = [item(1, "Alpha", 10, 1.0), item(3, "Gamma", 4, 1.0)];
        let p = profile();
        let routes = [route(0.0)];
        let by = |f: ShipFilter| build(&stock, &quotes(), &routes, &p, &f).checked;
        assert_eq!(by(ShipFilter { search: "alp".into(), ..Default::default() }), 1);
        assert_eq!(by(ShipFilter { excluded_type_ids: vec![1], ..Default::default() }), 1);
        assert_eq!(by(ShipFilter { locations: Some(vec![OTHER]), ..Default::default() }), 0);
        let all = build(&stock, &quotes(), &routes, &p, &ShipFilter::default());
        assert_eq!(all.stock_locations.len(), 1);
        assert_eq!(all.stock_locations[0].stacks, 2);
    }

    #[test]
    fn paths_follow_routes_and_the_to_filter() {
        let mut q = quotes();
        // Amarr (system 9) has a price but no route reaches it.
        q.get_mut(&1).unwrap().push(quote(OTHER, 9, 9_000.0));
        let stock = [item(1, "Alpha", 10, 1.0)];
        let l = build(&stock, &q, &[route(0.0)], &profile(), &ShipFilter::default());
        let to: Vec<i64> = l.paths.iter().map(|p| p.to_id).collect();
        assert_eq!(to, vec![JITA_4_4]);
        assert_eq!(l.paths[0].items, 1);
        // Alpha goes to Jita even though Amarr pays more: no route to Amarr.
        assert_eq!(l.routes[0].to_id, JITA_4_4);

        let only = ShipFilter { to: Some(OTHER), ..Default::default() };
        assert!(build(&stock, &q, &[route(0.0)], &profile(), &only).routes.is_empty());
    }

    #[test]
    fn unknown_volume_is_unpriced() {
        let stock = [item(1, "Alpha", 10, -1.0)];
        let l = build(&stock, &quotes(), &[route(0.0)], &profile(), &ShipFilter::default());
        assert_eq!(l.unpriced, 1);
        assert!(l.routes.is_empty());
    }
}
