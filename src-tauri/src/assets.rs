//! Stock you could sell: items in character and corp hangars (and containers
//! in them), read from ESI assets. Fitted modules, ship cargo, assembled
//! ships and containers, and blueprint copies are left out.

use crate::esi::auth::Character;
use crate::market_source::MarketServices;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

pub const SCOPE: &str = "esi-assets.read_assets.v1";
pub const CORP_SCOPE: &str = "esi-assets.read_corporation_assets.v1";

#[derive(Debug, Clone, Deserialize)]
pub struct EsiAsset {
    pub item_id: i64,
    pub type_id: i64,
    pub location_id: i64,
    pub location_flag: String,
    /// "station", "solar_system", "item" or "other".
    pub location_type: String,
    pub quantity: i64,
    pub is_singleton: bool,
    #[serde(default)]
    pub is_blueprint_copy: Option<bool>,
}

/// One stack of sellable items, merged per owner, type and location.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct StockLine {
    /// Character name, or "Corp: <name>".
    pub owner: String,
    pub type_id: i64,
    pub quantity: i64,
    /// Station or structure holding it.
    pub location_id: i64,
}

/// Hangar-like places whose contents count as stock.
fn is_hangar_flag(flag: &str) -> bool {
    matches!(
        flag,
        "Hangar" | "Deliveries" | "CorpDeliveries" | "OfficeFolder" | "Unlocked" | "Locked" | "AutoFit"
    ) || flag.starts_with("CorpSAG")
}

/// Sellable stacks in `items` (one owner's full asset list).
pub fn sellable(items: &[EsiAsset], owner: &str) -> Vec<StockLine> {
    let by_id: HashMap<i64, &EsiAsset> = items.iter().map(|a| (a.item_id, a)).collect();
    let mut merged: HashMap<(i64, i64), i64> = HashMap::new();

    for item in items {
        if item.is_singleton || item.is_blueprint_copy == Some(true) || !is_hangar_flag(&item.location_flag) {
            continue;
        }
        // Walk up through containers (and corp offices) to the station or structure.
        let mut current = item;
        let mut ok = true;
        let mut depth = 0;
        while let Some(parent) = by_id.get(&current.location_id) {
            depth += 1;
            if depth > 10 || !is_hangar_flag(&parent.location_flag) {
                ok = false;
                break;
            }
            current = parent;
        }
        // Stations, or structures (an item ID we don't own). Not things in space.
        if !ok || !matches!(current.location_type.as_str(), "station" | "item") {
            continue;
        }
        *merged.entry((item.type_id, current.location_id)).or_default() += item.quantity;
    }

    let mut out: Vec<StockLine> = merged
        .into_iter()
        .map(|((type_id, location_id), quantity)| StockLine {
            owner: owner.to_string(),
            type_id,
            quantity,
            location_id,
        })
        .collect();
    out.sort_by_key(|l| (l.location_id, l.type_id));
    out
}

#[derive(Deserialize)]
struct PublicCharacter {
    corporation_id: i64,
}

