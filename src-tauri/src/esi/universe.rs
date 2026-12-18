//! Static universe lookups (station → region, type volume/name), cached on
//! disk because they essentially never change.

use super::EsiClient;
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use tokio::sync::Mutex;

/// NPC corporation -> faction, from CCP's static data (SDE
/// crpNPCCorporations). ESI's /corporations/{id}/ leaves the faction out for
/// NPC corporations, so this is the reliable source.
static NPC_CORP_FACTIONS: std::sync::LazyLock<HashMap<i64, i64>> = std::sync::LazyLock::new(|| {
    let raw: HashMap<String, i64> =
        serde_json::from_str(include_str!("../../data/npc_corp_factions.json")).unwrap_or_default();
    raw.into_iter()
        .filter_map(|(k, v)| Some((k.parse().ok()?, v)))
        .collect()
});

pub fn npc_corp_faction(corp_id: i64) -> Option<i64> {
    NPC_CORP_FACTIONS.get(&corp_id).copied()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StationInfo {
    pub name: String,
    pub system_id: i64,
    pub region_id: i64,
    /// Owning NPC corporation (stations) or player corporation (structures).
    /// Missing in caches written before this field existed.
    #[serde(default)]
    pub owner_id: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TypeInfo {
    pub name: String,
    /// Packaged volume if the type has one, otherwise volume (m3).
    pub volume: f64,
}

#[derive(Default, Serialize, Deserialize)]
struct CacheFile {
    stations: HashMap<i64, StationInfo>,
    types: HashMap<i64, TypeInfo>,
    /// NPC corporation -> faction (None if the corp has no faction).
    #[serde(default)]
    corp_factions: HashMap<i64, Option<i64>>,
    #[serde(default)]
    names: HashMap<i64, String>,
}

pub struct Universe {
    path: PathBuf,
    data: Mutex<CacheFile>,
}

#[derive(Deserialize)]
struct EsiStation {
    name: String,
    system_id: i64,
    #[serde(default)]
    owner: Option<i64>,
}
#[derive(Deserialize)]
struct EsiCorporation {
    name: String,
    #[serde(default)]
    faction_id: Option<i64>,
}
#[derive(Deserialize)]
struct EsiFaction {
    faction_id: i64,
    name: String,
}
#[derive(Deserialize)]
struct EsiStructure {
    name: String,
    solar_system_id: i64,
    #[serde(default)]
    owner_id: Option<i64>,
}
#[derive(Deserialize)]
struct EsiSystem {
    constellation_id: i64,
}
#[derive(Deserialize)]
struct EsiConstellation {
    region_id: i64,
}
#[derive(Deserialize)]
struct EsiType {
    name: String,
    #[serde(default)]
    volume: Option<f64>,
    #[serde(default)]
    packaged_volume: Option<f64>,
}

impl Universe {
    pub fn load(app_data_dir: &std::path::Path) -> Self {
        let path = app_data_dir.join("universe_cache.json");
        let data = std::fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        Self {
            path,
            data: Mutex::new(data),
        }
    }

    async fn persist(&self) {
        let json = {
            let data = self.data.lock().await;
            serde_json::to_string(&*data)
        };
        if let Ok(json) = json {
            if let Err(e) = tokio::fs::write(&self.path, json).await {
                eprintln!("Failed to write universe cache: {e}");
            }
        }
    }

    /// NPC station info. Player structures need an authed lookup (not here).
    pub async fn station(&self, esi: &EsiClient, station_id: i64) -> Result<StationInfo> {
        if let Some(s) = self.data.lock().await.stations.get(&station_id) {
            if s.owner_id.is_some() {
                return Ok(s.clone());
            }
        }
        let st: EsiStation = esi
            .get(&format!("/universe/stations/{station_id}/"), None)
            .await?;
        let sys: EsiSystem = esi
            .get(&format!("/universe/systems/{}/", st.system_id), None)
            .await?;
        let con: EsiConstellation = esi
            .get(&format!("/universe/constellations/{}/", sys.constellation_id), None)
            .await?;
        let info = StationInfo {
            name: st.name,
            system_id: st.system_id,
            region_id: con.region_id,
            owner_id: st.owner,
        };
        self.data
            .lock()
            .await
            .stations
            .insert(station_id, info.clone());
        self.persist().await;
        Ok(info)
    }

    /// Player structure info. Needs a token for a character with docking access.
    pub async fn structure(
        &self,
        esi: &EsiClient,
        structure_id: i64,
        token: &str,
    ) -> Result<StationInfo> {
        if let Some(s) = self.data.lock().await.stations.get(&structure_id) {
            return Ok(s.clone());
        }
        let st: EsiStructure = esi
            .get(&format!("/universe/structures/{structure_id}/"), Some(token))
            .await?;
        let sys: EsiSystem = esi
            .get(&format!("/universe/systems/{}/", st.solar_system_id), None)
            .await?;
        let con: EsiConstellation = esi
            .get(&format!("/universe/constellations/{}/", sys.constellation_id), None)
            .await?;
        let info = StationInfo {
            name: st.name,
            system_id: st.solar_system_id,
            region_id: con.region_id,
            owner_id: st.owner_id,
        };
        self.data
            .lock()
            .await
            .stations
            .insert(structure_id, info.clone());
        self.persist().await;
        Ok(info)
    }

    /// Faction of an NPC corporation, and the corporation's name.
    pub async fn corporation(&self, esi: &EsiClient, corp_id: i64) -> Result<(String, Option<i64>)> {
        {
            let data = self.data.lock().await;
            if let (Some(f), Some(n)) = (data.corp_factions.get(&corp_id), data.names.get(&corp_id)) {
                return Ok((n.clone(), f.or_else(|| npc_corp_faction(corp_id))));
            }
        }
        let mut c: EsiCorporation = esi.get(&format!("/corporations/{corp_id}/"), None).await?;
        c.faction_id = c.faction_id.or_else(|| npc_corp_faction(corp_id));
        {
            let mut data = self.data.lock().await;
            data.corp_factions.insert(corp_id, c.faction_id);
            data.names.insert(corp_id, c.name.clone());
        }
        self.persist().await;
        Ok((c.name, c.faction_id))
    }

    pub async fn faction_name(&self, esi: &EsiClient, faction_id: i64) -> String {
        if let Some(n) = self.data.lock().await.names.get(&faction_id) {
            return n.clone();
        }
        let Ok(list) = esi.get::<Vec<EsiFaction>>("/universe/factions/", None).await else {
            return format!("Faction {faction_id}");
        };
        let mut data = self.data.lock().await;
        for f in &list {
            data.names.insert(f.faction_id, f.name.clone());
        }
        let name = data
            .names
            .get(&faction_id)
            .cloned()
            .unwrap_or_else(|| format!("Faction {faction_id}"));
        drop(data);
        self.persist().await;
        name
    }

    pub async fn type_info(&self, esi: &EsiClient, type_id: i64) -> Result<TypeInfo> {
        if let Some(t) = self.data.lock().await.types.get(&type_id) {
            return Ok(t.clone());
        }
        let t: EsiType = esi.get(&format!("/universe/types/{type_id}/"), None).await?;
        let info = TypeInfo {
            name: t.name,
            volume: t.packaged_volume.or(t.volume).unwrap_or(0.0),
        };
        self.data.lock().await.types.insert(type_id, info.clone());
        self.persist().await;
        Ok(info)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn static_corp_factions() {
        assert_eq!(super::npc_corp_faction(1000035), Some(500001)); // Caldari Navy
        assert_eq!(super::npc_corp_faction(1000049), Some(500002)); // Brutor Tribe
        assert_eq!(super::npc_corp_faction(1), None);
    }
}
