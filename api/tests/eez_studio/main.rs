//! Integration tests for `eez_studio`: the device REST proxy and the
//! firmware-screen parser used by the mock device API.
//!
//! The proxy is what lets the browser load an LVGL project from an ESP32
//! device without CORS failures: the frontend calls `/api/device-rest/<ip>/...`
//! on our own origin and this server forwards the request to the device
//! server-side (server → device has no CORS restrictions).
//!
//! The proxy only talks to discovered devices (DEVICES table) on port 80, never
//! loopback. The proxy tests therefore re-exec under
//! `unshare --net --map-root-user`, give `lo` the device address `10.9.8.7`, and
//! run the mock device on port 80 inside that private network namespace.
//!
//! Run with: `cargo test --test eez_studio`

use std::net::SocketAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use axum::{
    body::Bytes,
    http::StatusCode,
    routing::{any, get, put},
    Router,
};
use sea_orm::{ConnectionTrait, Database};
use t3_webview_api::app_state::T3AppState;
use t3_webview_api::eez_studio::parse_squareline::{
    canonical_screen_name, parse_screens, split_screen_blocks,
};
use t3_webview_api::eez_studio::proxy_device_rest;

const NETNS_FLAG: &str = "T3_EEZ_PROXY_NETNS";
/// Address of the discovered mock device inside the test network namespace.
const DEVICE_IP: &str = "10.9.8.7";

/// A client for talking to the test servers.
///
/// `no_proxy()` is required: `reqwest::Client::new()` picks up the host's system
/// proxy, so on a developer machine running a local proxy client every request to
/// the mock device was sent to that proxy instead. It answers `502 Bad Gateway`,
/// which made these tests fail locally while passing in CI (no proxy there).
fn loopback_client() -> reqwest::Client {
    reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(std::time::Duration::from_secs(8))
        .build()
        .expect("build loopback http client")
}

/// Re-run `test_name` alone inside a fresh network namespace. Returns `true` in
/// the outer process, which must then return without doing anything else.
fn rerun_in_netns(test_name: &str) -> bool {
    if std::env::var_os(NETNS_FLAG).is_some() {
        return false;
    }
    let status = std::process::Command::new("unshare")
        .args(["--net", "--map-root-user", "--"])
        .arg(std::env::current_exe().expect("current test binary"))
        .args(["--test-threads=1", "--nocapture", "--exact", test_name])
        .env(NETNS_FLAG, "1")
        .status()
        .unwrap_or_else(|err| panic!("re-exec {test_name} in a network namespace: {err}"));
    assert!(status.success(), "{test_name} failed inside the network namespace");
    true
}

/// Bring up `lo` and give it `DEVICE_IP` (namespace-local, via netlink).
fn assign_device_address() {
    let script = r#"
import socket, struct, sys
def nl(typ, flags, payload):
    sock = socket.socket(socket.AF_NETLINK, socket.SOCK_RAW, 0)
    sock.bind((0, 0))
    sock.send(struct.pack("IHHII", 16 + len(payload), typ, flags, 1, 0) + payload)
    resp = sock.recv(4096)
    kind = struct.unpack_from("IHHII", resp)[1]
    code = struct.unpack_from("i", resp, 16)[0] if kind == 2 else 0
    sock.close()
    if code not in (0, -17):
        raise SystemExit(f"netlink type {typ} failed with {code}")
def rta(typ, data):
    ln = 4 + len(data)
    return struct.pack("HH", ln, typ) + data + b"\x00" * ((4 - ln % 4) % 4)
nl(16, 1 | 4, struct.pack("BBHiII", 0, 0, 0, 1, 1, 1))
raw = socket.inet_aton(sys.argv[1])
nl(20, 1 | 4 | 0x400 | 0x200, struct.pack("BBBBi", 2, 32, 0, 0, 1) + rta(2, raw) + rta(1, raw))
"#;
    let output = std::process::Command::new("python3")
        .args(["-c", script, DEVICE_IP])
        .output()
        .expect("python3");
    assert!(
        output.status.success(),
        "could not assign {DEVICE_IP}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// Proxy router whose DEVICES table lists exactly `discovered`.
async fn spawn_proxy(discovered: &[&str]) -> SocketAddr {
    let conn = Database::connect("sqlite::memory:").await.expect("in-memory db");
    conn.execute_unprepared("CREATE TABLE DEVICES (ip_address TEXT)")
        .await
        .expect("create DEVICES");
    for ip in discovered {
        conn.execute_unprepared(&format!("INSERT INTO DEVICES (ip_address) VALUES ('{ip}')"))
            .await
            .expect("insert device");
    }
    let conn = Arc::new(tokio::sync::Mutex::new(conn));
    let state = T3AppState {
        conn: Arc::clone(&conn),
        t3_device_conn: Some(conn),
        local_config_conn: None,
        mssql_pool: None,
        server_db_enabled: false,
        server_db_role: String::new(),
        server_db_connected: false,
    };
    let router = Router::new()
        .route("/api/device-rest/:device_ip/*path", any(proxy_device_rest))
        .with_state(state);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, router).await.unwrap();
    });
    addr
}

