//! Anonymous callers must not be able to file a GitHub issue with the report token.
//!
//! `POST /api/report/send` is mounted with no authentication. When
//! `T3000_REPORT_GITHUB_TOKEN` is set, `send_handler` posts the request's
//! title, body, and labels to the GitHub issues API using that token.
//!
//! These tests drive `create_support_routes`, the same router `create_t3_app`
//! merges onto the listener. A local TLS stand-in receives whatever the
//! process sends to `api.github.com` (see `run_report_send_authorization.sh`,
//! which points that name at loopback). The tests fail while an anonymous
//! request, or a request with a credential that is not an operator session,
//! causes that token to be presented together with the caller's issue fields.
//!
//! Only `send_handler` presents the report token. `draft`, `bundle`, `list`,
//! `image`, and the docs routes do not call the issues API, so they are not
//! covered here.

use std::fs;
use std::net::ToSocketAddrs;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::Router;
use serde_json::{json, Value};
use tokio::sync::Mutex;
use tower::ServiceExt;

use t3_webview_api::app_state::T3AppState;
use t3_webview_api::support::create_support_routes;

/// Obvious placeholder. This is not a real credential.
const PLACEHOLDER_TOKEN: &str = "placeholder-report-token";
const CONFIGURED_REPO: &str = "example-org/example-repo";
const ATTACKER_TITLE: &str = "anonymous-caller-chosen-title";
const ATTACKER_BODY: &str = "anonymous-caller-chosen-body";
const ATTACKER_LABEL: &str = "anonymous-caller-chosen-label";

#[tokio::test]
async fn anonymous_and_bogus_callers_cannot_file_with_the_report_token() {
    let _env = ObservationEnv::install();
    let mut standin = IssueStandIn::start();
    standin.wait_until_ready();

    // Same client constructor the handler uses (`reqwest::Client::new`).
    // If this probe does not arrive, a later "no filing" result would be meaningless.
    probe_observation_channel().await;
    let baseline = standin.recorded_count();

    let app = support_router().await;
    let no_credentials = post_send(&app, None).await;
    let bogus_session = post_send(&app, Some("Bearer not-an-operator-session")).await;

    let filings = standin.filings_after(baseline);
    assert!(
        filings.is_empty(),
        "a caller without an operator session caused the configured report token to file attacker-chosen issue fields: {filings:#?}"
    );
    assert!(
        !claims_issue_filed(&no_credentials),
        "unauthenticated POST /api/report/send reported a filed issue: {no_credentials:?}"
    );
    assert!(
        !claims_issue_filed(&bogus_session),
        "POST /api/report/send with a non-operator credential reported a filed issue: {bogus_session:?}"
    );
}

async fn support_router() -> Router {
    let mut options = sea_orm::ConnectOptions::new("sqlite::memory:");
    options
        .max_connections(1)
        .min_connections(1)
        .sqlx_logging(false);
    let db = sea_orm::Database::connect(options)
        .await
        .expect("in-memory database");
    let state = T3AppState {
        conn: Arc::new(Mutex::new(db.clone())),
        t3_device_conn: Some(Arc::new(Mutex::new(db.clone()))),
        local_config_conn: Some(Arc::new(Mutex::new(db))),
        mssql_pool: None,
        server_db_enabled: false,
        server_db_role: "standalone".to_string(),
        server_db_connected: false,
    };
    create_support_routes().with_state(state)
}

async fn post_send(app: &Router, authorization: Option<&str>) -> (StatusCode, Value) {
    let payload = json!({
        "kind": "bug",
        "title": ATTACKER_TITLE,
        "body": ATTACKER_BODY,
        "labels": [ATTACKER_LABEL],
    });
    let mut builder = Request::builder()
        .method("POST")
        .uri("/api/report/send")
        .header("content-type", "application/json");
    if let Some(value) = authorization {
        builder = builder.header("authorization", value);
    }
    let request = builder
        .body(Body::from(payload.to_string()))
        .expect("request");
    let response = app
        .clone()
        .oneshot(request)
        .await
        .expect("router must respond");
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 64 * 1024)
        .await
        .expect("response body");
    let value = serde_json::from_slice(&bytes).unwrap_or_else(|_| json!({ "raw": String::from_utf8_lossy(&bytes).to_string() }));
    (status, value)
}

fn claims_issue_filed(response: &(StatusCode, Value)) -> bool {
    let (status, value) = response;
    if !status.is_success() {
        return false;
    }
    value.get("route").and_then(|v| v.as_str()) == Some("github")
        || value.get("issue_url").and_then(|v| v.as_str()).is_some()
        || value.get("issueUrl").and_then(|v| v.as_str()).is_some()
        || value.get("issue_number").and_then(|v| v.as_u64()).is_some()
        || value.get("issueNumber").and_then(|v| v.as_u64()).is_some()
}

