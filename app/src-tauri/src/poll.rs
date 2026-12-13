//! The background loop: log in, poll the router, run meetings,
//! and push a snapshot to the UI. Also logging in and quitting cleanly.

use crate::app_state::{AppState, MeetingKey, SavedLogin};
use crate::{meeting, presence, store, tray};
use chrono::Local;
use router_core::session::{Credentials, Session};
use router_core::{Device, RouterError};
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

    trust_this_computer(state, &devices).await;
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

/// Remember the computer the app runs on as trusted (★). Meetings already skip
/// it by IP address, but its MAC address stays the same if the IP can't be
/// worked out later, for example behind a VPN.
async fn trust_this_computer(state: &AppState, devices: &[Device]) {
    let Some(ip) = state.this_ip.lock().await.clone() else {
        return;
    };
    let Some(me) = devices
        .iter()
        .find(|d| d.ip.as_deref() == Some(ip.as_str()))
    else {
        return;
    };
    let newly_trusted = state.trusted.lock().await.insert(me.mac.clone());
    if newly_trusted {
        store::save_settings(state).await;
    }
}

/// Lift every block the app applied by itself (meetings).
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

    drop(guard);
    store::save_runtime(state).await;
}

/// Let go of the router: lift the app's own blocks, then log out so the
/// router's single admin session is free for someone else right away.
pub async fn disconnect(state: &AppState) {
    release_app_blocks(state).await;
    // Take the session out first, so the poll loop can't log back in.
    let session = state.session.write().await.take();
    if let Some(session) = session {
        let _ = session.logout().await;
    }
}

/// Quit, letting go of the router first (giving up after a few seconds if it
/// doesn't answer; blocks left behind are then lifted on the next launch).
pub fn quit(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let state = app.state::<AppState>().inner().clone();
        state.quitting.store(true, Ordering::Relaxed);
        let _ = tokio::time::timeout(Duration::from_secs(6), disconnect(&state)).await;
        app.exit(0);
    });
}

#[cfg(test)]
mod tests {
    use super::{disconnect, trust_this_computer};
    use crate::testutil::{self, PHONE};
    use router_core::RouterError;
    use std::sync::atomic::Ordering;

    /// Quitting or logging out frees the router's admin session at once.
    #[tokio::test]
    async fn disconnecting_logs_out_of_the_router() {
        let (state, router) = testutil::logged_in().await;
        assert!(router.logged_in.load(Ordering::Relaxed));
        disconnect(&state).await;
        assert!(!router.logged_in.load(Ordering::Relaxed));
        assert!(
            state.session.read().await.is_none(),
            "poll loop can't log back in"
        );
    }

    #[tokio::test]
    async fn the_computer_running_the_app_is_trusted_automatically() {
        let (state, _) = testutil::logged_in().await;
        *state.this_ip.lock().await = Some("192.168.100.10".into()); // the phone's IP
        let devices = {
            let guard = state.session.read().await;
            guard
                .as_ref()
                .expect("session")
                .devices()
                .await
                .expect("devices")
        };
        trust_this_computer(&state, &devices).await;
        assert!(state.trusted.lock().await.contains(PHONE));
        assert_eq!(state.trusted.lock().await.len(), 1);
    }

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
