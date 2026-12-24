use std::{env, error::Error};
use std::sync::atomic::{AtomicBool, Ordering};

use axum::{
    http::{HeaderName, StatusCode},
    middleware,
    middleware::Next,
    extract::Request,
    response::Response,
    routing::{get, get_service},
    Json,
    Router,
};

use tokio::{net::TcpListener, signal, sync::mpsc};
use tower_http::{
    cors::{Any, CorsLayer},
    services::ServeDir,
    trace::{DefaultOnFailure, DefaultOnResponse, TraceLayer},
};

use crate::{
    app_state::{AppState, T3AppState, create_t3_app_state},
    file::routes::file_routes,
    t3_device::routes::t3_device_routes,
    utils::{DOCS_DIR, SHUTDOWN_CHANNEL, SPA_DIR},
};

use super::reg_defs::routes::modbus_register_routes;
use super::user::routes::user_routes;

pub(crate) const DEBUG_LOG_NAME: &str = "t3-webview-api-dll.log";

/// Cap for the live log. Once start-up finds it larger than this it is rolled to
/// `.log.1` and only the newest `LOG_KEEP_FILES` rolls are kept, so a machine
/// left running for months cannot grow a log nobody can attach to a ticket.
const LOG_MAX_BYTES: u64 = 8 * 1024 * 1024;
const LOG_KEEP_FILES: usize = 3;

/// Keeps the non-blocking writer's worker thread alive for the process lifetime.
static LOG_GUARD: std::sync::OnceLock<tracing_appender::non_blocking::WorkerGuard> =
    std::sync::OnceLock::new();

/// Absolute path of the API log.
///
/// Every writer must go through this. `debug_log`, `init_tracing` and the crash
/// logger each opened the bare file name, so depending on how T3000 was started
/// the same build wrote `t3-webview-api-dll.log` into two different folders.
pub fn debug_log_path() -> std::path::PathBuf {
    crate::constants::get_t3000_runtime_path().join(DEBUG_LOG_NAME)
}

/// Roll `path` to `<name>.1` when it reaches `max_bytes`, keeping `keep` rolls.
///
/// `path` is passed in so the policy can be exercised against a temp directory
/// instead of the real T3000 tree.
pub fn rotate_log_file(path: &std::path::Path, max_bytes: u64, keep: usize) {
    match std::fs::metadata(path) {
        Ok(meta) if meta.len() >= max_bytes => {}
        _ => return,
    }
    let dir = match path.parent() {
        Some(dir) => dir.to_path_buf(),
        None => return,
    };
    let name = match path.file_name().and_then(|n| n.to_str()) {
        Some(name) => name,
        None => return,
    };
    for i in (1..keep).rev() {
        let from = dir.join(format!("{name}.{i}"));
        let to = dir.join(format!("{name}.{}", i + 1));
        if from.exists() {
            let _ = std::fs::rename(&from, &to);
        }
    }
    let _ = std::fs::rename(path, dir.join(format!("{name}.1")));
}

/// Roll the live API log if it has outgrown `LOG_MAX_BYTES`.
fn rotate_debug_log() {
    rotate_log_file(&debug_log_path(), LOG_MAX_BYTES, LOG_KEEP_FILES);
}

/// Level filter: `RUST_LOG` wins, otherwise `debug_log=1` in setting.ini selects
/// debug, else info.
///
/// Without this the subscriber defaulted to INFO and the 15 `debug!` calls in the
/// codebase could never be switched on, so the log had no detail to diagnose with
/// while INFO chatter from every panel refresh filled it.
pub fn build_env_filter(debug: bool) -> tracing_subscriber::EnvFilter {
    use tracing_subscriber::EnvFilter;

    if let Ok(raw) = std::env::var("RUST_LOG") {
        if let Ok(filter) = EnvFilter::try_new(raw.trim()) {
            return filter;
        }
        eprintln!("[init_tracing] ignoring malformed RUST_LOG={raw:?}");
    }

    // Third-party crates are unusably chatty at debug; pin them to warn.
    let base = if debug { "debug" } else { "info" };
    EnvFilter::new(format!(
        "{base},hyper=warn,hyper_util=warn,reqwest=warn,sqlx=warn,sea_orm=warn,sea_orm_migration=warn"
    ))
}

