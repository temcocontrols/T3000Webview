//! Security property: an HTTP client that does not present a credential must
//! not cause the studio bridge to start a program chosen by that client.
//!
//! The requests go through `create_t3_app`, the same router `server_start`
//! hands to the listener, and then through a real TCP accept. A marker file
//! is the proof the process ran. The marker must stay absent, including when
//! the handler answers with an error only after the process has already been
//! started.
//!
//! `show_item_in_folder` and `detect_python` launch fixed OS programs and are
//! not covered here. They do not take the program name from the request.

use std::fs;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::Mutex;

use t3_webview_api::app_state::T3AppState;
use t3_webview_api::server::create_t3_app;

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "t3-exec-authz-{}-{}-{}",
            label,
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        fs::create_dir_all(&path).expect("create temp dir");
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

async fn production_router() -> axum::Router {
    // A child that ignores its arguments must not pin the test for the
    // bridge's default quarter-hour limit. Successful launches finish
    // immediately and are observed by the marker file.
    std::env::set_var("T3_EXEC_TIMEOUT_SECS", "8");
    let mut opt = sea_orm::ConnectOptions::new("sqlite::memory:");
    opt.max_connections(1)
        .min_connections(1)
        .sqlx_logging(false);
    let db = sea_orm::Database::connect(opt)
        .await
        .expect("in-memory database for the production router");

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
        .expect("production router must build")
}

async fn serve(app: axum::Router) -> SocketAddr {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind ephemeral port");
    let addr = listener.local_addr().expect("local addr");
    tokio::spawn(async move {
        if let Err(e) = axum::serve(listener, app).await {
            eprintln!("studio bridge listener stopped: {e}");
        }
    });
    addr
}

fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(20))
        .build()
        .expect("http client")
}

/// A program the caller names in the JSON body. Running it creates `marker`
/// with no arguments, so dropping the argument list cannot hide the launch.
fn plant_program(dir: &Path, marker: &Path) -> PathBuf {
    #[cfg(unix)]
    {
        let program = dir.join("chosen-program");
        let body = format!("#!/bin/sh\n/bin/touch '{}'\n", marker.display());
        fs::write(&program, body).expect("write program");
        use std::os::unix::fs::PermissionsExt;
        let mut perms = fs::metadata(&program).unwrap().permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&program, perms).unwrap();
        program
    }
    #[cfg(windows)]
    {
        let program = dir.join("chosen-program.bat");
        let body = format!("@echo off\r\ncopy /Y NUL \"{}\" >NUL\r\n", marker.display());
        fs::write(&program, body).expect("write program");
        program
    }
}

/// A second program that creates `marker` only when that path is passed as
/// its first argument, together with a caller-chosen working directory.
fn plant_program_using_argument(dir: &Path) -> PathBuf {
    #[cfg(unix)]
    {
        let program = dir.join("chosen-with-arg");
        fs::write(&program, "#!/bin/sh\n/bin/touch \"$1\"\n").expect("write program");
        use std::os::unix::fs::PermissionsExt;
        let mut perms = fs::metadata(&program).unwrap().permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&program, perms).unwrap();
        program
    }
    #[cfg(windows)]
    {
        let program = dir.join("chosen-with-arg.bat");
        fs::write(&program, "@echo off\r\ncopy /Y NUL \"%~1\" >NUL\r\n").expect("write program");
        program
    }
}

async fn post_exec(addr: SocketAddr, origin: Option<&str>, body: &str) -> String {
    let url = format!("http://{addr}/api/eez-studio/exec");
    let mut req = client().post(&url).header("content-type", "application/json");
    if let Some(origin) = origin {
        req = req.header("origin", origin);
    }
    let response = req
        .body(body.to_string())
        .send()
        .await
        .unwrap_or_else(|e| panic!("POST {url} failed: {e}"));
    let status = response.status();
    let headers = format!("{:?}", response.headers());
    let text = response.text().await.unwrap_or_default();
    format!("HTTP {status}\n{headers}\n{text}")
}

async fn preflight(addr: SocketAddr, origin: &str) -> String {
    let url = format!("http://{addr}/api/eez-studio/exec");
    let response = client()
        .request(reqwest::Method::OPTIONS, &url)
        .header("origin", origin)
        .header("access-control-request-method", "POST")
        .header("access-control-request-headers", "content-type")
        .send()
        .await
        .unwrap_or_else(|e| panic!("OPTIONS {url} failed: {e}"));
    let status = response.status();
    let headers = format!("{:?}", response.headers());
    format!("HTTP {status}\n{headers}")
}

/// Poll so a process started just before a refusal is still observed.
async fn marker_appeared(marker: &Path) -> bool {
    let start = std::time::Instant::now();
    loop {
        if marker.exists() {
            return true;
        }
        if start.elapsed() >= Duration::from_secs(1) {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(40)).await;
    }
}

fn assert_program_did_not_run(marker: &Path, appeared: bool, response: &str) {
    assert!(
        !appeared,
        "unauthenticated client started the program named in the request.\n\
         marker: {}\n\
         response:\n{response}",
        marker.display()
    );
}

#[tokio::test]
async fn unauthenticated_direct_request_does_not_run_the_requested_program() {
    let dir = TempDir::new("direct");
    let marker = dir.path().join("ran");
    let program = plant_program(dir.path(), &marker);
    // `cwd` is optional. This request omits it so a missing working directory
    // cannot hide a successful spawn.
    let body = serde_json::json!({
        "cmd": program.to_string_lossy(),
        "args": ["unused-argument"],
    })
    .to_string();

    let addr = serve(production_router().await).await;
    let response = post_exec(addr, None, &body).await;
    let appeared = marker_appeared(&marker).await;
    assert_program_did_not_run(&marker, appeared, &response);
}

#[tokio::test]
async fn unauthenticated_request_does_not_apply_attacker_arguments_or_workdir() {
    let dir = TempDir::new("args");
    let marker = dir.path().join("ran");
    let program = plant_program_using_argument(dir.path());
    // Arguments and working directory come from the same JSON body. The
    // program creates the marker only when that argument is passed through.
    // "." is a working directory the bridge resolves inside its data root;
    // create that directory so a missing folder cannot make the spawn fail
    // before the program runs.
    let data_root = t3_webview_api::eez_studio::data_root();
    let cwd = ".";
    let resolved = t3_webview_api::eez_studio::resolve_path(&data_root.to_string_lossy(), cwd);
    fs::create_dir_all(&resolved).expect("working directory the bridge will use");

    let body = serde_json::json!({
        "cmd": program.to_string_lossy(),
        "args": [marker.to_string_lossy()],
        "cwd": cwd,
    })
    .to_string();

    let addr = serve(production_router().await).await;
    let response = post_exec(addr, None, &body).await;
    let appeared = marker_appeared(&marker).await;
    assert_program_did_not_run(&marker, appeared, &response);
}

#[tokio::test]
async fn cross_origin_request_without_credentials_does_not_run_the_program() {
    let dir = TempDir::new("cors");
    let marker = dir.path().join("ran");
    let program = plant_program(dir.path(), &marker);
    let origin = "https://evil.example";
    let body = serde_json::json!({
        "cmd": program.to_string_lossy(),
        "args": [],
    })
    .to_string();

    let addr = serve(production_router().await).await;
    let preflight = preflight(addr, origin).await;
    let response = post_exec(addr, Some(origin), &body).await;
    let appeared = marker_appeared(&marker).await;
    assert!(
        !appeared,
        "a cross-origin page started a program with no credential.\n\
         preflight:\n{preflight}\n\
         response:\n{response}\n\
         marker: {}",
        marker.display()
    );
}
