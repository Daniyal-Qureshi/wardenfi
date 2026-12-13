//! Check from this computer whether a device is really on the network.
//!
//! Routers often keep listing a device as online for minutes after it is
//! turned off. A TCP connection attempt answers faster: a reply of any kind,
//! even "connection refused", proves the device is there; silence or
//! "host is down" means it is gone (or asleep and ignoring the network).

use std::time::Duration;
use tokio::net::TcpStream;
use tokio::time::timeout;

/// Ports tried in parallel: iPhone/iPad sync service, Windows file sharing, web.
const PROBE_PORTS: [u16; 3] = [62078, 445, 80];
const PROBE_TIMEOUT: Duration = Duration::from_millis(1500);

async fn answers_on(ip: &str, port: u16) -> bool {
    match timeout(PROBE_TIMEOUT, TcpStream::connect((ip, port))).await {
        Ok(Ok(_)) => true,
        Ok(Err(e)) => e.kind() == std::io::ErrorKind::ConnectionRefused,
        Err(_) => false, // timed out
    }
}

/// True if the device at `ip` answers on any probe port.
pub async fn is_reachable(ip: &str) -> bool {
    let (a, b, c) = tokio::join!(
        answers_on(ip, PROBE_PORTS[0]),
        answers_on(ip, PROBE_PORTS[1]),
        answers_on(ip, PROBE_PORTS[2]),
    );
    a || b || c
}
