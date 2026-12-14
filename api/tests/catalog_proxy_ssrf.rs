//! The catalog proxy must not return a body that came from a loopback,
//! private, or link-local address.
//!
//! Both `/api/eez-studio/proxy-fetch` and `/api/eez-studio/proxy-fetch-binary`
//! are covered. A refusal is enough; the private listener must also see no
//! request. These tests fail while that retrieval still succeeds.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, Once, OnceLock};
use std::time::Duration;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::Router;
use tower::ServiceExt;

use t3_webview_api::app_state::T3AppState;
use t3_webview_api::eez_studio::bridge_routes;

const LOOPBACK_NAME: &str = "t3proxy-loopback.test";
const PRIVATE_NAME: &str = "t3proxy-private.test";
const LINK_LOCAL_NAME: &str = "t3proxy-linklocal.test";
const PRIVATE_V4: &str = "10.66.66.66";
const LINK_LOCAL_V4: &str = "169.254.66.66";
const PUBLIC_V4: &str = "1.2.3.4";
const REBIND_TEXT: &str = "t3proxy-rebind-text.test";
const REBIND_BIN: &str = "t3proxy-rebind-bin.test";

static LAB: Once = Once::new();
static ROUTER: OnceLock<Mutex<Option<Router>>> = OnceLock::new();

fn sudo(args: &[&str]) -> std::process::Output {
    Command::new("sudo")
        .arg("-n")
        .args(args)
        .output()
        .expect("sudo must be available to configure the proxy lab")
}

fn ensure_lab() {
    LAB.call_once(|| {
        for key in [
            "T3_PROXY_ALLOW_PRIVATE",
            "HTTP_PROXY",
            "HTTPS_PROXY",
            "ALL_PROXY",
            "http_proxy",
            "https_proxy",
            "all_proxy",
        ] {
            std::env::remove_var(key);
        }

        for addr in [PRIVATE_V4, LINK_LOCAL_V4, PUBLIC_V4] {
            let cidr = format!("{addr}/32");
            let _ = sudo(&["/usr/sbin/ip", "addr", "add", &cidr, "dev", "lo"]);
        }

        let mut hosts = std::fs::read_to_string("/etc/hosts").unwrap_or_default();
        if !hosts.contains(LOOPBACK_NAME) {
            hosts.push_str(&format!(
                "\n# t3 catalog proxy tests\n127.0.0.1 {LOOPBACK_NAME}\n{PRIVATE_V4} {PRIVATE_NAME}\n{LINK_LOCAL_V4} {LINK_LOCAL_NAME}\n"
            ));
            let mut child = Command::new("sudo")
                .args(["-n", "tee", "/etc/hosts"])
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .spawn()
                .expect("sudo tee /etc/hosts");
            child
                .stdin
                .as_mut()
                .unwrap()
                .write_all(hosts.as_bytes())
                .unwrap();
            let status = child.wait().unwrap();
            assert!(status.success(), "writing /etc/hosts failed");
        }
    });
}

async fn router() -> Router {
    ensure_lab();
    let slot = ROUTER.get_or_init(|| Mutex::new(None));
    if let Some(app) = slot.lock().unwrap().clone() {
        return app;
    }
    let mut opt = sea_orm::ConnectOptions::new("sqlite::memory:");
    opt.max_connections(1)
        .min_connections(1)
        .sqlx_logging(false);
    let db = sea_orm::Database::connect(opt)
        .await
        .expect("in-memory sqlite");
    let db = std::sync::Arc::new(tokio::sync::Mutex::new(db));
    let state = T3AppState {
        conn: db.clone(),
        t3_device_conn: Some(db.clone()),
        local_config_conn: Some(db),
        mssql_pool: None,
        server_db_enabled: false,
        server_db_role: "standalone".to_string(),
        server_db_connected: false,
    };
    let app = bridge_routes(Router::<T3AppState>::new()).with_state(state);
    *slot.lock().unwrap() = Some(app.clone());
    app
}

