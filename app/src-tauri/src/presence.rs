//! Double-check the router's "online" list from this computer, because the
//! router keeps turned-off devices "online" for minutes.

use crate::app_state::AppState;
use router_core::Device;
use std::time::{Duration, Instant};

const CHECK_EVERY: Duration = Duration::from_secs(10);

/// Fill in `reachable` for each device, probing at most every `CHECK_EVERY`.
pub async fn check(state: &AppState, devices: &mut [Device]) {
    let this_ip = state.this_ip.lock().await.clone();
    let mut reach = state.reach.lock().await;
    if reach.1.is_none_or(|next| Instant::now() >= next) {
        reach.1 = Some(Instant::now() + CHECK_EVERY);
        let probes: Vec<_> = devices
            .iter()
            .filter(|d| d.online && !d.blocked && d.ip.is_some() && d.ip != this_ip)
            .map(|d| {
                let (mac, ip) = (d.mac.clone(), d.ip.clone().unwrap_or_default());
                tokio::spawn(async move { (mac, router_core::presence::is_reachable(&ip).await) })
            })
            .collect();
        reach.0.clear();
        for probe in probes {
            if let Ok((mac, ok)) = probe.await {
                reach.0.insert(mac, ok);
            }
        }
    }
    for d in devices.iter_mut() {
        d.reachable = if this_ip.is_some() && d.ip == this_ip {
            Some(true)
        } else if d.online {
            reach.0.get(&d.mac).copied()
        } else {
            None
        };
    }
}
