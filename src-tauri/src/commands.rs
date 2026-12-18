use crate::market_source::MarketServices;
use crate::profile::Profile;
use crate::settings::AppSettings;
use crate::shipping::ShippingRoute;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager, State};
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
    #[serde(default = "crate::profile::default_move_min_gain")]
    pub move_min_gain: f64,
    #[serde(default = "crate::profile::default_import_target_profit")]
    pub import_target_profit: f64,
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
            move_min_gain: profile.move_min_gain,
            import_target_profit: profile.import_target_profit,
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
            move_min_gain: dto.move_min_gain,
            import_target_profit: dto.import_target_profit,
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
    let settings =
        AppSettings::load(&app_data_dir).map_err(|e| format!("Failed to load settings: {}", e))?;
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
    Profile::list_all(&profiles_dir).map_err(|e| format!("Failed to list profiles: {}", e))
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
pub async fn save_shipping_routes(
    app: AppHandle,
    routes: Vec<ShippingRoute>,
) -> Result<(), String> {
    let dir = get_app_data_dir(&app)?;
    crate::shipping::save_routes(&dir, &routes).map_err(|e| format!("Failed to save routes: {}", e))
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

/// When the shown watch list was saved, if it is still last session's list
/// (0 once a live check has replaced it).
#[tauri::command]
pub async fn watch_list_saved_at(saved_at: State<'_, crate::poller::WatchListSavedAt>) -> Result<u64, String> {
    Ok(saved_at.load(std::sync::atomic::Ordering::Relaxed))
}

/// Open orders and order slots per character, from the last check.
#[tauri::command]
pub async fn get_order_slots(
    slots: State<'_, crate::poller::SlotList>,
) -> Result<Vec<crate::slots::OrderSlots>, String> {
    Ok(slots.read().await.clone())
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
        .ok_or("Log in to EVE in Settings → Account first")?;
    let token = services
        .auth
        .access_token(c.character_id)
        .await
        .map_err(|e| e.to_string())?;
    services
        .esi
        .post_empty(
            &format!("/ui/openwindow/marketdetails/?type_id={type_id}"),
            &token,
        )
        .await
        .map_err(|e| e.to_string())?;
    // Show that client so the market window is right there.
    if !crate::eve_window::bring_to_front(&c.name) {
        eprintln!("Open in game: no EVE window titled \"EVE - {}\" to bring forward", c.name);
    }
    Ok(())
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
        .ok_or("Log in to EVE in Settings → Account first")?;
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
        .get(
            &format!("/characters/{}/skills/", c.character_id),
            Some(&token),
        )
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
            match crate::standings::for_location(&services, profile.char_id as i64, location).await
            {
                Ok(s) => (Some(s), None),
                Err(e) => (None, Some(e.to_string())),
            }
        } else {
            (None, None)
        };

    let routes = crate::shipping::load_routes(&get_app_data_dir(&app)?).unwrap_or_default();
    let system_id = if location >= 0 {
        services.location(location).await.map_or(0, |s| s.system_id)
    } else {
        0
    };
    let mut analysis = crate::analysis::analyze(&crate::analysis::AnalysisInput {
        export: &market,
        reference: reference.as_ref(),
        standings: standings.as_ref(),
        profile: &profile,
        routes: &routes,
        system_id,
        route_override: route_override.as_deref(),
        quantity,
    });
    analysis.standings_error = standings_error;
    Ok(Some(analysis))
}

/// Stock and market prices behind the ship list, reused for a few minutes so
/// changing a filter doesn't refetch.
pub struct ShipListSnapshot {
    at: std::time::Instant,
    stock: Vec<crate::shiplist::StockItem>,
    quotes: std::collections::HashMap<i64, Vec<crate::relocate::MarketQuote>>,
    warnings: Vec<String>,
}

pub type ShipListCache = Arc<tokio::sync::Mutex<Option<ShipListSnapshot>>>;

