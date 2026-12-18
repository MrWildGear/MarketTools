mod alerts;
mod analysis;
mod assets;
mod commands;
mod contracts;
mod esi;
mod eve_window;
mod file_watcher;
mod firesale;
mod market_parser;
mod market_source;
mod pip;
mod poller;
mod pricing;
mod profile;
mod relocate;
mod sales;
mod settings;
mod shiplist;
mod shipping;
mod slots;
mod tracked;
mod standings;
mod watch;

use crate::profile::Profile;
use crate::settings::AppSettings;
use std::path::PathBuf;
use std::sync::Arc;
use tauri::Manager;
use tokio::sync::RwLock;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        // Must be first: a second launch focuses this window instead of
        // starting another poller (which would double every alert).
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            show_main_window(app);
        }))
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_notification::init())
        .setup(|app| {
            // Get default log directory
            let app_data_dir = app
                .path()
                .app_data_dir()
                .expect("Failed to get app data directory");
            let log_dir = AppSettings::load(&app_data_dir)
                .ok()
                .and_then(|s| s.log_dir)
                .map(PathBuf::from)
                .unwrap_or_else(get_default_log_dir);
            let watcher_restart = Arc::new(tokio::sync::Notify::new());
            let log_dir_arc = Arc::new(RwLock::new(log_dir.clone()));

            // Initialize current profile state with default profile
            let profiles_dir = app
                .path()
                .app_data_dir()
                .expect("Failed to get app data directory");
            let default_profile = Profile::default("Default".to_string());
            let current_profile_arc = Arc::new(RwLock::new(default_profile));

            // Load the selected profile from settings if available
            if let Ok(settings) = AppSettings::load(&profiles_dir) {
                if let Ok(profile) = Profile::load(&profiles_dir, &settings.selected_profile) {
                    *current_profile_arc.blocking_write() = profile;
                }
            }

            // ESI client and static-data cache
            std::fs::create_dir_all(&profiles_dir).ok();
            let services = Arc::new(market_source::MarketServices {
                esi: esi::EsiClient::new().expect("Failed to build HTTP client"),
                universe: esi::universe::Universe::load(&profiles_dir),
                auth: esi::auth::Auth::load(&profiles_dir, reqwest::Client::new()),
            });
            // Order and contract alerts
            // Show the last session's orders until the first live check.
            let saved = poller::load_saved_watch_list(&profiles_dir);
            let watch_list: poller::WatchList =
                std::sync::Arc::new(tokio::sync::RwLock::new(saved.orders.clone()));
            app.manage(watch_list.clone());
            let saved_at: poller::WatchListSavedAt = std::sync::Arc::new(
                std::sync::atomic::AtomicU64::new(if saved.orders.is_empty() { 0 } else { saved.saved_at }),
            );
            app.manage(saved_at.clone());
            let slot_list: poller::SlotList = Default::default();
            app.manage(slot_list.clone());
            let poller = poller::Poller::new(
                app.handle().clone(),
                services.clone(),
                profiles_dir.clone(),
                watch_list,
                slot_list,
                &saved,
                saved_at,
            );
            tauri::async_runtime::spawn(poller.run());
            app.manage(services);
            let last_export: commands::SharedExport = Default::default();
            app.manage(last_export.clone());
            let ship_list_cache: commands::ShipListCache = Default::default();
            app.manage(ship_list_cache);

            // Initialize file watcher
            let app_handle = app.handle().clone();
            let log_dir_for_watcher = log_dir_arc.clone();
            let profile_for_watcher = current_profile_arc.clone();
            let restart_for_watcher = watcher_restart.clone();
            tauri::async_runtime::spawn(async move {
                file_watcher::watch_market_logs(
                    app_handle,
                    log_dir_for_watcher,
                    profile_for_watcher,
                    restart_for_watcher,
                    last_export,
                )
                .await;
            });
            app.manage(watcher_restart);

            app.manage(log_dir_arc);
            app.manage(current_profile_arc);

            // Initialize profiles directory
            let profiles_dir = app
                .path()
                .app_data_dir()
                .expect("Failed to get app data directory");
            std::fs::create_dir_all(&profiles_dir.join("profiles"))
                .expect("Failed to create profiles directory");

            // Restore window state
            if let Some(window) = app.get_webview_window("main") {
                restore_window_state(&window, &profiles_dir);
            }

            // Set up window event listener to save window state on close
            setup_tray(app)?;

            // Closing the window hides it to the tray so alerts keep running.
            let app_handle = app.handle().clone();
            if let Some(window) = app.get_webview_window("main") {
                let app_handle_clone = app_handle.clone();
                window.on_window_event(move |event| {
                    if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                        if let Some(win) = app_handle_clone.get_webview_window("main") {
                            save_window_state(&win, &app_handle_clone);
                            api.prevent_close();
                            let _ = win.hide();
                            notify_hidden_once(&app_handle_clone);
                        }
                    }
                });
            }

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::list_profiles,
            commands::load_profile,
            commands::save_profile,
            commands::delete_profile,
            commands::select_log_path,
            commands::load_settings,
            commands::save_settings,
            commands::load_shipping_routes,
            commands::save_shipping_routes,
            commands::location_name,
            commands::list_characters,
            commands::esi_login,
            commands::esi_logout,
            commands::load_alert_settings,
            commands::save_alert_settings,
            commands::load_alert_log,
            commands::test_alert,
            commands::get_watch_list,
            commands::get_order_slots,
            commands::watch_list_saved_at,
            commands::load_tracked_items,
            commands::save_tracked_items,
            commands::find_type_by_name,
            commands::open_market_in_game,
            commands::load_trade_skills,
            commands::toggle_price_popup,
            commands::analyze_export,
            commands::build_ship_list,
            commands::load_ship_list_settings,
            commands::save_ship_list_settings,
            commands::location_info,
            commands::known_locations,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

fn show_main_window(app: &tauri::AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.show();
        let _ = win.unminimize();
        let _ = win.set_focus();
    }
}

