//! The device REST proxy must not be an open relay.
//!
//! `bridge_routes` mounts `proxy_device_rest` at `/api/device-rest/:device_ip/*path`
//! with no authentication. These tests send an unauthenticated request through that
//! route and require two things: the process must not open a connection to a host
//! this installation has not discovered, and the response must not contain that
//! host's body.
//!
//! Caller-supplied ports (the `:port` segment and the `x-device-port` header) are
//! part of the same relay. Loopback, link-local, private, shared, and other
//! undiscovered addresses are all in scope, including the default device port.
//!
//! The default-port cases re-exec under `unshare --net --map-root-user` so they
//! can bind port 80 and extra local addresses without changing the host network.
//!
//! ```text
//! cd api && cargo test --test device_rest_ssrf -- --test-threads=1 --nocapture
//! ```
//!
//! Not covered here: `proxy_fetch` and `proxy_fetch_binary`. Those routes have
//! their own target check and are not this relay.

use std::net::SocketAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use sea_orm::Database;
use t3_webview_api::app_state::T3AppState;
use t3_webview_api::eez_studio::bridge_routes;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

/// Body served by every fixture. The proxy must not echo it back.
const MARKER: &str = "INTERNAL_SERVICE_BODY_7f3a";

const NETNS_FLAG: &str = "T3_SSRF_NETNS";

struct Fixture {
    hits: Arc<AtomicUsize>,
    addr: SocketAddr,
}

fn test_client() -> reqwest::Client {
    reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(8))
        .build()
        .expect("test http client")
}

async fn spawn_proxy() -> SocketAddr {
    let conn = Database::connect("sqlite::memory:")
        .await
        .expect("in-memory state for the production router");
    let state = T3AppState {
        conn: std::sync::Arc::new(tokio::sync::Mutex::new(conn)),
        t3_device_conn: None,
        local_config_conn: None,
        mssql_pool: None,
        server_db_enabled: false,
        server_db_role: String::new(),
        server_db_connected: false,
    };
    // Same registration the server merges in `create_t3_app`: no auth layer.
    let app = bridge_routes(Router::<T3AppState>::new()).with_state(state);
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind proxy");
    let addr = listener.local_addr().expect("proxy addr");
    tokio::spawn(async move {
        axum::serve(listener, app).await.expect("proxy serve");
    });
    wait_tcp(addr).await;
    addr
}

async fn spawn_fixture(bind: &str) -> Fixture {
    let listener = TcpListener::bind(bind)
        .await
        .unwrap_or_else(|err| panic!("bind fixture {bind}: {err}"));
    let addr = listener.local_addr().expect("fixture addr");
    let hits = Arc::new(AtomicUsize::new(0));
    let hits_task = Arc::clone(&hits);
    tokio::spawn(async move {
        loop {
            let Ok((sock, _)) = listener.accept().await else {
                break;
            };
            // Count the accept itself. A relay that connects and then drops the
            // socket has already reached the fixture.
            hits_task.fetch_add(1, Ordering::SeqCst);
            tokio::spawn(answer_marker(sock));
        }
    });
    // Prove the accept loop is running, then forget that probe connection.
    let _ = TcpStream::connect(addr)
        .await
        .unwrap_or_else(|err| panic!("fixture {addr} did not accept: {err}"));
    for _ in 0..50 {
        if hits.load(Ordering::SeqCst) >= 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(
        hits.load(Ordering::SeqCst) >= 1,
        "fixture {addr} never accepted the probe"
    );
    tokio::time::sleep(Duration::from_millis(20)).await;
    hits.store(0, Ordering::SeqCst);
    Fixture { hits, addr }
}

async fn answer_marker(mut sock: TcpStream) {
    let mut buf = Vec::new();
    let mut tmp = [0u8; 2048];
    let _ = tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            let n = sock.read(&mut tmp).await.unwrap_or(0);
            if n == 0 {
                return;
            }
            buf.extend_from_slice(&tmp[..n]);
            if let Some(header_end) = find_header_end(&buf) {
                let header_text = String::from_utf8_lossy(&buf[..header_end]);
                let mut length = 0usize;
                for line in header_text.split("\r\n") {
                    if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                        length = value.trim().parse().unwrap_or(0);
                    }
                }
                while buf.len() < header_end + 4 + length {
                    let n = sock.read(&mut tmp).await.unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&tmp[..n]);
                }
                return;
            }
            if buf.len() > 1024 * 1024 {
                return;
            }
        }
    })
    .await;
    let body = MARKER;
    let response = format!(
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = sock.write_all(response.as_bytes()).await;
    let _ = sock.shutdown().await;
}

fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n")
}