async fn ship_list_snapshot(
    services: &MarketServices,
    orders: &[crate::watch::WatchedOrder],
    routes: &[ShippingRoute],
) -> ShipListSnapshot {
    use crate::market_source::JITA_4_4;
    use futures::stream::{self, StreamExt};
    use std::collections::{HashMap, HashSet};

    let characters = services.auth.characters().await;
    let (lines, mut warnings) = crate::assets::fetch_stock(services, &characters).await;

    let mut types: Vec<i64> = lines.iter().map(|l| l.type_id).collect();
    types.sort_unstable();
    types.dedup();
    let infos: HashMap<i64, crate::esi::universe::TypeInfo> = stream::iter(types.iter().copied())
        .map(|t| async move { (t, services.universe.type_info(&services.esi, t).await) })
        .buffer_unordered(8)
        .filter_map(|(t, r)| async move { r.ok().map(|i| (t, i)) })
        .collect()
        .await;

    // Price at Jita, where the stock is, where you have orders, and route destinations.
    let mut markets: Vec<i64> = lines.iter().map(|l| l.location_id).collect();
    markets.push(JITA_4_4);
    markets.extend(orders.iter().map(|o| o.location_id));
    markets.extend(routes.iter().flat_map(|r| r.end_ids()));
    markets.sort_unstable();
    markets.dedup();

    let mine: HashSet<i64> = orders.iter().map(|o| o.order_id).collect();
    let mut places: HashMap<i64, (String, i64)> = HashMap::new();
    let mut quotes: HashMap<i64, Vec<crate::relocate::MarketQuote>> = HashMap::new();
    let mut jita: HashMap<i64, f64> = HashMap::new();
    for m in &markets {
        let place = match services.location(*m).await {
            Ok(s) => (s.name, s.system_id),
            Err(_) => (format!("Location {m}"), 0),
        };
        places.insert(*m, place.clone());
        let book = match services.orders_at(*m, &types).await {
            Ok(b) => b,
            // Many stock locations (e.g. a station without a market you use,
            // or a structure you can't dock at) simply have no prices.
            Err(e) => {
                eprintln!("Ship list: no market data at {}: {e}", place.0);
                continue;
            }
        };
        for t in &types {
            let (sell, _) = crate::watch::best_prices(&book, *t, &mine);
            if *m == JITA_4_4 {
                jita.insert(*t, sell);
            }
            if sell > 0.0 {
                quotes
                    .entry(*t)
                    .or_default()
                    .push(crate::relocate::MarketQuote {
                        location_id: *m,
                        location_name: place.0.clone(),
                        system_id: place.1,
                        best_sell: sell,
                    });
            }
        }
    }

    let stock: Vec<crate::shiplist::StockItem> = lines
        .into_iter()
        .map(|l| {
            let info = infos.get(&l.type_id);
            let (location_name, system_id) = places
                .get(&l.location_id)
                .cloned()
                .unwrap_or_else(|| (format!("Location {}", l.location_id), 0));
            crate::shiplist::StockItem {
                owner: l.owner,
                type_id: l.type_id,
                type_name: info.map_or_else(|| format!("Type {}", l.type_id), |i| i.name.clone()),
                quantity: l.quantity,
                location_id: l.location_id,
                location_name,
                system_id,
                volume: info.map_or(-1.0, |i| i.volume),
                jita_sell: jita.get(&l.type_id).copied().unwrap_or(-1.0),
            }
        })
        .collect();
    if characters.is_empty() {
        warnings.push("Log in in Settings → Account to read your assets.".into());
    }
    eprintln!(
        "Ship list: {} stacks of {} types, priced at {} markets, {} warnings",
        stock.len(),
        types.len(),
        markets.len(),
        warnings.len()
    );
    ShipListSnapshot {
        at: std::time::Instant::now(),
        stock,
        quotes,
        warnings,
    }
}

/// What to haul where, from your hangars. Only `refresh` reads assets and
/// prices (it can take a while); otherwise the last data is reused, and None
/// comes back until it has been loaded once.
#[tauri::command]
pub async fn build_ship_list(
    profile: ProfileDto,
    filter: crate::shiplist::ShipFilter,
    refresh: bool,
    app: AppHandle,
    cache: State<'_, ShipListCache>,
    services: State<'_, Arc<MarketServices>>,
    watch_list: State<'_, crate::poller::WatchList>,
) -> Result<Option<crate::shiplist::ShipList>, String> {
    let profile: Profile = profile.into();
    let routes = crate::shipping::load_routes(&get_app_data_dir(&app)?).unwrap_or_default();
    if refresh {
        // Fetch without holding the cache, so filters and other lookups don't wait.
        let orders = watch_list.read().await.clone();
        let snap = ship_list_snapshot(&services, &orders, &routes).await;
        *cache.lock().await = Some(snap);
    }
    let cache = cache.lock().await;
    let Some(snap) = cache.as_ref() else {
        return Ok(None);
    };
    let mut list = crate::shiplist::build(&snap.stock, &snap.quotes, &routes, &profile, &filter);
    list.warnings = snap.warnings.clone();
    list.data_age_secs = snap.at.elapsed().as_secs();
    Ok(Some(list))
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ExcludedItem {
    pub type_id: i64,
    pub name: String,
}

/// Saved ship list filters (the search box is not saved).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ShipListSettings {
    pub excluded: Vec<ExcludedItem>,
    /// Stock locations to include; None means all.
    pub locations: Option<Vec<i64>>,
    pub cargo_m3: Option<f64>,
    /// Destination picked in the "to" list; None means every destination.
    pub to: Option<i64>,
}

