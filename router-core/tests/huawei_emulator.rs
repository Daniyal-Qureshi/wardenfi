//! End-to-end tests of the Huawei adapter against an emulated HG8546M admin
//! panel, served over real HTTP on localhost.
//!
//! The emulator copies what the real router was seen doing: a one-time login
//! token, a `Cookie=sid=...` session cookie, the login page (with status 200)
//! instead of data once the session is gone, `\xNN`-escaped JavaScript, and a
//! MAC filter page guarded by a CSRF token.

use axum::extract::{Form, Query, State};
use axum::http::{header, HeaderMap};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use router_core::huawei::HuaweiRouter;
use router_core::session::{Credentials, Session};
use router_core::{Link, Router, RouterError};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

const USERNAME: &str = "admin";
const PASSWORD: &str = "secret";
/// base64("secret"), how the router expects the password.
const PASSWORD_BASE64: &str = "c2VjcmV0";
const FILTER_DOMAIN: &str = "InternetGatewayDevice.X_HW_Security.MacFilter";
const LOGIN_PAGE: &str = "<html><body><form id=\"loginform\"></form></body></html>";

/// One row of the router's device list.
struct LanDevice {
    ip: &'static str,
    mac: &'static str,
    port: &'static str,
    port_type: &'static str,
    status: &'static str,
    host_name: &'static str,
}

/// State of the emulated admin panel.
struct Panel {
    login_token: u32,
    session_id: Option<String>,
    sessions_started: u32,
    csrf_token: u32,
    filter_enabled: bool,
    blacklist_mode: bool,
    ignore_changes: bool,
    devices: Vec<LanDevice>,
    /// (entry number, MAC as the router stores it)
    filter: Vec<(u32, String)>,
    next_entry: u32,
}

impl Panel {
    fn new() -> Self {
        Self {
            login_token: 1000,
            session_id: None,
            sessions_started: 0,
            csrf_token: 5000,
            filter_enabled: true,
            blacklist_mode: true,
            ignore_changes: false,
            devices: vec![
                LanDevice {
                    ip: "192.168.100.10",
                    mac: "aa:bb:cc:00:00:01",
                    port: "SSID1",
                    port_type: "WIFI",
                    status: "Online",
                    host_name: "phone",
                },
                LanDevice {
                    ip: "192.168.100.20",
                    mac: "AA:BB:CC:00:00:02",
                    port: "LAN4",
                    port_type: "ETH",
                    status: "Online",
                    host_name: "laptop",
                },
                LanDevice {
                    ip: "--",
                    mac: "aa:bb:cc:00:00:03",
                    port: "SSID5",
                    port_type: "WIFI",
                    status: "Offline",
                    host_name: "",
                },
            ],
            // Blocked earlier from the router's own page; not in the device list.
            filter: vec![(1, "aa:bb:cc:00:00:09".to_string())],
            next_entry: 2,
        }
    }

    fn logged_in(&self, headers: &HeaderMap) -> bool {
        let sent = headers.get(header::COOKIE).and_then(|v| v.to_str().ok());
        match (&self.session_id, sent) {
            (Some(id), Some(sent)) => sent == format!("Cookie=sid={id}"),
            _ => false,
        }
    }

    fn filter_has(&self, mac: &str) -> bool {
        self.filter.iter().any(|(_, m)| m == mac)
    }
}

type Shared = Arc<Mutex<Panel>>;

/// The router escapes `.` and `:` in its JavaScript strings.
fn js_escape(s: &str) -> String {
    s.replace('.', "\\x2e").replace(':', "\\x3a")
}

async fn rand_count(State(panel): State<Shared>) -> String {
    let mut panel = panel.lock().expect("panel lock");
    panel.login_token += 1;
    format!("\u{feff}{}", panel.login_token)
}

