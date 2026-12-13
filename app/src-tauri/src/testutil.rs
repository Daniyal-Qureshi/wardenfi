//! Helpers for the app's tests: a logged-in state backed by a fake router.

use crate::app_state::AppState;
use router_core::fake::{self, FakeRouter};
use router_core::session::{Credentials, Session};
use std::sync::Arc;

pub const PHONE: &str = "aa:aa:aa:aa:aa:01";
pub const TV: &str = "aa:aa:aa:aa:aa:02";

/// A fresh state logged in to a fake router with a phone and a TV online.
pub async fn logged_in() -> (AppState, Arc<FakeRouter>) {
    let router = Arc::new(FakeRouter::with_devices(vec![
        fake::device(PHONE, "192.168.100.10"),
        fake::device(TV, "192.168.100.20"),
    ]));
    (logged_in_to(router.clone()).await, router)
}

/// A fresh state logged in to an existing fake router (e.g. after a "restart").
pub async fn logged_in_to(router: Arc<FakeRouter>) -> AppState {
    let state = AppState::new();
    let credentials = Credentials {
        username: "admin".into(),
        password: "test".into(),
    };
    let session = Session::start(router, credentials)
        .await
        .expect("fake login");
    *state.session.write().await = Some(session);
    state
}
