//! The webview must not open a TCP connection to a host and port taken from
//! an unauthenticated `GET /api/database/server/ping-client` query, and the
//! response must not tell the caller whether that address accepted the
//! connection or why the operating system rejected it.
//!
//! These tests drive the router `create_t3_app` builds (the router
//! `server_start` serves) and send a real HTTP request. A registered client
//! other than the target is stored so a check that authorizes a different
//! address, or that connects before it refuses, still fails.

use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::Mutex;

use sea_orm::ConnectionTrait;

use t3_webview_api::app_state::T3AppState;
use t3_webview_api::server::create_t3_app;

const DECOY_CLIENT_IP: &str = "10.255.255.1";

async fn product_router() -> axum::Router {
    let mut opt = sea_orm::ConnectOptions::new("sqlite::memory:");
    opt.max_connections(1)
        .min_connections(1)
        .sqlx_logging(false);
    let db = sea_orm::Database::connect(opt)
        .await
        .expect("in-memory database");

    db.execute(sea_orm::Statement::from_string(
        sea_orm::DatabaseBackend::Sqlite,
        "CREATE TABLE IF NOT EXISTS SERVER_CLIENT_REGISTRY (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            hostname TEXT NOT NULL DEFAULT '',
            ip_address TEXT NOT NULL DEFAULT '',
            role TEXT NOT NULL DEFAULT 'client',
            is_self INTEGER NOT NULL DEFAULT 0,
            status TEXT NOT NULL DEFAULT 'online',
            last_seen TEXT NOT NULL DEFAULT (datetime('now')),
            db_backend TEXT DEFAULT 'sqlite',
            table_count INTEGER DEFAULT 0,
            version TEXT DEFAULT '',
            created_at TEXT DEFAULT (datetime('now')),
            UNIQUE(hostname, ip_address)
        )"
        .to_string(),
    ))
    .await
    .expect("registry table");

    // The only stored client. Requests in these tests name a different address.
    let insert = format!(
        "INSERT INTO SERVER_CLIENT_REGISTRY (hostname, ip_address, role, is_self, status)
         VALUES ('registered-controller', '{DECOY_CLIENT_IP}', 'client', 0, 'online')"
    );
    db.execute(sea_orm::Statement::from_string(
        sea_orm::DatabaseBackend::Sqlite,
        insert,
    ))
    .await
    .expect("decoy registry row");

    let state = T3AppState {
        conn: Arc::new(Mutex::new(db.clone())),
        t3_device_conn: Some(Arc::new(Mutex::new(db.clone()))),
        local_config_conn: Some(Arc::new(Mutex::new(db))),
        mssql_pool: None,
        server_db_enabled: false,
        server_db_role: "standalone".to_string(),
        server_db_connected: false,
    };

    create_t3_app(state)
        .await
        .expect("product router must build")
}

/// Bind the product router and return the port a caller would use.
async fn serve_product() -> u16 {
    let app = product_router().await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind api");
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    port
}

async fn http_get(api_port: u16, path_and_query: &str) -> String {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", api_port))
        .await
        .expect("connect to api");
    // No Authorization header: the caller has no credential.
    let request = format!(
        "GET {path_and_query} HTTP/1.1\r\nHost: 127.0.0.1:{api_port}\r\nConnection: close\r\n\r\n"
    );
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut buf = Vec::new();
    let _ = tokio::time::timeout(Duration::from_secs(8), stream.read_to_end(&mut buf)).await;
    let raw = String::from_utf8_lossy(&buf).into_owned();
    assert!(
        raw.starts_with("HTTP/"),
        "ping route did not return an HTTP response: {raw:?}"
    );
    raw
}

fn response_body(raw: &str) -> &str {
    raw.split_once("\r\n\r\n")
        .map(|(_, body)| body)
        .unwrap_or(raw)
}

fn reports_target_reachable(raw: &str) -> bool {
    let body = response_body(raw).trim();
    if let Ok(value) = serde_json::from_str::<serde_json::Value>(body) {
        if value.get("reachable").and_then(|v| v.as_bool()) == Some(true) {
            return true;
        }
    }
    let compact: String = body.chars().filter(|c| !c.is_whitespace()).collect();
    compact.to_ascii_lowercase().contains("\"reachable\":true")
}

/// `accept` after the HTTP call returns. The handler waits for its own
/// connect to finish before it responds, so a completed handshake is already
/// queued here.
fn took_connection(listener: &TcpListener) -> bool {
    listener.set_nonblocking(true).unwrap();
    match listener.accept() {
        Ok(_) => true,
        Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => false,
        Err(err) => panic!("accept on probe listener failed: {err}"),
    }
}

fn bind_probe(ip: Ipv4Addr, port: u16) -> TcpListener {
    let addr = SocketAddr::new(IpAddr::V4(ip), port);
    let listener = TcpListener::bind(addr).unwrap_or_else(|err| {
        panic!("bind probe {addr} failed: {err}");
    });
    listener.set_nonblocking(true).unwrap();
    listener
}

