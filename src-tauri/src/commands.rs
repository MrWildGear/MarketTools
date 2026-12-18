use crate::profile::Profile;
use crate::market_source::MarketServices;
use crate::settings::AppSettings;
use crate::shipping::ShippingRoute;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};
use std::sync::Arc;
use tokio::sync::RwLock;

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileDto {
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
    #[serde(default = "crate::profile::default_broker_fee_base")]
    pub broker_fee_base: f64,
    #[serde(default = "crate::profile::default_sales_tax_base")]
    pub sales_tax_base: f64,
    #[serde(default = "crate::profile::default_firesale_gap")]
    pub firesale_gap: f64,
    #[serde(default)]
    pub auto_standings: bool,
}

impl From<Profile> for ProfileDto {
    fn from(profile: Profile) -> Self {
        ProfileDto {
            char_id: profile.char_id,
            profile_name: profile.profile_name,
            margin_threshold: profile.margin_threshold,
            minimum_threshold: profile.minimum_threshold,
            accounting: profile.accounting,
            broker_relations: profile.broker_relations,
            faction_standing: profile.faction_standing,
            corp_standing: profile.corp_standing,
            use_buy_custom_broker: profile.use_buy_custom_broker,
            buy_custom_broker: profile.buy_custom_broker,
            use_sell_custom_broker: profile.use_sell_custom_broker,
            sell_custom_broker: profile.sell_custom_broker,
            buy_range: profile.buy_range,
            sell_range: profile.sell_range,
            broker_fee_base: profile.broker_fee_base,
            sales_tax_base: profile.sales_tax_base,
            firesale_gap: profile.firesale_gap,
            auto_standings: profile.auto_standings,
        }
    }
}

impl From<ProfileDto> for Profile {
    fn from(dto: ProfileDto) -> Self {
        Profile {
            char_id: dto.char_id,
            profile_name: dto.profile_name,
            margin_threshold: dto.margin_threshold,
            minimum_threshold: dto.minimum_threshold,
            accounting: dto.accounting,
            broker_relations: dto.broker_relations,
            faction_standing: dto.faction_standing,
            corp_standing: dto.corp_standing,
            use_buy_custom_broker: dto.use_buy_custom_broker,
            buy_custom_broker: dto.buy_custom_broker,
            use_sell_custom_broker: dto.use_sell_custom_broker,
            sell_custom_broker: dto.sell_custom_broker,
            buy_range: dto.buy_range,
            sell_range: dto.sell_range,
            broker_fee_base: dto.broker_fee_base,
            sales_tax_base: dto.sales_tax_base,
            firesale_gap: dto.firesale_gap,
            auto_standings: dto.auto_standings,
        }
    }
}

fn get_profiles_dir(app: &AppHandle) -> Result<std::path::PathBuf, String> {
    app.path()
        .app_data_dir()
        .map_err(|e| format!("Failed to get app data directory: {}", e))
}

