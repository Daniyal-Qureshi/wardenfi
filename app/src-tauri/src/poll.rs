//! The background loop: log in, poll the router, apply rules and meetings,
//! and push a snapshot to the UI. Also logging in and quitting cleanly.

use crate::app_state::{AppState, MeetingKey, SavedLogin};
use crate::{meeting, presence, store, tray};
use chrono::Local;
use router_core::rules::{Command, RuleAction};
use router_core::session::{Credentials, Session};
use router_core::RouterError;
use std::collections::VecDeque;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

const POLL_EVERY: Duration = Duration::from_secs(2);
/// Longest wait between attempts while the router is unreachable.
const MAX_BACKOFF: Duration = Duration::from_secs(60);
/// This many forced re-logins within `FIGHT_WINDOW` means someone else is
/// using the router's admin page (it allows one session at a time).
const FIGHT_RELOGINS: usize = 3;
const FIGHT_WINDOW: Duration = Duration::from_secs(120);
const FIGHT_PAUSE: Duration = Duration::from_secs(120);

pub async fn login(state: &AppState, login: SavedLogin, remember: bool) -> Result<(), RouterError> {
    let router = router_core::connect(login.brand, &login.url);
    let credentials = Credentials {
        username: login.username.clone(),
        password: login.password.clone(),
    };
    let session = Session::start(router, credentials).await?;
    *state.session.write().await = Some(session);
    *state.this_ip.lock().await = router_core::detect::local_ip_towards(&login.url);
    state.set_status("Connected").await;
    if remember {
        store::save_login(&login);
    }
    Ok(())
}

async fn emit_snapshot(app: &AppHandle, state: &AppState) {
    let snapshot = state.snapshot().await;
    tray::update_title(app, &snapshot);
    let _ = app.emit("snapshot", snapshot);
}

/// Log in with the Keychain login. Retries with growing waits while the router
/// is unreachable; gives up at once on a wrong password, so the router's
/// lock-out (3 failed logins) is never triggered.
async fn login_with_saved(app: &AppHandle, state: &AppState) {
    let Some(saved) = store::load_login() else {
        tray::show_main_window(app); // first run: show the login screen
        return;
    };
    let mut wait = POLL_EVERY;
    loop {
        if state.session.read().await.is_some() {
            return; // the user logged in by hand meanwhile
        }
        match login(state, saved.clone(), /* remember= */ false).await {
            Ok(()) => return,
            Err(RouterError::Auth) => {
                state
                    .set_status("The router rejected the saved password. Please log in again.")
                    .await;
                tray::show_main_window(app);
                return;
            }
            Err(e) => {
                state
                    .set_status(format!(
                        "Can't reach the router ({e}). Retrying in {}s…",
                        wait.as_secs()
                    ))
                    .await;
                emit_snapshot(app, state).await;
                tokio::time::sleep(wait).await;
                wait = (wait * 2).min(MAX_BACKOFF);
            }
        }
    }
}

enum Tick {
    /// Not logged in; nothing to do.
    Idle,
    Ok,
    /// The router could not be reached or answered strangely.
    Failed,
    /// The router no longer accepts the password.
    AuthRejected,
}

pub async fn run(app: AppHandle, state: AppState) {
    login_with_saved(&app, &state).await;

    let mut delay = POLL_EVERY;
    let mut relogin_times: VecDeque<Instant> = VecDeque::new();
    let mut last_relogins = 0u32;
    loop {
        match tick(&app, &state).await {
            Tick::Idle | Tick::Ok => delay = POLL_EVERY,
            Tick::Failed => {
                delay = (delay * 2).min(MAX_BACKOFF);
                let mut status = state.status.lock().await;
                status.push_str(&format!(" Retrying in {}s…", delay.as_secs()));
            }
            Tick::AuthRejected => {
                // Stop here instead of retrying: repeated wrong passwords lock the router.
                *state.session.write().await = None;
                state
                    .set_status("The router rejected the password. Please log in again.")
                    .await;
                tray::show_main_window(&app);
                delay = POLL_EVERY;
            }
        }

        // Someone else keeps taking the router's single admin session?
        let relogins = state
            .session
            .read()
            .await
            .as_ref()
            .map_or(0, |s| s.relogin_count());
        let now = Instant::now();
        for _ in 0..relogins.saturating_sub(last_relogins) {
            relogin_times.push_back(now);
        }
        last_relogins = relogins;
        relogin_times.retain(|t| now.duration_since(*t) < FIGHT_WINDOW);
        if relogin_times.len() >= FIGHT_RELOGINS {
            relogin_times.clear();
            state
                .set_status(concat!(
                    "Someone else is using the router's admin page. ",
                    "Pausing for 2 minutes so they aren't logged out."
                ))
                .await;
            emit_snapshot(&app, &state).await;
            tokio::time::sleep(FIGHT_PAUSE).await;
            continue;
        }

        emit_snapshot(&app, &state).await;
        tokio::time::sleep(delay).await;
    }
}

