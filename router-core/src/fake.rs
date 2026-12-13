//! An in-memory router for tests. Only compiled with the `fake` feature (or in
//! this crate's own tests), so it never ships in the app.

use crate::router::{Brand, Capabilities, Device, Link, Result, Router, RouterError};
use async_trait::async_trait;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

/// A router that keeps its devices in memory and never touches the network.
#[derive(Default)]
pub struct FakeRouter {
    devices: Mutex<Vec<Device>>,
    /// When set, logins fail with [`RouterError::Auth`].
    pub reject_password: AtomicBool,
    /// When set, the next `devices` call reports an expired session once.
    pub expire_session: AtomicBool,
    /// Set by `login`, cleared by `logout`.
    pub logged_in: AtomicBool,
}

impl FakeRouter {
    /// A fake router with these devices connected.
    pub fn with_devices(devices: Vec<Device>) -> Self {
        Self {
            devices: Mutex::new(devices),
            ..Self::default()
        }
    }

    /// Whether the device with this MAC is on the block list.
    pub fn is_blocked(&self, mac: &str) -> bool {
        self.devices
            .lock()
            .expect("device lock poisoned")
            .iter()
            .any(|d| d.mac == mac && d.blocked)
    }
}

/// A connected device with the given MAC and IP, for building test fixtures.
pub fn device(mac: &str, ip: &str) -> Device {
    Device {
        mac: mac.into(),
        ip: Some(ip.into()),
        name: mac.into(),
        link: Link::Wifi24,
        online: true,
        reachable: None,
        down_bytes_per_sec: 0,
        up_bytes_per_sec: 0,
        down_total_bytes: 0,
        up_total_bytes: 0,
        blocked: false,
        speed_limit_kbps: None,
    }
}

#[async_trait]
impl Router for FakeRouter {
    fn brand(&self) -> Brand {
        Brand::Huawei
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities {
            live_speed: false,
            totals: false,
            block: true,
            speed_limit: false,
        }
    }

    async fn login(&self, _username: &str, _password: &str) -> Result<()> {
        if self.reject_password.load(Ordering::Relaxed) {
            return Err(RouterError::Auth);
        }
        self.logged_in.store(true, Ordering::Relaxed);
        Ok(())
    }

    async fn logout(&self) -> Result<()> {
        self.logged_in.store(false, Ordering::Relaxed);
        Ok(())
    }

    async fn devices(&self) -> Result<Vec<Device>> {
        if self.expire_session.swap(false, Ordering::Relaxed) {
            return Err(RouterError::SessionExpired);
        }
        Ok(self.devices.lock().expect("device lock poisoned").clone())
    }

    async fn set_blocked(&self, mac: &str, blocked: bool) -> Result<()> {
        let mut devices = self.devices.lock().expect("device lock poisoned");
        let d = devices
            .iter_mut()
            .find(|d| d.mac == mac)
            .ok_or_else(|| RouterError::UnknownDevice(mac.into()))?;
        d.blocked = blocked;
        Ok(())
    }
}