/// Tray icon: left click shows the window; menu has Show and Quit.
fn setup_tray(app: &tauri::App) -> tauri::Result<()> {
    use tauri::menu::{Menu, MenuItem};
    use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};

    let show = MenuItem::with_id(app, "show", "Show Market Toolbox", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show, &quit])?;

    let mut builder = TrayIconBuilder::with_id("main")
        .tooltip("Market Toolbox")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "show" => show_main_window(app),
            "quit" => {
                if let Some(win) = app.get_webview_window("main") {
                    save_window_state(&win, app);
                }
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main_window(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    Ok(())
}

/// The first time the window is hidden, say where the app went.
fn notify_hidden_once(app: &tauri::AppHandle) {
    use std::sync::atomic::{AtomicBool, Ordering};
    use tauri_plugin_notification::NotificationExt;
    static SHOWN: AtomicBool = AtomicBool::new(false);
    if !SHOWN.swap(true, Ordering::Relaxed) {
        let _ = app
            .notification()
            .builder()
            .title("Market Toolbox is still running")
            .body("Alerts keep working. Use the tray icon to reopen or quit.")
            .show();
    }
}

fn restore_window_state(window: &tauri::WebviewWindow, app_data_dir: &PathBuf) {
    if let Ok(settings) = AppSettings::load(app_data_dir) {
        if let (Some(x), Some(y)) = (settings.window_x, settings.window_y) {
            let pos = tauri::PhysicalPosition::new(x, y);
            let _ = window.set_position(pos);
        }
        if let (Some(width), Some(height)) = (settings.window_width, settings.window_height) {
            let size = tauri::PhysicalSize::new(width, height);
            let _ = window.set_size(size);
        }
    }
}

fn save_window_state(window: &tauri::WebviewWindow, app: &tauri::AppHandle) {
    if let Ok(app_data_dir) = app.path().app_data_dir() {
        let mut settings =
            AppSettings::load(&app_data_dir).unwrap_or_else(|_| AppSettings::default());

        if let Ok(pos) = window.outer_position() {
            settings.window_x = Some(pos.x);
            settings.window_y = Some(pos.y);
        }

        if let Ok(size) = window.outer_size() {
            settings.window_width = Some(size.width);
            settings.window_height = Some(size.height);
        }

        let _ = settings.save(&app_data_dir);
    }
}

fn get_default_log_dir() -> PathBuf {
    #[cfg(windows)]
    {
        let mut path = PathBuf::from(std::env::var("USERPROFILE").unwrap_or_default());
        path.push("Documents");
        path.push("EVE");
        path.push("logs");
        path.push("marketlogs");
        path
    }

    #[cfg(unix)]
    {
        let mut path = PathBuf::from(std::env::var("HOME").unwrap_or_default());
        path.push(".local");
        path.push("share");
        path.push("EVE");
        path.push("logs");
        path.push("marketlogs");
        path
    }
}
