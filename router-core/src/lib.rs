//! Core logic for WardenFi: router adapters, session keep-alive and usage rules.
//!
//! Every router brand is an adapter implementing [`Router`]. The app and CLI only
//! talk to the trait, so adding a brand never touches the UI or the rules engine.

pub mod detect;
#[cfg(any(test, feature = "fake"))]
pub mod fake;
pub mod huawei;
pub mod presence;
pub mod router;
pub mod rules;
pub mod schedule;
pub mod session;

pub use router::*;

use std::sync::Arc;

/// Build the adapter for `brand`, pointed at the router's admin URL.
pub fn connect(brand: Brand, base_url: &str) -> Arc<dyn Router> {
    match brand {
        Brand::Huawei => Arc::new(huawei::HuaweiRouter::new(base_url)),
    }
}