/// Write a line to both console and the debug log file — only when debug_log=1 in setting.ini.
/// In production (debug_log=0), this is a complete no-op — zero overhead.
/// Uses tracing-compatible format: YYYY-MM-DDTHH:MM:SS.ffffffZ  INFO t3_webview_api: msg
pub(crate) fn debug_log(msg: &str) {
    if !crate::ini_config::read_debug_log_flag() {
        return;
    }
    let ts = chrono::Utc::now().format("%Y-%m-%dT%H:%M:%S%.6fZ");
    let line = format!("{}  INFO t3_webview_api: {}", ts, msg);
    println!("{}", line);
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(debug_log_path())
    {
        let _ = std::io::Write::write_all(&mut f, line.as_bytes());
        let _ = std::io::Write::write_all(&mut f, b"\n");
    }
}

/// Initialize tracing: console always, plus the rotation-capped file when
/// debug_log=1 in setting.ini. Safe to call more than once; later calls no-op.
pub(crate) fn init_tracing() {
    static INIT: std::sync::Once = std::sync::Once::new();
    INIT.call_once(|| {
        let debug = crate::ini_config::read_debug_log_flag();
        let filter = build_env_filter(debug);

        let writer = if debug {
            rotate_debug_log();
            let path = debug_log_path();
            match std::fs::OpenOptions::new().create(true).append(true).open(&path) {
                Ok(file) => {
                    // Non-blocking: a full or slow disk must never stall a request
                    // thread. The guard keeps the writer thread alive.
                    let (non_blocking, guard) = tracing_appender::non_blocking(file);
                    if LOG_GUARD.set(guard).is_err() {
                        eprintln!("[init_tracing] log guard already set");
                    }
                    Some(non_blocking)
                }
                Err(err) => {
                    eprintln!("[init_tracing] cannot open {}: {err}", path.display());
                    None
                }
            }
        } else {
            None
        };

        let builder = tracing_subscriber::fmt()
            .with_ansi(false)
            .with_env_filter(filter);
        let installed = match writer {
            Some(writer) => builder.with_writer(writer).try_init().is_ok(),
            None => builder.try_init().is_ok(),
        };
        if !installed {
            eprintln!("[init_tracing] tracing subscriber was already installed");
        }
    });
}
/// Axum middleware that propagates an incoming `X-Flow-Id` header to the response.
/// If the request carries no such header, the response is unchanged.
async fn propagate_flow_id(req: Request, next: Next) -> Response {
    static X_FLOW_ID: HeaderName = HeaderName::from_static("x-flow-id");

    let flow_id = req
        .headers()
        .get(&X_FLOW_ID)
        .cloned();

    let mut resp = next.run(req).await;

    if let Some(v) = flow_id {
        resp.headers_mut().insert(X_FLOW_ID.clone(), v);
    }

    resp
}

/// Returns the server's current local time as an ISO-8601 string (no timezone suffix).
/// The frontend uses this to align query windows with the server's clock, regardless
/// of whether the client is in a different timezone.
async fn server_time_handler() -> Json<serde_json::Value> {
    let now = chrono::Local::now();
    Json(serde_json::json!({
        "server_time": now.format("%Y-%m-%dT%H:%M:%S").to_string(),
        "utc_offset_seconds": now.offset().local_minus_utc(),
    }))
}

fn routes_wasm() -> Router {
    Router::new().nest_service(
        "/",
        get_service(ServeDir::new(
            crate::eez_studio::data_root().join("resources").join("eez-studio-wasm")
        )).handle_error(|_| async move {
            (StatusCode::INTERNAL_SERVER_ERROR, "internal server error")
        }),
    )
}

