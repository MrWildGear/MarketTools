//! Standings toward the owner of the station you trade at, which set the NPC
//! broker fee: 3% − 0.3%·Broker Relations − 0.03%·faction − 0.02%·corp.
//!
//! Uses base standings from ESI (no Connections/Diplomacy adjustment).
//! Player structures set their own broker fee, so they get no standings.

use crate::market_source::{is_structure, MarketServices};
use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};

pub const SCOPE: &str = "esi-characters.read_standings.v1";

#[derive(Debug, Clone, Deserialize)]
pub struct EsiStanding {
    pub from_id: i64,
    /// "agent", "npc_corp" or "faction"
    pub from_type: String,
    pub standing: f64,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocationStandings {
    pub location_id: i64,
    pub location_name: String,
    /// Structures set their own broker fee; standings don't apply.
    pub is_structure: bool,
    pub corp_name: String,
    pub corp_standing: f64,
    pub faction_name: String,
    pub faction_standing: f64,
}

/// Your standing with `corp_id` and `faction_id` (0 when you have none).
pub fn pick(standings: &[EsiStanding], corp_id: i64, faction_id: Option<i64>) -> (f64, f64) {
    let find = |id: i64, kind: &str| {
        standings
            .iter()
            .find(|s| s.from_id == id && s.from_type == kind)
            .map(|s| s.standing)
            .unwrap_or(0.0)
    };
    (
        find(corp_id, "npc_corp"),
        faction_id.map(|f| find(f, "faction")).unwrap_or(0.0),
    )
}

pub async fn for_location(
    services: &MarketServices,
    character_id: i64,
    location_id: i64,
) -> Result<LocationStandings> {
    let location = services.location(location_id).await?;
    let mut out = LocationStandings {
        location_id,
        location_name: location.name.clone(),
        is_structure: is_structure(location_id),
        ..Default::default()
    };
    if out.is_structure {
        return Ok(out);
    }

    let character = services
        .auth
        .characters()
        .await
        .into_iter()
        .find(|c| c.character_id == character_id)
        .ok_or_else(|| anyhow!("that character is not logged in"))?;
    if !character.scopes.iter().any(|s| s == SCOPE) {
        return Err(anyhow!(
            "{} needs to log in again in Settings → Account to share standings",
            character.name
        ));
    }

    let corp_id = location
        .owner_id
        .ok_or_else(|| anyhow!("station owner unknown"))?;
    let (corp_name, faction_id) = services.universe.corporation(&services.esi, corp_id).await?;
    let token = services.auth.access_token(character_id).await?;
    let standings: Vec<EsiStanding> = services
        .esi
        .get(&format!("/characters/{character_id}/standings/"), Some(&token))
        .await?;
    let (corp, faction) = pick(&standings, corp_id, faction_id);

    out.corp_name = corp_name;
    out.corp_standing = corp;
    out.faction_standing = faction;
    if let Some(f) = faction_id {
        out.faction_name = services.universe.faction_name(&services.esi, f).await;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(id: i64, kind: &str, v: f64) -> EsiStanding {
        EsiStanding {
            from_id: id,
            from_type: kind.into(),
            standing: v,
        }
    }

    #[test]
    fn picks_corp_and_faction() {
        let list = vec![
            s(1000035, "npc_corp", 4.2), // Caldari Navy
            s(500001, "faction", 2.5),   // Caldari State
            s(3008416, "agent", 9.0),
            s(1000035, "agent", -5.0), // same id, wrong type
        ];
        assert_eq!(pick(&list, 1000035, Some(500001)), (4.2, 2.5));
        assert_eq!(pick(&list, 999, None), (0.0, 0.0));
    }

    /// Live ESI lookup of Jita 4-4's owner. Run with `--ignored live_owner`.
    #[tokio::test]
    #[ignore]
    async fn live_owner_and_faction() {
        use crate::esi::universe::Universe;
        use crate::esi::EsiClient;
        let dir = std::env::temp_dir().join("market_toolbox_test_standings");
        std::fs::create_dir_all(&dir).unwrap();
        let esi = EsiClient::new().unwrap();
        let uni = Universe::load(&dir);
        let st = uni.station(&esi, 60003760).await.unwrap();
        let owner = st.owner_id.unwrap();
        let (name, faction) = uni.corporation(&esi, owner).await.unwrap();
        let fname = uni.faction_name(&esi, faction.unwrap()).await;
        println!("{} owned by {name} ({owner}), faction {fname}", st.name);
        assert_eq!(owner, 1000035);
        assert_eq!(faction, Some(500001));
    }
}