async fn spawn_device(bind: &str, app: Router) -> SocketAddr {
    let listener = tokio::net::TcpListener::bind(bind)
        .await
        .unwrap_or_else(|e| panic!("bind {bind}: {e}"));
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    addr
}

/// A server that counts every request it receives.
async fn spawn_counter(bind: &str) -> (SocketAddr, Arc<AtomicUsize>) {
    let hits = Arc::new(AtomicUsize::new(0));
    let h = Arc::clone(&hits);
    let app = Router::new().fallback(move || {
        let h = Arc::clone(&h);
        async move {
            h.fetch_add(1, Ordering::SeqCst);
            (StatusCode::OK, "COUNTER_BODY")
        }
    });
    (spawn_device(bind, app).await, hits)
}

/// The proxy forwards method, path and body to the discovered device on port 80
/// and returns its status and body.
#[tokio::test]
async fn device_proxy_forwards_get_and_preserves_body() {
    if rerun_in_netns("device_proxy_forwards_get_and_preserves_body") {
        return;
    }
    assign_device_address();
    let mock = Router::new()
        .route(
            "/api/eez-device/screens",
            get(|| async { (StatusCode::OK, "{\"screens\":[{\"name\":\"A\"}]}") }),
        )
        .route(
            "/api/eez-device/screens/foo",
            put(|body: Bytes| async move {
                (StatusCode::OK, format!("received:{}", body.len()))
            }),
        );
    spawn_device(&format!("{DEVICE_IP}:80"), mock).await;
    let proxy_addr = spawn_proxy(&[DEVICE_IP]).await;
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;

    let client = loopback_client();
    let url = format!("http://{proxy_addr}/api/device-rest/{DEVICE_IP}/api/eez-device/screens");
    let resp = client.get(&url).send().await.expect("GET through proxy failed");
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(resp.text().await.unwrap(), "{\"screens\":[{\"name\":\"A\"}]}");

    let url_put =
        format!("http://{proxy_addr}/api/device-rest/{DEVICE_IP}/api/eez-device/screens/foo");
    let resp = client
        .put(&url_put)
        .body("hello")
        .send()
        .await
        .expect("PUT through proxy failed");
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(resp.text().await.unwrap(), "received:5");
}

/// Has query strings — the real deploy stages every file as
/// `PUT deploy/<id>/file?path=screens/<name>`, so the proxy must forward `?path=…`
/// to the device or it answers `400 missing_path`.
#[tokio::test]
async fn device_proxy_forwards_the_query_string() {
    if rerun_in_netns("device_proxy_forwards_the_query_string") {
        return;
    }
    assign_device_address();
    async fn echo_path(
        axum::extract::RawQuery(q): axum::extract::RawQuery,
    ) -> (StatusCode, String) {
        (StatusCode::OK, q.unwrap_or_default())
    }
    let mock = Router::new().route("/api/eez-device/deploy/x/file", put(echo_path));
    spawn_device(&format!("{DEVICE_IP}:80"), mock).await;
    let proxy_addr = spawn_proxy(&[DEVICE_IP]).await;
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;

    let url = format!(
        "http://{proxy_addr}/api/device-rest/{DEVICE_IP}/api/eez-device/deploy/x/file?path=screens%2FHome"
    );
    let resp = loopback_client()
        .put(&url)
        .body("{}")
        .send()
        .await
        .expect("PUT through proxy failed");
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(
        resp.text().await.unwrap(),
        "path=screens%2FHome",
        "the device must receive the query string unchanged"
    );
}