fn routes_assets() -> Router {
    Router::new().nest_service(
        "/",
        get_service(ServeDir::new(
            crate::eez_studio::data_root().join("resources").join("eez-studio-assets")
        )).handle_error(|_| async move {
            (StatusCode::INTERNAL_SERVER_ERROR, "internal server error")
        }),
    )
}

/// Serves the generated documentation site (DocFX output) at `/docs/`.
/// Development: `DOCS_DIR=dist/docs`. Release: `./ResourceFile/webview/docs`.
fn routes_docs() -> Router {
    Router::new().nest_service(
        "/",
        get_service(ServeDir::new(DOCS_DIR.as_str())).handle_error(|_| async move {
            (StatusCode::INTERNAL_SERVER_ERROR, "internal server error")
        }),
    )
}

fn routes_static() -> Router {
    Router::new().nest_service(
        "/",
        get_service(ServeDir::new(SPA_DIR.as_str())).handle_error(|_| async move {
            (StatusCode::INTERNAL_SERVER_ERROR, "internal server error")
        }),
    )
}

async fn health_check_handler() -> &'static str {
    "T3000 WebView Service OK"
}

static SKIP_GENERAL_MIGRATIONS: AtomicBool = AtomicBool::new(false);

pub fn set_skip_general_migrations(skip: bool) {
    SKIP_GENERAL_MIGRATIONS.store(skip, Ordering::SeqCst);
}

// This function creates the application state and returns a router with all of the routes for the API.
pub async fn create_app(app_state: AppState) -> Result<Router, Box<dyn Error>> {
    let cors = CorsLayer::new()
        .allow_methods(Any)
        .allow_headers(Any)
        .allow_origin(Any);

    Ok(Router::new()
        .nest(
            "/api",
            modbus_register_routes()
                .merge(user_routes())
                .merge(file_routes())
                .merge(crate::logging::routes::log_routes())
                .route("/health", get(health_check_handler)),
        )
        .with_state(app_state)
        .fallback_service(routes_static())
        .layer(cors))
}

