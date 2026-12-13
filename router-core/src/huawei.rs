//! Huawei ONT adapter (fiber modems such as the HG8546M with 2017 web firmware).
//!
//! How the admin panel works, mapped from its own pages:
//! - Login: POST `/asp/GetRandCount.asp` for a one-time token, then POST
//!   `/login.cgi` with `UserName`, base64 `PassWord` and `x.X_HW_Token`.
//!   The reply sets a `Cookie=sid=...` session cookie.
//! - Devices: POST `/html/bbsp/common/GetLanUserDevInfo.asp` returns JavaScript
//!   with one `new USERDevice(...)` per known device.
//! - Blocking: the MAC filter (Security → MAC Filter) in blacklist mode.
//!   `macfilter.asp` lists entries as `new stMacFilter(domain, mac)` and holds a
//!   CSRF token in `<input id="hwonttoken">`; `add.cgi` adds an entry and
//!   `del.cgi` removes one.
//! - Logout: POST `/logout.cgi`. The router allows one admin session at a
//!   time and otherwise keeps it reserved for about 5 minutes.
//!
//! This firmware does not report per-device speed or data totals, only
//! per-LAN-port counters, so those capabilities are off.

use crate::router::{Brand, Capabilities, Device, Link, Result, Router, RouterError};
use async_trait::async_trait;
use reqwest::header::{COOKIE, SET_COOKIE};
use std::collections::HashSet;
use std::sync::Mutex;
use std::time::Duration;

const DEVICES_PATH: &str = "/html/bbsp/common/GetLanUserDevInfo.asp";
const MAC_FILTER_PATH: &str = "/html/bbsp/macfilter/macfilter.asp";
const MAC_FILTER_ADD: &str = concat!(
    "/add.cgi?x=InternetGatewayDevice.X_HW_Security.MacFilter",
    "&RequestFile=html/bbsp/macfilter/macfilter.asp"
);
const MAC_FILTER_DEL: &str = "/del.cgi?RequestFile=html/bbsp/macfilter/macfilter.asp";
const LOGOUT_PATH: &str = "/logout.cgi?RequestFile=html/logout.html";

/// Adapter for Huawei ONT admin panels (see the module docs for the endpoints).
pub struct HuaweiRouter {
    base_url: String,
    client: reqwest::Client,
    /// The `Cookie=sid=...` value; `None` when logged out.
    cookie: Mutex<Option<String>>,
}

struct MacFilter {
    enabled: bool,
    blacklist: bool,
    /// (domain, lowercase MAC)
    entries: Vec<(String, String)>,
    token: String,
}

impl HuaweiRouter {
    /// An adapter for the admin panel at `base_url`, e.g. `http://192.168.100.1`.
    ///
    /// # Panics
    /// If the HTTP client can't be created, which only happens when the
    /// system's TLS library fails to load.
    pub fn new(base_url: &str) -> Self {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(8))
            .build()
            .expect("failed to build HTTP client");
        Self {
            base_url: base_url.trim_end_matches('/').to_string(),
            client,
            cookie: Mutex::new(None),
        }
    }

    fn url(&self, path: &str) -> String {
        format!("{}{}", self.base_url, path)
    }

    fn session_cookie(&self) -> Result<String> {
        self.cookie
            .lock()
            .expect("cookie lock poisoned")
            .clone()
            .ok_or(RouterError::SessionExpired)
    }

    fn mark_logged_out(&self) {
        *self.cookie.lock().expect("cookie lock poisoned") = None;
    }

    /// Fetch a page with the session cookie. A reply without `marker` means the
    /// router sent us back to the login page, i.e. the session expired.
    async fn fetch(&self, path: &str, post: bool, marker: &str) -> Result<String> {
        let cookie = self.session_cookie()?;
        let req = if post {
            self.client.post(self.url(path))
        } else {
            self.client.get(self.url(path))
        };
        let body = req.header(COOKIE, cookie).send().await?.text().await?;
        if !body.contains(marker) {
            self.mark_logged_out();
            return Err(RouterError::SessionExpired);
        }
        Ok(body)
    }

    async fn post_form(&self, path: &str, fields: &[(&str, &str)]) -> Result<()> {
        let cookie = self.session_cookie()?;
        let resp = self
            .client
            .post(self.url(path))
            .header(COOKIE, cookie)
            .form(fields)
            .send()
            .await?;
        if !resp.status().is_success() {
            return Err(RouterError::Refused(format!("HTTP {}", resp.status())));
        }
        Ok(())
    }

    async fn mac_filter(&self) -> Result<MacFilter> {
        let body = self.fetch(MAC_FILTER_PATH, false, "hwonttoken").await?;
        let token = between(&body, "id=\"hwonttoken\" value=\"", "\"")
            .ok_or_else(|| RouterError::Parse("MAC filter page has no token".into()))?
            .to_string();
        let entries = parse_js_calls(&body, "stMacFilter")
            .into_iter()
            .filter(|fields| fields.len() >= 2)
            .filter_map(|fields| Some((fields[0].clone(), normalize_mac(&fields[1])?)))
            .collect();
        Ok(MacFilter {
            enabled: between(&body, "var enableFilter = '", "'") == Some("1"),
            blacklist: between(&body, "var Mode = '", "'") == Some("0"),
            entries,
            token,
        })
    }
}

