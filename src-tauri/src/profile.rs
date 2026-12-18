use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Profile {
    pub char_id: u64,
    pub profile_name: String,
    pub margin_threshold: f64,
    pub minimum_threshold: f64,
    pub accounting: u8,
    pub broker_relations: u8,
    pub faction_standing: f64,
    pub corp_standing: f64,
    pub use_buy_custom_broker: bool,
    pub buy_custom_broker: f64,
    pub use_sell_custom_broker: bool,
    pub sell_custom_broker: f64,
    pub buy_range: u8,
    pub sell_range: u8,
    /// Base NPC broker fee in percent before skills and standings.
    #[serde(default = "default_broker_fee_base")]
    pub broker_fee_base: f64,
    /// Base sales tax in percent before Accounting.
    #[serde(default = "default_sales_tax_base")]
    pub sales_tax_base: f64,
    /// Flag the lowest sell as a dump when it is this fraction under the next.
    #[serde(default = "default_firesale_gap")]
    pub firesale_gap: f64,
    /// Suggest moving a sell order to another market only when it nets at
    /// least this many percent more there (after fees and shipping).
    #[serde(default = "default_move_min_gain")]
    pub move_min_gain: f64,
    /// Profit wanted on an import, in percent of the landed cost (Jita price
    /// plus shipping), after broker fee and sales tax.
    #[serde(default = "default_import_target_profit")]
    pub import_target_profit: f64,
    /// Use your EVE standings toward the trading station's owner for the
    /// broker fee (needs `char_id` linked to a logged-in character).
    #[serde(default)]
    pub auto_standings: bool,
}

pub fn default_move_min_gain() -> f64 {
    5.0
}

pub fn default_import_target_profit() -> f64 {
    20.0
}

pub fn default_firesale_gap() -> f64 {
    0.2
}

pub fn default_broker_fee_base() -> f64 {
    3.0
}

pub fn default_sales_tax_base() -> f64 {
    7.5
}

impl Profile {
    pub fn default(profile_name: String) -> Self {
        Profile {
            char_id: 0,
            profile_name,
            margin_threshold: 0.1,
            minimum_threshold: 0.02,
            accounting: 5,
            broker_relations: 5,
            faction_standing: 0.0,
            corp_standing: 0.0,
            use_buy_custom_broker: false,
            buy_custom_broker: 0.01,
            use_sell_custom_broker: false,
            sell_custom_broker: 0.01,
            buy_range: 0, // HUB
            sell_range: 0, // HUB
            broker_fee_base: default_broker_fee_base(),
            sales_tax_base: default_sales_tax_base(),
            firesale_gap: default_firesale_gap(),
            move_min_gain: default_move_min_gain(),
            import_target_profit: default_import_target_profit(),
            auto_standings: false,
        }
    }

    pub fn get_profile_path(profiles_dir: &PathBuf, profile_name: &str) -> PathBuf {
        let mut path = profiles_dir.clone();
        path.push("profiles");
        path.push(format!("{}.json", profile_name));
        path
    }

    pub fn save(&self, profiles_dir: &PathBuf) -> anyhow::Result<()> {
        if self.profile_name == "Default" {
            return Ok(()); // Don't save Default profile
        }

        let path = Self::get_profile_path(profiles_dir, &self.profile_name);
        let json = serde_json::to_string_pretty(self)?;
        fs::write(path, json)?;
        Ok(())
    }

    pub fn load(profiles_dir: &PathBuf, profile_name: &str) -> anyhow::Result<Self> {
        let path = Self::get_profile_path(profiles_dir, profile_name);
        if !path.exists() {
            return Ok(Self::default(profile_name.to_string()));
        }

        let content = fs::read_to_string(path)?;
        let profile: Profile = serde_json::from_str(&content)?;
        Ok(profile)
    }

    pub fn list_all(profiles_dir: &PathBuf) -> anyhow::Result<Vec<String>> {
        let mut profiles = vec!["Default".to_string()];
        let profiles_path = profiles_dir.join("profiles");

        if profiles_path.exists() {
            let entries = fs::read_dir(profiles_path)?;
            for entry in entries {
                let entry = entry?;
                let path = entry.path();
                if let Some(ext) = path.extension() {
                    if ext == "json" {
                        if let Some(stem) = path.file_stem() {
                            if let Some(name) = stem.to_str() {
                                if name != "Default" {
                                    profiles.push(name.to_string());
                                }
                            }
                        }
                    }
                }
            }
        }

        Ok(profiles)
    }

    pub fn delete(profiles_dir: &PathBuf, profile_name: &str) -> anyhow::Result<()> {
        if profile_name == "Default" {
            return Err(anyhow::anyhow!("Cannot delete Default profile"));
        }

        let path = Self::get_profile_path(profiles_dir, profile_name);
        if path.exists() {
            fs::remove_file(path)?;
        }
        Ok(())
    }
}
