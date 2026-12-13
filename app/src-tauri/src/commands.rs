//! Commands the UI calls through `invoke`.

use crate::app_state::{AppState, LogEntry, MeetingKey, SavedLogin, Snapshot};
use crate::{poll, store, tray};
use chrono::Local;
use router_core::rules::Rule;
use router_core::schedule::Meeting;
use router_core::Brand;
use tauri::{AppHandle, State};

type CmdResult<T = ()> = Result<T, String>;

#[tauri::command]
pub async fn detect_router(url: String) -> Option<Brand> {
    router_core::detect::detect(&url).await
}

#[tauri::command]
pub async fn login(
    state: State<'_, AppState>,
    brand: Brand,
    url: String,
    username: String,
    password: String,
    remember: bool,
) -> CmdResult {
    poll::login(
        &state,
        SavedLogin {
            brand,
            url,
            username,
            password,
        },
        remember,
    )
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn logout(state: State<'_, AppState>) -> CmdResult {
    // Lift the app's own blocks while we can still talk to the router.
    poll::release_app_blocks(&state).await;
    *state.session.write().await = None;
    state.devices.lock().await.clear();
    state.set_status("Not logged in").await;
    store::forget_login();
    Ok(())
}

#[tauri::command]
pub async fn get_snapshot(state: State<'_, AppState>) -> CmdResult<Snapshot> {
    Ok(state.snapshot().await)
}

async fn is_this_computer(state: &AppState, mac: &str) -> bool {
    let Some(ip) = state.this_ip.lock().await.clone() else {
        return false;
    };
    state
        .devices
        .lock()
        .await
        .iter()
        .any(|d| d.mac == mac && d.ip.as_deref() == Some(ip.as_str()))
}

#[tauri::command]
pub async fn set_blocked(state: State<'_, AppState>, mac: String, blocked: bool) -> CmdResult {
    if blocked && is_this_computer(&state, &mac).await {
        return Err(
            "That's this computer. Blocking it would cut the app off from the router.".into(),
        );
    }
    let result = {
        let guard = state.session.read().await;
        let session = guard.as_ref().ok_or("Not logged in")?;
        session
            .set_blocked(&mac, blocked)
            .await
            .map_err(|e| e.to_string())
    };
    if result.is_ok() {
        state.engine.lock().await.clear(&mac);
        // A manual choice wins over a running meeting: unblocked stays allowed,
        // blocked stays blocked after the meeting ends.
        let mut control = state.meeting.lock().await;
        control.run.blocked.retain(|m| m != &mac);
        if !blocked && control.run.key.is_some() {
            control.run.allowed.insert(mac.clone());
        }
    }
    state
        .push_log(
            &mac,
            if blocked { "block" } else { "unblock" },
            "manual",
            result.is_ok(),
        )
        .await;
    store::save_runtime(&state).await;
    result
}

#[tauri::command]
pub async fn set_speed_limit(
    state: State<'_, AppState>,
    mac: String,
    kbps: Option<u32>,
) -> CmdResult {
    let result = {
        let guard = state.session.read().await;
        let session = guard.as_ref().ok_or("Not logged in")?;
        session
            .set_speed_limit(&mac, kbps)
            .await
            .map_err(|e| e.to_string())
    };
    if result.is_ok() {
        state.engine.lock().await.clear(&mac);
    }
    let action = match kbps {
        Some(k) => format!("limit {k} kbps"),
        None => "remove limit".into(),
    };
    state
        .push_log(&mac, &action, "manual", result.is_ok())
        .await;
    store::save_runtime(&state).await;
    result
}

#[tauri::command]
pub async fn get_rules(state: State<'_, AppState>) -> CmdResult<Vec<Rule>> {
    Ok(state.engine.lock().await.rules.clone())
}

#[tauri::command]
pub async fn save_rules(state: State<'_, AppState>, rules: Vec<Rule>) -> CmdResult {
    state.engine.lock().await.rules = rules;
    store::save_settings(&state).await;
    Ok(())
}

#[tauri::command]
pub async fn get_whitelist(state: State<'_, AppState>) -> CmdResult<Vec<String>> {
    Ok(state
        .engine
        .lock()
        .await
        .whitelist
        .iter()
        .cloned()
        .collect())
}

#[tauri::command]
pub async fn set_whitelisted(state: State<'_, AppState>, mac: String, on: bool) -> CmdResult {
    {
        let mut engine = state.engine.lock().await;
        if on {
            engine.whitelist.insert(mac);
        } else {
            engine.whitelist.remove(&mac);
        }
    }
    store::save_settings(&state).await;
    Ok(())
}

#[tauri::command]
pub async fn get_meetings(state: State<'_, AppState>) -> CmdResult<Vec<Meeting>> {
    Ok(state.meetings.lock().await.clone())
}

#[tauri::command]
pub async fn save_meetings(state: State<'_, AppState>, meetings: Vec<Meeting>) -> CmdResult {
    *state.meetings.lock().await = meetings;
    store::save_settings(&state).await;
    Ok(())
}

/// Start a meeting now that blocks everyone except trusted devices.
#[tauri::command]
pub async fn start_meeting_now(state: State<'_, AppState>, minutes: u32) -> CmdResult {
    let minutes = minutes.clamp(5, 24 * 60) as i64;
    state.meeting.lock().await.now_until = Some(Local::now() + chrono::Duration::minutes(minutes));
    store::save_runtime(&state).await;
    Ok(())
}

/// End the running meeting early; its blocks are lifted on the next poll.
#[tauri::command]
pub async fn end_meeting_now(state: State<'_, AppState>) -> CmdResult {
    {
        let mut control = state.meeting.lock().await;
        if control.now_until.take().is_none() {
            if let Some(MeetingKey::Scheduled(id)) = control.run.key {
                control.suppressed = Some(id);
            }
        }
    }
    store::save_runtime(&state).await;
    Ok(())
}

/// Let a device back online for the rest of the running meeting.
#[tauri::command]
pub async fn meeting_allow(state: State<'_, AppState>, mac: String) -> CmdResult {
    let result = {
        let guard = state.session.read().await;
        let session = guard.as_ref().ok_or("Not logged in")?;
        session
            .set_blocked(&mac, false)
            .await
            .map_err(|e| e.to_string())
    };
    if result.is_ok() {
        let mut control = state.meeting.lock().await;
        control.run.blocked.retain(|m| m != &mac);
        control.run.allowed.insert(mac.clone());
    }
    state
        .push_log(
            &mac,
            "meeting allow",
            "allowed during meeting",
            result.is_ok(),
        )
        .await;
    store::save_runtime(&state).await;
    result
}

#[tauri::command]
pub fn open_main_window(app: AppHandle) {
    tray::show_main_window(&app);
}

#[tauri::command]
pub fn quit_app(app: AppHandle) {
    poll::quit(&app);
}

#[tauri::command]
pub async fn get_log(state: State<'_, AppState>) -> CmdResult<Vec<LogEntry>> {
    Ok(state.log.lock().await.clone())
}