/// Sellable stock for every logged-in character and the corps they can read.
/// Problems (missing scopes, no corp role) come back as warnings.
pub async fn fetch_stock(
    services: &MarketServices,
    characters: &[Character],
) -> (Vec<StockLine>, Vec<String>) {
    let mut stock = Vec::new();
    let mut warnings = Vec::new();
    let mut corps_done: HashSet<i64> = HashSet::new();
    let mut corps_failed: HashMap<i64, String> = HashMap::new();

    for c in characters {
        if !c.scopes.iter().any(|s| s == SCOPE) {
            warnings.push(format!("{}: log in again in Settings → Account to read assets", c.name));
            continue;
        }
        let token = match services.auth.access_token(c.character_id).await {
            Ok(t) => t,
            Err(e) => {
                warnings.push(format!("{}: {e}", c.name));
                continue;
            }
        };
        match services
            .esi
            .get_all_pages::<EsiAsset>(&format!("/characters/{}/assets/", c.character_id), Some(&token))
            .await
        {
            Ok(items) => stock.extend(sellable(&items, &c.name)),
            Err(e) => warnings.push(format!("{} assets: {e}", c.name)),
        }

        // Corp hangars, once per corp, through the first character allowed to read them.
        if !c.scopes.iter().any(|s| s == CORP_SCOPE) {
            continue;
        }
        let corp_id = match services
            .esi
            .get::<PublicCharacter>(&format!("/characters/{}/", c.character_id), None)
            .await
        {
            Ok(p) => p.corporation_id,
            Err(_) => continue,
        };
        // NPC corporations have no assets to read.
        if corp_id < 2_000_000 || corps_done.contains(&corp_id) {
            continue;
        }
        let corp_name = services
            .universe
            .corporation(&services.esi, corp_id)
            .await
            .map(|(n, _)| n)
            .unwrap_or_else(|_| format!("Corp {corp_id}"));
        match services
            .esi
            .get_all_pages::<EsiAsset>(&format!("/corporations/{corp_id}/assets/"), Some(&token))
            .await
        {
            Ok(items) => {
                stock.extend(sellable(&items, &format!("Corp: {corp_name}")));
                corps_done.insert(corp_id);
                corps_failed.remove(&corp_id);
            }
            Err(e) => {
                let why = if e.to_string().contains("403") {
                    "needs the Director role".to_string()
                } else {
                    e.to_string()
                };
                corps_failed.insert(corp_id, format!("{corp_name} assets: {} {why}", c.name));
            }
        }
    }
    warnings.extend(corps_failed.into_values());
    (stock, warnings)
}

#[cfg(test)]
mod tests {
    use super::*;

    const STATION: i64 = 60003760;
    const STRUCTURE: i64 = 1_035_466_617_946;

    fn a(item_id: i64, type_id: i64, location_id: i64, flag: &str, kind: &str, qty: i64, singleton: bool) -> EsiAsset {
        EsiAsset {
            item_id,
            type_id,
            location_id,
            location_flag: flag.into(),
            location_type: kind.into(),
            quantity: qty,
            is_singleton: singleton,
            is_blueprint_copy: None,
        }
    }

    #[test]
    fn keeps_hangar_and_container_stock() {
        let items = vec![
            a(1, 34, STATION, "Hangar", "station", 100, false),
            a(2, 34, STATION, "Hangar", "station", 50, false), // merged with 1
            a(3, 3467, STATION, "Hangar", "station", 1, true), // container itself
            a(4, 35, 3, "Unlocked", "item", 20, false),         // inside it
            a(5, 36, STRUCTURE, "Hangar", "item", 7, false),    // structure hangar
        ];
        let s = sellable(&items, "Me");
        assert_eq!(s.len(), 3);
        assert!(s.contains(&StockLine { owner: "Me".into(), type_id: 34, quantity: 150, location_id: STATION }));
        assert!(s.contains(&StockLine { owner: "Me".into(), type_id: 35, quantity: 20, location_id: STATION }));
        assert!(s.contains(&StockLine { owner: "Me".into(), type_id: 36, quantity: 7, location_id: STRUCTURE }));
    }

    #[test]
    fn drops_ships_fittings_cargo_bpcs_and_space() {
        let mut bpc = a(6, 999, STATION, "Hangar", "station", 1, false);
        bpc.is_blueprint_copy = Some(true);
        let items = vec![
            a(1, 587, STATION, "Hangar", "station", 1, true), // assembled ship
            a(2, 2048, 1, "HiSlot0", "item", 1, false),       // fitted module
            a(3, 34, 1, "Cargo", "item", 500, false),          // ship cargo
            a(4, 3467, 1, "Cargo", "item", 1, true),           // container in cargo
            a(5, 35, 4, "Unlocked", "item", 10, false),        // inside that container
            bpc,
            a(7, 34, 30000142, "AutoFit", "solar_system", 5, false), // in space
        ];
        assert!(sellable(&items, "Me").is_empty());
    }

    #[test]
    fn corp_office_hangars_resolve_to_the_structure() {
        let items = vec![
            a(10, 27, STRUCTURE, "OfficeFolder", "item", 1, true), // the office
            a(11, 34, 10, "CorpSAG2", "item", 1000, false),
            a(12, 35, 10, "CorpDeliveries", "item", 5, false),
        ];
        let s = sellable(&items, "Corp: X");
        assert_eq!(s.len(), 2);
        assert!(s.iter().all(|l| l.location_id == STRUCTURE));
    }
}