/// Undiscovered hosts, loopback (even when listed in DEVICES), host names,
/// caller-chosen ports and redirects must never reach anything but the device.
#[tokio::test]
async fn device_proxy_only_reaches_discovered_devices_on_the_device_port() {
    if rerun_in_netns("device_proxy_only_reaches_discovered_devices_on_the_device_port") {
        return;
    }
    assign_device_address();
    let (internal, internal_hits) = spawn_counter("127.0.0.1:0").await;
    let (_, loopback80_hits) = spawn_counter("127.0.0.1:80").await;
    let (alt, alt_hits) = spawn_counter(&format!("{DEVICE_IP}:0")).await;
    // The device answers every request with a redirect to the internal service.
    let location = format!("http://{internal}/admin");
    let device = Router::new().fallback(move || {
        let location = location.clone();
        async move { (StatusCode::FOUND, [(axum::http::header::LOCATION, location)], "") }
    });
    spawn_device(&format!("{DEVICE_IP}:80"), device).await;
    let proxy_addr = spawn_proxy(&[DEVICE_IP, "127.0.0.1"]).await;
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;

    let client = loopback_client();
    let base = format!("http://{proxy_addr}/api/device-rest");
    let cases: Vec<(String, Option<u16>)> = vec![
        (format!("{base}/127.0.0.1/admin"), None),
        (format!("{base}/127.0.0.1:{}/admin", internal.port()), None),
        (format!("{base}/localhost/admin"), None),
        (format!("{base}/{DEVICE_IP}:{}/admin", alt.port()), None),
        (format!("{base}/{DEVICE_IP}/admin"), Some(alt.port())),
        (format!("{base}/{DEVICE_IP}/admin"), Some(internal.port())),
        (format!("{base}/10.9.8.8/admin"), None),
    ];
    for (url, header_port) in cases {
        let mut req = client.get(&url);
        if let Some(port) = header_port {
            req = req.header("x-device-port", port.to_string());
        }
        let resp = req.send().await.expect("proxy request");
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        assert!(!body.contains("COUNTER_BODY"), "{url} ({header_port:?}) leaked: {status} {body}");
    }
    assert_eq!(internal_hits.load(Ordering::SeqCst), 0, "internal service reached");
    assert_eq!(loopback80_hits.load(Ordering::SeqCst), 0, "loopback :80 reached");
    assert_eq!(alt_hits.load(Ordering::SeqCst), 0, "caller-chosen device port reached");
}

// ── Firmware screen parser ───────────────────────────────────────────
//
// The mock device API reports the firmware's screens. SquareLine generates one
// screen per `ui_*.c` file, but hand-written files can hold several — the real
// `ui_RemoteAccess.c` carries both `ui_WireGuardScreen` and `ui_DdnsScreen`.
// The parser must emit one screen per `ui_<Name>_screen_init()` block, named
// exactly as the device names it (`DefaultScreens/<name>.json`).

/// A trimmed-down stand-in for the firmware's `ui_RemoteAccess.c`: two screens
/// in one file, the second introduced by its `lv_obj_t *ui_<Name>;` declaration.
const REMOTE_ACCESS_C: &str = r#"
#include "../ui.h"
#include "wireguard.h"

lv_obj_t *ui_WireGuardScreen;
static lv_obj_t *wg_enable;

void ui_WireGuardScreen_screen_init(void)
{
    ui_WireGuardScreen = lv_obj_create(NULL);
    lv_obj_set_style_bg_color(ui_WireGuardScreen, lv_color_hex(0x101010), LV_PART_MAIN|LV_STATE_DEFAULT);
    wg_enable = lv_switch_create(ui_WireGuardScreen);
    lv_obj_set_width(wg_enable, 50);
    lv_obj_t *wg_label = lv_label_create(ui_WireGuardScreen);
    lv_label_set_text(wg_label, "Enable");
}

