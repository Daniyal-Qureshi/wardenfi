#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! WardenFi: a menu-bar app that logs in to your router, shows who is
//! connected, and blocks devices by hand, by usage rules or during meetings.

mod app_state;
mod commands;
mod meeting;
mod poll;
mod presence;
mod store;
#[cfg(test)]
mod testutil;
mod tray;

use app_state::{AppState, Paths};
use tauri::{Manager, WindowEvent};

fn main() {
    let state = AppState::new();

    tauri::Builder::default()
        .plugin(tauri_plugin_positioner::init())
        .manage(state.clone())
        .setup(move |app| {
            // Menu-bar only: no Dock icon, no app menu.
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);
            tray::build(app)?;
            if let Ok(dir) = app.path().app_data_dir() {
                store::load_all(
                    &state,
                    Paths {
                        settings: dir.join("settings.json"),
                        runtime: dir.join("runtime.json"),
                    },
                );
            }
            tauri::async_runtime::spawn(poll::run(app.handle().clone(), state));
            Ok(())
        })
        .on_window_event(|window, event| match event {
            // Closing the full window just hides it; the app keeps running in the menu bar.
            WindowEvent::CloseRequested { api, .. } if window.label() == "main" => {
                api.prevent_close();
                let _ = window.hide();
            }
            WindowEvent::Focused(false) if window.label() == "panel" => {
                tray::panel_lost_focus(window)
            }
            _ => {}
        })
        .invoke_handler(tauri::generate_handler![
            commands::detect_router,
            commands::login,
            commands::logout,
            commands::get_snapshot,
            commands::set_blocked,
            commands::set_speed_limit,
            commands::get_rules,
            commands::save_rules,
            commands::get_whitelist,
            commands::set_whitelisted,
            commands::get_log,
            commands::open_main_window,
            commands::quit_app,
            commands::get_meetings,
            commands::save_meetings,
            commands::start_meeting_now,
            commands::end_meeting_now,
            commands::meeting_allow,
        ])
        .run(tauri::generate_context!())
        .expect("error while running WardenFi");
}