async fn login(
    State(panel): State<Shared>,
    headers: HeaderMap,
    Form(form): Form<HashMap<String, String>>,
) -> Response {
    let mut panel = panel.lock().expect("panel lock");
    let language_cookie = headers
        .get(header::COOKIE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.contains("Language:english"));
    let field = |name: &str| form.get(name).map(String::as_str);
    let accepted = language_cookie
        && field("UserName") == Some(USERNAME)
        && field("PassWord") == Some(PASSWORD_BASE64)
        && field("x.X_HW_Token") == Some(panel.login_token.to_string().as_str());
    if !accepted {
        return LOGIN_PAGE.into_response();
    }
    panel.sessions_started += 1;
    let id = format!("session{}", panel.sessions_started);
    panel.session_id = Some(id.clone());
    (
        [(header::SET_COOKIE, format!("Cookie=sid={id};path=/"))],
        "<script>window.location='/index.asp';</script>",
    )
        .into_response()
}

async fn logout(State(panel): State<Shared>, headers: HeaderMap) -> &'static str {
    let mut panel = panel.lock().expect("panel lock");
    if panel.logged_in(&headers) {
        panel.session_id = None;
    }
    LOGIN_PAGE
}

async fn lan_devices(State(panel): State<Shared>, headers: HeaderMap) -> String {
    let panel = panel.lock().expect("panel lock");
    if !panel.logged_in(&headers) {
        return LOGIN_PAGE.into();
    }
    let rows: Vec<String> = panel
        .devices
        .iter()
        .enumerate()
        .map(|(i, d)| {
            format!(
                "new USERDevice(\"{}\",\"{}\",\"{}\",\"{}\",\"DHCP\",\"\",\"{}\",\"{}\",\"{}\",\"{}\",\"1\",\"1\",\"0\")",
                js_escape(&format!("InternetGatewayDevice.LANDevice.1.X_HW_UserDev.{}", i + 1)),
                js_escape(d.ip),
                js_escape(d.mac),
                d.port,
                d.status,
                d.port_type,
                js_escape("0:26"),
                d.host_name,
            )
        })
        .collect();
    format!("var UserDevinfo = new Array({},null);", rows.join(","))
}

async fn mac_filter_page(State(panel): State<Shared>, headers: HeaderMap) -> String {
    let panel = panel.lock().expect("panel lock");
    if !panel.logged_in(&headers) {
        return LOGIN_PAGE.into();
    }
    let entries: Vec<String> = panel
        .filter
        .iter()
        .map(|(n, mac)| {
            format!(
                "new stMacFilter(\"{}\",\"{}\")",
                js_escape(&format!("{FILTER_DOMAIN}.{n}")),
                js_escape(mac)
            )
        })
        .collect();
    format!(
        concat!(
            "<script>var enableFilter = '{}';\nvar Mode = '{}';\n",
            "function stMacFilter(domain,MACAddress) {{ this.domain = domain; }}\n",
            "var MacFilter = new Array({},null);</script>\n",
            "<input type=\"hidden\" name=\"onttoken\" id=\"hwonttoken\" value=\"{}\">"
        ),
        u8::from(panel.filter_enabled),
        if panel.blacklist_mode { 0 } else { 1 },
        entries.join(","),
        panel.csrf_token,
    )
}

/// Checks the session and CSRF token of a change; returns whether to apply it.
fn change_allowed(panel: &mut Panel, headers: &HeaderMap, form: &HashMap<String, String>) -> bool {
    let token_ok = form.get("x.X_HW_Token") == Some(&panel.csrf_token.to_string());
    if !panel.logged_in(headers) || !token_ok {
        return false;
    }
    panel.csrf_token += 1; // Each token works once.
    !panel.ignore_changes
}

async fn add_entry(
    State(panel): State<Shared>,
    Query(query): Query<HashMap<String, String>>,
    headers: HeaderMap,
    Form(form): Form<HashMap<String, String>>,
) -> &'static str {
    let mut panel = panel.lock().expect("panel lock");
    if query.get("x").map(String::as_str) != Some(FILTER_DOMAIN)
        || !change_allowed(&mut panel, &headers, &form)
    {
        return LOGIN_PAGE;
    }
    if let Some(mac) = form.get("x.SourceMACAddress") {
        let entry = panel.next_entry;
        panel.next_entry += 1;
        panel.filter.push((entry, mac.clone()));
    }
    "ok"
}

