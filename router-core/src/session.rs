//! Keeps the app logged in: when the router reports an expired session, log in
//! again with the saved credentials and retry the call once.

use crate::router::{Device, Result, Router, RouterError};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

/// Router admin credentials. Deliberately not `Debug`, so the password never
/// ends up in logs.
#[derive(Clone, Serialize, Deserialize)]
pub struct Credentials {
    /// Admin username.
    pub username: String,
    /// Admin password.
    pub password: String,
}

/// A logged-in router that logs in again by itself when the router ends the
/// session, retrying the call once.
pub struct Session {
    router: Arc<dyn Router>,
    credentials: Credentials,
    relogins: AtomicU32,
}

impl Session {
    /// Log in and return the session.
    ///
    /// # Errors
    /// [`RouterError::Auth`] for a wrong password; network errors as they come.
    pub async fn start(router: Arc<dyn Router>, credentials: Credentials) -> Result<Self> {
        router
            .login(&credentials.username, &credentials.password)
            .await?;
        Ok(Self {
            router,
            credentials,
            relogins: AtomicU32::new(0),
        })
    }

    /// The adapter, e.g. to ask for its [`crate::Capabilities`].
    pub fn router(&self) -> &Arc<dyn Router> {
        &self.router
    }

    /// How many times the session had to log in again. A fast-rising count
    /// means someone else keeps taking over the router's single admin session.
    pub fn relogin_count(&self) -> u32 {
        self.relogins.load(Ordering::Relaxed)
    }

    async fn relogin(&self) -> Result<()> {
        self.relogins.fetch_add(1, Ordering::Relaxed);
        self.router
            .login(&self.credentials.username, &self.credentials.password)
            .await
    }

    /// See [`Router::logout`].
    pub async fn logout(&self) -> Result<()> {
        self.router.logout().await
    }

    /// See [`Router::devices`].
    pub async fn devices(&self) -> Result<Vec<Device>> {
        match self.router.devices().await {
            Err(RouterError::SessionExpired) => {
                self.relogin().await?;
                self.router.devices().await
            }
            other => other,
        }
    }

    /// See [`Router::set_blocked`].
    pub async fn set_blocked(&self, mac: &str, blocked: bool) -> Result<()> {
        match self.router.set_blocked(mac, blocked).await {
            Err(RouterError::SessionExpired) => {
                self.relogin().await?;
                self.router.set_blocked(mac, blocked).await
            }
            other => other,
        }
    }

    /// See [`Router::set_speed_limit`].
    pub async fn set_speed_limit(&self, mac: &str, kbps: Option<u32>) -> Result<()> {
        match self.router.set_speed_limit(mac, kbps).await {
            Err(RouterError::SessionExpired) => {
                self.relogin().await?;
                self.router.set_speed_limit(mac, kbps).await
            }
            other => other,
        }
    }
}