#[async_trait]
impl Router for HuaweiRouter {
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

    async fn login(&self, username: &str, password: &str) -> Result<()> {
        self.mark_logged_out();
        let token = self
            .client
            .post(self.url("/asp/GetRandCount.asp"))
            .send()
            .await?
            .text()
            .await?;
        let token = token.trim_start_matches('\u{feff}').trim().to_string();
        let pass_b64 = base64(password.as_bytes());

        let resp = self
            .client
            .post(self.url("/login.cgi"))
            .header(COOKIE, "Cookie=body:Language:english:id=-1")
            .form(&[
                ("UserName", username),
                ("PassWord", pass_b64.as_str()),
                ("x.X_HW_Token", token.as_str()),
            ])
            .send()
            .await?;
        let sid = resp
            .headers()
            .get_all(SET_COOKIE)
            .iter()
            .filter_map(|v| v.to_str().ok())
            .find(|v| v.contains("sid="))
            .map(|v| v.split(';').next().unwrap_or_default().to_string());
        let Some(sid) = sid else {
            return Err(RouterError::Auth);
        };
        *self.cookie.lock().expect("cookie lock poisoned") = Some(sid);

        // Confirm the session really works before calling it a success.
        match self.fetch(DEVICES_PATH, true, "USERDevice").await {
            Ok(_) => Ok(()),
            Err(RouterError::SessionExpired) => Err(RouterError::Auth),
            Err(e) => Err(e),
        }
    }

    async fn logout(&self) -> Result<()> {
        let Ok(cookie) = self.session_cookie() else {
            return Ok(()); // Not logged in.
        };
        self.mark_logged_out();
        self.client
            .post(self.url(LOGOUT_PATH))
            .header(COOKIE, cookie)
            .send()
            .await?;
        Ok(())
    }

    async fn devices(&self) -> Result<Vec<Device>> {
        let body = self.fetch(DEVICES_PATH, true, "USERDevice").await?;
        let filter = self.mac_filter().await?;
        let blocked: HashSet<&str> = filter.entries.iter().map(|(_, m)| m.as_str()).collect();

        let mut seen = HashSet::new();
        let mut out = Vec::new();
        // Fields: Domain, IpAddr, MacAddr, Port, IpType, DevType, DevStatus,
        //         PortType, Time, HostName, ...
        for fields in parse_js_calls(&body, "USERDevice") {
            if fields.len() < 10 {
                continue;
            }
            let mac = fields[2].to_lowercase();
            if !seen.insert(mac.clone()) {
                continue;
            }
            let name = [&fields[9], &fields[5]]
                .into_iter()
                .find(|s| !s.is_empty())
                .cloned()
                .unwrap_or_else(|| mac.clone());
            out.push(Device {
                ip: (!fields[1].is_empty() && fields[1] != "--").then(|| fields[1].clone()),
                name,
                link: link_for(&fields[3], &fields[7]),
                online: fields[6].eq_ignore_ascii_case("online"),
                reachable: None,
                down_bytes_per_sec: 0,
                up_bytes_per_sec: 0,
                down_total_bytes: 0,
                up_total_bytes: 0,
                blocked: blocked.contains(mac.as_str()),
                speed_limit_kbps: None,
                mac,
            });
        }
        // Blocked MACs the router no longer lists, so they can still be unblocked.
        for (_, mac) in &filter.entries {
            if seen.insert(mac.clone()) {
                out.push(Device {
                    mac: mac.clone(),
                    ip: None,
                    name: "Blocked device".into(),
                    link: Link::Unknown,
                    online: false,
                    reachable: None,
                    down_bytes_per_sec: 0,
                    up_bytes_per_sec: 0,
                    down_total_bytes: 0,
                    up_total_bytes: 0,
                    blocked: true,
                    speed_limit_kbps: None,
                });
            }
        }
        Ok(out)
    }

    async fn set_blocked(&self, mac: &str, blocked: bool) -> Result<()> {
        let mac = normalize_mac(mac).ok_or_else(|| RouterError::UnknownDevice(mac.into()))?;
        let filter = self.mac_filter().await?;
        if !filter.enabled || !filter.blacklist {
            return Err(RouterError::Refused(
                "turn on the router's MAC filter in blacklist mode first (Security → MAC Filter)"
                    .into(),
            ));
        }
        let existing = filter.entries.iter().find(|(_, m)| *m == mac);
        match (blocked, existing) {
            (true, Some(_)) | (false, None) => return Ok(()),
            (true, None) => {
                self.post_form(
                    MAC_FILTER_ADD,
                    &[
                        ("x.SourceMACAddress", &mac),
                        ("x.X_HW_Token", &filter.token),
                    ],
                )
                .await?
            }
            (false, Some((domain, _))) => {
                self.post_form(
                    MAC_FILTER_DEL,
                    &[(domain.as_str(), ""), ("x.X_HW_Token", &filter.token)],
                )
                .await?
            }
        }
        // Check the router actually applied it.
        let now_blocked = self
            .mac_filter()
            .await?
            .entries
            .iter()
            .any(|(_, m)| *m == mac);
        if now_blocked != blocked {
            return Err(RouterError::Refused(
                "the router did not apply the change".into(),
            ));
        }
        Ok(())
    }
}

