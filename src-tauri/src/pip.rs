//! Small always-on-top "price popup" window that shows the latest export's
//! suggested price over the game. The main window feeds it through events;
//! this module only opens, closes and remembers where it was dragged.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use tauri::{AppHandle, Manager, PhysicalPosition, WebviewUrl, WebviewWindowBuilder, WindowEvent};

pub const LABEL: &str = "pip";

#[derive(Debug, Default, Serialize, Deserialize)]
struct PipPosition {
    x: i32,
    y: i32,
}

fn position_file(app: &AppHandle) -> Option<PathBuf> {
    app.path()
        .app_data_dir()
        .ok()
        .map(|d| d.join("pip_window.json"))
}

fn load_position(app: &AppHandle) -> Option<PipPosition> {
    let text = std::fs::read_to_string(position_file(app)?).ok()?;
    serde_json::from_str(&text).ok()
}

fn save_position(app: &AppHandle, x: i32, y: i32) {
    if let Some(path) = position_file(app) {
        if let Ok(text) = serde_json::to_string(&PipPosition { x, y }) {
            let _ = std::fs::write(path, text);
        }
    }
}

/// Open the popup, or close it if it is already open. Returns whether it is open now.
pub fn toggle(app: &AppHandle) -> tauri::Result<bool> {
    if let Some(win) = app.get_webview_window(LABEL) {
        win.close()?;
        return Ok(false);
    }

    let win = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("index.html".into()))
        .title("MarketTools price")
        .inner_size(300.0, 150.0)
        .min_inner_size(220.0, 120.0)
        .decorations(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .resizable(true)
        .visible(false)
        .build()?;

    if let Some(pos) = load_position(app) {
        let _ = win.set_position(PhysicalPosition::new(pos.x, pos.y));
    }
    let _ = win.show();

    let handle = app.clone();
    win.on_window_event(move |event| {
        if let WindowEvent::Moved(p) = event {
            save_position(&handle, p.x, p.y);
        }
    });
    Ok(true)
}
