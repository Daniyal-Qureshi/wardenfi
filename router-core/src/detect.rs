//! Guess the router brand from its admin page.

use crate::router::Brand;
use std::time::Duration;

/// Fetch the admin page at `base_url` and look for brand markers.
/// Returns `None` when the brand is not recognised or the router is unreachable.
pub async fn detect(base_url: &str) -> Option<Brand> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(4))
        .build()
        .ok()?;
    let resp = client.get(base_url).send().await.ok()?;
    let server = resp
        .headers()
        .get("server")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_lowercase();
    let body = resp.text().await.unwrap_or_default().to_lowercase();

    // Huawei ONT firmware has no brand name on the login page, but uses these.
    let huawei_markers = ["x_hw_token", "frameaspdes", "getrandcount.asp"];
    if server.contains("huawei")
        || body.contains("huawei")
        || huawei_markers.iter().any(|m| body.contains(m))
    {
        return Some(Brand::Huawei);
    }
    None
}

/// This computer's IP address on the router's network, so the app can avoid
/// blocking the machine it runs on.
pub fn local_ip_towards(base_url: &str) -> Option<String> {
    let host = base_url.split("://").last()?.split(['/', ':']).next()?;
    let socket = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect((host, 80)).ok()?;
    Some(socket.local_addr().ok()?.ip().to_string())
}
