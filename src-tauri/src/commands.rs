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
    let settings_rust: AppSettings = settings.into();
    settings_rust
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
pub async fn select_log_path(app: AppHandle) -> Result<(), String> {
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
        // Update the log directory
        // This would need to be stored and passed to the watcher
        // For now, we'll just show a message
        if let Some(path_ref) = path.as_path() {
            app.emit("status-update", format!("Log path: {}", path_ref.display()))
                .map_err(|e| format!("Failed to emit event: {}", e))?;
        }
    }

    Ok(())
}

/// Profit and fees for listing a sell order at `sell_price` and a buy order at
/// `buy_price`, using the given (possibly unsaved) profile.
#[tauri::command]
pub fn calculate_trade(
    sell_price: f64,
    buy_price: f64,
    profile: ProfileDto,
) -> crate::pricing::TradeCalc {
    let profile: Profile = profile.into();
    crate::pricing::calculate_trade(sell_price, buy_price, &profile)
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

/// Profit from buying in Jita, hauling on `route`, and selling at `local_sell`.
#[tauri::command]
pub fn calculate_import(
    jita_sell: f64,
    volume: f64,
    local_sell: f64,
    quantity: f64,
    route: ShippingRoute,
    profile: ProfileDto,
) -> crate::shipping::ImportCalc {
    let profile: Profile = profile.into();
    crate::shipping::calculate_import(jita_sell, volume, local_sell, quantity, &route, &profile)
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
pub fn detect_firesale(input: crate::firesale::FiresaleInput) -> crate::firesale::FiresaleFlags {
    crate::firesale::detect(&input)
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
