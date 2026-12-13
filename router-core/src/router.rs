//! The [`Router`] trait every adapter implements, and the types it uses.

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Router brands with an adapter. Add a variant here and in [`crate::connect`]
/// for each new brand.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[non_exhaustive]
pub enum Brand {
    /// Huawei fiber modems (ONTs) such as the HG8546M.
    Huawei,
}

/// How a device is connected to the router.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[non_exhaustive]
pub enum Link {
    /// 2.4 GHz WiFi.
    Wifi24,
    /// 5 GHz WiFi.
    Wifi5,
    /// A cable in one of the router's LAN ports.
    Ethernet,
    /// The router doesn't say.
    Unknown,
}

/// One device connected to the router. Rates are bytes per second.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Device {
    /// Lowercase, colon-separated, e.g. `aa:bb:cc:dd:ee:ff`. Identifies the device.
    pub mac: String,
    /// IPv4 address, if the router knows one.
    pub ip: Option<String>,
    /// Host name the router reports, or the MAC when there is none.
    pub name: String,
    /// WiFi band or cable.
    pub link: Link,
    /// What the router reports. Routers can lag minutes behind reality.
    pub online: bool,
    /// Whether the device answered a direct check from this computer;
    /// `None` when not checked. Filled in by the app, not by adapters.
    #[serde(default)]
    pub reachable: Option<bool>,
    /// Current download speed; 0 unless [`Capabilities::live_speed`].
    pub down_bytes_per_sec: u64,
    /// Current upload speed; 0 unless [`Capabilities::live_speed`].
    pub up_bytes_per_sec: u64,
    /// Data downloaded so far; 0 unless [`Capabilities::totals`].
    pub down_total_bytes: u64,
    /// Data uploaded so far; 0 unless [`Capabilities::totals`].
    pub up_total_bytes: u64,
    /// On the router's block list.
    pub blocked: bool,
    /// Speed cap in kilobits per second, if one is set.
    pub speed_limit_kbps: Option<u32>,
}

/// What an adapter can do. The UI hides features a router does not support.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Capabilities {
    /// Reports each device's current speed.
    pub live_speed: bool,
    /// Reports each device's data totals.
    pub totals: bool,
    /// Can block and unblock devices.
    pub block: bool,
    /// Can cap a device's speed.
    pub speed_limit: bool,
}

/// Everything that can go wrong talking to a router.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum RouterError {
    /// Wrong username or password, or the router locked the account.
    #[error("wrong username or password")]
    Auth,
    /// The router ended our session; [`crate::session::Session`] logs in again.
    #[error("session expired")]
    SessionExpired,
    /// The router can't do this (see [`Capabilities`]).
    #[error("not supported by this router: {0}")]
    Unsupported(&'static str),
    /// No device with this MAC address.
    #[error("unknown device {0}")]
    UnknownDevice(String),
    /// The router rejected or ignored a change.
    #[error("router refused: {0}")]
    Refused(String),
    /// The router could not be reached.
    #[error("network error: {0}")]
    Http(#[from] reqwest::Error),
    /// The router answered with something the adapter doesn't understand.
    #[error("unexpected response from router: {0}")]
    Parse(String),
}

/// Result type of every router operation.
pub type Result<T> = std::result::Result<T, RouterError>;

/// A router admin panel. All methods take `&self`; adapters keep their own
/// session state (cookies, tokens) behind interior mutability.
#[async_trait]
pub trait Router: Send + Sync {
    /// Which brand this adapter is for.
    fn brand(&self) -> Brand;

    /// What this router supports. Must be accurate: the UI hides the rest.
    fn capabilities(&self) -> Capabilities;

    /// Log in to the admin panel. Called again automatically when the session expires.
    async fn login(&self, username: &str, password: &str) -> Result<()>;

    /// Connected devices with live usage. Must return
    /// [`RouterError::SessionExpired`] when the router logged us out.
    async fn devices(&self) -> Result<Vec<Device>>;

    /// Block (`true`) or unblock (`false`) a device. Should check that the
    /// router applied the change and return [`RouterError::Refused`] if not.
    async fn set_blocked(&self, mac: &str, blocked: bool) -> Result<()>;

    /// End the admin session, so the router's admin page (which often allows
    /// only one session at a time) is free straight away instead of after the
    /// router's timeout. Logging out when not logged in is not an error.
    async fn logout(&self) -> Result<()> {
        Ok(())
    }

    /// Cap a device's speed, or remove the cap with `None`.
    async fn set_speed_limit(&self, _mac: &str, _kbps: Option<u32>) -> Result<()> {
        Err(RouterError::Unsupported("speed limit"))
    }
}

/// Format a byte rate for humans, in bits per second like routers and ISPs do.
pub fn human_rate(bytes_per_sec: u64) -> String {
    let bits = bytes_per_sec as f64 * 8.0;
    if bits >= 1e6 {
        format!("{:.1} Mbps", bits / 1e6)
    } else if bits >= 1e3 {
        format!("{:.0} kbps", bits / 1e3)
    } else {
        format!("{bits:.0} bps")
    }
}

/// Format a byte count for humans, e.g. `1.25 GB`.
pub fn human_bytes(bytes: u64) -> String {
    let b = bytes as f64;
    if b >= 1e9 {
        format!("{:.2} GB", b / 1e9)
    } else if b >= 1e6 {
        format!("{:.1} MB", b / 1e6)
    } else if b >= 1e3 {
        format!("{:.0} KB", b / 1e3)
    } else {
        format!("{bytes} B")
    }
}
