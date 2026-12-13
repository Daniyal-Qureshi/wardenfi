//! Shared app state, the snapshot sent to the UI, and the activity log.

use chrono::{DateTime, Local};
use router_core::schedule::Meeting;
use router_core::session::Session;
use router_core::{Brand, Capabilities, Device};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::ops::Deref;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, OnceLock};
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::{Mutex, RwLock};

const MAX_LOG: usize = 500;

pub struct Inner {
    pub session: RwLock<Option<Session>>,
    /// Trusted devices (★): meetings never block them.
    pub trusted: Mutex<HashSet<String>>,
    pub devices: Mutex<Vec<Device>>,
    pub log: Mutex<Vec<LogEntry>>,
    pub status: Mutex<String>,
    /// This computer's IP on the router's network; never blocked.
    pub this_ip: Mutex<Option<String>>,
    pub meetings: Mutex<Vec<Meeting>>,
    pub meeting: Mutex<MeetingControl>,
    /// Last direct-check result per MAC, and when the next check is due.
    pub reach: Mutex<(HashMap<String, bool>, Option<Instant>)>,
    pub paths: OnceLock<Paths>,
    /// Last runtime state written to disk, to skip identical writes.
    pub last_runtime: Mutex<String>,
    /// Set while quitting, so the poll loop stops blocking devices.
    pub quitting: AtomicBool,
}

pub struct Paths {
    /// Trusted devices and meeting schedules.
    pub settings: PathBuf,
    /// Blocks the app applied itself, so they can be lifted after a crash.
    pub runtime: PathBuf,
}

/// Shared by the Tauri commands and the background poll task, hence the `Arc`.
#[derive(Clone)]
pub struct AppState(Arc<Inner>);

impl Deref for AppState {
    type Target = Inner;
    fn deref(&self) -> &Inner {
        &self.0
    }
}

impl AppState {
    pub fn new() -> Self {
        Self(Arc::new(Inner {
            session: RwLock::new(None),
            trusted: Mutex::new(HashSet::new()),
            devices: Mutex::new(Vec::new()),
            log: Mutex::new(Vec::new()),
            status: Mutex::new("Not logged in".into()),
            this_ip: Mutex::new(None),
            meetings: Mutex::new(Vec::new()),
            meeting: Mutex::new(MeetingControl::default()),
            reach: Mutex::new((HashMap::new(), None)),
            paths: OnceLock::new(),
            last_runtime: Mutex::new(String::new()),
            quitting: AtomicBool::new(false),
        }))
    }
}

/// Which meeting a [`MeetingRun`] belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "id", rename_all = "snake_case")]
pub enum MeetingKey {
    /// A schedule from the Meetings list, by its id.
    Scheduled(u32),
    /// Started with "Start meeting now".
    AdHoc,
    /// Blocks the router refused to lift when the app quit; retried on the next poll.
    Leftover,
}

/// What a running meeting has done so far.
#[derive(Default)]
pub struct MeetingRun {
    pub key: Option<MeetingKey>,
    pub name: String,
    pub until: String,
    /// Devices this meeting blocked; unblocked again when it ends.
    pub blocked: Vec<String>,
    /// Devices the user allowed during this meeting.
    pub allowed: HashSet<String>,
}

#[derive(Default)]
pub struct MeetingControl {
    pub run: MeetingRun,
    /// End time of a meeting started with "Start meeting now".
    pub now_until: Option<DateTime<Local>>,
    /// A scheduled meeting ended early; ignored until its time window passes.
    pub suppressed: Option<u32>,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct SavedLogin {
    pub brand: Brand,
    pub url: String,
    pub username: String,
    pub password: String,
}

#[derive(Serialize, Clone)]
pub struct LogEntry {
    /// Unix time in seconds.
    pub at: u64,
    pub mac: String,
    pub action: String,
    pub reason: String,
    pub ok: bool,
}

#[derive(Serialize, Clone)]
pub struct MeetingStatus {
    pub name: String,
    pub until: String,
    pub blocked: Vec<String>,
    pub allowed: Vec<String>,
}

#[derive(Serialize, Clone)]
pub struct Snapshot {
    pub connected: bool,
    pub status: String,
    pub brand: Option<Brand>,
    pub capabilities: Option<Capabilities>,
    pub devices: Vec<Device>,
    pub this_ip: Option<String>,
    pub meeting: Option<MeetingStatus>,
}

pub fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

impl Default for AppState {
    fn default() -> Self {
        Self::new()
    }
}

impl AppState {
    /// Add a line to the activity log shown in the full window.
    pub async fn push_log(&self, mac: &str, action: &str, reason: &str, ok: bool) {
        let mut log = self.log.lock().await;
        log.push(LogEntry {
            at: now_unix(),
            mac: mac.into(),
            action: action.into(),
            reason: reason.into(),
            ok,
        });
        let overflow = log.len().saturating_sub(MAX_LOG);
        log.drain(..overflow);
    }

    /// Set the status line shown in the panel and window.
    pub async fn set_status(&self, status: impl Into<String>) {
        *self.status.lock().await = status.into();
    }

    /// Everything the UI needs to draw itself.
    pub async fn snapshot(&self) -> Snapshot {
        let session = self.session.read().await;
        let meeting = {
            let control = self.meeting.lock().await;
            control.run.key.as_ref().map(|_| MeetingStatus {
                name: control.run.name.clone(),
                until: control.run.until.clone(),
                blocked: control.run.blocked.clone(),
                allowed: control.run.allowed.iter().cloned().collect(),
            })
        };
        Snapshot {
            connected: session.is_some(),
            status: self.status.lock().await.clone(),
            brand: session.as_ref().map(|s| s.router().brand()),
            capabilities: session.as_ref().map(|s| s.router().capabilities()),
            devices: self.devices.lock().await.clone(),
            this_ip: self.this_ip.lock().await.clone(),
            meeting,
        }
    }
}