async fn delete_entry(
    State(panel): State<Shared>,
    headers: HeaderMap,
    Form(form): Form<HashMap<String, String>>,
) -> &'static str {
    let mut panel = panel.lock().expect("panel lock");
    if !change_allowed(&mut panel, &headers, &form) {
        return LOGIN_PAGE;
    }
    let prefix = format!("{FILTER_DOMAIN}.");
    let doomed: Vec<u32> = form
        .keys()
        .filter_map(|k| k.strip_prefix(&prefix)?.parse().ok())
        .collect();
    panel.filter.retain(|(n, _)| !doomed.contains(n));
    "ok"
}

/// Serve `panel` on a free localhost port; returns its base URL and state.
async fn start(panel: Panel) -> (String, Shared) {
    let shared = Arc::new(Mutex::new(panel));
    let app = axum::Router::new()
        .route("/asp/GetRandCount.asp", post(rand_count))
        .route("/login.cgi", post(login))
        .route("/logout.cgi", post(logout))
        .route("/html/bbsp/common/GetLanUserDevInfo.asp", post(lan_devices))
        .route("/html/bbsp/macfilter/macfilter.asp", get(mac_filter_page))
        .route("/add.cgi", post(add_entry))
        .route("/del.cgi", post(delete_entry))
        .with_state(shared.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind localhost");
    let url = format!("http://{}", listener.local_addr().expect("local address"));
    tokio::spawn(async move { axum::serve(listener, app).await.expect("emulator stopped") });
    (url, shared)
}

async fn logged_in_router() -> (HuaweiRouter, Shared) {
    let (url, panel) = start(Panel::new()).await;
    let router = HuaweiRouter::new(&url);
    router.login(USERNAME, PASSWORD).await.expect("login");
    (router, panel)
}

#[tokio::test]
async fn lists_devices_with_names_links_and_status() {
    let (router, _panel) = logged_in_router().await;
    let devices = router.devices().await.expect("devices");
    let macs: Vec<&str> = devices.iter().map(|d| d.mac.as_str()).collect();
    assert_eq!(
        macs,
        [
            "aa:bb:cc:00:00:01",
            "aa:bb:cc:00:00:02",
            "aa:bb:cc:00:00:03",
            "aa:bb:cc:00:00:09"
        ]
    );

    let phone = &devices[0];
    assert_eq!(phone.name, "phone");
    assert_eq!(phone.ip.as_deref(), Some("192.168.100.10"));
    assert_eq!(phone.link, Link::Wifi24);
    assert!(phone.online && !phone.blocked);

    let laptop = &devices[1];
    assert_eq!(laptop.link, Link::Ethernet);

    let tablet = &devices[2];
    assert_eq!(
        tablet.name, "aa:bb:cc:00:00:03",
        "no host name falls back to the MAC"
    );
    assert_eq!(tablet.ip, None);
    assert_eq!(tablet.link, Link::Wifi5);
    assert!(!tablet.online);
}

#[tokio::test]
async fn device_blocked_on_the_router_but_not_listed_still_shows_up() {
    let (router, _panel) = logged_in_router().await;
    let devices = router.devices().await.expect("devices");
    let hidden = devices
        .iter()
        .find(|d| d.mac == "aa:bb:cc:00:00:09")
        .expect("listed");
    assert!(hidden.blocked);
    assert_eq!(hidden.name, "Blocked device");
}

#[tokio::test]
async fn wrong_password_is_an_auth_error() {
    let (url, panel) = start(Panel::new()).await;
    let router = HuaweiRouter::new(&url);
    let result = router.login(USERNAME, "wrong").await;
    assert!(matches!(result, Err(RouterError::Auth)), "{result:?}");
    assert_eq!(panel.lock().expect("panel lock").sessions_started, 0);
}

#[tokio::test]
async fn blocks_and_unblocks_through_the_mac_filter() {
    let (router, panel) = logged_in_router().await;

    router
        .set_blocked("AA-BB-CC-00-00-01", true)
        .await
        .expect("block");
    assert!(panel
        .lock()
        .expect("panel lock")
        .filter_has("aa:bb:cc:00:00:01"));
    let devices = router.devices().await.expect("devices");
    assert!(devices[0].blocked);

    router
        .set_blocked("aa:bb:cc:00:00:01", false)
        .await
        .expect("unblock");
    let panel = panel.lock().expect("panel lock");
    assert!(!panel.filter_has("aa:bb:cc:00:00:01"));
    assert!(
        panel.filter_has("aa:bb:cc:00:00:09"),
        "other entries are left alone"
    );
}

#[tokio::test]
async fn blocking_twice_changes_nothing() {
    let (router, panel) = logged_in_router().await;
    router
        .set_blocked("aa:bb:cc:00:00:09", true)
        .await
        .expect("already blocked");
    router
        .set_blocked("aa:bb:cc:00:00:01", false)
        .await
        .expect("already unblocked");
    assert_eq!(panel.lock().expect("panel lock").filter.len(), 1);
}

#[tokio::test]
async fn refuses_to_block_while_the_mac_filter_is_off() {
    let (router, panel) = logged_in_router().await;
    panel.lock().expect("panel lock").filter_enabled = false;
    let result = router.set_blocked("aa:bb:cc:00:00:01", true).await;
    assert!(matches!(result, Err(RouterError::Refused(_))), "{result:?}");
    assert!(!panel
        .lock()
        .expect("panel lock")
        .filter_has("aa:bb:cc:00:00:01"));
}

#[tokio::test]
async fn refuses_to_block_in_whitelist_mode() {
    let (router, panel) = logged_in_router().await;
    panel.lock().expect("panel lock").blacklist_mode = false;
    let result = router.set_blocked("aa:bb:cc:00:00:01", true).await;
    assert!(matches!(result, Err(RouterError::Refused(_))), "{result:?}");
}

#[tokio::test]
async fn notices_when_the_router_ignores_a_change() {
    let (router, panel) = logged_in_router().await;
    panel.lock().expect("panel lock").ignore_changes = true;
    let result = router.set_blocked("aa:bb:cc:00:00:01", true).await;
    assert!(matches!(result, Err(RouterError::Refused(_))), "{result:?}");
}

#[tokio::test]
async fn rejects_a_malformed_mac() {
    let (router, _panel) = logged_in_router().await;
    let result = router.set_blocked("not-a-mac", true).await;
    assert!(
        matches!(result, Err(RouterError::UnknownDevice(_))),
        "{result:?}"
    );
}

#[tokio::test]
async fn reports_an_expired_session() {
    let (router, panel) = logged_in_router().await;
    panel.lock().expect("panel lock").session_id = None; // Someone else logged in.
    let result = router.devices().await;
    assert!(
        matches!(result, Err(RouterError::SessionExpired)),
        "{result:?}"
    );
}

#[tokio::test]
async fn session_logs_in_again_when_the_router_drops_it() {
    let (url, panel) = start(Panel::new()).await;
    let credentials = Credentials {
        username: USERNAME.into(),
        password: PASSWORD.into(),
    };
    let session = Session::start(Arc::new(HuaweiRouter::new(&url)), credentials)
        .await
        .expect("session");

    panel.lock().expect("panel lock").session_id = None;
    let devices = session
        .devices()
        .await
        .expect("devices after logging in again");
    assert_eq!(devices.len(), 4);
    assert_eq!(session.relogin_count(), 1);
    assert_eq!(panel.lock().expect("panel lock").sessions_started, 2);

    panel.lock().expect("panel lock").session_id = None;
    session
        .set_blocked("aa:bb:cc:00:00:02", true)
        .await
        .expect("block after logging in again");
    assert!(panel
        .lock()
        .expect("panel lock")
        .filter_has("aa:bb:cc:00:00:02"));
}

#[tokio::test]
async fn logging_out_frees_the_admin_session() {
    let (router, panel) = logged_in_router().await;
    router.logout().await.expect("logout");
    assert_eq!(panel.lock().expect("panel lock").session_id, None);
    let result = router.devices().await;
    assert!(
        matches!(result, Err(RouterError::SessionExpired)),
        "{result:?}"
    );
    router.logout().await.expect("logging out twice is fine");
}
