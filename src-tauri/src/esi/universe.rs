//! Static universe lookups (station → region, type volume/name), cached on
//! disk because they essentially never change.

use super::EsiClient;
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use tokio::sync::Mutex;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StationInfo {
    pub name: String,
    pub system_id: i64,
    pub region_id: i64,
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
}

pub struct Universe {
    path: PathBuf,
    data: Mutex<CacheFile>,
}

#[derive(Deserialize)]
struct EsiStation {
    name: String,
    system_id: i64,
}
#[derive(Deserialize)]
struct EsiStructure {
    name: String,
    solar_system_id: i64,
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
            return Ok(s.clone());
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
        };
        self.data
            .lock()
            .await
            .stations
            .insert(structure_id, info.clone());
        self.persist().await;
        Ok(info)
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