// Enhanced T3000 application router with both original and T3000 device routes
pub async fn create_t3_app(app_state: T3AppState) -> Result<Router, Box<dyn Error>> {
    let cors = CorsLayer::new()
        .allow_methods(Any)
        .allow_headers(Any)
        .allow_origin(Any);

    // Create original AppState from T3AppState for compatibility with original routes
    let original_state = AppState {
        conn: app_state.conn.clone(),
    };

    // Start heartbeat task for server/client registry
    crate::server_db::registry_service::start_heartbeat_task(app_state.clone());

    Ok(Router::new()
        .nest(
            "/api",
            // Original routes with original AppState
            modbus_register_routes()
                .merge(user_routes())
                .merge(file_routes())
                .merge(crate::logging::routes::log_routes())
                .route("/health", get(health_check_handler))
                .with_state(original_state)
                .merge(
                    // Data Sync Metadata API routes with T3AppState
                    crate::server_db::data_sync_endpoints::create_sync_status_routes()
                        .with_state(app_state.clone())
                )
        )
        // T3000 device routes with T3AppState
        .nest("/api/t3_device", t3_device_routes())
        // T3000 FFI API routes with T3AppState
        .merge(crate::t3_device::ffi_api_service::create_ffi_api_routes())
        // Bridge API for EEZ Studio web frontend file operations
        .merge(crate::eez_studio::bridge_routes(Router::<T3AppState>::new()))
        // Database Management routes with T3AppState
        .merge(crate::server_db::endpoints::server_db_routes())
        // Application Configuration API routes
        .merge(crate::server_db::config_api::config_routes())
        // Database Backend Configuration API routes
        .merge(crate::server_db::db_backend_routes::db_backend_routes())
        // Server DB Status route (server/client mode)
        .merge(crate::web_routing::server_db_routes())
        // Server/Client Registry routes (heartbeat + listing)
        .merge(crate::server_db::registry_service::registry_routes())
        // Sync Health + Event Log routes
        .merge(crate::server_db::sync_health::sync_health_routes())
        // Developer Tools routes
        .nest("/api/develop", crate::t3_develop::create_develop_routes())
        // Flow log routes
        .merge(crate::logging::flow_api::flow_routes())
        // Haystack Tags API routes (v2)
        .merge(crate::haystack::tags_routes::create_haystack_tags_routes())
        // Haystack Auto-tagging routes (v3)
        .merge(crate::haystack::auto_tagging_routes::create_auto_tagging_routes())
        // FDD (Fault Detection & Diagnostics) routes
        .merge(crate::fdd::routes::create_fdd_routes())
        // MCP Server routes (JSON-RPC over HTTP)
        .merge(crate::mcp::server::create_mcp_routes())
        // AI Chat routes (SSE streaming + tool-call loop)
        .merge(crate::ai::create_ai_routes())
        // Report an Issue (self-check, draft, bundle, send) + local docs search
        .merge(crate::support::create_support_routes())
        // Point Sets API routes (DB-backed)
        .merge(crate::t3_device::routes::point_sets_routes::create_point_sets_routes())
        // Server local-time endpoint (for client timezone alignment)
        .route("/api/server/time", get(server_time_handler))
        // Build identity (AppConfig.props -> action 23): title/exe/version/locale for the web UI
        .merge(crate::app_config::app_config_routes())
        // Real-time trend data routes - TEMPORARILY DISABLED
        // .nest("/api", crate::t3_device::routes::trend_routes::trend_data_routes())
        .with_state(app_state)
        // Serve WASM runtimes & font assets from the Rust resource tree (not public/)
        .nest("/eez-studio-wasm", routes_wasm())
        .nest("/eez-studio-assets", routes_assets())
        // Generated documentation site: /docs/... (DOCS_DIR)
        .nest("/docs", routes_docs())
        .fallback_service(routes_static())
        .layer(middleware::from_fn(propagate_flow_id))
        // Access log + a span carrying the flow id, method and path. The span is
        // what lets one request's lines be grepped together; without it every
        // "Refreshing all inputs - Serial: 123" was an orphan. Response lines
        // stay at debug so an info-level log is not flooded with 200s.
        .layer(
            TraceLayer::new_for_http()
                .make_span_with(|req: &Request| {
                    let flow = req
                        .headers()
                        .get("x-flow-id")
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or("-");
                    tracing::info_span!(
                        "http",
                        flow = %flow,
                        method = %req.method(),
                        path = %req.uri().path()
                    )
                })
                .on_response(DefaultOnResponse::new().level(tracing::Level::DEBUG))
                .on_failure(DefaultOnFailure::new().level(tracing::Level::ERROR)),
        )
        .layer(cors))
}