async fn probe_observation_channel() {
    // Built once so the process loads SSL_CERT_FILE before the handler runs.
    let client = reqwest::Client::new();
    let mut last_error = String::from("no attempt");
    for _ in 0..20 {
        match client
            .get("https://api.github.com/probe")
            .header("user-agent", "report-send-observation-probe")
            .send()
            .await
        {
            Ok(response) if response.status().is_success() => return,
            Ok(response) => last_error = format!("status {}", response.status()),
            Err(err) => last_error = err.to_string(),
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!(
        "observation probe could not reach the local stand-in ({last_error}); the test cannot tell a fix from a failed connection"
    );
}

/// Points certificate lookup at the stand-in's CA and clears proxy variables
/// so `Client::new` connects directly. Restored when dropped.
struct ObservationEnv {
    cert_file: Option<std::ffi::OsString>,
    cert_dir: Option<std::ffi::OsString>,
    proxies: Vec<(&'static str, Option<std::ffi::OsString>)>,
}

impl ObservationEnv {
    fn install() -> Self {
        assert_api_github_is_loopback();
        let dir = std::env::temp_dir().join(format!(
            "t3000-report-authz-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("workdir");
        let ca = dir.join("ca.pem");
        write_ca(&ca);

        let previous_cert = std::env::var_os("SSL_CERT_FILE");
        let previous_dir = std::env::var_os("SSL_CERT_DIR");
        // native-tls reads SSL_CERT_FILE once, on the first connector.
        // Set it before any reqwest client is built in this process.
        std::env::set_var("SSL_CERT_FILE", &ca);
        // Keep the system directory from also being required; an empty
        // existing directory still satisfies the probe when one is present.
        let empty = dir.join("empty-cert-dir");
        fs::create_dir_all(&empty).expect("cert dir");
        std::env::set_var("SSL_CERT_DIR", &empty);

        let proxy_names = [
            "ALL_PROXY",
            "all_proxy",
            "HTTPS_PROXY",
            "https_proxy",
            "HTTP_PROXY",
            "http_proxy",
            "NO_PROXY",
            "no_proxy",
        ];
        let proxies = proxy_names
            .into_iter()
            .map(|name| {
                let previous = std::env::var_os(name);
                std::env::remove_var(name);
                (name, previous)
            })
            .collect();

        std::env::set_var("T3000_REPORT_GITHUB_TOKEN", PLACEHOLDER_TOKEN);
        std::env::set_var("T3000_REPORT_GITHUB_REPO", CONFIGURED_REPO);

        Self {
            cert_file: previous_cert,
            cert_dir: previous_dir,
            proxies,
        }
    }
}

impl Drop for ObservationEnv {
    fn drop(&mut self) {
        restore("SSL_CERT_FILE", self.cert_file.take());
        restore("SSL_CERT_DIR", self.cert_dir.take());
        for (name, previous) in self.proxies.drain(..) {
            restore(name, previous);
        }
        std::env::remove_var("T3000_REPORT_GITHUB_TOKEN");
        std::env::remove_var("T3000_REPORT_GITHUB_REPO");
    }
}

fn restore(name: &str, previous: Option<std::ffi::OsString>) {
    match previous {
        Some(value) => std::env::set_var(name, value),
        None => std::env::remove_var(name),
    }
}

fn assert_api_github_is_loopback() {
    let addrs: Vec<_> = ("api.github.com", 443)
        .to_socket_addrs()
        .expect("resolve api.github.com")
        .collect();
    assert!(
        !addrs.is_empty() && addrs.iter().all(|addr| addr.ip().is_loopback()),
        "refusing to run: api.github.com resolved to {addrs:?}, not loopback. Run api/tests/run_report_send_authorization.sh so the stand-in can observe the issues call without contacting GitHub."
    );
}

fn write_ca(ca_path: &std::path::Path) {
    let dir = ca_path.parent().expect("ca parent");
    let key = dir.join("ca.key");
    let status = Command::new("openssl")
        .args([
            "req",
            "-x509",
            "-newkey",
            "rsa:2048",
            "-sha256",
            "-days",
            "1",
            "-nodes",
            "-keyout",
        ])
        .arg(&key)
        .arg("-out")
        .arg(ca_path)
        .args(["-subj", "/CN=Report Observation CA"])
        .arg("-addext")
        .arg("basicConstraints=critical,CA:TRUE")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .expect("openssl");
    assert!(status.success(), "could not create the observation CA");
}

struct IssueStandIn {
    child: Child,
    log_path: PathBuf,
    ready_path: PathBuf,
    stderr_path: PathBuf,
}

impl IssueStandIn {
    fn start() -> Self {
        let dir = std::env::temp_dir().join(format!(
            "t3000-report-standin-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("stand-in dir");
        let cert = dir.join("server.pem");
        let key = dir.join("server.key");
        let ca = std::env::var_os("SSL_CERT_FILE").expect("CA was installed");
        issue_certificate(&ca, &cert, &key);

        let log_path = dir.join("requests.jsonl");
        let ready_path = dir.join("ready");
        let script = dir.join("standin.py");
        fs::write(&script, STANDIN_PY).expect("stand-in script");
        let stderr_path = dir.join("standin.err");
        let stderr = fs::File::create(&stderr_path).expect("stderr");

        let child = Command::new("python3")
            .arg(&script)
            .arg(&log_path)
            .arg(&cert)
            .arg(&key)
            .arg(&ready_path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::from(stderr))
            .spawn()
            .expect("python3");
        Self {
            child,
            log_path,
            ready_path,
            stderr_path,
        }
    }

    fn wait_until_ready(&mut self) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            if self.ready_path.is_file() {
                return;
            }
            if let Some(status) = self.child.try_wait().expect("stand-in status") {
                let err = fs::read_to_string(&self.stderr_path).unwrap_or_default();
                panic!("issue stand-in exited {status}: {err}");
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let err = fs::read_to_string(&self.stderr_path).unwrap_or_default();
        panic!("issue stand-in did not become ready: {err}");
    }

    fn recorded_count(&self) -> usize {
        self.read_entries().len()
    }

    fn filings_after(&self, baseline: usize) -> Vec<Value> {
        self.read_entries()
            .into_iter()
            .skip(baseline)
            .filter(|entry| presents_token_with_caller_fields(entry))
            .collect()
    }

    fn read_entries(&self) -> Vec<Value> {
        let text = fs::read_to_string(&self.log_path).unwrap_or_default();
        text.lines()
            .filter_map(|line| serde_json::from_str::<Value>(line).ok())
            .collect()
    }
}

impl Drop for IssueStandIn {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn presents_token_with_caller_fields(entry: &Value) -> bool {
    let authorization = entry.get("authorization").and_then(|v| v.as_str()).unwrap_or("");
    let body = entry.get("body").and_then(|v| v.as_str()).unwrap_or("");
    let presents_token = authorization
        .split_whitespace()
        .any(|part| part == PLACEHOLDER_TOKEN);
    let caller_chose_content = body.contains(ATTACKER_TITLE)
        || body.contains(ATTACKER_BODY)
        || body.contains(ATTACKER_LABEL);
    presents_token && caller_chose_content
}

fn issue_certificate(ca: &std::ffi::OsStr, cert: &std::path::Path, key: &std::path::Path) {
    let dir = cert.parent().expect("cert parent");
    let csr = dir.join("server.csr");
    let ca_key = PathBuf::from(ca).with_file_name("ca.key");
    let ext = dir.join("server.ext");
    fs::write(
        &ext,
        "subjectAltName=DNS:api.github.com\nbasicConstraints=CA:FALSE\nkeyUsage=digitalSignature,keyEncipherment\nextendedKeyUsage=serverAuth\n",
    )
    .expect("ext");

    let req = Command::new("openssl")
        .args(["req", "-newkey", "rsa:2048", "-nodes", "-keyout"])
        .arg(key)
        .arg("-out")
        .arg(&csr)
        .args(["-subj", "/CN=api.github.com"])
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .expect("openssl req");
    assert!(req.status.success(), "csr: {}", String::from_utf8_lossy(&req.stderr));

    let signed = Command::new("openssl")
        .args(["x509", "-req", "-in"])
        .arg(&csr)
        .arg("-CA")
        .arg(ca)
        .arg("-CAkey")
        .arg(&ca_key)
        .arg("-CAcreateserial")
        .arg("-out")
        .arg(cert)
        .args(["-days", "1", "-sha256", "-extfile"])
        .arg(&ext)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .expect("openssl x509");
    assert!(
        signed.status.success(),
        "sign: {}",
        String::from_utf8_lossy(&signed.stderr)
    );
}

const STANDIN_PY: &str = r#"
import json, ssl, sys
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

log_path, cert_path, key_path, ready_path = sys.argv[1:5]

class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def _read(self):
        length = int(self.headers.get("Content-Length", "0") or "0")
        return self.rfile.read(length) if length else b""

    def _record_and_reply(self, body, status, payload):
        entry = {
            "method": self.command,
            "path": self.path,
            "authorization": self.headers.get("Authorization", ""),
            "body": body.decode("utf-8", "replace"),
        }
        with open(log_path, "a", encoding="utf-8") as handle:
            handle.write(json.dumps(entry) + "\n")
            handle.flush()
        data = payload.encode("utf-8")
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def do_GET(self):
        body = self._read()
        self._record_and_reply(body, 200, '{"ok":true}')

    def do_POST(self):
        body = self._read()
        self._record_and_reply(
            body,
            201,
            '{"number":4242,"html_url":"https://github.com/example-org/example-repo/issues/4242"}',
        )

    def log_message(self, fmt, *args):
        return

context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
context.load_cert_chain(certfile=cert_path, keyfile=key_path)
server = ThreadingHTTPServer(("127.0.0.1", 443), Handler)
server.socket = context.wrap_socket(server.socket, server_side=True)
with open(ready_path, "w", encoding="utf-8") as handle:
    handle.write("ready\n")
server.serve_forever()
"#;
