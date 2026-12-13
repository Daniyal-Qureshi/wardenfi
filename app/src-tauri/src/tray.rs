//! The menu-bar icon, its drop-down panel and the full window.

use crate::app_state::Snapshot;
use crate::poll;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::image::Image;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, Window};
use tauri_plugin_positioner::{Position, WindowExt};

const TRAY_ID: &str = "main";

/// Where the panel opens, next to the icon: below it in the macOS menu bar,
/// above it in the Windows taskbar.
#[cfg(target_os = "windows")]
const PANEL_AT_ICON: Position = Position::TrayCenter;
#[cfg(not(target_os = "windows"))]
const PANEL_AT_ICON: Position = Position::TrayBottomCenter;

/// Where the panel opens when nobody clicked the icon: the corner the icon is in.
#[cfg(target_os = "windows")]
const PANEL_AT_CORNER: Position = Position::BottomRight;
#[cfg(not(target_os = "windows"))]
const PANEL_AT_CORNER: Position = Position::TopRight;

/// When the panel last hid itself after losing focus, in ms. Clicking the
/// menu-bar icon first blurs the panel; without this the same click would
/// immediately reopen it.
static PANEL_HIDDEN_AT: AtomicU64 = AtomicU64::new(0);

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub fn show_main_window(app: &AppHandle) {
    if let Some(panel) = app.get_webview_window("panel") {
        let _ = panel.hide();
    }
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

fn toggle_panel(app: &AppHandle) {
    let Some(panel) = app.get_webview_window("panel") else {
        return;
    };
    if panel.is_visible().unwrap_or(false) {
        let _ = panel.hide();
    } else if now_ms().saturating_sub(PANEL_HIDDEN_AT.load(Ordering::Relaxed)) > 300 {
        let _ = panel.move_window(PANEL_AT_ICON);
        let _ = panel.show();
        let _ = panel.set_focus();
    }
}

/// Show the panel without a click on the icon, e.g. when a meeting blocks someone.
pub fn show_panel_near_menu_bar(app: &AppHandle) {
    if let Some(panel) = app.get_webview_window("panel") {
        // Works even before the icon has been clicked once.
        let _ = panel.move_window(PANEL_AT_CORNER);
        let _ = panel.show();
        let _ = panel.set_focus();
    }
}

/// The panel closes when you click anywhere else.
pub fn panel_lost_focus(window: &Window) {
    PANEL_HIDDEN_AT.store(now_ms(), Ordering::Relaxed);
    let _ = window.hide();
}

/// The icon: a black template glyph macOS recolours for light and dark menu
/// bars, and the full-colour app icon elsewhere, where a black glyph could
/// vanish on a dark taskbar.
fn tray_icon() -> tauri::Result<Image<'static>> {
    if cfg!(target_os = "macos") {
        Image::from_bytes(include_bytes!("../icons/tray.png"))
    } else {
        Image::from_bytes(include_bytes!("../icons/32x32.png"))
    }
}

pub fn build(app: &tauri::App) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "Open WardenFi", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit WardenFi", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &quit])?;
    let builder = TrayIconBuilder::with_id(TRAY_ID);
    let builder = if cfg!(target_os = "macos") {
        builder.icon_templated(tray_icon()?)
    } else {
        builder.icon(tray_icon()?)
    };
    builder
        .tooltip("WardenFi")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "open" => show_main_window(app),
            "quit" => poll::quit(app),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            tauri_plugin_positioner::on_tray_event(tray.app_handle(), &event);
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                toggle_panel(tray.app_handle());
            }
        })
        .build(app)?;
    Ok(())
}

/// Text next to the icon (macOS, Linux): devices really online, or "!" when
/// not connected. Windows can't show text there, so the tooltip says it too.
pub fn update_title(app: &AppHandle, snapshot: &Snapshot) {
    let (title, tooltip) = if snapshot.connected {
        let online = snapshot
            .devices
            .iter()
            .filter(|d| d.online && d.reachable != Some(false) && !d.blocked)
            .count();
        (
            online.to_string(),
            format!("WardenFi: {online} devices online"),
        )
    } else {
        (
            "!".to_string(),
            "WardenFi: not connected to the router".to_string(),
        )
    };
    if let Some(tray) = app.tray_by_id(TRAY_ID) {
        let _ = tray.set_title(Some(title));
        let _ = tray.set_tooltip(Some(tooltip));
    }
}