pub async fn server_start(
    flow_opt: Option<(crate::logging::flow::FlowHandle, sea_orm::DatabaseConnection)>,
) -> Result<(), Box<dyn Error>> {
    use crate::logging::logger::ServiceLogger;

    // Initialize service logger - route to API log category
    let mut logger = ServiceLogger::new("T3_Webview_API")
        .unwrap_or_else(|_| ServiceLogger::new("fallback_service").unwrap());

    logger.info("T3000 WebView HTTP API Service Starting on port 9103...");
    debug_log("T3000 WebView HTTP API Service Starting on port 9103...");
    init_tracing();

    // Load environment variables from .env file
    dotenvy::dotenv().ok();
    logger.info("Environment variables loaded");

    if SKIP_GENERAL_MIGRATIONS.load(Ordering::SeqCst) {
        logger.info("Skipping general migrations (T3-only startup mode)");
    } else {
        // Smart migration system: only run if there are pending migrations
        let t_mig = std::time::Instant::now();
        match crate::utils::run_migrations_if_pending().await {
            Ok(_) => {
                if let Some((ref fh, ref db)) = flow_opt {
                    fh.step(db, "migrations", "info", "db", "ok",
                        t_mig.elapsed().as_millis() as i64, "schema verified — all migrations applied", None).await;
                }
            },
            Err(e) => {
                logger.error(&format!("Migration check/execution failed: {:?}", e));
                if let Some((ref fh, ref db)) = flow_opt {
                    fh.step(db, "migrations", "error", "db", "error",
                        t_mig.elapsed().as_millis() as i64, &e.to_string(), None).await;
                    fh.done(db, "error").await;
                }
                return Err(e);
            }
        }
    }

    // Create the enhanced T3000 application state
    let t_state = std::time::Instant::now();
    let state = match create_t3_app_state().await {
        Ok(state) => {
            logger.info("T3000 application state created");
            if let Some((ref fh, ref db)) = flow_opt {
                fh.step(db, "app_state", "info", "db", "ok",
                    t_state.elapsed().as_millis() as i64,
                    &format!("center_db={} role={}", state.server_db_connected, state.server_db_role),
                    None).await;
            }
            // Emit a STARTUP activity-log entry now that the DB is ready
            {
                use crate::logging::service::emit_app_log;
                let db = state.conn.lock().await;
                emit_app_log(
                    &db,
                    "info",
                    "STARTUP",
                    Some("server"),
                    None,
                    "T3000 WebView server started",
                    None,
                ).await;
            }
            state
        },
        Err(e) => {
            logger.error(&format!("Failed to create T3000 application state: {:?}", e));
            if let Some((ref fh, ref db)) = flow_opt {
                fh.step(db, "app_state", "error", "db", "error",
                    t_state.elapsed().as_millis() as i64, &e.to_string(), None).await;
                fh.done(db, "error").await;
            }
            return Err(e);
        }
    };

    // Initialize global server DB writer for FFI dual-write support
    // Use server_db_connected (not server_db_enabled) — only activate replication
    // when the actual server DB connection succeeded. If MSSQL timed out and
    // we fell back to local SQLite, server_db_connected=false, so replication
    // is skipped to prevent self-replication and SQLite deadlocks.
    crate::server_db_writer::init_server_db_writer(
        state.t3_device_conn.clone(),
        state.mssql_pool.clone(),
        state.server_db_role.clone(),
        state.server_db_connected, // only true when center DB actually connected
    );
    if state.server_db_connected {
        logger.info(&format!(
            "Server DB writer initialized (role={}, center DB connected)",
            state.server_db_role
        ));
        if let Some((ref fh, ref db)) = flow_opt {
            fh.step(db, "server_db_writer", "info", "lib", "ok", 0,
                &format!("server DB writer active, role={}", state.server_db_role), None).await;
        }
    } else if state.server_db_enabled {
        logger.warn(&format!(
            "Server DB enabled in INI but center DB unreachable — replication disabled (role={})",
            state.server_db_role
        ));
        // Pause FFI sampling so no data is written to SQLite when center DB is expected
        crate::app_state::set_sampling_paused("Center DB unreachable at startup");
        logger.warn("Sampling paused: center DB unreachable at startup");
        if let Some((ref fh, ref db)) = flow_opt {
            fh.step(db, "server_db_writer", "warn", "lib", "warn", 0,
                &format!("center DB unreachable, replication disabled, role={}", state.server_db_role), None).await;
        }
    } else {
        if let Some((ref fh, ref db)) = flow_opt {
            fh.step(db, "server_db_writer", "info", "lib", "skip", 0,
                "center DB not enabled, local-only mode", None).await;
        }
    }

    // Create the application with T3000 device routes
    let t_router = std::time::Instant::now();
    let app = match create_t3_app(state.clone()).await {
        Ok(app) => {
            logger.info("Application router created");
            if let Some((ref fh, ref db)) = flow_opt {
                fh.step(db, "router_create", "info", "lib", "ok",
                    t_router.elapsed().as_millis() as i64, "HTTP routes registered — device, auth, trendlog, users, logs", None).await;
            }
            app
        },
        Err(e) => {
            logger.error(&format!("Failed to create application router: {:?}", e));
            if let Some((ref fh, ref db)) = flow_opt {
                fh.step(db, "router_create", "error", "lib", "error",
                    t_router.elapsed().as_millis() as i64, &e.to_string(), None).await;
                fh.done(db, "error").await;
            }
            return Err(e);
        }
    };

    // Get the server port from environment variable or default to 9103
    let server_port = env::var("PORT").unwrap_or_else(|_| "9103".to_string());
    logger.info(&format!("Server will bind to port: {}", server_port));

    // Bind the server to the specified port
    let t_bind = std::time::Instant::now();
    let listener = match TcpListener::bind(format!("0.0.0.0:{}", &server_port)).await {
        Ok(listener) => {
            logger.info(&format!("Server bound to 0.0.0.0:{}", server_port));
            if let Some((ref fh, ref db)) = flow_opt {
                fh.step(db, "bind_port", "info", "lib", "ok",
                    t_bind.elapsed().as_millis() as i64,
                    &format!("port {} open — API ready to accept requests", server_port), None).await;
                fh.done(db, "ok").await;
            }
            listener
        },
        Err(e) => {
            logger.error(&format!("Failed to bind server to port {}: {:?}", server_port, e));
            if let Some((ref fh, ref db)) = flow_opt {
                fh.step(db, "bind_port", "error", "lib", "error",
                    t_bind.elapsed().as_millis() as i64, &e.to_string(), None).await;
                fh.done(db, "error").await;
            }
            return Err(e.into());
        }
    };

    logger.info(&format!("T3000 WebView Service listening on {:?}", listener.local_addr()));

    // Print visible confirmation so user knows server is ready
    println!("Server is READY — listening on {:?}", listener.local_addr());
    debug_log(&format!("Server is READY — listening on {:?}", listener.local_addr()));
    println!("   Open http://localhost:{} in your browser", server_port);
    debug_log(&format!("   Open http://localhost:{} in your browser", server_port));

    // Start the server with graceful shutdown. The connect info (peer address) is
    // recorded so handlers can restrict host-only actions to loopback callers.
    match axum::serve(
        listener,
        app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
    )
        .with_graceful_shutdown(shutdown_signal_t3(state))
        .await {
        Ok(_) => {
            logger.info("Server stopped gracefully");
            Ok(())
        },
        Err(e) => {
            logger.error(&format!("Server error: {:?}", e));
            Err(e.into())
        }
    }
}
#[allow(dead_code)]
async fn shutdown_signal(state: AppState) {
    let (shutdown_tx, mut shutdown_rx) = mpsc::channel(1);

    // Store the sender in the SHUTDOWN_CHANNEL
    *SHUTDOWN_CHANNEL.lock().await = shutdown_tx;

    let ctrl_c = async {
        signal::ctrl_c()
            .await
            .expect("failed to install Ctrl+C handler");
    };

    #[cfg(unix)]
    let terminate = async {
        signal::unix::signal(signal::unix::SignalKind::terminate())
            .expect("failed to install signal handler")
            .recv()
            .await;
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
        _ = shutdown_rx.recv() => {}, // Listen for the shutdown signal
    }

    // Drop the database connection gracefully
    println!("->> SHUTTING DOWN: Closing database connection...");
    let _ = state.conn.lock().await; // Lock and drop the connection
}

async fn shutdown_signal_t3(state: T3AppState) {
    let (shutdown_tx, mut shutdown_rx) = mpsc::channel(1);

    // Store the sender in the SHUTDOWN_CHANNEL
    *SHUTDOWN_CHANNEL.lock().await = shutdown_tx;

    let ctrl_c = async {
        signal::ctrl_c()
            .await
            .expect("failed to install Ctrl+C handler");
    };

    #[cfg(unix)]
    let terminate = async {
        signal::unix::signal(signal::unix::SignalKind::terminate())
            .expect("failed to install signal handler")
            .recv()
            .await;
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
        _ = shutdown_rx.recv() => {}, // Listen for the shutdown signal
    }

    // Drop the database connections gracefully
    println!("->> SHUTTING DOWN: Closing database connections...");
    let _ = state.conn.lock().await; // Lock and drop the original connection
    if let Some(ref t3_device_conn) = state.t3_device_conn {
        let _ = t3_device_conn.lock().await; // Lock and drop the T3 device connection if available
    }
}
