//! What the app keeps between launches:
//! - the router login, in the system Keychain;
//! - settings (rules, trusted devices, meetings), in `settings.json`;
//! - blocks the app applied itself, in `runtime.json`, so a crash or force-quit
//!   never leaves a device blocked forever.

use crate::app_state::{self, AppState, MeetingKey, MeetingRun, Paths, SavedLogin};
use chrono::{DateTime, Local};
use router_core::rules::{Rule, RuleAction};
use router_core::schedule::Meeting;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::time::{Duration, Instant};

const KEYCHAIN_SERVICE: &str = "wardenfi";
const KEYCHAIN_ACCOUNT: &str = "router-login";

// ---------- keychain ----------

fn keychain() -> Option<keyring::Entry> {
    keyring::Entry::new(KEYCHAIN_SERVICE, KEYCHAIN_ACCOUNT).ok()
}

pub fn save_login(login: &SavedLogin) {
    if let (Some(entry), Ok(json)) = (keychain(), serde_json::to_string(login)) {
        let _ = entry.set_password(&json);
    }
}

pub fn load_login() -> Option<SavedLogin> {
    let saved = keychain()?.get_password().ok()?;
    let login = serde_json::from_str(&saved).ok();
    if login.is_none() {
        forget_login(); // e.g. an old login for a router type that no longer exists
    }
    login
}

pub fn forget_login() {
    if let Some(entry) = keychain() {
        let _ = entry.delete_credential();
    }
}

// ---------- files ----------

/// Format version of `settings.json` and `runtime.json`. Bump it when a change
/// would make older app versions misread the files, and migrate in `load_all`.
const FORMAT_VERSION: u32 = 1;

#[derive(Serialize, Deserialize, Default)]
struct Settings {
    /// Missing in files written before versioning; treated as version 1.
    #[serde(default)]
    version: u32,
    rules: Option<Vec<Rule>>,
    #[serde(default)]
    whitelist: Vec<String>,
    #[serde(default)]
    meetings: Vec<Meeting>,
}

#[derive(Serialize, Deserialize, Default)]
struct Runtime {
    #[serde(default)]
    version: u32,
    run: Option<SavedRun>,
    /// Unix end time of a "Start meeting now" meeting.
    now_until: Option<i64>,
    suppressed: Option<u32>,
    #[serde(default)]
    penalties: Vec<SavedPenalty>,
}

#[derive(Serialize, Deserialize)]
struct SavedRun {
    key: MeetingKey,
    name: String,
    until: String,
    blocked: Vec<String>,
    allowed: Vec<String>,
}

#[derive(Serialize, Deserialize)]
struct SavedPenalty {
    mac: String,
    action: RuleAction,
    /// Unix time the block or limit ends.
    until: u64,
}

/// Write via a temporary file so a crash mid-write can't corrupt the file.
fn write_atomic(path: &Path, contents: &str) {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let tmp = path.with_extension("json.tmp");
    if std::fs::write(&tmp, contents).is_ok() {
        let _ = std::fs::rename(&tmp, path);
    }
}