fn get_app_data_dir(app: &AppHandle) -> Result<std::path::PathBuf, String> {
    app.path()
        .app_data_dir()
        .map_err(|e| format!("Failed to get app data directory: {}", e))
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettingsDto {
    pub selected_profile: String,
    pub auto_copy_enabled: bool,
    pub auto_copy_mode: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window_x: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window_y: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window_width: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window_height: Option<u32>,
}

impl From<AppSettings> for AppSettingsDto {
    fn from(settings: AppSettings) -> Self {
        AppSettingsDto {
            selected_profile: settings.selected_profile,
            auto_copy_enabled: settings.auto_copy_enabled,
            auto_copy_mode: settings.auto_copy_mode,
            window_x: settings.window_x,
            window_y: settings.window_y,
            window_width: settings.window_width,
            window_height: settings.window_height,
        }
    }
}

impl From<AppSettingsDto> for AppSettings {
    fn from(dto: AppSettingsDto) -> Self {
        AppSettings {
            selected_profile: dto.selected_profile,
            auto_copy_enabled: dto.auto_copy_enabled,
            auto_copy_mode: dto.auto_copy_mode,
            window_x: dto.window_x,
            window_y: dto.window_y,
            window_width: dto.window_width,
            window_height: dto.window_height,
            log_dir: None,
        }
    }
}

#[tauri::command]
pub async fn load_settings(app: AppHandle) -> Result<AppSettingsDto, String> {
    let app_data_dir = get_app_data_dir(&app)?;
    let settings = AppSettings::load(&app_data_dir)
        .map_err(|e| format!("Failed to load settings: {}", e))?;
    Ok(AppSettingsDto::from(settings))
}

#[tauri::command]
pub async fn save_settings(app: AppHandle, settings: AppSettingsDto) -> Result<(), String> {
    let app_data_dir = get_app_data_dir(&app)?;
    // The UI only owns these fields; keep window position and log folder.
    let mut current = AppSettings::load(&app_data_dir).unwrap_or_else(|_| AppSettings::default());
    current.selected_profile = settings.selected_profile;
    current.auto_copy_enabled = settings.auto_copy_enabled;
    current.auto_copy_mode = settings.auto_copy_mode;
    current
        .save(&app_data_dir)
        .map_err(|e| format!("Failed to save settings: {}", e))?;
    Ok(())
}

#[tauri::command]
pub async fn list_profiles(app: AppHandle) -> Result<Vec<String>, String> {
    let profiles_dir = get_profiles_dir(&app)?;
    Profile::list_all(&profiles_dir)
        .map_err(|e| format!("Failed to list profiles: {}", e))
}

#[tauri::command]
pub async fn load_profile(
    app: AppHandle,
    profile_name: String,
    current_profile: State<'_, Arc<RwLock<Profile>>>,
) -> Result<Option<ProfileDto>, String> {
    let profiles_dir = get_profiles_dir(&app)?;
    let profile = Profile::load(&profiles_dir, &profile_name)
        .map_err(|e| format!("Failed to load profile: {}", e))?;
    
    // Update the managed profile state
    *current_profile.write().await = profile.clone();
    
    Ok(Some(ProfileDto::from(profile)))
}

#[tauri::command]
pub async fn save_profile(
    app: AppHandle, 
    profile: ProfileDto,
    current_profile: State<'_, Arc<RwLock<Profile>>>,
) -> Result<(), String> {
    let profiles_dir = get_profiles_dir(&app)?;
    let profile_rust: Profile = profile.into();
    
    // Check if this is the currently selected profile by checking settings
    let app_data_dir = get_app_data_dir(&app)?;
    let is_current_profile = if let Ok(settings) = AppSettings::load(&app_data_dir) {
        profile_rust.profile_name == settings.selected_profile
    } else {
        false
    };
    
    // Update the managed profile state if this is the currently selected profile
    if is_current_profile {
        *current_profile.write().await = profile_rust.clone();
    }
    
    profile_rust
        .save(&profiles_dir)
        .map_err(|e| format!("Failed to save profile: {}", e))?;
    Ok(())
}

#[tauri::command]
pub async fn delete_profile(app: AppHandle, profile_name: String) -> Result<(), String> {
    let profiles_dir = get_profiles_dir(&app)?;
    Profile::delete(&profiles_dir, &profile_name)
        .map_err(|e| format!("Failed to delete profile: {}", e))?;
    Ok(())
}

#[tauri::command]
pub async fn select_log_path(
    app: AppHandle,
    log_dir: State<'_, Arc<RwLock<std::path::PathBuf>>>,
    restart: State<'_, Arc<tokio::sync::Notify>>,
) -> Result<(), String> {
    use std::sync::mpsc;
    use tauri_plugin_dialog::{DialogExt, FilePath};

    let (tx, rx) = mpsc::channel();

    app.dialog()
        .file()
        .pick_folder(move |path: Option<FilePath>| {
            tx.send(path).ok();
        });

    let dialog_result = tokio::task::spawn_blocking(move || rx.recv())
        .await
        .map_err(|e| format!("Task join error: {}", e))?
        .map_err(|e| format!("Dialog error: {}", e))?;

    if let Some(path) = dialog_result {
        if let Some(path_ref) = path.as_path() {
            let new_dir = path_ref.to_path_buf();
            *log_dir.write().await = new_dir.clone();
            restart.notify_one();

            let app_data_dir = get_app_data_dir(&app)?;
            let mut settings =
                AppSettings::load(&app_data_dir).unwrap_or_else(|_| AppSettings::default());
            settings.log_dir = Some(new_dir.display().to_string());
            settings
                .save(&app_data_dir)
                .map_err(|e| format!("Failed to save settings: {}", e))?;

            app.emit("status-update", format!("Log path: {}", new_dir.display()))
                .map_err(|e| format!("Failed to emit event: {}", e))?;
        }
    }

    Ok(())
}

#[tauri::command]
pub async fn load_shipping_routes(app: AppHandle) -> Result<Vec<ShippingRoute>, String> {
    let dir = get_app_data_dir(&app)?;
    crate::shipping::load_routes(&dir).map_err(|e| format!("Failed to load routes: {}", e))
}

#[tauri::command]
pub async fn save_shipping_routes(app: AppHandle, routes: Vec<ShippingRoute>) -> Result<(), String> {
    let dir = get_app_data_dir(&app)?;
    crate::shipping::save_routes(&dir, &routes).map_err(|e| format!("Failed to save routes: {}", e))
}

/// Score each of your orders against the Jita alternative (see shipping::compare_with_jita).
#[tauri::command]
pub fn compare_orders_with_jita(
    orders: Vec<crate::shipping::JitaCompareInput>,
    profile: ProfileDto,
) -> Vec<crate::shipping::JitaCompare> {
    let profile: Profile = profile.into();
    orders
        .iter()
        .map(|o| crate::shipping::compare_with_jita(o, &profile))
        .collect()
}

/// Name of an NPC station (cached). Structures need a login (not yet supported).
#[tauri::command]
pub async fn location_name(
    location_id: i64,
    services: State<'_, Arc<MarketServices>>,
) -> Result<String, String> {
    services
        .location(location_id)
        .await
        .map(|s| s.name)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn list_characters(
    services: State<'_, Arc<MarketServices>>,
) -> Result<Vec<crate::esi::auth::Character>, String> {
    Ok(services.auth.characters().await)
}

/// Open the EVE login page in the browser and wait for the redirect.
#[tauri::command]
pub async fn esi_login(
    app: AppHandle,
    services: State<'_, Arc<MarketServices>>,
) -> Result<crate::esi::auth::Character, String> {
    use tauri_plugin_opener::OpenerExt;
    services
        .auth
        .login(|url| {
            app.opener()
                .open_url(url, None::<&str>)
                .map_err(|e| anyhow::anyhow!("could not open browser: {e}"))
        })
        .await
        .map_err(|e| format!("{e:#}"))
}

#[tauri::command]
pub async fn esi_logout(
    character_id: i64,
    services: State<'_, Arc<MarketServices>>,
) -> Result<(), String> {
    services
        .auth
        .logout(character_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn load_alert_settings(app: AppHandle) -> Result<crate::alerts::AlertSettings, String> {
    Ok(crate::alerts::AlertSettings::load(&get_app_data_dir(&app)?))
}

#[tauri::command]
pub async fn save_alert_settings(
    app: AppHandle,
    settings: crate::alerts::AlertSettings,
) -> Result<(), String> {
    settings
        .save(&get_app_data_dir(&app)?)
        .map_err(|e| format!("Failed to save alert settings: {}", e))
}

#[tauri::command]
pub async fn load_alert_log(app: AppHandle) -> Result<Vec<crate::alerts::Alert>, String> {
    Ok(crate::alerts::load_log(&get_app_data_dir(&app)?))
}

/// Send a test alert through every enabled channel.
#[tauri::command]
pub async fn test_alert(app: AppHandle) -> Result<(), String> {
    use crate::alerts::{Alert, AlertKind};
    let dir = get_app_data_dir(&app)?;
    let alert = Alert::new(
        AlertKind::Test,
        "Market Toolbox",
        "Test alert".into(),
        "If you can read this, alerts are working.".into(),
    );
    crate::alerts::dispatch(&app, &dir, &reqwest::Client::new(), alert).await;
    Ok(())
}

#[tauri::command]
pub async fn get_watch_list(
    list: State<'_, crate::poller::WatchList>,
) -> Result<Vec<crate::watch::WatchedOrder>, String> {
    Ok(list.read().await.clone())
}

/// Open the market details window for `type_id` in the EVE client of a
/// logged-in character (the first one, unless `character_name` is given).
#[tauri::command]
pub async fn open_market_in_game(
    type_id: i64,
    character_name: Option<String>,
    services: State<'_, Arc<MarketServices>>,
) -> Result<(), String> {
    let chars = services.auth.characters().await;
    let c = character_name
        .and_then(|n| chars.iter().find(|c| c.name == n).cloned())
        .or_else(|| chars.first().cloned())
        .ok_or("Log in to EVE on the Account tab first")?;
    let token = services
        .auth
        .access_token(c.character_id)
        .await
        .map_err(|e| e.to_string())?;
    services
        .esi
        .post_empty(&format!("/ui/openwindow/marketdetails/?type_id={type_id}"), &token)
        .await
        .map_err(|e| e.to_string())
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TradeSkills {
    pub character_name: String,
    pub accounting: u8,
    pub broker_relations: u8,
}

/// Read Accounting and Broker Relations from a logged-in character.
#[tauri::command]
pub async fn load_trade_skills(
    character_id: Option<i64>,
    character_name: Option<String>,
    services: State<'_, Arc<MarketServices>>,
) -> Result<TradeSkills, String> {
    const ACCOUNTING: i64 = 16622;
    const BROKER_RELATIONS: i64 = 3446;

    #[derive(Deserialize)]
    struct Skill {
        skill_id: i64,
        active_skill_level: u8,
    }
    #[derive(Deserialize)]
    struct Skills {
        skills: Vec<Skill>,
    }

    let chars = services.auth.characters().await;
    let c = character_name
        .and_then(|n| chars.iter().find(|c| c.name == n).cloned())
        .or_else(|| chars.first().cloned())
        .ok_or("Log in to EVE on the Account tab first")?;
    let c = character_id
        .and_then(|id| chars.iter().find(|x| x.character_id == id).cloned())
        .unwrap_or(c);
    let token = services
        .auth
        .access_token(c.character_id)
        .await
        .map_err(|e| e.to_string())?;
    let skills: Skills = services
        .esi
        .get(&format!("/characters/{}/skills/", c.character_id), Some(&token))
        .await
        .map_err(|e| e.to_string())?;
    let level = |id: i64| {
        skills
            .skills
            .iter()
            .find(|s| s.skill_id == id)
            .map(|s| s.active_skill_level)
            .unwrap_or(0)
    };
    Ok(TradeSkills {
        character_name: c.name,
        accounting: level(ACCOUNTING),
        broker_relations: level(BROKER_RELATIONS),
    })
}

/// Open or close the always-on-top price popup. Async: building a window from a
/// synchronous command can deadlock on Windows.
#[tauri::command]
pub async fn toggle_price_popup(app: AppHandle) -> Result<bool, String> {
    crate::pip::toggle(&app).map_err(|e| e.to_string())
}

/// Last market export and its Jita reference prices, kept for `analyze_export`.
#[derive(Default)]
pub struct LastExport {
    pub market: Option<crate::market_parser::MarketData>,
    pub reference: Option<crate::market_source::ReferencePrices>,
}

pub type SharedExport = Arc<RwLock<LastExport>>;

/// Everything the Overview shows for the last export (None before the first
/// one). The UI calls this on `export-updated` and when the profile, route or
/// quantity changes.
#[tauri::command]
pub async fn analyze_export(
    profile: ProfileDto,
    route_override: Option<String>,
    quantity: f64,
    app: AppHandle,
    last: State<'_, SharedExport>,
    services: State<'_, Arc<MarketServices>>,
) -> Result<Option<crate::analysis::ExportAnalysis>, String> {
    let profile: Profile = profile.into();
    let (market, reference) = {
        let last = last.read().await;
        match &last.market {
            Some(m) => (m.clone(), last.reference.clone()),
            None => return Ok(None),
        }
    };
    let reference = reference.filter(|r| r.type_id == market.type_id as i64);

    let location = market.sell_location_id;
    let (standings, standings_error) =
        if profile.auto_standings && profile.char_id > 0 && location >= 0 {
            match crate::standings::for_location(&services, profile.char_id as i64, location).await {
                Ok(s) => (Some(s), None),
                Err(e) => (None, Some(e.to_string())),
            }
        } else {
            (None, None)
        };

    let routes = crate::shipping::load_routes(&get_app_data_dir(&app)?).unwrap_or_default();
    let mut analysis = crate::analysis::analyze(&crate::analysis::AnalysisInput {
        export: &market,
        reference: reference.as_ref(),
        standings: standings.as_ref(),
        profile: &profile,
        routes: &routes,
        route_override: route_override.as_deref(),
        quantity,
    });
    analysis.standings_error = standings_error;
    Ok(Some(analysis))
}
