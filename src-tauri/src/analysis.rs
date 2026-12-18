//! Everything the Overview shows for one market export, computed in one place.
//!
//! The steps depend on each other, so their order lives here rather than in
//! the UI: standings set the fees, the route sets the landed cost, the landed
//! cost feeds the firesale check, and the firesale check picks the sell price
//! that the trade and "ship to Jita" numbers use.

use crate::firesale::{self, FiresaleFlags, FiresaleInput};
use crate::market_parser::MarketData;
use crate::market_source::{ReferencePrices, JITA_4_4};
use crate::pricing::{self, TradeCalc};
use crate::profile::Profile;
use crate::shipping::{self, ExportCalc, ImportCalc, RouteSource, ShippingRoute};
use crate::standings::LocationStandings;
use serde::Serialize;

pub struct AnalysisInput<'a> {
    pub export: &'a MarketData,
    /// Jita book and item volume; None until they have been fetched.
    pub reference: Option<&'a ReferencePrices>,
    /// Your standings at the export's station; None when not looked up.
    pub standings: Option<&'a LocationStandings>,
    /// The profile as edited in the UI (may be unsaved).
    pub profile: &'a Profile,
    pub routes: &'a [ShippingRoute],
    /// Solar system of the export's station, 0 if unknown.
    pub system_id: i64,
    /// Route name picked by hand; falls back to automatic when it doesn't exist.
    pub route_override: Option<&'a str>,
    /// Units for the shipping numbers (at least 1).
    pub quantity: f64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RouteChoice {
    pub name: String,
    pub source: RouteSource,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportAnalysis {
    pub market: MarketData,
    pub reference: Option<ReferencePrices>,
    /// Price to list a sell at: undercuts the lowest sell, or the next real
    /// order when the lowest looks like a dump. -1 when there are no sells.
    pub suggested_sell: f64,
    /// Price to list a buy at, -1 when there are no buys.
    pub suggested_buy: f64,
    pub firesale: FiresaleFlags,
    /// Buy here, sell here, per unit. None without both prices.
    pub trade: Option<TradeCalc>,
    pub route: Option<RouteChoice>,
    /// Buy in Jita and haul here. None without a route or Jita data.
    pub import: Option<ImportCalc>,
    /// Sell here or haul to Jita. None in Jita, or without a route or prices.
    pub export: Option<ExportCalc>,
    /// Standings used for the broker fee, when auto standings applied
    /// (structures included, flagged `is_structure`).
    pub standings: Option<LocationStandings>,
    /// Why standings could not be read; set by the caller.
    pub standings_error: Option<String>,
}

pub fn analyze(input: &AnalysisInput) -> ExportAnalysis {
    let export = input.export;
    let location = export.sell_location_id;

    // 1. Fees: your real standings toward an NPC station's owner.
    let standings = input
        .standings
        .filter(|s| input.profile.auto_standings && s.location_id == location);
    let mut profile = input.profile.clone();
    if let Some(s) = standings.filter(|s| !s.is_structure) {
        profile.corp_standing = s.corp_standing;
        profile.faction_standing = s.faction_standing;
    }

    // 2. Route: manual pick, else by destination, else the default.
    let manual = input
        .route_override
        .and_then(|name| input.routes.iter().find(|r| r.name == name));
    let route = match manual {
        Some(r) => Some((r, RouteSource::Manual)),
        None => shipping::route_for_location(
            input.routes,
            shipping::Place { location_id: location, system_id: input.system_id },
        ),
    };

    let jita = input.reference.and_then(|r| r.jita.as_ref());
    let jita_sell = jita.map_or(-1.0, |j| j.best_sell);
    let jita_buy = jita.map_or(-1.0, |j| j.best_buy);
    let volume = input.reference.and_then(|r| r.volume);
    let quantity = input.quantity.max(1.0);
    // Route and volume, when there is a Jita price to ship against.
    let ship = route
        .filter(|_| jita_sell > 0.0)
        .zip(volume)
        .map(|((r, _), v)| (r, v));

    // 3. Landed cost (does not depend on the local price).
    let landed_cost = ship
        .map(|(r, v)| shipping::calculate_import(jita_sell, v, 0.0, quantity, r, &profile).landed_cost)
        .unwrap_or(-1.0);

    // 4. Dump check, which can move the sell suggestion to the next real order.
    let firesale = firesale::detect(&FiresaleInput {
        best_sell: export.sell_price,
        second_sell: export.second_sell_price,
        jita_buy,
        landed_cost,
        gap_threshold: profile.firesale_gap,
    });
    let suggested_sell = if firesale.skip_lowest {
        firesale.suggested_sell_skipping
    } else {
        export.suggested_sell
    };
    let suggested_buy = export.suggested_buy;

    // 5. What the suggested prices make.
    let trade = (suggested_sell >= 0.0 && suggested_buy >= 0.0)
        .then(|| pricing::calculate_trade(suggested_sell, suggested_buy, &profile));
    let import = ship.map(|(r, v)| {
        shipping::calculate_import(jita_sell, v, suggested_sell, quantity, r, &profile)
    });
    let export_calc = ship
        .filter(|_| location != JITA_4_4)
        .map(|(r, v)| {
            shipping::calculate_export(
                suggested_sell, jita_sell, jita_buy, v, quantity, r, &profile, input.profile,
            )
        })
        .filter(|c| c.valid);

    ExportAnalysis {
        market: export.clone(),
        reference: input.reference.cloned(),
        suggested_sell,
        suggested_buy,
        firesale,
        trade,
        route: route.map(|(r, source)| RouteChoice {
            name: r.name.clone(),
            source,
        }),
        import,
        export: export_calc,
        standings: standings.cloned(),
        standings_error: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::market_source::BookSummary;

    const STATION: i64 = 60008494; // Amarr
    const STRUCTURE: i64 = 1_035_466_617_946;

    fn export(location: i64, best: f64, second: f64) -> MarketData {
        MarketData {
            item_name: "X".into(),
            type_id: 34,
            sell_price: best,
            buy_price: 50.0,
            sell_order_count: 2,
            buy_order_count: 1,
            suggested_sell: pricing::undercut(best).unwrap(),
            suggested_buy: pricing::overbid(50.0).unwrap(),
            sell_location_id: location,
            second_sell_price: second,
            sell_total_quantity: 2.0,
            buy_total_quantity: 1.0,
            sell_total_isk_value: best + second,
            buy_total_isk_value: 50.0,
        }
    }

    fn reference(jita_sell: f64, jita_buy: f64) -> ReferencePrices {
        ReferencePrices {
            type_id: 34,
            jita: Some(BookSummary {
                best_sell: jita_sell,
                best_buy: jita_buy,
                ..Default::default()
            }),
            volume: Some(1.0),
            errors: vec![],
        }
    }

    /// Runs between Jita and `destinations`.
    fn route(name: &str, destinations: Vec<i64>, is_default: bool) -> ShippingRoute {
        ShippingRoute {
            name: name.into(),
            from: vec![crate::shipping::RouteEnd::jita()],
            to: destinations
                .into_iter()
                .map(|location_id| crate::shipping::RouteEnd {
                    location_id,
                    name: String::new(),
                    system_id: 0,
                })
                .collect(),
            isk_per_m3: 10.0,
            is_default,
            ..Default::default()
        }
    }

    fn profile() -> Profile {
        let mut p = Profile::default("t".into());
        p.firesale_gap = 0.2;
        p
    }

    fn input<'a>(
        export: &'a MarketData,
        reference: Option<&'a ReferencePrices>,
        profile: &'a Profile,
        routes: &'a [ShippingRoute],
    ) -> AnalysisInput<'a> {
        AnalysisInput {
            export,
            reference,
            standings: None,
            profile,
            routes,
            system_id: 0,
            route_override: None,
            quantity: 1.0,
        }
    }

    #[test]
    fn dump_skipped_using_default_route_landed_cost() {
        // Lowest 100 is 50% under the next order (200): a dump, so undercut 200.
        let e = export(STATION, 100.0, 200.0);
        let r = reference(150.0, 90.0);
        let p = profile();
        let routes = [route("JF", vec![], true)];
        let a = analyze(&input(&e, Some(&r), &p, &routes));
        assert!(a.firesale.big_gap && a.firesale.skip_lowest);
        // Landed cost 150 + 10 shipping = 160 > 100: also below import cost.
        assert!(a.firesale.below_import_cost);
        assert_eq!(a.suggested_sell, pricing::undercut(200.0).unwrap());
        let route = a.route.unwrap();
        assert_eq!((route.name.as_str(), route.source), ("JF", RouteSource::Default));
        assert!((a.import.unwrap().landed_cost - 160.0).abs() < 1e-9);
        assert!(a.trade.is_some() && a.export.is_some());
    }

    #[test]
    fn standings_apply_at_npc_stations_only() {
        let p = Profile {
            auto_standings: true,
            corp_standing: 0.0,
            ..profile()
        };
        let s = |location_id, is_structure| LocationStandings {
            location_id,
            is_structure,
            corp_standing: 10.0,
            faction_standing: 10.0,
            ..Default::default()
        };
        let base = {
            let e = export(STATION, 100.0, 101.0);
            analyze(&input(&e, None, &p, &[])).trade.unwrap()
        };

        let e = export(STATION, 100.0, 101.0);
        let st = s(STATION, false);
        let mut i = input(&e, None, &p, &[]);
        i.standings = Some(&st);
        let with = analyze(&i);
        assert!(with.trade.unwrap().sell_order_cost < base.sell_order_cost);
        assert!(with.standings.is_some());

        let e = export(STRUCTURE, 100.0, 101.0);
        let st = s(STRUCTURE, true);
        let mut i = input(&e, None, &p, &[]);
        i.standings = Some(&st);
        let structure = analyze(&i);
        assert_eq!(structure.trade.unwrap().sell_order_cost, base.sell_order_cost);
        assert!(structure.standings.unwrap().is_structure);

        // Standings for another station are ignored.
        let e = export(STATION, 100.0, 101.0);
        let st = s(STATION + 1, false);
        let mut i = input(&e, None, &p, &[]);
        i.standings = Some(&st);
        assert!(analyze(&i).standings.is_none());
    }

    #[test]
    fn manual_route_beats_destination() {
        let e = export(STATION, 100.0, 101.0);
        let r = reference(90.0, 80.0);
        let p = profile();
        let routes = [route("Here", vec![STATION], false), route("Other", vec![], false)];
        let auto = analyze(&input(&e, Some(&r), &p, &routes)).route.unwrap();
        assert_eq!((auto.name.as_str(), auto.source), ("Here", RouteSource::Destination));

        let mut i = input(&e, Some(&r), &p, &routes);
        i.route_override = Some("Other");
        let manual = analyze(&i).route.unwrap();
        assert_eq!((manual.name.as_str(), manual.source), ("Other", RouteSource::Manual));

        // An override that no longer exists falls back to automatic.
        i.route_override = Some("Gone");
        assert_eq!(analyze(&i).route.unwrap().source, RouteSource::Destination);
    }

    #[test]
    fn without_reference_only_trade() {
        let e = export(STATION, 100.0, 101.0);
        let p = profile();
        let routes = [route("JF", vec![STATION], false)];
        let a = analyze(&input(&e, None, &p, &routes));
        assert!(a.trade.is_some());
        assert!(a.route.is_some());
        assert!(a.import.is_none() && a.export.is_none());
        assert!(!a.firesale.below_import_cost);
        assert_eq!(a.suggested_sell, e.suggested_sell);
    }

    #[test]
    fn no_export_comparison_in_jita() {
        let e = export(JITA_4_4, 100.0, 101.0);
        let r = reference(100.0, 90.0);
        let p = profile();
        let routes = [route("JF", vec![], true)];
        let a = analyze(&input(&e, Some(&r), &p, &routes));
        assert!(a.import.is_some());
        assert!(a.export.is_none());
    }

    #[test]
    fn no_sells_means_no_trade() {
        let mut e = export(STATION, 100.0, 101.0);
        e.sell_price = -1.0;
        e.second_sell_price = -1.0;
        e.suggested_sell = -1.0;
        let p = profile();
        let a = analyze(&input(&e, None, &p, &[]));
        assert_eq!(a.suggested_sell, -1.0);
        assert!(a.trade.is_none() && a.route.is_none());
    }

    #[test]
    fn route_for_location_prefers_destination() {
        let routes = [route("Default", vec![], true), route("Here", vec![STATION], false)];
        let at = |location_id| shipping::Place { location_id, system_id: 0 };
        let (r, src) = shipping::route_for_location(&routes, at(STATION)).unwrap();
        assert_eq!((r.name.as_str(), src), ("Here", RouteSource::Destination));
        let (r, src) = shipping::route_for_location(&routes, at(1)).unwrap();
        assert_eq!((r.name.as_str(), src), ("Default", RouteSource::Default));
        assert!(shipping::route_for_location(&routes[1..], at(1)).is_none());
    }
}