#[tauri::command]
pub async fn load_ship_list_settings(app: AppHandle) -> Result<ShipListSettings, String> {
    let path = get_app_data_dir(&app)?.join("ship_list_settings.json");
    Ok(std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default())
}

#[tauri::command]
pub async fn save_ship_list_settings(
    app: AppHandle,
    settings: ShipListSettings,
) -> Result<(), String> {
    let path = get_app_data_dir(&app)?.join("ship_list_settings.json");
    let json = serde_json::to_string_pretty(&settings).map_err(|e| e.to_string())?;
    std::fs::write(path, json).map_err(|e| e.to_string())
}

/// A station or structure as a route end (name and system from ESI).
#[tauri::command]
pub async fn location_info(
    location_id: i64,
    services: State<'_, Arc<MarketServices>>,
) -> Result<crate::shipping::RouteEnd, String> {
    let s = services
        .location(location_id)
        .await
        .map_err(|e| e.to_string())?;
    Ok(crate::shipping::RouteEnd {
        location_id,
        name: s.name,
        system_id: s.system_id,
    })
}

/// Places you could use as route ends: Jita, where you have orders, and where
/// your stock is (once the ship list has been loaded).
#[tauri::command]
pub async fn known_locations(
    services: State<'_, Arc<MarketServices>>,
    watch_list: State<'_, crate::poller::WatchList>,
    cache: State<'_, ShipListCache>,
) -> Result<Vec<crate::shipping::RouteEnd>, String> {
    let mut ids: Vec<i64> = vec![crate::market_source::JITA_4_4];
    ids.extend(watch_list.read().await.iter().map(|o| o.location_id));
    // Skip the ship list's places if it is busy rather than wait for it.
    if let Ok(guard) = cache.try_lock() {
        if let Some(snap) = guard.as_ref() {
            ids.extend(snap.stock.iter().map(|s| s.location_id));
        }
    }
    ids.sort_unstable();
    ids.dedup();
    let mut out = Vec::new();
    for id in ids {
        if let Ok(s) = services.location(id).await {
            out.push(crate::shipping::RouteEnd {
                location_id: id,
                name: s.name,
                system_id: s.system_id,
            });
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(out)
}

#[tauri::command]
pub async fn load_tracked_items(app: AppHandle) -> Result<Vec<crate::tracked::TrackedItem>, String> {
    Ok(crate::tracked::load(&get_app_data_dir(&app)?))
}

/// Save the tracked list and tell every open view.
#[tauri::command]
pub async fn save_tracked_items(
    items: Vec<crate::tracked::TrackedItem>,
    app: AppHandle,
) -> Result<(), String> {
    crate::tracked::save(&get_app_data_dir(&app)?, &items).map_err(|e| e.to_string())?;
    app.emit("tracked-items", &items).ok();
    Ok(())
}

/// Find an item or ship by its exact name (any capitalisation).
#[tauri::command]
pub async fn find_type_by_name(
    name: String,
    services: State<'_, Arc<MarketServices>>,
) -> Result<crate::tracked::TrackedItem, String> {
    #[derive(Deserialize)]
    struct Hit {
        id: i64,
        name: String,
    }
    #[derive(Deserialize)]
    struct Ids {
        #[serde(default)]
        inventory_types: Vec<Hit>,
    }
    let name = name.trim().to_string();
    if name.is_empty() {
        return Err("Type an item or ship name".into());
    }
    let ids: Ids = services
        .esi
        .post_json("/universe/ids/", &[&name])
        .await
        .map_err(|e| e.to_string())?;
    let hit = ids
        .inventory_types
        .into_iter()
        .next()
        .ok_or(format!("No item called \"{name}\". Use the exact name as shown in game."))?;
    Ok(crate::tracked::TrackedItem::new(hit.id, &hit.name))
}