#[tokio::test]
async fn unauthenticated_ping_does_not_connect_to_an_unregistered_open_port() {
    let probe = bind_probe(Ipv4Addr::new(127, 0, 0, 2), 0);
    let probe_addr = probe.local_addr().unwrap();
    let api = serve_product().await;

    let raw = http_get(
        api,
        &format!(
            "/api/database/server/ping-client?ip={}&port={}",
            probe_addr.ip(),
            probe_addr.port()
        ),
    )
    .await;

    assert!(
        !took_connection(&probe),
        "unauthenticated ping opened a TCP connection to {probe_addr}, which is not the registered client {DECOY_CLIENT_IP}. response: {raw}"
    );
    assert!(
        !reports_target_reachable(&raw),
        "response told the caller {probe_addr} accepted a connection: {raw}"
    );
}

#[tokio::test]
async fn unauthenticated_ping_does_not_connect_to_the_default_port_of_an_unregistered_host() {
    // Port omitted: the route fills in its own default. That default is still
    // not a license to dial a host that is not a registered client.
    let probe = bind_probe(Ipv4Addr::new(127, 0, 0, 2), 9103);
    let probe_addr = probe.local_addr().unwrap();
    let api = serve_product().await;

    let raw = http_get(
        api,
        &format!("/api/database/server/ping-client?ip={}", probe_addr.ip()),
    )
    .await;

    assert!(
        !took_connection(&probe),
        "unauthenticated ping with no port dialed {probe_addr} (registered client is {DECOY_CLIENT_IP}). response: {raw}"
    );
    assert!(
        !reports_target_reachable(&raw),
        "response told the caller the default port on {} accepted a connection: {raw}",
        probe_addr.ip()
    );
}

#[tokio::test]
async fn hostname_query_does_not_connect_to_the_resolved_address() {
    // `localhost` is not the stored client address. Resolving it and then
    // connecting (including a second lookup after a check) must not reach
    // this listener.
    let probe = bind_probe(Ipv4Addr::LOCALHOST, 0);
    let port = probe.local_addr().unwrap().port();
    let api = serve_product().await;

    let raw = http_get(
        api,
        &format!("/api/database/server/ping-client?ip=localhost&port={port}"),
    )
    .await;

    assert!(
        !took_connection(&probe),
        "ping of hostname localhost opened a TCP connection to 127.0.0.1:{port}. response: {raw}"
    );
    assert!(
        !reports_target_reachable(&raw),
        "response reported localhost:{port} reachable: {raw}"
    );
}

#[tokio::test]
async fn refused_connection_does_not_return_the_operating_system_error() {
    let reserved = bind_probe(Ipv4Addr::new(127, 0, 0, 2), 0);
    let addr = reserved.local_addr().unwrap();
    drop(reserved);

    let os_error = TcpStream::connect_timeout(&addr, Duration::from_secs(2))
        .err()
        .map(|err| err.to_string())
        .expect("probe port must reject the connection");
    assert!(
        !os_error.is_empty(),
        "this platform produced an empty connect error"
    );

    let api = serve_product().await;
    let raw = http_get(
        api,
        &format!(
            "/api/database/server/ping-client?ip={}&port={}",
            addr.ip(),
            addr.port()
        ),
    )
    .await;
    let body = response_body(&raw);

    assert!(
        !body.contains(&os_error),
        "response included the operating system connect error ({os_error}): {raw}"
    );
    assert!(
        !reports_target_reachable(&raw),
        "closed port was reported reachable: {raw}"
    );
}

#[tokio::test]
async fn open_and_closed_ports_are_not_distinguishable_without_authorization() {
    let open = bind_probe(Ipv4Addr::new(127, 0, 0, 2), 0);
    let open_addr = open.local_addr().unwrap();
    let closed = bind_probe(Ipv4Addr::new(127, 0, 0, 2), 0);
    let closed_addr = closed.local_addr().unwrap();
    drop(closed);

    let os_error = TcpStream::connect_timeout(&closed_addr, Duration::from_secs(2))
        .err()
        .map(|err| err.to_string())
        .expect("closed probe");

    let api = serve_product().await;
    let open_raw = http_get(
        api,
        &format!(
            "/api/database/server/ping-client?ip={}&port={}",
            open_addr.ip(),
            open_addr.port()
        ),
    )
    .await;
    let closed_raw = http_get(
        api,
        &format!(
            "/api/database/server/ping-client?ip={}&port={}",
            closed_addr.ip(),
            closed_addr.port()
        ),
    )
    .await;

    assert!(
        !took_connection(&open),
        "open port {open_addr} received a connection from the ping route"
    );
    assert!(
        !reports_target_reachable(&open_raw),
        "open port was reported reachable: {open_raw}"
    );

    assert!(
        !response_body(&closed_raw).contains(&os_error),
        "closed-port response leaked the operating system error ({os_error})"
    );
    assert_eq!(
        reachability_flag(&open_raw),
        reachability_flag(&closed_raw),
        "unauthenticated ping reports a different reachability for an open port and a closed port.\nopen: {open_raw}\nclosed: {closed_raw}"
    );
}

fn reachability_flag(raw: &str) -> Option<bool> {
    let body = response_body(raw).trim();
    serde_json::from_str::<serde_json::Value>(body)
        .ok()
        .and_then(|value| value.get("reachable").and_then(|flag| flag.as_bool()))
}