void ui_WireGuardScreen_screen_destroy(void)
{
    if(ui_WireGuardScreen)
    {
        lv_obj_del(ui_WireGuardScreen);
        ui_WireGuardScreen = NULL;
    }
}

#if 1
lv_obj_t *ui_DdnsScreen;
static lv_obj_t *ddns_enable;

void ui_DdnsScreen_screen_init(void)
{
    ui_DdnsScreen = lv_obj_create(NULL);
    ddns_enable = lv_switch_create(ui_DdnsScreen);
    lv_obj_t *ddns_label = lv_label_create(ui_DdnsScreen);
    lv_label_set_text(ddns_label, "Hostname");
}
#endif
"#;

/// A stand-in for a SquareLine-generated single-screen file (`ui_HomeScreen.c`).
const HOME_C: &str = r#"
#include "../ui.h"

lv_obj_t *ui_HomeScreen;

void ui_HomeScreen_screen_init(void)
{
    ui_HomeScreen = lv_obj_create(NULL);
    lv_obj_set_style_bg_color(ui_HomeScreen, lv_color_hex(0x000000), LV_PART_MAIN|LV_STATE_DEFAULT);
    lv_obj_t *title = lv_label_create(ui_HomeScreen);
    lv_label_set_text(title, "T3000");
}
"#;

#[test]
fn split_screen_blocks_separates_screens_in_one_file() {
    let blocks = split_screen_blocks(REMOTE_ACCESS_C);

    assert_eq!(blocks.len(), 2, "expected one block per screen init");
    assert_eq!(blocks[0].0, "wireguard_screen");
    assert_eq!(blocks[1].0, "ddns_screen");

    // Block 0 keeps the file header (includes + shared statics) with the first screen…
    assert!(blocks[0].1.contains("#include \"../ui.h\""));
    assert!(blocks[0].1.contains("void ui_WireGuardScreen_screen_init(void)"));
    // …and must not leak the second screen's widgets.
    assert!(!blocks[0].1.contains("ddns_enable"));

    // Block 1 starts at its own declaration and holds only its own widgets.
    assert!(blocks[1].1.trim_start().starts_with("lv_obj_t *ui_DdnsScreen;"));
    assert!(blocks[1].1.contains("ddns_enable"));
    assert!(!blocks[1].1.contains("wg_enable"));
}

#[test]
fn split_screen_blocks_leaves_single_screen_files_alone() {
    // One screen → no split, so the caller keeps the file-derived name.
    assert!(split_screen_blocks(HOME_C).is_empty());
    // A file with no screen init at all is not split either.
    assert!(split_screen_blocks("int helper(void) { return 1; }").is_empty());
}

#[test]
fn canonical_screen_name_matches_device_json_names() {
    // DefaultScreens/*.json filenames, as the device reports them.
    assert_eq!(canonical_screen_name("WireGuardScreen"), "wireguard_screen");
    assert_eq!(canonical_screen_name("DdnsScreen"), "ddns_screen");
    assert_eq!(canonical_screen_name("HomeScreen"), "home_screen");
    assert_eq!(canonical_screen_name("SchedulesScreen"), "schedules_screen");
    assert_eq!(canonical_screen_name("InputsScreen"), "inputs_screen");
}