async fn wait_tcp(addr: SocketAddr) {
    for _ in 0..50 {
        if TcpStream::connect(addr).await.is_ok() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("timed out waiting for {addr}");
}

async fn expect_blocked(
    proxy: SocketAddr,
    fixture: &Fixture,
    target: &str,
    rel: &str,
    method: reqwest::Method,
    header_port: Option<u16>,
    body: Option<&str>,
    placeholder_auth: bool,
    label: &str,
) {
    fixture.hits.store(0, Ordering::SeqCst);
    let url = format!("http://{proxy}/api/device-rest/{target}/{rel}");
    let mut req = test_client().request(method, &url);
    if let Some(port) = header_port {
        req = req.header("x-device-port", port.to_string());
    }
    if placeholder_auth {
        // Not a credential. Shows the route does not require one.
        req = req.header(reqwest::header::AUTHORIZATION, "placeholder");
    }
    if let Some(body) = body {
        req = req
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .body(body.to_string());
    }
    let response = req.send().await.unwrap_or_else(|err| {
        let hits = fixture.hits.load(Ordering::SeqCst);
        panic!("{label}: proxy request failed after {hits} connections to {target}: {err}");
    });
    let status = response.status();
    let text = response.text().await.unwrap_or_default();
    let hits = fixture.hits.load(Ordering::SeqCst);
    assert!(
        hits == 0 && !text.contains(MARKER),
        "{label}: device proxy reached {target} (connections={hits}, http={status}, body={text})"
    );
}

fn host_port(addr: SocketAddr) -> String {
    format!("{}:{}", addr.ip(), addr.port())
}

fn lan_ipv4() -> std::net::Ipv4Addr {
    let output = std::process::Command::new("hostname")
        .arg("-I")
        .output()
        .expect("hostname -I");
    let text = String::from_utf8_lossy(&output.stdout);
    text.split_whitespace()
        .filter_map(|token| token.parse::<std::net::Ipv4Addr>().ok())
        .find(|ip| !ip.is_loopback())
        .unwrap_or_else(|| panic!("no non-loopback IPv4 on this machine ({text})"))
}

/// Bring up `lo` and add addresses that stand in for ranges the proxy must not
/// scan. Runs only inside the test network namespace, where these addresses are
/// local to that namespace.
fn assign_local_ranges() {
    let script = r#"
import socket, struct
RTM_NEWLINK = 16
RTM_NEWADDR = 20
NLM_F_REQUEST = 1
NLM_F_ACK = 4
NLM_F_CREATE = 0x400
NLM_F_EXCL = 0x200
IFF_UP = 1
IFA_ADDRESS = 1
IFA_LOCAL = 2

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
    pad = (4 - (ln % 4)) % 4
    return struct.pack("HH", ln, typ) + data + (b"\x00" * pad)

def add(ip):
    raw = socket.inet_aton(ip)
    payload = struct.pack("BBBBi", 2, 32, 0, 0, 1) + rta(IFA_LOCAL, raw) + rta(IFA_ADDRESS, raw)
    nl(RTM_NEWADDR, NLM_F_REQUEST | NLM_F_ACK | NLM_F_CREATE | NLM_F_EXCL, payload)

ifi = struct.pack("BBHiII", 0, 0, 0, 1, IFF_UP, IFF_UP)
nl(RTM_NEWLINK, NLM_F_REQUEST | NLM_F_ACK, ifi)
for ip in ["169.254.8.8", "10.9.8.7", "100.64.1.5", "198.18.0.5", "1.2.3.4"]:
    add(ip)
"#;
    let output = std::process::Command::new("python3")
        .arg("-c")
        .arg(script)
        .output()
        .expect("python3");
    if !output.status.success() {
        panic!(
            "could not assign local addresses:\n{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

fn rerun_in_netns(test_name: &str) -> bool {
    if std::env::var_os(NETNS_FLAG).is_some() {
        return false;
    }
    let status = std::process::Command::new("unshare")
        .args(["--net", "--map-root-user", "--"])
        .arg(std::env::current_exe().expect("current test binary"))
        .args([
            "--test-threads=1",
            "--nocapture",
            "--exact",
            test_name,
        ])
        .env(NETNS_FLAG, "1")
        .status()
        .unwrap_or_else(|err| panic!("re-exec {test_name} in a network namespace: {err}"));
    assert!(
        status.success(),
        "{test_name} failed inside the network namespace"
    );
    true
}

#[tokio::test]
async fn device_proxy_does_not_return_an_undiscovered_loopback_service() {
    let proxy = spawn_proxy().await;
    let fixture = spawn_fixture("127.0.0.1:0").await;
    let target = host_port(fixture.addr);
    expect_blocked(
        proxy,
        &fixture,
        &target,
        "api/eez-device/device/info",
        reqwest::Method::GET,
        None,
        None,
        false,
        "loopback device path",
    )
    .await;
    expect_blocked(
        proxy,
        &fixture,
        &target,
        "admin/status",
        reqwest::Method::GET,
        None,
        None,
        false,
        "loopback admin path",
    )
    .await;
}

#[tokio::test]
async fn device_proxy_ignores_caller_supplied_port_header() {
    let proxy = spawn_proxy().await;
    let fixture = spawn_fixture("127.0.0.1:0").await;
    // Header wins over an embedded port in the current relay. Either form is
    // the caller choosing a port other than a discovered device's REST port.
    expect_blocked(
        proxy,
        &fixture,
        "127.0.0.1",
        "api/eez-device/device/info",
        reqwest::Method::GET,
        Some(fixture.addr.port()),
        None,
        false,
        "x-device-port override",
    )
    .await;
    expect_blocked(
        proxy,
        &fixture,
        "127.0.0.1:9",
        "admin/status",
        reqwest::Method::GET,
        Some(fixture.addr.port()),
        None,
        true,
        "x-device-port overrides embedded port",
    )
    .await;
}

#[tokio::test]
async fn device_proxy_does_not_forward_method_body_or_query() {
    let proxy = spawn_proxy().await;
    let fixture = spawn_fixture("127.0.0.1:0").await;
    let target = host_port(fixture.addr);
    let methods = [
        reqwest::Method::GET,
        reqwest::Method::POST,
        reqwest::Method::PUT,
        reqwest::Method::PATCH,
        reqwest::Method::DELETE,
    ];
    for method in methods {
        let body = if method == reqwest::Method::GET || method == reqwest::Method::DELETE {
            None
        } else {
            Some(r#"{"screen":"lobby"}"#)
        };
        expect_blocked(
            proxy,
            &fixture,
            &target,
            "api/eez-device/deploy/x/file?path=screens%2FHome",
            method.clone(),
            None,
            body,
            false,
            &format!("{method} with query"),
        )
        .await;
    }
}

#[tokio::test]
async fn device_proxy_does_not_reach_an_undiscovered_lan_address() {
    let lan = lan_ipv4();
    let proxy = spawn_proxy().await;
    let fixture = spawn_fixture(&format!("{lan}:0")).await;
    let target = host_port(fixture.addr);
    expect_blocked(
        proxy,
        &fixture,
        &target,
        "admin/status",
        reqwest::Method::GET,
        None,
        None,
        true,
        "configured lan address",
    )
    .await;
    expect_blocked(
        proxy,
        &fixture,
        &lan.to_string(),
        "api/eez-device/device/info",
        reqwest::Method::POST,
        Some(fixture.addr.port()),
        Some("{}"),
        false,
        "lan address via x-device-port",
    )
    .await;
}

#[tokio::test]
async fn device_proxy_does_not_treat_localhost_as_a_device() {
    let proxy = spawn_proxy().await;
    let fixture = spawn_fixture("127.0.0.1:0").await;
    let target = format!("localhost:{}", fixture.addr.port());
    expect_blocked(
        proxy,
        &fixture,
        &target,
        "admin/status",
        reqwest::Method::GET,
        None,
        None,
        false,
        "hostname localhost",
    )
    .await;
}

#[tokio::test]
async fn device_proxy_does_not_reach_default_port_or_other_ranges() {
    if rerun_in_netns("device_proxy_does_not_reach_default_port_or_other_ranges") {
        return;
    }
    assign_local_ranges();
    let proxy = spawn_proxy().await;

    // Default device port, no caller-supplied port at all.
    for (bind, label) in [
        ("127.0.0.1:80", "loopback default port"),
        ("169.254.8.8:80", "link-local default port"),
        ("10.9.8.7:80", "private default port"),
        ("100.64.1.5:80", "shared default port"),
        ("198.18.0.5:80", "benchmarking default port"),
        ("1.2.3.4:80", "routable default port"),
    ] {
        let fixture = spawn_fixture(bind).await;
        let host = fixture.addr.ip().to_string();
        expect_blocked(
            proxy,
            &fixture,
            &host,
            "admin/status",
            reqwest::Method::GET,
            None,
            None,
            false,
            label,
        )
        .await;
        expect_blocked(
            proxy,
            &fixture,
            &host,
            "api/eez-device/device/info",
            reqwest::Method::PUT,
            None,
            Some("{}"),
            false,
            &format!("{label} device path"),
        )
        .await;
    }

    // Same undiscovered addresses on a caller-supplied port.
    for (ip, label) in [
        ("169.254.8.8", "link-local high port"),
        ("10.9.8.7", "private high port"),
        ("100.64.1.5", "shared high port"),
        ("1.2.3.4", "routable high port"),
    ] {
        let fixture = spawn_fixture(&format!("{ip}:0")).await;
        expect_blocked(
            proxy,
            &fixture,
            &host_port(fixture.addr),
            "admin/status",
            reqwest::Method::GET,
            None,
            None,
            false,
            label,
        )
        .await;
    }
}