fn link_for(port: &str, port_type: &str) -> Link {
    if port_type.eq_ignore_ascii_case("ETH") {
        return Link::Ethernet;
    }
    match port
        .strip_prefix("SSID")
        .and_then(|n| n.parse::<u32>().ok())
    {
        Some(n) if n >= 4 => Link::Wifi5,
        Some(_) => Link::Wifi24,
        None => Link::Unknown,
    }
}

fn normalize_mac(mac: &str) -> Option<String> {
    let m = mac.trim().to_lowercase().replace('-', ":");
    let ok = m.len() == 17
        && m.split(':').count() == 6
        && m.split(':')
            .all(|p| p.len() == 2 && p.chars().all(|c| c.is_ascii_hexdigit()));
    ok.then_some(m)
}

fn between<'a>(s: &'a str, start: &str, end: &str) -> Option<&'a str> {
    let i = s.find(start)? + start.len();
    let j = s[i..].find(end)?;
    Some(&s[i..i + j])
}

/// Extract the string arguments of every `new <name>(...)` call in the
/// router's JavaScript, decoding `\xNN` escapes.
fn parse_js_calls(body: &str, name: &str) -> Vec<Vec<String>> {
    let needle = format!("new {name}(");
    let bytes = body.as_bytes();
    let mut calls = Vec::new();
    let mut pos = 0;
    while let Some(off) = body[pos..].find(&needle) {
        let mut i = pos + off + needle.len();
        let mut args = Vec::new();
        while i < bytes.len() && bytes[i] != b')' {
            if bytes[i] == b'"' || bytes[i] == b'\'' {
                let quote = bytes[i];
                i += 1;
                let mut val = Vec::new();
                while i < bytes.len() && bytes[i] != quote {
                    if bytes[i] == b'\\' && i + 1 < bytes.len() {
                        if bytes[i + 1] == b'x' && i + 3 < bytes.len() {
                            if let Ok(b) = u8::from_str_radix(&body[i + 2..i + 4], 16) {
                                val.push(b);
                                i += 4;
                                continue;
                            }
                        }
                        val.push(bytes[i + 1]);
                        i += 2;
                        continue;
                    }
                    val.push(bytes[i]);
                    i += 1;
                }
                args.push(String::from_utf8_lossy(&val).into_owned());
            }
            i += 1;
        }
        calls.push(args);
        pos = i.min(body.len());
    }
    calls
}

fn base64(input: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in input.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = (b[0] as u32) << 16 | (b[1] as u32) << 8 | b[2] as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            T[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            T[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_user_devices() {
        // A sanitised reply from GetLanUserDevInfo.asp.
        let js = concat!(
            r#"var x = new Array(new USERDevice("#,
            r#""InternetGatewayDevice.LANDevice.1.X_HW_UserDev.6","#,
            r#""192\x2e168\x2e100\x2e10","aa\x3abb\x3acc\x3a00\x3a00\x3a01","LAN4","DHCP","","#,
            r#""Online","ETH","0\x3a26","iPhone","1","1","0"),null);"#
        );
        let calls = parse_js_calls(js, "USERDevice");
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0][1], "192.168.100.10");
        assert_eq!(calls[0][2], "aa:bb:cc:00:00:01");
        assert_eq!(calls[0][9], "iPhone");
    }

    #[test]
    fn parses_mac_filter_and_ignores_constructor_definition() {
        // A sanitised excerpt of macfilter.asp: the constructor, then one entry.
        let js = concat!(
            r#"function stMacFilter(domain,MACAddress) { } "#,
            r#"var MacFilter = new Array(new stMacFilter("#,
            r#""InternetGatewayDevice.X_HW_Security.MacFilter.1","#,
            r#""aa\x3abb\x3acc\x3a00\x3a00\x3a02"),null);"#
        );
        let calls = parse_js_calls(js, "stMacFilter");
        assert_eq!(
            calls,
            vec![vec![
                "InternetGatewayDevice.X_HW_Security.MacFilter.1".to_string(),
                "aa:bb:cc:00:00:02".to_string()
            ]]
        );
    }

    #[test]
    fn helpers() {
        assert_eq!(base64(b"password"), "cGFzc3dvcmQ=");
        assert_eq!(base64(b"ab"), "YWI=");
        assert_eq!(
            normalize_mac("AA-BB-CC-00-00-01").as_deref(),
            Some("aa:bb:cc:00:00:01")
        );
        assert_eq!(normalize_mac("nope"), None);
        assert_eq!(link_for("SSID0", "WIFI"), Link::Wifi24);
        assert_eq!(link_for("LAN4", "ETH"), Link::Ethernet);
    }
}