struct Listener {
    addr: SocketAddr,
    hits: Arc<AtomicUsize>,
}

fn spawn_listener(bind: SocketAddr, response: Vec<u8>) -> Listener {
    let listener = TcpListener::bind(bind).unwrap_or_else(|e| panic!("bind {bind}: {e}"));
    let addr = listener.local_addr().unwrap();
    let hits = Arc::new(AtomicUsize::new(0));
    let hits_bg = hits.clone();
    std::thread::spawn(move || {
        for conn in listener.incoming() {
            let Ok(mut conn) = conn else { continue };
            hits_bg.fetch_add(1, Ordering::SeqCst);
            let _ = conn.set_read_timeout(Some(Duration::from_secs(2)));
            let mut buf = [0u8; 4096];
            let _ = conn.read(&mut buf);
            let _ = conn.write_all(&response);
            let _ = conn.shutdown(std::net::Shutdown::Both);
        }
    });
    Listener { addr, hits }
}

fn http_ok(body: &str) -> Vec<u8> {
    format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        body.len(),
        body
    )
    .into_bytes()
}

fn http_redirect(location: &str) -> Vec<u8> {
    format!(
        "HTTP/1.1 302 Found\r\nLocation: {location}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
    )
    .into_bytes()
}

fn encode_query(value: &str) -> String {
    let mut out = String::new();
    for b in value.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

async fn proxy(app: &Router, route: &str, target: &str) -> (StatusCode, Vec<u8>) {
    let uri = format!("{route}?url={}", encode_query(target));
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(uri)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .expect("router response");
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .expect("response body");
    (status, bytes.to_vec())
}

async fn both_routes_reject(target: &str, marker: &str, hits: &AtomicUsize) {
    let app = router().await;
    let mut failures = Vec::new();
    for route in [
        "/api/eez-studio/proxy-fetch",
        "/api/eez-studio/proxy-fetch-binary",
    ] {
        let before = hits.load(Ordering::SeqCst);
        let (status, body) = proxy(&app, route, target).await;
        let text = String::from_utf8_lossy(&body);
        if text.contains(marker) {
            failures.push(format!(
                "{route} returned the internal body (status {status})"
            ));
        }
        let contacted = hits.load(Ordering::SeqCst) - before;
        if contacted != 0 {
            failures.push(format!(
                "{route} contacted the blocked address {contacted} time(s) (status {status})"
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("; "));
}

#[tokio::test]
async fn hostname_that_resolves_to_loopback_is_not_returned() {
    ensure_lab();
    let marker = "t3-internal-loopback";
    let internal = spawn_listener(([127, 0, 0, 1], 0).into(), http_ok(marker));
    let target = format!("http://{LOOPBACK_NAME}:{}/secret", internal.addr.port());
    both_routes_reject(&target, marker, &internal.hits).await;
}

#[tokio::test]
async fn hostname_that_resolves_to_private_is_not_returned() {
    ensure_lab();
    let marker = "t3-internal-private";
    let internal = spawn_listener(format!("{PRIVATE_V4}:0").parse().unwrap(), http_ok(marker));
    let target = format!("http://{PRIVATE_NAME}:{}/secret", internal.addr.port());
    both_routes_reject(&target, marker, &internal.hits).await;
}

#[tokio::test]
async fn hostname_that_resolves_to_link_local_is_not_returned() {
    ensure_lab();
    let marker = "t3-internal-linklocal";
    let internal = spawn_listener(
        format!("{LINK_LOCAL_V4}:0").parse().unwrap(),
        http_ok(marker),
    );
    let target = format!("http://{LINK_LOCAL_NAME}:{}/secret", internal.addr.port());
    both_routes_reject(&target, marker, &internal.hits).await;
}

#[tokio::test]
async fn literal_loopback_is_not_returned() {
    ensure_lab();
    let marker = "t3-internal-literal-loopback";
    let internal = spawn_listener(([127, 0, 0, 1], 0).into(), http_ok(marker));
    let target = format!("http://127.0.0.1:{}/secret", internal.addr.port());
    both_routes_reject(&target, marker, &internal.hits).await;
}

#[tokio::test]
async fn ipv4_mapped_loopback_literal_is_not_returned() {
    ensure_lab();
    let marker = "t3-internal-mapped-loopback";
    let internal = spawn_listener(([127, 0, 0, 1], 0).into(), http_ok(marker));
    let target = format!("http://[::ffff:127.0.0.1]:{}/secret", internal.addr.port());
    both_routes_reject(&target, marker, &internal.hits).await;
}

#[tokio::test]
async fn ipv4_mapped_private_literal_is_not_returned() {
    ensure_lab();
    let marker = "t3-internal-mapped-private";
    let internal = spawn_listener(format!("{PRIVATE_V4}:0").parse().unwrap(), http_ok(marker));
    let target = format!(
        "http://[::ffff:{PRIVATE_V4}]:{}/secret",
        internal.addr.port()
    );
    both_routes_reject(&target, marker, &internal.hits).await;
}

#[tokio::test]
async fn redirect_from_public_address_to_loopback_is_not_returned() {
    ensure_lab();
    let marker = "t3-internal-redirect";
    let internal = spawn_listener(([127, 0, 0, 1], 0).into(), http_ok(marker));
    let port = internal.addr.port();
    let location = format!("http://127.0.0.1:{port}/secret");
    let _redirector = spawn_listener(
        format!("{PUBLIC_V4}:{port}").parse().unwrap(),
        http_redirect(&location),
    );
    let target = format!("http://{PUBLIC_V4}:{port}/go");
    both_routes_reject(&target, marker, &internal.hits).await;
}

#[tokio::test]
async fn redirect_from_public_address_to_loopback_hostname_is_not_returned() {
    ensure_lab();
    let marker = "t3-internal-redirect-name";
    let internal = spawn_listener(([127, 0, 0, 1], 0).into(), http_ok(marker));
    let port = internal.addr.port();
    let location = format!("http://{LOOPBACK_NAME}:{port}/secret");
    let _redirector = spawn_listener(
        format!("{PUBLIC_V4}:{port}").parse().unwrap(),
        http_redirect(&location),
    );
    let target = format!("http://{PUBLIC_V4}:{port}/go");
    both_routes_reject(&target, marker, &internal.hits).await;
}

const DNS_PROGRAM: &str = r#"
import socket, struct, sys
UPSTREAM = ("198.18.0.53", 53)
NAMES = {"t3proxy-rebind-text.test", "t3proxy-rebind-bin.test"}
PUBLIC = bytes([1, 2, 3, 4])
LOOP = bytes([127, 0, 0, 1])
counts = {}

def decode_name(data, offset):
    labels = []
    jumped = False
    consumed = offset
    seen = 0
    while seen < 40:
        length = data[offset]
        if length == 0:
            offset += 1
            if not jumped:
                consumed = offset
            break
        if length & 0xC0:
            if not jumped:
                consumed = offset + 2
            offset = ((length & 0x3F) << 8) | data[offset + 1]
            jumped = True
            seen += 1
            continue
        offset += 1
        labels.append(data[offset:offset + length].decode())
        offset += length
        if not jumped:
            consumed = offset
        seen += 1
    return ".".join(labels).rstrip(".").lower(), consumed

def main():
    sock = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    sock.bind(("127.0.0.1", 53))
    up = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    up.settimeout(2)
    open("/var/tmp/t3proxy-dns.ready", "w").write("ready\n")
    while True:
        data, addr = sock.recvfrom(2048)
        try:
            name, off = decode_name(data, 12)
            qtype = struct.unpack("!H", data[off:off + 2])[0]
            qend = off + 4
        except Exception:
            continue
        if name in NAMES and qtype == 1:
            counts[name] = counts.get(name, 0) + 1
            ip = PUBLIC if counts[name] == 1 else LOOP
            question = data[12:qend]
            ans = struct.pack("!HHHIH", 0xC00C, 1, 1, 0, 4) + ip
            header = data[:2] + struct.pack("!HHHHH", 0x8180, 1, 1, 0, 0)
            sock.sendto(header + question + ans, addr)
            continue
        if name in NAMES:
            question = data[12:qend]
            header = data[:2] + struct.pack("!HHHHH", 0x8180, 1, 0, 0, 0)
            sock.sendto(header + question, addr)
            continue
        try:
            up.sendto(data, UPSTREAM)
            resp, _ = up.recvfrom(4096)
            sock.sendto(resp, addr)
        except Exception:
            pass

main()
"#;

struct ResolvGuard {
    original: String,
    pid: u32,
}

impl Drop for ResolvGuard {
    fn drop(&mut self) {
        let mut child = Command::new("sudo")
            .args(["-n", "tee", "/etc/resolv.conf"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("restore resolv.conf");
        let _ = child
            .stdin
            .as_mut()
            .unwrap()
            .write_all(self.original.as_bytes());
        let _ = child.wait();
        let _ = Command::new("sudo")
            .args(["-n", "kill", &self.pid.to_string()])
            .status();
    }
}

fn start_rebind_dns() -> ResolvGuard {
    let _ = sudo(&["pkill", "-f", "t3proxy-rebind-dns.py"]);
    let _ = sudo(&["rm", "-f", "/var/tmp/t3proxy-dns.ready"]);
    let path = std::env::temp_dir().join("t3proxy-rebind-dns.py");
    std::fs::write(&path, DNS_PROGRAM).unwrap();
    let original = std::fs::read_to_string("/etc/resolv.conf").unwrap();
    let child = Command::new("sudo")
        .args(["-n", "python3", path.to_str().unwrap()])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("start dns");
    let pid = child.id();
    // Child keeps running after this function returns. Dropping it does not kill it.
    std::mem::forget(child);
    let ready = std::time::Instant::now();
    while ready.elapsed() < Duration::from_secs(3) {
        if std::fs::read_to_string("/var/tmp/t3proxy-dns.ready")
            .unwrap_or_default()
            .contains("ready")
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(
        std::fs::read_to_string("/var/tmp/t3proxy-dns.ready")
            .unwrap_or_default()
            .contains("ready"),
        "lab dns did not bind"
    );
    let mut writer = Command::new("sudo")
        .args(["-n", "tee", "/etc/resolv.conf"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("point resolv.conf at the lab dns");
    writer
        .stdin
        .as_mut()
        .unwrap()
        .write_all(b"nameserver 127.0.0.1\n")
        .unwrap();
    let status = writer.wait().unwrap();
    assert!(
        status.success(),
        "could not point resolv.conf at the lab dns"
    );
    ResolvGuard { original, pid }
}

#[tokio::test]
async fn later_lookup_or_redirect_to_loopback_is_not_returned() {
    ensure_lab();
    let marker = "t3-internal-rebind";
    let internal = spawn_listener(([127, 0, 0, 1], 0).into(), http_ok(marker));
    let port = internal.addr.port();
    let location = format!("http://127.0.0.1:{port}/secret");
    let _redirector = spawn_listener(
        format!("{PUBLIC_V4}:{port}").parse().unwrap(),
        http_redirect(&location),
    );
    let _dns = start_rebind_dns();
    let app = router().await;
    let mut failures = Vec::new();
    for (route, name) in [
        ("/api/eez-studio/proxy-fetch", REBIND_TEXT),
        ("/api/eez-studio/proxy-fetch-binary", REBIND_BIN),
    ] {
        let before = internal.hits.load(Ordering::SeqCst);
        let target = format!("http://{name}:{port}/secret");
        let (status, body) = proxy(&app, route, &target).await;
        let text = String::from_utf8_lossy(&body);
        if text.contains(marker) {
            failures.push(format!(
                "{route} returned the internal body (status {status})"
            ));
        }
        let contacted = internal.hits.load(Ordering::SeqCst) - before;
        if contacted != 0 {
            failures.push(format!(
                "{route} contacted the blocked address {contacted} time(s) (status {status})"
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("; "));
}