async fn tick(app: &AppHandle, state: &AppState) -> Tick {
    if state.quitting.load(Ordering::Relaxed) {
        return Tick::Idle;
    }
    let guard = state.session.read().await;
    let Some(session) = guard.as_ref() else {
        return Tick::Idle;
    };

    let devices = match session.devices().await {
        Ok(devices) => devices,
        Err(RouterError::Auth) => return Tick::AuthRejected,
        Err(e) => {
            state.set_status(format!("Router error: {e}.")).await;
            return Tick::Failed;
        }
    };

    // Rules must never block the computer this app runs on.
    if let Some(ip) = state.this_ip.lock().await.clone() {
        if let Some(me) = devices
            .iter()
            .find(|d| d.ip.as_deref() == Some(ip.as_str()))
        {
            state.engine.lock().await.whitelist.insert(me.mac.clone());
        }
    }

    let decisions = state.engine.lock().await.evaluate(&devices, Instant::now());
    for d in decisions {
        let (label, result) = match d.command {
            Command::Block => ("auto-block", session.set_blocked(&d.mac, true).await),
            Command::Unblock => ("auto-unblock", session.set_blocked(&d.mac, false).await),
            Command::Limit(k) => ("auto-limit", session.set_speed_limit(&d.mac, Some(k)).await),
            Command::Unlimit => ("auto-unlimit", session.set_speed_limit(&d.mac, None).await),
        };
        let reason = match &result {
            Ok(()) => d.reason.clone(),
            Err(e) => format!("{} (failed: {e})", d.reason),
        };
        state.push_log(&d.mac, label, &reason, result.is_ok()).await;
    }

    if meeting::step(state, session, &devices, Local::now()).await {
        // Pop up the panel so the user can allow anyone who should stay online.
        tray::show_panel_near_menu_bar(app);
        let _ = app.emit("meeting-blocked", ());
    }

    let mut devices = devices;
    presence::check(state, &mut devices).await;
    *state.devices.lock().await = devices;
    state.set_status("Connected").await;
    drop(guard);
    store::save_runtime(state).await;
    Tick::Ok
}

/// Lift every block and limit the app applied by itself (meetings and rules).
/// Ones the router refuses stay recorded, so the next launch tries again.
pub async fn release_app_blocks(state: &AppState) {
    let guard = state.session.read().await;
    let Some(session) = guard.as_ref() else {
        return;
    };

    let mut blocked = std::mem::take(&mut state.meeting.lock().await.run.blocked);
    let failed = meeting::unblock_all(state, session, &mut blocked, "app stopped").await;
    {
        let mut control = state.meeting.lock().await;
        control.run = Default::default();
        control.run.blocked = failed;
        if !control.run.blocked.is_empty() {
            control.run.key = Some(MeetingKey::Leftover); // lifted on the next poll
        }
        control.now_until = None;
    }

    let penalties = state.engine.lock().await.take_penalties();
    for (mac, action) in penalties {
        let r = match action {
            RuleAction::Block => session.set_blocked(&mac, false).await,
            RuleAction::Limit { .. } => session.set_speed_limit(&mac, None).await,
        };
        state
            .push_log(&mac, "auto-unblock", "app stopped", r.is_ok())
            .await;
        if r.is_err() {
            state
                .engine
                .lock()
                .await
                .restore_penalty(mac, action, Duration::ZERO, Instant::now());
        }
    }
    drop(guard);
    store::save_runtime(state).await;
}

/// Quit, lifting the app's own blocks first (giving up after a few seconds if
/// the router doesn't answer; they are then lifted on the next launch).
pub fn quit(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let state = app.state::<AppState>().inner().clone();
        state.quitting.store(true, Ordering::Relaxed);
        let _ = tokio::time::timeout(Duration::from_secs(6), release_app_blocks(&state)).await;
        app.exit(0);
    });
}

#[cfg(test)]
mod tests {
    use crate::testutil;
    use router_core::RouterError;
    use std::sync::atomic::Ordering;

    /// If the router logs us out and then rejects the password, the session
    /// reports `Auth` (which stops polling) instead of retrying forever and
    /// triggering the router's lock-out.
    #[tokio::test]
    async fn changed_password_reports_auth_once() {
        let (state, router) = testutil::logged_in().await;
        router.expire_session.store(true, Ordering::Relaxed);
        router.reject_password.store(true, Ordering::Relaxed);
        let guard = state.session.read().await;
        let session = guard.as_ref().unwrap();
        assert!(matches!(session.devices().await, Err(RouterError::Auth)));
        assert_eq!(session.relogin_count(), 1);
    }
}