#[test]
fn parse_screens_emits_one_screen_per_init_block() {
    let dir = std::env::temp_dir().join(format!("t3_parse_screens_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    std::fs::write(dir.join("ui_RemoteAccess.c"), REMOTE_ACCESS_C).unwrap();
    std::fs::write(dir.join("ui_HomeScreen.c"), HOME_C).unwrap();
    // Must be skipped: the ui.c bootstrap, image/font assets and event tables.
    std::fs::write(dir.join("ui.c"), "void ui_init(void) {}").unwrap();
    std::fs::write(dir.join("ui_img_logo_png.c"), "const unsigned char a[] = {0};").unwrap();
    std::fs::write(dir.join("ui_events.c"), "void events_init(void) {}").unwrap();

    let screens = parse_screens(&dir).expect("parse_screens failed");
    let mut names: Vec<&str> = screens.iter().map(|s| s.name.as_str()).collect();
    names.sort_unstable();

    assert_eq!(
        names,
        vec!["ddns_screen", "home_screen", "wireguard_screen"],
        "one screen per init block, non-screen files skipped"
    );

    for screen in &screens {
        assert!(
            !screen.widgets.is_empty(),
            "screen {} has no widgets",
            screen.name
        );
    }

    // The split really happened: each block only knows its own widgets.
    let wg = screens.iter().find(|s| s.name == "wireguard_screen").unwrap();
    let ddns = screens.iter().find(|s| s.name == "ddns_screen").unwrap();
    let ids = |s: &t3_webview_api::eez_studio::parse_squareline::ParsedScreen| {
        s.widgets.iter().map(|w| w.id.clone()).collect::<Vec<_>>()
    };
    assert!(ids(wg).iter().any(|i| i.contains("wg_enable")));
    assert!(!ids(wg).iter().any(|i| i.contains("ddns_enable")));
    assert!(ids(ddns).iter().any(|i| i.contains("ddns_enable")));
    assert!(!ids(ddns).iter().any(|i| i.contains("wg_enable")));

    let _ = std::fs::remove_dir_all(&dir);
}

/// The mock device API must serve the firmware's canonical screens — the same
/// JSON a real device serves from SPIFFS — not a re-derived approximation.
/// This drives the real handler (`bacnet_api_mock::get_screens`), which the
/// standalone `device_mock_server` example does NOT cover (it reads a fixture
/// file instead).
///
/// Skips when the firmware checkout is not next to this repo (CI without it).
#[tokio::test]
async fn mock_get_screens_serves_firmware_defaults() {
    use axum::extract::Query;
    use t3_webview_api::eez_studio::bacnet_api_mock::{get_screens, ScreenQuery};

    let resp = get_screens(Query(ScreenQuery {
        serial_number: Some(1028),
    }))
    .await
    .expect("get_screens failed");

    let v = serde_json::to_value(&resp.0).expect("serialize");
    let screens = v["screens"].as_array().expect("screens array");
    if screens.is_empty() {
        eprintln!("skipping: firmware checkout not found next to this repo");
        return;
    }

    let names: Vec<&str> = screens
        .iter()
        .map(|s| s["name"].as_str().unwrap())
        .collect();

    // Same set and page order as the firmware's ui_init(). The set grew from 13
    // to 15 when the IR Blaster screens landed; the mock enumerates the firmware
    // folder, so this number tracks DefaultScreens/*.json on disk.
    assert_eq!(names.len(), 15, "screen count: {:?}", names);
    assert_eq!(names[0], "start_up_screen");
    assert_eq!(names[1], "home_screen");
    assert!(names.contains(&"wireguard_screen"));
    assert!(names.contains(&"ddns_screen"));
    assert!(names.contains(&"ir_blaster_screen"));
    assert!(names.contains(&"ir_slot_detail_screen"));

    // Canonical payload shape the frontend's firmware-loader consumes.
    for s in screens {
        let root = s["json"]["widgets"]
            .as_object()
            .unwrap_or_else(|| panic!("{}: widgets is not an object", s["name"]));
        assert_eq!(root.len(), 1, "{}: one root widget", s["name"]);
        let (_, root_w) = root.iter().next().unwrap();
        assert_eq!(root_w["sub_type"], "screen", "{}: root is a screen", s["name"]);
    }

    // Widgets built through runtime helpers in C (ui_RemoteAccess.c) are present
    // only in the canonical JSON — a C parse cannot see them.
    let count_widgets = |name: &str| -> usize {
        fn walk(v: &serde_json::Value) -> usize {
            match v.get("children").and_then(|c| c.as_object()) {
                Some(kids) => kids.values().map(|k| 1 + walk(k)).sum(),
                None => 0,
            }
        }
        let screen = screens.iter().find(|s| s["name"] == name).unwrap();
        let root = screen["json"]["widgets"].as_object().unwrap();
        root.values().map(walk).sum()
    };
    assert!(count_widgets("wireguard_screen") >= 10, "wireguard widgets");
    assert!(count_widgets("ddns_screen") >= 5, "ddns widgets");
    assert!(count_widgets("home_screen") >= 30, "home widgets");
}