fn read_json<T: for<'de> Deserialize<'de> + Default>(path: &Path) -> T {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub async fn save_settings(state: &AppState) {
    let Some(paths) = state.paths.get() else {
        return;
    };
    let settings = {
        let engine = state.engine.lock().await;
        Settings {
            version: FORMAT_VERSION,
            rules: Some(engine.rules.clone()),
            whitelist: engine.whitelist.iter().cloned().collect(),
            meetings: state.meetings.lock().await.clone(),
        }
    };
    if let Ok(json) = serde_json::to_string_pretty(&settings) {
        write_atomic(&paths.settings, &json);
    }
}

/// Save the blocks the app is responsible for. Cheap to call often: it only
/// writes when something changed.
pub async fn save_runtime(state: &AppState) {
    let Some(paths) = state.paths.get() else {
        return;
    };
    let now = Instant::now();
    let unix = app_state::now_unix();
    let penalties = state
        .engine
        .lock()
        .await
        .penalties(now)
        .into_iter()
        .map(|(mac, action, left)| SavedPenalty {
            mac,
            action,
            until: unix + left.as_secs(),
        })
        .collect();
    let runtime = {
        let control = state.meeting.lock().await;
        Runtime {
            version: FORMAT_VERSION,
            run: control.run.key.map(|key| SavedRun {
                key,
                name: control.run.name.clone(),
                until: control.run.until.clone(),
                blocked: control.run.blocked.clone(),
                allowed: control.run.allowed.iter().cloned().collect(),
            }),
            now_until: control.now_until.map(|t| t.timestamp()),
            suppressed: control.suppressed,
            penalties,
        }
    };
    let Ok(json) = serde_json::to_string_pretty(&runtime) else {
        return;
    };
    let mut last = state.last_runtime.lock().await;
    if *last != json {
        write_atomic(&paths.runtime, &json);
        *last = json;
    }
}

/// Load everything at startup, before the UI or the poll loop can touch the
/// state, so the locks are always free here.
pub fn load_all(state: &AppState, paths: Paths) {
    let settings: Settings = read_json(&paths.settings);
    let runtime: Runtime = read_json(&paths.runtime);
    if settings.version > FORMAT_VERSION || runtime.version > FORMAT_VERSION {
        // Written by a newer WardenFi. Leave the files alone (paths stay
        // unset, so nothing is saved) rather than overwrite them with less.
        if let Ok(mut status) = state.status.try_lock() {
            *status = "Settings were saved by a newer version of WardenFi; please update.".into();
        }
        return;
    }
    let now = Instant::now();
    let unix = app_state::now_unix();

    if let Ok(mut engine) = state.engine.try_lock() {
        if let Some(rules) = settings.rules {
            engine.rules = rules;
        }
        engine.whitelist.extend(settings.whitelist);
        // Expired penalties come back with no time left and are lifted on the
        // first poll after login.
        for p in runtime.penalties {
            let left = Duration::from_secs(p.until.saturating_sub(unix));
            engine.restore_penalty(p.mac, p.action, left, now);
        }
    }
    if let Ok(mut meetings) = state.meetings.try_lock() {
        *meetings = settings.meetings;
    }
    if let Ok(mut control) = state.meeting.try_lock() {
        // A meeting that is over by now is ended (and its blocks lifted) on the
        // first poll, because its key no longer matches the current meeting.
        if let Some(run) = runtime.run {
            control.run = MeetingRun {
                key: Some(run.key),
                name: run.name,
                until: run.until,
                blocked: run.blocked,
                allowed: run.allowed.into_iter().collect(),
            };
        }
        control.now_until = runtime
            .now_until
            .and_then(|t| DateTime::from_timestamp(t, 0))
            .map(|t| t.with_timezone(&Local));
        control.suppressed = runtime.suppressed;
    }
    let _ = state.paths.set(paths);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::meeting;
    use crate::testutil::{self, PHONE};
    use chrono::Duration as ChronoDuration;

    fn temp_paths(name: &str) -> Paths {
        let dir = std::env::temp_dir().join(format!("wardenfi-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        Paths {
            settings: dir.join("settings.json"),
            runtime: dir.join("runtime.json"),
        }
    }

    fn copy(paths: &Paths) -> Paths {
        Paths {
            settings: paths.settings.clone(),
            runtime: paths.runtime.clone(),
        }
    }

    /// The app crashes mid-meeting; after the meeting is over, the next launch
    /// unblocks everyone the meeting blocked.
    #[tokio::test]
    async fn blocks_left_by_a_crash_are_lifted_on_next_launch() {
        let paths = temp_paths("crash");
        let (state, router) = testutil::logged_in().await;
        load_all(&state, copy(&paths));
        let start = Local::now();
        state.meeting.lock().await.now_until = Some(start + ChronoDuration::minutes(30));
        {
            let guard = state.session.read().await;
            let session = guard.as_ref().unwrap();
            meeting::step(&state, session, &session.devices().await.unwrap(), start).await;
        }
        save_runtime(&state).await;
        assert!(router.is_blocked(PHONE));
        drop(state); // "crash": nothing is released

        // Relaunch: a fresh state loads runtime.json and talks to the same router.
        let fresh = testutil::logged_in_to(router.clone()).await;
        load_all(&fresh, copy(&paths));
        assert_eq!(fresh.meeting.lock().await.run.blocked.len(), 2);
        let guard = fresh.session.read().await;
        let session = guard.as_ref().unwrap();
        meeting::step(
            &fresh,
            session,
            &session.devices().await.unwrap(),
            start + ChronoDuration::minutes(31),
        )
        .await;
        assert!(!router.is_blocked(PHONE));
    }

    #[tokio::test]
    async fn settings_round_trip() {
        let paths = temp_paths("settings");
        let (state, _) = testutil::logged_in().await;
        load_all(&state, copy(&paths));
        state.engine.lock().await.whitelist.insert(PHONE.into());
        save_settings(&state).await;

        let (fresh, _) = testutil::logged_in().await;
        load_all(&fresh, copy(&paths));
        assert!(fresh.engine.lock().await.whitelist.contains(PHONE));
    }

    #[tokio::test]
    async fn files_from_a_newer_version_are_left_alone() {
        let paths = temp_paths("newer");
        std::fs::create_dir_all(paths.settings.parent().unwrap()).unwrap();
        let newer = r#"{"version": 99, "whitelist": ["aa:bb:cc:dd:ee:ff"]}"#;
        std::fs::write(&paths.settings, newer).unwrap();

        let (state, _) = testutil::logged_in().await;
        load_all(&state, copy(&paths));
        assert!(state.engine.lock().await.whitelist.is_empty());
        save_settings(&state).await; // must not overwrite
        assert_eq!(std::fs::read_to_string(&paths.settings).unwrap(), newer);
    }
}
