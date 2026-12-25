//! Bridge API — file system operations for the EEZ Studio web frontend.
//! Replaces Node.js `fs` in the browser by routing through the Rust backend.

pub mod font_extract;
pub mod bacnet_api_mock;
pub mod parse_squareline;
pub mod lvgl_img_extract;

use axum::{
    body::Bytes,
    extract::{Path, Query, State},
    http::{header, HeaderMap, Method, StatusCode},
    response::{IntoResponse, Response},
    routing::{any, delete, get, patch, post, put},
    Json, Router,
};
use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path as FsPath, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use tokio::fs;
use tracing::{error, info, warn};

use crate::app_state::T3AppState;

////////////////////////////////////////////////////////////////////////////////
// Types
////////////////////////////////////////////////////////////////////////////////

#[derive(Debug, Deserialize)]
struct PathQuery {
    path: String,
}

#[derive(Debug, Deserialize)]
struct MakeFolderBody {
    path: String,
}

#[derive(Debug, Serialize)]
struct FileExistsResponse {
    exists: bool,
}

#[derive(Debug, Serialize)]
struct FileSizeResponse {
    size: u64,
}

#[derive(Debug, Serialize)]
struct IsDirectoryResponse {
    is_directory: bool,
}

/// Combined stat response — avoids separate file-size + is-directory calls
#[derive(Debug, Serialize)]
struct StatResponse {
    exists: bool,
    size: u64,
    is_directory: bool,
}

#[derive(Debug, Serialize)]
struct FileEntry {
    name: String,
    is_directory: bool,
}

#[derive(Debug, Serialize)]
struct ListFilesDetailedResponse {
    entries: Vec<FileEntry>,
}

#[derive(Debug, Deserialize)]
struct DeleteRecursiveQuery {
    path: String,
    #[serde(default)]
    force: bool,
    /// Opt-in for deleting project data (see `guard_project_delete`).
    #[serde(default, rename = "allowProject", alias = "allow_project")]
    allow_project: bool,
}

#[derive(Debug, Deserialize)]
struct DeleteFileQuery {
    path: String,
    /// Opt-in for deleting project data (see `guard_project_delete`).
    #[serde(default, rename = "allowProject", alias = "allow_project")]
    allow_project: bool,
}

////////////////////////////////////////////////////////////////////////////////
// Helpers
////////////////////////////////////////////////////////////////////////////////

lazy_static::lazy_static! {
    /// Absolute folders the local user chose in a native picker dialog. A drive
    /// path is honoured only when it lies under one of these **and** the caller
    /// is on the host machine (the bridge is reachable over the network).
    static ref PICKED_ROOTS: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
}

/// Allow later bridge calls to reach `dir`, which the local user picked.
pub fn remember_picked_root(dir: &FsPath) {
    if !dir.is_absolute() || dir.components().any(|c| matches!(c, std::path::Component::ParentDir)) {
        return;
    }
    let mut roots = PICKED_ROOTS.lock().unwrap_or_else(|e| e.into_inner());
    if !roots.iter().any(|root| root == dir) {
        roots.push(dir.to_path_buf());
    }
}

fn is_picked_path(path: &FsPath) -> bool {
    PICKED_ROOTS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .any(|root| path.starts_with(root))
}

/// A path component that `PathBuf::push` would treat as a new absolute or
/// drive-relative path (e.g. `C:` on Windows), discarding everything before it.
fn component_escapes(part: &std::ffi::OsStr) -> bool {
    let as_path = FsPath::new(part);
    as_path.has_root()
        || as_path.is_absolute()
        || (cfg!(windows) && part.to_string_lossy().contains(':'))
}

/// Resolve a user-supplied path to an absolute path under
/// `ResourceFile/webview/t3web/t3-eez`, or `None` when it must be refused.
///
/// Leading `/` and `\` are virtual-root markers and are stripped. `..` is
/// capped at the root (the LVGL WASM runtime prepends a virtual `/wasm/`
/// prefix). A drive or UNC path is accepted only when it lies under a folder
/// the local user picked through a native dialog (`remember_picked_root`);
/// every other result must stay under `base`.
pub fn resolve_path(base: &str, user_path: &str) -> Option<PathBuf> {
    resolve_path_for(base, user_path, true)
}

/// `resolve_path`, with the picked-folder escape hatch usable only when
/// `allow_picked` is true (the caller is on the host machine).
fn resolve_path_for(base: &str, user_path: &str, allow_picked: bool) -> Option<PathBuf> {
    use std::path::Component;

    let root = PathBuf::from(base);
    let cleaned = FsPath::new(user_path.trim_start_matches(['/', '\\']));

    if cleaned.has_root() || cleaned.components().any(|c| matches!(c, Component::Prefix(_))) {
        // Drive-relative (`C:file`) and `..` forms are never valid here.
        if !allow_picked || !cleaned.is_absolute() {
            return None;
        }
        let mut absolute = PathBuf::new();
        for component in cleaned.components() {
            match component {
                Component::Prefix(_) | Component::RootDir => absolute.push(component),
                Component::CurDir => {}
                Component::ParentDir => return None,
                Component::Normal(part) => {
                    if component_escapes(part) {
                        return None;
                    }
                    absolute.push(part);
                }
            }
        }
        return if is_picked_path(&absolute) { Some(absolute) } else { None };
    }

    let mut relative = PathBuf::new();
    for component in cleaned.components() {
        match component {
            Component::ParentDir => {
                relative.pop();
            }
            Component::CurDir => {}
            Component::Normal(part) => {
                if component_escapes(part) {
                    return None;
                }
                relative.push(part);
            }
            Component::Prefix(_) | Component::RootDir => return None,
        }
    }

    let resolved = root.join(&relative);
    if resolved.starts_with(&root) {
        Some(resolved)
    } else {
        None
    }
}

/// `resolve_path` against `data_root()`; a picked folder only for a host caller.
fn resolve_in_data_root(user_path: &str, allow_picked: bool) -> Option<PathBuf> {
    let resolved = resolve_path_for(&data_root().to_string_lossy(), user_path, allow_picked);
    if resolved.is_none() {
        warn!("refusing bridge path outside the design root: {}", user_path);
    }
    resolved
}

/// Whether the bridge request comes from the host machine.
fn bridge_caller_is_host(
    peer: Option<axum::extract::ConnectInfo<std::net::SocketAddr>>,
    headers: &HeaderMap,
) -> bool {
    let addr = peer.map(|axum::extract::ConnectInfo(addr)| addr);
    crate::local_operator::caller_is_host(addr, headers)
}

/// Data root for the EEZ Studio bridge: `<T3000 root>/ResourceFile/webview/t3web/t3-eez`.
///
/// The T3000 root is the folder that holds the running executable — `T3000.exe`
/// when this code runs as `t3_webview_api.dll`, `run_server.exe` when it runs as
/// the dev server. `T3_RUNTIME_PATH` overrides it. The process working
/// directory is never consulted, so the answer is the same however the app was
/// started (shortcut, service, Explorer double-click).
///
/// Resolution order:
///   1. `T3_RUNTIME_PATH` (or its legacy spelling `TEMCO_T3000_PATH`), when it contains the
///      assets.
///   2. The executable's folder, then one level above it — dev binaries live in
///      `target/<profile>/examples` or `/deps` while `build.rs` stages the assets
///      in `target/<profile>`.
///   3. `constants::get_t3000_runtime_path()` (dev output dir, else its own
///      fallback), used only to create the tree when nothing exists yet.
pub fn data_root() -> PathBuf {
    let rel = FsPath::new(crate::constants::T3WEB_REL_DIR).join("t3-eez");

    for key in [
        crate::constants::RUNTIME_PATH_ENV,
        crate::constants::LEGACY_RUNTIME_PATH_ENV,
    ] {
        if let Some(root) = std::env::var_os(key) {
            let candidate = PathBuf::from(root).join(&rel);
            if candidate.is_dir() {
                return candidate;
            }
        }
    }

    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            for root in [dir.to_path_buf(), dir.join("..")] {
                let candidate = root.join(&rel);
                if candidate.is_dir() {
                    return candidate;
                }
            }
        }
    }

    crate::constants::get_t3000_runtime_path().join(rel)
}

////////////////////////////////////////////////////////////////////////////////
// Data-loss guard
////////////////////////////////////////////////////////////////////////////////

/// A project is a folder holding `<name>.eez-project`, so this extension marks project data.
const PROJECT_FILE_EXTENSION: &str = ".eez-project";

fn is_project_file(path: &std::path::Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .map(|name| name.to_lowercase().ends_with(PROJECT_FILE_EXTENSION))
        .unwrap_or(false)
}

/// First `*.eez-project` inside `dir`, if any.
///
/// A project sits one level deep (`project/<name>/<name>.eez-project`), but a half-finished create can nest,
/// so two extra levels are scanned. Bounded in both directions (depth and entries visited) because this runs
/// inside a request handler and a runaway walk would be worse than a missed guard.
fn find_project_file(dir: &std::path::Path) -> Option<PathBuf> {
    const MAX_DEPTH: usize = 4;
    const MAX_ENTRIES: usize = 5_000;

    let mut queue = vec![(dir.to_path_buf(), 0usize)];
    let mut visited = 0usize;

    while let Some((current, depth)) = queue.pop() {
        let entries = match std::fs::read_dir(&current) {
            Ok(entries) => entries,
            Err(_) => continue,
        };

        for entry in entries.flatten() {
            visited += 1;
            if visited > MAX_ENTRIES {
                return None;
            }

            let path = entry.path();
            let is_dir = entry.file_type().map(|kind| kind.is_dir()).unwrap_or(false);
            if is_dir {
                // `MAX_DEPTH` is how far we *descend*: a project is `project/<name>/<name>.eez-project`
                // (two levels), and a half-finished create can nest once more. Off-by-one here is a silent
                // hole — the guard would miss project data and delete it — so the bound is pinned by a test.
                if depth < MAX_DEPTH {
                    queue.push((path, depth + 1));
                }
            } else if is_project_file(&path) {
                return Some(path);
            }
        }
    }

    None
}

/// Refuses a destructive request that would remove project data unless the caller opted in.
///
/// `delete-recursive` is a plain `remove_dir_all` with no staging and no backup, and that is how an existing
/// project folder was destroyed once: the designer's create hand-off cleaned up its target folder on retry,
/// and the caller's name collided with a project that already existed. The frontend now checks ownership
/// before cleaning anything up; this is the defence in depth, so a *future* caller mistake is a 409 instead of
/// lost work. Deleting project data has to be explicit (`allowProject=true`), and the deliberate call sites
/// (hub → Delete, EEZ → Remove project) do pass it.
///
/// Public so the guard tests in `tests/eez_studio_delete_guard.rs` can call it.
pub fn guard_project_delete(
    full_path: &std::path::Path,
    allow_project: bool,
) -> Result<(), (StatusCode, String)> {
    if allow_project {
        return Ok(());
    }

    let project_file = if full_path.is_dir() {
        find_project_file(full_path)
    } else if is_project_file(full_path) {
        Some(full_path.to_path_buf())
    } else {
        None
    };

    match project_file {
        Some(file) => {
            let message = format!(
                "refusing to delete project data ({}) — pass allowProject=true to confirm",
                file.display()
            );
            error!("delete guard: {}", message);
            Err((StatusCode::CONFLICT, message))
        }
        None => Ok(()),
    }
}

////////////////////////////////////////////////////////////////////////////////
// Handlers
////////////////////////////////////////////////////////////////////////////////

/// Refuse the targets whose removal breaks the installation or the machine.
///
/// Projects can live in a folder the user picked anywhere on disk (the EEZ wizard
/// deletes its own `location/name` folder), so this is not a sandbox — it only
/// stops the handful of paths that must never be removed: drive roots, the
/// WebView data roots and everything above them, the Windows tree, and the
/// Program Files folders themselves (their *contents* include our install, whose
/// project folders are legitimate targets).
pub fn guard_destructive_target(path: &FsPath) -> Result<(), (StatusCode, String)> {
    let refuse = |why: &str| {
        warn!("destructive guard refused {}: {}", path.display(), why);
        Err((StatusCode::BAD_REQUEST, why.to_string()))
    };

    // A drive root ("C:\") has no file name.
    if path.file_name().is_none() {
        return refuse("refusing to remove a drive root");
    }

    for root in [data_root(), hvac_root()] {
        if root.starts_with(path) {
            return refuse("refusing to remove a folder the WebView needs");
        }
    }

    // The structural folders inside the data root: removing one takes every
    // project (or the runtime assets) with it.
    let data_root = data_root();
    for name in ["project", "userData", "resources"] {
        if path == data_root.join(name) {
            return refuse("refusing to remove a WebView data folder");
        }
    }

    if let Some(windir) = std::env::var_os("SystemRoot") {
        if path.starts_with(FsPath::new(&windir)) {
            return refuse("refusing to remove a Windows system folder");
        }
    }
    for var in ["ProgramFiles", "ProgramFiles(x86)"] {
        if let Some(dir) = std::env::var_os(var) {
            if path == FsPath::new(&dir) {
                return refuse("refusing to remove a Program Files folder");
            }
        }
    }

    Ok(())
}

/// Write a file through a sibling temp file and a rename.
///
/// `fs::write` truncates first, so a crash, power loss or full disk in the middle
/// of a save left a half-written `.eez-project` — the user's whole project gone.
/// The rename is atomic on both NTFS and POSIX, and the temp name keeps the
/// original extension so an interrupted run leaves nothing that looks like a
/// real project folder.
pub async fn write_atomic(full_path: &FsPath, bytes: &[u8]) -> std::io::Result<()> {
    let parent = full_path.parent().ok_or_else(|| {
        std::io::Error::new(std::io::ErrorKind::InvalidInput, "path has no parent")
    })?;
    fs::create_dir_all(parent).await?;

    let mut tmp_name = full_path
        .file_name()
        .map(|n| n.to_os_string())
        .unwrap_or_default();
    tmp_name.push(format!(".tmp{}", std::process::id()));
    let tmp_path = parent.join(tmp_name);

    fs::write(&tmp_path, bytes).await?;
    if let Err(e) = fs::rename(&tmp_path, full_path).await {
        let _ = fs::remove_file(&tmp_path).await;
        return Err(e);
    }
    Ok(())
}

async fn read_text_file(
    Query(q): Query<PathQuery>,
    peer: Option<axum::extract::ConnectInfo<std::net::SocketAddr>>,
    headers: HeaderMap,
) -> Result<String, StatusCode> {
    let host = bridge_caller_is_host(peer, &headers);
    let full_path = resolve_in_data_root(&q.path, host).ok_or(StatusCode::FORBIDDEN)?;
    info!("read_text_file: raw={} → resolved={}", q.path, full_path.display());
    match fs::read_to_string(&full_path).await {
        Ok(content) => Ok(content),
        Err(e) => {
            error!("read_text_file failed: {} — {:?}", full_path.display(), e);
            Err(StatusCode::NOT_FOUND)
        }
    }
}

async fn read_file(
    Query(q): Query<PathQuery>,
    peer: Option<axum::extract::ConnectInfo<std::net::SocketAddr>>,
    headers: HeaderMap,
) -> Result<(axum::http::HeaderMap, Vec<u8>), StatusCode> {
    let host = bridge_caller_is_host(peer, &headers);
    let full_path = resolve_in_data_root(&q.path, host).ok_or(StatusCode::FORBIDDEN)?;
    match fs::read(&full_path).await {
        Ok(data) => {
            let mime = mime_guess::from_path(&full_path).first_or_octet_stream();
            let mut headers = axum::http::HeaderMap::new();
            headers.insert(
                axum::http::header::CONTENT_TYPE,
                mime.to_string().parse().unwrap(),
            );
            Ok((headers, data))
        }
        Err(e) => {
            error!("read_file failed: {} — {:?}", full_path.display(), e);
            Err(StatusCode::NOT_FOUND)
        }
    }
}

async fn write_file(
    Query(q): Query<PathQuery>,
    peer: Option<axum::extract::ConnectInfo<std::net::SocketAddr>>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Result<StatusCode, StatusCode> {
    let host = bridge_caller_is_host(peer, &headers);
    let full_path = resolve_in_data_root(&q.path, host).ok_or(StatusCode::FORBIDDEN)?;
    match write_atomic(&full_path, &body).await {
        Ok(_) => {
            info!("write_file: {} ({} bytes)", full_path.display(), body.len());
            Ok(StatusCode::OK)
        }
        Err(e) => {
            error!("write_file failed: {} — {:?}", full_path.display(), e);
            Err(StatusCode::INTERNAL_SERVER_ERROR)
        }
    }
}

async fn write_text_file(
    Query(q): Query<PathQuery>,
    peer: Option<axum::extract::ConnectInfo<std::net::SocketAddr>>,
    headers: HeaderMap,
    body: String,
) -> Result<StatusCode, StatusCode> {
    let host = bridge_caller_is_host(peer, &headers);
    let full_path = resolve_in_data_root(&q.path, host).ok_or(StatusCode::FORBIDDEN)?;
    match write_atomic(&full_path, body.as_bytes()).await {
        Ok(_) => {
            info!("write_text_file: {} ({} chars)", full_path.display(), body.len());
            Ok(StatusCode::OK)
        }
        Err(e) => {
            error!("write_text_file failed: {} — {:?}", full_path.display(), e);
            Err(StatusCode::INTERNAL_SERVER_ERROR)
        }
    }
}

async fn make_folder(
    peer: Option<axum::extract::ConnectInfo<std::net::SocketAddr>>,
    headers: HeaderMap,
    Json(body): Json<MakeFolderBody>,
) -> Result<StatusCode, StatusCode> {
    info!("bridge_api::make_folder called: path={}", body.path);
    let host = bridge_caller_is_host(peer, &headers);
    let full_path = resolve_in_data_root(&body.path, host).ok_or(StatusCode::FORBIDDEN)?;
    match fs::create_dir_all(&full_path).await {
        Ok(_) => {
            info!("make_folder: {}", full_path.display());
            Ok(StatusCode::OK)
        }
        Err(e) => {
            error!("make_folder failed: {} — {:?}", full_path.display(), e);
            Err(StatusCode::INTERNAL_SERVER_ERROR)
        }
    }
}

async fn file_exists(
    Query(q): Query<PathQuery>,
    peer: Option<axum::extract::ConnectInfo<std::net::SocketAddr>>,
    headers: HeaderMap,
) -> Json<FileExistsResponse> {
    let host = bridge_caller_is_host(peer, &headers);
    let Some(full_path) = resolve_in_data_root(&q.path, host) else {
        return Json(FileExistsResponse { exists: false });
    };
    let exists = fs::metadata(&full_path).await.map(|m| m.is_file() || m.is_dir()).unwrap_or(false);
    Json(FileExistsResponse { exists })
}

async fn delete_file(
    Query(q): Query<DeleteFileQuery>,
    peer: Option<axum::extract::ConnectInfo<std::net::SocketAddr>>,
    headers: HeaderMap,
) -> Result<StatusCode, (StatusCode, String)> {
    let host = bridge_caller_is_host(peer, &headers);
    let full_path = resolve_in_data_root(&q.path, host)
        .ok_or((StatusCode::FORBIDDEN, "path is outside the design folder".to_string()))?;
    guard_destructive_target(&full_path)?;
    guard_project_delete(&full_path, q.allow_project)?;
    // Try file first, then empty directory
    match fs::remove_file(&full_path).await {
        Ok(_) => {
            info!("delete_file: {}", full_path.display());
            Ok(StatusCode::OK)
        }
        Err(e) => {
            if e.kind() == std::io::ErrorKind::NotFound {
                Ok(StatusCode::OK) // idempotent
            } else {
                // Might be a directory — try remove_dir (only works if empty)
                match fs::remove_dir(&full_path).await {
                    Ok(_) => {
                        info!("delete_file (dir): {}", full_path.display());
                        Ok(StatusCode::OK)
                    }
                    Err(e2) => {
                        error!("delete_file failed: {} — {:?}", full_path.display(), e2);
                        Err((
                            StatusCode::INTERNAL_SERVER_ERROR,
                            format!("delete_file failed: {}", e2),
                        ))
                    }
                }
            }
        }
    }
}

async fn list_files(
    Query(q): Query<PathQuery>,
    peer: Option<axum::extract::ConnectInfo<std::net::SocketAddr>>,
    headers: HeaderMap,
) -> Result<Json<Vec<String>>, StatusCode> {
    let host = bridge_caller_is_host(peer, &headers);
    let full_path = resolve_in_data_root(&q.path, host).ok_or(StatusCode::FORBIDDEN)?;
    let mut entries = Vec::new();
    if let Ok(mut dir) = fs::read_dir(&full_path).await {
        while let Ok(Some(entry)) = dir.next_entry().await {
            if let Ok(name) = entry.file_name().into_string() {
                entries.push(name);
            }
        }
    }
    Ok(Json(entries))
}

async fn file_size(
    Query(q): Query<PathQuery>,
    peer: Option<axum::extract::ConnectInfo<std::net::SocketAddr>>,
    headers: HeaderMap,
) -> Result<Json<FileSizeResponse>, StatusCode> {
    let host = bridge_caller_is_host(peer, &headers);
    let full_path = resolve_in_data_root(&q.path, host).ok_or(StatusCode::FORBIDDEN)?;
    match fs::metadata(&full_path).await {
        Ok(meta) => Ok(Json(FileSizeResponse { size: meta.len() })),
        Err(_) => Err(StatusCode::NOT_FOUND),
    }
}

async fn list_files_detailed(
    Query(q): Query<PathQuery>,
    peer: Option<axum::extract::ConnectInfo<std::net::SocketAddr>>,
    headers: HeaderMap,
) -> Result<Json<ListFilesDetailedResponse>, StatusCode> {
    let host = bridge_caller_is_host(peer, &headers);
    let full_path = resolve_in_data_root(&q.path, host).ok_or(StatusCode::FORBIDDEN)?;
    let mut entries = Vec::new();
    if let Ok(mut dir) = fs::read_dir(&full_path).await {
        while let Ok(Some(entry)) = dir.next_entry().await {
            if let Ok(name) = entry.file_name().into_string() {
                let is_dir = entry.file_type().await.map(|ft| ft.is_dir()).unwrap_or(false);
                entries.push(FileEntry { name, is_directory: is_dir });
            }
        }
    }
    Ok(Json(ListFilesDetailedResponse { entries }))
}

async fn delete_recursive(
    Query(q): Query<DeleteRecursiveQuery>,
    peer: Option<axum::extract::ConnectInfo<std::net::SocketAddr>>,
    headers: HeaderMap,
) -> Result<StatusCode, (StatusCode, String)> {
    let host = bridge_caller_is_host(peer, &headers);
    let full_path = resolve_in_data_root(&q.path, host)
        .ok_or((StatusCode::FORBIDDEN, "path is outside the design folder".to_string()))?;
    // Never remove project data by accident: the caller has to say it means to (see `guard_project_delete`).
    guard_destructive_target(&full_path)?;
    guard_project_delete(&full_path, q.allow_project)?;
    // force=true: don't error if path doesn't exist
    if q.force && fs::metadata(&full_path).await.is_err() {
        return Ok(StatusCode::OK);
    }
    match fs::remove_dir_all(&full_path).await {
        Ok(_) => {
            info!("delete_recursive: {}", full_path.display());
            Ok(StatusCode::OK)
        }
        Err(e) => {
            if q.force && e.kind() == std::io::ErrorKind::NotFound {
                Ok(StatusCode::OK)
            } else {
                error!("delete_recursive failed: {} — {:?}", full_path.display(), e);
                Err((StatusCode::INTERNAL_SERVER_ERROR, format!("delete_recursive failed: {}", e)))
            }
        }
    }
}

async fn stat_file(
    Query(q): Query<PathQuery>,
    peer: Option<axum::extract::ConnectInfo<std::net::SocketAddr>>,
    headers: HeaderMap,
) -> Json<StatResponse> {
    let host = bridge_caller_is_host(peer, &headers);
    let Some(full_path) = resolve_in_data_root(&q.path, host) else {
        return Json(StatResponse { exists: false, size: 0, is_directory: false });
    };
    match fs::metadata(&full_path).await {
        Ok(meta) => Json(StatResponse {
            exists: true,
            size: meta.len(),
            is_directory: meta.is_dir(),
        }),
        Err(_) => Json(StatResponse {
            exists: false,
            size: 0,
            is_directory: false,
        }),
    }
}

async fn is_directory(
    Query(q): Query<PathQuery>,
    peer: Option<axum::extract::ConnectInfo<std::net::SocketAddr>>,
    headers: HeaderMap,
) -> Json<IsDirectoryResponse> {
    let host = bridge_caller_is_host(peer, &headers);
    let Some(full_path) = resolve_in_data_root(&q.path, host) else {
        return Json(IsDirectoryResponse { is_directory: false });
    };
    let is_dir = fs::metadata(&full_path).await.map(|m| m.is_dir()).unwrap_or(false);
    Json(IsDirectoryResponse { is_directory: is_dir })
}

////////////////////////////////////////////////////////////////////////////////
// Proxy fetch — bypasses browser CORS by fetching server-side
////////////////////////////////////////////////////////////////////////////////

#[derive(Debug, Deserialize)]
struct ProxyFetchQuery {
    url: String,
}

/// Give up on a stalled download instead of hanging the request forever.
const PROXY_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(120);
/// Extension catalogs and model zips are big, but not unlimited.
const PROXY_MAX_BYTES: usize = 32 * 1024 * 1024;

const PROXY_MAX_REDIRECTS: usize = 10;

lazy_static::lazy_static! {
    // Redirects are followed by `proxy_get`, one checked hop at a time, so the
    // client itself never follows them. The system proxy is left enabled: a proxy
    // resolves the name itself, so `proxy_check_resolved` resolves and checks the
    // host before each request, and `PublicOnlyResolver` is the second gate for
    // the direct (no-proxy) case.
    static ref PROXY_CLIENT: reqwest::Client = reqwest::Client::builder()
        .timeout(PROXY_TIMEOUT)
        .redirect(reqwest::redirect::Policy::none())
        .dns_resolver(std::sync::Arc::new(PublicOnlyResolver))
        .build()
        .expect("catalog proxy http client");
}

fn proxy_allow_private() -> bool {
    std::env::var_os("T3_PROXY_ALLOW_PRIVATE").is_some()
}

struct PublicOnlyResolver;

impl reqwest::dns::Resolve for PublicOnlyResolver {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let host = name.as_str().to_string();
        Box::pin(async move {
            let addrs: Vec<std::net::SocketAddr> =
                tokio::net::lookup_host((host.as_str(), 0)).await?.collect();
            if !proxy_allow_private() {
                if let Some(bad) = addrs.iter().find(|a| is_blocked_ip(a.ip())) {
                    warn!("proxy_fetch: {} resolves to blocked address {}", host, bad.ip());
                    return Err(format!("{} resolves to a blocked address", host).into());
                }
            }
            if addrs.is_empty() {
                return Err(format!("{} did not resolve", host).into());
            }
            Ok(Box::new(addrs.into_iter()) as reqwest::dns::Addrs)
        })
    }
}

/// Resolve the host ourselves before sending, so a name that points at a private
/// address is refused even when the request goes through a system proxy — behind
/// a proxy the client never sees the address it actually connects to.
async fn proxy_check_resolved(url: &reqwest::Url) -> Result<(), StatusCode> {
    if proxy_allow_private() {
        return Ok(());
    }
    let Some(host) = url.host_str() else {
        return Err(StatusCode::FORBIDDEN);
    };
    if host.parse::<std::net::IpAddr>().is_ok() {
        return Ok(()); // literal IPs are classified by `proxy_url_allowed`
    }
    let port = url.port_or_known_default().unwrap_or(80);
    match tokio::net::lookup_host((host, port)).await {
        Ok(iter) => {
            let addrs: Vec<std::net::SocketAddr> = iter.collect();
            if addrs.is_empty() {
                warn!("proxy_fetch: {} did not resolve", host);
                return Err(StatusCode::BAD_GATEWAY);
            }
            if let Some(bad) = addrs.iter().find(|a| is_blocked_ip(a.ip())) {
                warn!("proxy_fetch: {} resolves to blocked address {}", host, bad.ip());
                return Err(StatusCode::FORBIDDEN);
            }
            Ok(())
        }
        Err(e) => {
            warn!("proxy_fetch: {} could not be resolved: {}", host, e);
            Err(StatusCode::BAD_GATEWAY)
        }
    }
}

/// One catalog fetch, checking the target and every redirect hop before it is
/// sent — the same rules whether the request goes direct or through the proxy.
async fn proxy_get(url: &str) -> Result<reqwest::Response, StatusCode> {
    let mut current = reqwest::Url::parse(url).map_err(|_| StatusCode::FORBIDDEN)?;
    for _ in 0..=PROXY_MAX_REDIRECTS {
        if !proxy_url_allowed(&current) {
            warn!("proxy_fetch: refused target {}", current);
            return Err(StatusCode::FORBIDDEN);
        }
        proxy_check_resolved(&current).await?;
        let resp = PROXY_CLIENT.get(current.clone()).send().await.map_err(|e| {
            error!("proxy_fetch failed: {} — {:?}", current, e);
            StatusCode::BAD_GATEWAY
        })?;
        if resp.status().is_redirection() {
            let next = resp
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|v| v.to_str().ok());
            if let Some(next) = next {
                match current.join(next) {
                    Ok(target) => {
                        current = target;
                        continue;
                    }
                    Err(_) => return Err(StatusCode::BAD_GATEWAY),
                }
            }
        }
        return Ok(resp);
    }
    warn!("proxy_fetch: too many redirects for {}", url);
    Err(StatusCode::BAD_GATEWAY)
}

/// Literal IP hosts are classified here; host names by `proxy_check_resolved`
/// (and `PublicOnlyResolver` when the connection is direct).
fn proxy_url_allowed(url: &reqwest::Url) -> bool {
    if !matches!(url.scheme(), "http" | "https") {
        return false;
    }
    if proxy_allow_private() {
        return url.host().is_some();
    }
    match url.host_str() {
        Some(host) => match host
            .trim_start_matches('[')
            .trim_end_matches(']')
            .parse::<std::net::IpAddr>()
        {
            Ok(ip) => !is_blocked_ip(ip),
            Err(_) => true,
        },
        None => false,
    }
}

fn is_blocked_ipv4(v4: std::net::Ipv4Addr) -> bool {
    let o = v4.octets();
    v4.is_loopback()
        || v4.is_private()
        || v4.is_link_local()
        || v4.is_unspecified()
        || v4.is_broadcast()
        || v4.is_documentation()
        || v4.is_multicast()
        || o[0] == 0
        || (o[0] == 100 && (o[1] & 0xc0) == 64)
        || (o[0] == 198 && (o[1] & 0xfe) == 18)
        || o[0] >= 240
}

fn is_blocked_ip(ip: std::net::IpAddr) -> bool {
    match ip {
        std::net::IpAddr::V4(v4) => is_blocked_ipv4(v4),
        std::net::IpAddr::V6(v6) => {
            let seg = v6.segments();
            let first = seg[0];
            // ::ffff:a.b.c.d (mapped), ::a.b.c.d (compatible) and 64:ff9b::a.b.c.d
            // (NAT64) all reach the embedded IPv4 address.
            let embedded_v4 = if seg[..5] == [0, 0, 0, 0, 0] && (seg[5] == 0 || seg[5] == 0xffff)
                || seg[..6] == [0x64, 0xff9b, 0, 0, 0, 0]
            {
                Some(std::net::Ipv4Addr::new(
                    (seg[6] >> 8) as u8,
                    seg[6] as u8,
                    (seg[7] >> 8) as u8,
                    seg[7] as u8,
                ))
            } else {
                None
            };
            if let Some(v4) = embedded_v4 {
                if is_blocked_ipv4(v4) {
                    return true;
                }
            }
            v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || (first & 0xfe00) == 0xfc00
                || (first & 0xffc0) == 0xfe80
                || (first & 0xffc0) == 0xfec0
        }
    }
}

/// Read a proxied response, refusing anything above `PROXY_MAX_BYTES`.
///
/// `bytes()` would buffer whatever the server sends, so the cap is applied while
/// streaming — a 4 GB zip otherwise takes the whole process down.
async fn read_body_capped(res: reqwest::Response) -> Result<Vec<u8>, StatusCode> {
    use futures_util::StreamExt;

    if let Some(len) = res.content_length() {
        if len as usize > PROXY_MAX_BYTES {
            warn!("proxy_fetch: refusing {} byte body (cap {})", len, PROXY_MAX_BYTES);
            return Err(StatusCode::PAYLOAD_TOO_LARGE);
        }
    }

    let mut stream = res.bytes_stream();
    let mut buf: Vec<u8> = Vec::new();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| {
            error!("proxy_fetch stream error: {:?}", e);
            StatusCode::BAD_GATEWAY
        })?;
        if buf.len() + chunk.len() > PROXY_MAX_BYTES {
            warn!("proxy_fetch: body exceeded {} bytes", PROXY_MAX_BYTES);
            return Err(StatusCode::PAYLOAD_TOO_LARGE);
        }
        buf.extend_from_slice(&chunk);
    }
    Ok(buf)
}

async fn proxy_fetch(
    Query(q): Query<ProxyFetchQuery>,
) -> Result<String, StatusCode> {
    match proxy_get(&q.url).await {
        Ok(resp) => match read_body_capped(resp).await {
            Ok(body) => Ok(String::from_utf8_lossy(&body).into_owned()),
            Err(status) => {
                error!("proxy_fetch read failed: {} — {:?}", q.url, status);
                Err(status)
            }
        },
        Err(status) => Err(status),
    }
}

async fn proxy_fetch_binary(
    Query(q): Query<ProxyFetchQuery>,
) -> Result<Vec<u8>, StatusCode> {
    match proxy_get(&q.url).await {
        Ok(resp) => match read_body_capped(resp).await {
            Ok(body) => Ok(body),
            Err(status) => {
                error!("proxy_fetch_binary read failed: {} — {:?}", q.url, status);
                Err(status)
            }
        },
        Err(status) => Err(status),
    }
}

////////////////////////////////////////////////////////////////////////////////
// Device REST proxy — forwards EEZ device calls through THIS server so the
// browser never talks to the device directly.
//
// The ESP32 device serves /api/eez-device/* on port 80 but sends no CORS
// headers, so direct browser→device fetches are blocked by the browser. This
// route proxies them server-side (server→device has no CORS), returning the
// device's status + body to the browser as a same-origin response.
////////////////////////////////////////////////////////////////////////////////

/// Device REST port (ESP32 dynamic-display API). The only port the proxy uses.
const DEVICE_REST_PORT: u16 = 80;

/// Addresses that can never be a controller on the building network, even if a
/// row in DEVICES claims otherwise.
fn device_ip_eligible(ip: std::net::Ipv4Addr) -> bool {
    !(ip.is_loopback()
        || ip.is_link_local()
        || ip.is_unspecified()
        || ip.is_broadcast()
        || ip.is_multicast())
}

/// True when `ip` is the address of a device this installation has discovered
/// (a row in the T3 device database's DEVICES table).
async fn is_discovered_device(state: &T3AppState, ip: std::net::Ipv4Addr) -> bool {
    use crate::entity::t3_device::devices;
    use sea_orm::{EntityTrait, QuerySelect};

    let db = if let Some(conn) = &state.t3_device_conn {
        conn.lock().await.clone()
    } else {
        match crate::db_connection::establish_t3_device_connection().await {
            Ok(conn) => conn,
            Err(e) => {
                warn!("[device-proxy] device database unavailable: {}", e);
                return false;
            }
        }
    };
    let rows: Vec<Option<String>> = match devices::Entity::find()
        .select_only()
        .column(devices::Column::IpAddress)
        .into_tuple()
        .all(&db)
        .await
    {
        Ok(rows) => rows,
        Err(e) => {
            warn!("[device-proxy] could not read DEVICES: {}", e);
            return false;
        }
    };
    rows.iter()
        .flatten()
        .any(|stored| stored.trim().parse::<std::net::Ipv4Addr>().ok() == Some(ip))
}

/// Forward any method + body to `http://{device ip}:80/{path}`.
///
/// Browser → `/api/device-rest/<ip>/api/eez-device/<path>` → this server
/// → device. Method, Content-Type and body are forwarded; status, body and
/// Content-Type are passed back.
///
/// `<ip>` must be a bare IPv4 address of a discovered device (DEVICES table).
/// Host names, embedded ports and the `x-device-port` header are not accepted:
/// this route is unauthenticated, and anything looser makes it an open relay
/// into the building network.
#[doc(hidden)]
pub async fn proxy_device_rest(
    State(state): State<T3AppState>,
    Path((device_ip, path)): Path<(String, String)>,
    axum::extract::RawQuery(query): axum::extract::RawQuery,
    method: Method,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let refuse = |status: StatusCode, msg: &str| {
        (status, Json(serde_json::json!({ "error": msg }))).into_response()
    };
    let ip = match device_ip.parse::<std::net::Ipv4Addr>() {
        Ok(ip) if device_ip_eligible(ip) => ip,
        _ => {
            warn!("[device-proxy] refused target {:?}", device_ip);
            return refuse(StatusCode::BAD_REQUEST, "device proxy target must be a device IPv4 address");
        }
    };
    if !is_discovered_device(&state, ip).await {
        warn!("[device-proxy] refused undiscovered device {}", ip);
        return refuse(StatusCode::FORBIDDEN, "device proxy target is not a discovered device");
    }

    let mut target = reqwest::Url::parse(&format!("http://{}:{}/", ip, DEVICE_REST_PORT))
        .expect("an IPv4 address and port always form a valid URL");
    target.set_path(&path);
    // The query string has to travel too: `PUT deploy/<id>/file?path=screens/Foo`
    // is how every staged file is named, and dropping `?path=` made the device
    // answer `400 missing_path`, so a real deploy failed on its first file.
    target.set_query(query.as_deref().filter(|q| !q.is_empty()));
    let url = target.to_string();

    let client = match reqwest::Client::builder()
        // A redirect from the device would send this request to a host that was
        // never checked above.
        .redirect(reqwest::redirect::Policy::none())
        // `no_proxy()` is REQUIRED here: reqwest uses the host's system proxy by
        // default (Windows: the WinINET/registry setting), so on a PC running a
        // local proxy client (e.g. 127.0.0.1:7892) every device call was sent to
        // that proxy instead of the ESP32. The proxy cannot reach the LAN device
        // and answers `502 Bad Gateway` with an EMPTY body, which this handler
        // faithfully relayed to the browser — looking like "the device is gone"
        // while `curl` to the device worked fine. The device is always on the
        // LAN/loopback, never the internet, so it must never go through a proxy.
        .no_proxy()
        // 120s budget for the device round trip — a FULL deploy writes every
        // screen to the device flash over WiFi and can exceed the old 35s cap
        // (which, combined with the 10s dev-proxy timeout, surfaced as a
        // frontend "socket hang up" even though the device was fine).
        .timeout(std::time::Duration::from_secs(120))
        .build()
    {
        Ok(client) => client,
        // Do NOT fall back to `Client::new()`: that client keeps the system proxy
        // and drops the timeout, which recreates exactly the 502 above.
        Err(e) => {
            error!("[device-proxy] could not build the device http client: {}", e);
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({ "error": format!("device proxy client unavailable: {}", e) })),
            )
                .into_response();
        }
    };

    let mut req = client.request(method.clone(), &url);
    if let Some(ct) = headers.get(header::CONTENT_TYPE) {
        req = req.header(header::CONTENT_TYPE, ct);
    }
    let resp = if body.is_empty() {
        req.send().await
    } else {
        req.body(body).send().await
    };

    match resp {
        Ok(r) => {
            let status = r.status();
            if !status.is_success() {
                // Relay the device's own status, but say so in the log — a
                // failure coming from in front of the device (proxy) is
                // otherwise indistinguishable from the device itself failing.
                warn!("[device-proxy] {} {} -> {}", method, url, status);
            }
            let ct = r
                .headers()
                .get(header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .map(|s| s.to_string());
            let bytes = r.bytes().await.unwrap_or_default();
            let mut out = Response::new(axum::body::Body::from(bytes));
            *out.status_mut() = status;
            if let Some(ct) = ct {
                if let Ok(v) = ct.parse() {
                    out.headers_mut().insert(header::CONTENT_TYPE, v);
                }
            }
            out
        }
        Err(e) => {
            warn!("[device-proxy] {} {} failed: {}", method, url, e);
            (
                StatusCode::BAD_GATEWAY,
                Json(serde_json::json!({ "error": format!("device proxy failed: {}", e) })),
            )
                .into_response()
        }
    }
}

////////////////////////////////////////////////////////////////////////////////
// Font extraction — pure Rust TTF → LVGL binary (replaces lv_font_conv)
////////////////////////////////////////////////////////////////////////////////

#[derive(Debug, Deserialize)]
struct FontExtractRequest {
    args: Value,
    output: String,
}

/// Most code points one extract-font request may rasterize, summed over every
/// range and symbol of every font entry, before deduplication. Large enough for
/// the CJK Unified Ideographs block (U+4E00..=U+9FFF) plus Latin; each code
/// point becomes a rasterized glyph in the 32-bit host process.
const MAX_EXTRACT_CODEPOINTS: u64 = 32_768;

/// Most rasterized pixels one request may produce: `MAX_EXTRACT_CODEPOINTS`
/// code points at 32 px (`32768 × 32²`). A glyph at `size` px takes roughly
/// `size × size` bytes, so the code-point budget shrinks for larger sizes:
/// 64 px allows 8192 code points, 256 px 512, 512 px 128. Without this a small
/// request at a huge size would still rasterize gigabytes in the 32-bit host.
const MAX_EXTRACT_PIXELS: f64 = (MAX_EXTRACT_CODEPOINTS as f64) * 32.0 * 32.0;

/// Largest font size (pixels) the extractor will rasterize. Real LVGL UI fonts
/// are well under this; anything above is refused.
const MAX_FONT_SIZE_PX: f64 = 512.0;

const MAX_UNICODE_CODEPOINT: u64 = 0x10FFFF;

/// Code points one request may ask for at the given font size.
fn extract_budget(size: f64) -> u64 {
    if size <= 32.0 {
        return MAX_EXTRACT_CODEPOINTS;
    }
    ((MAX_EXTRACT_PIXELS / (size * size)) as u64).clamp(1, MAX_EXTRACT_CODEPOINTS)
}

fn range_bound(value: &Value) -> Result<u32, StatusCode> {
    match value.as_u64() {
        Some(v) if v <= MAX_UNICODE_CODEPOINT => Ok(v as u32),
        _ => Err(StatusCode::BAD_REQUEST),
    }
}

/// Validates every font entry's ranges and symbols against `budget` and
/// returns each entry's sorted, deduplicated code points. The budget is
/// charged before anything is pushed, so an oversized request is refused
/// before any code point is materialized or rasterized.
fn collect_requested_codepoints(
    font_entries: &[Value],
    budget: u64,
) -> Result<Vec<Vec<u32>>, StatusCode> {
    let mut total: u64 = 0;
    let mut charge = |count: u64| -> Result<(), StatusCode> {
        total = total.saturating_add(count);
        if total > budget {
            warn!(
                "extract_font: refused, request asks for more than {} code points",
                budget
            );
            Err(StatusCode::PAYLOAD_TOO_LARGE)
        } else {
            Ok(())
        }
    };

    let mut per_entry = Vec::with_capacity(font_entries.len());
    for entry in font_entries {
        let mut codepoints: Vec<u32> = Vec::new();
        if let Some(ranges) = entry["ranges"].as_array() {
            for range_item in ranges {
                if let Some(range_arr) = range_item["range"].as_array() {
                    for chunk in range_arr.chunks(3) {
                        if chunk.len() >= 2 {
                            let from = range_bound(&chunk[0])?;
                            let to = range_bound(&chunk[1])?;
                            if to < from {
                                return Err(StatusCode::BAD_REQUEST);
                            }
                            charge(u64::from(to - from) + 1)?;
                            codepoints.extend(from..=to);
                        }
                    }
                }
                if let Some(symbols) = range_item["symbols"].as_str() {
                    for c in symbols.chars() {
                        charge(1)?;
                        codepoints.push(c as u32);
                    }
                }
            }
        }
        codepoints.sort_unstable();
        codepoints.dedup();
        per_entry.push(codepoints);
    }
    Ok(per_entry)
}

async fn extract_font(
    Json(req): Json<FontExtractRequest>,
) -> Result<Json<Value>, StatusCode> {
    // ── Entry log ──────────────────────────────────────────────────────
    info!("extract_font: RECEIVED request, output={}", req.output);
    info!("extract_font: args keys: {:?}", req.args.as_object().map(|o| o.keys().collect::<Vec<_>>()));
    info!("extract_font: args.size={:?}, args.bpp={:?}", req.args["size"], req.args["bpp"]);

    let font_entries = req.args["font"].as_array().ok_or(StatusCode::BAD_REQUEST)?;
    info!("extract_font: font_entries count={}", font_entries.len());

    for (i, entry) in font_entries.iter().enumerate() {
        let has_b64 = entry["source_bin_base64"].is_string();
        let b64_len = entry["source_bin_base64"].as_str().map(|s| s.len()).unwrap_or(0);
        let has_ranges = entry["ranges"].is_array();
        let ranges_count = entry["ranges"].as_array().map(|r| r.len()).unwrap_or(0);
        info!(
            "extract_font: entry[{}] has_b64={} b64_len={} has_ranges={} ranges_count={}",
            i, has_b64, b64_len, has_ranges, ranges_count
        );
    }

    let size = match req.args["size"].as_f64() {
        None => 16.0,
        Some(v) if v.is_finite() && (1.0..=MAX_FONT_SIZE_PX).contains(&v) => v,
        Some(_) => return Err(StatusCode::BAD_REQUEST),
    };
    let bpp = match req.args["bpp"].as_u64() {
        None => 4,
        Some(v) if matches!(v, 1 | 2 | 4 | 8) => v as u8,
        Some(_) => return Err(StatusCode::BAD_REQUEST),
    };
    let no_compress = req.args["no_compress"].as_bool().unwrap_or(true);
    let lcd = req.args["lcd"].as_bool().unwrap_or(false);
    let lcd_v = req.args["lcd_v"].as_bool().unwrap_or(false);
    let no_kerning = req.args["no_kerning"].as_bool().unwrap_or(true);
    let no_prefilter = req.args["no_prefilter"].as_bool().unwrap_or(false);

    let mut all_glyphs: Vec<serde_json::Value> = Vec::new();
    let mut font_ascent: u16 = 0;
    let mut font_descent: i16 = 0;
    let mut last_bin = String::new();
    let mut last_source = String::new();
    let mut last_diag_tables = serde_json::Value::Null;

    let entry_codepoints = collect_requested_codepoints(font_entries, extract_budget(size))?;

    for (entry_index, entry) in font_entries.iter().enumerate() {
        let source_bin_base64 = entry["source_bin_base64"]
            .as_str()
            .ok_or(StatusCode::BAD_REQUEST)?;

        // Diagnostic: log first 80 chars to see what format the data is in
        let preview: String = source_bin_base64.chars().take(80).collect();
        info!("extract_font: source_bin_base64 preview: {}", preview);

        let codepoints = &entry_codepoints[entry_index];

        let result = font_extract::process_font(
            source_bin_base64, size as f32, bpp, codepoints, &req.output,
            no_compress, lcd, lcd_v, no_kerning, no_prefilter,
        ).map_err(|e| {
            error!("extract_font: process_font FAILED: {}", e);
            StatusCode::INTERNAL_SERVER_ERROR
        })?;

        info!(
            "extract_font: process_font OK — glyphs={} ascent={} descent={} binFile_len={} sourceFile_len={}",
            result.font_data.glyphs.len(),
            result.font_data.ascent,
            result.font_data.descent,
            result.lvgl_bin_file.len(),
            result.lvgl_source_file.len()
        );

        for g in &result.font_data.glyphs {
            all_glyphs.push(serde_json::json!({
                "code": g.code,
                "advanceWidth": g.advance_width,
                "bbox": {"x": g.bbox.x, "y": g.bbox.y, "width": g.bbox.width, "height": g.bbox.height},
                "pixels": g.pixels
            }));
        }
        font_ascent = result.font_data.ascent;
        font_descent = result.font_data.descent;
        last_bin = result.lvgl_bin_file;
        last_source = result.lvgl_source_file;
        last_diag_tables = result.diag_tables;
    }

    info!(
        "extract_font: DONE — total_glyphs={} last_bin_len={} last_source_len={}",
        all_glyphs.len(),
        last_bin.len(),
        last_source.len()
    );

    Ok(Json(serde_json::json!({
        "_diag": {
            "bin_bytes": last_bin.len(),
            "glyph_count": all_glyphs.len(),
            "first_5_glyphs": all_glyphs.iter().take(5).map(|g| serde_json::json!({
                "code": g["code"],
                "x": g["bbox"]["x"],
                "y": g["bbox"]["y"],
                "w": g["bbox"]["width"],
                "h": g["bbox"]["height"],
                "adv": g["advanceWidth"]
            })).collect::<Vec<_>>(),
            "ascent": font_ascent,
            "descent": font_descent
        },
        "_diag_tables": last_diag_tables,
        "fontData": { "ascent": font_ascent, "descent": font_descent, "glyphs": all_glyphs },
        "lvglBinFile": last_bin,
        "lvglSourceFile": last_source
    })))
}

////////////////////////////////////////////////////////////////////////////////
// Health check — used by browser frontend to detect backend availability
////////////////////////////////////////////////////////////////////////////////

#[derive(Debug, Serialize)]
struct HealthResponse {
    status: &'static str,
}

async fn health() -> Json<HealthResponse> {
    Json(HealthResponse { status: "ok" })
}

////////////////////////////////////////////////////////////////////////////////
// LVGL "Full Sim" — the only program the studio may ask the backend to run
////////////////////////////////////////////////////////////////////////////////
//
// `/api/eez-studio/exec` ran whatever program the browser named (no auth, LAN +
// CORS-any reachable). The one feature that used it is the LVGL "Full Sim"
// Docker build, so it gets its own endpoint here: the caller supplies Docker
// arguments only — never a program name — only the Docker subcommands the build
// needs are accepted, the working directory and `docker cp` sources must stay
// inside the T3000 data folder, and the request must come from this machine
// (loopback peer + loopback Host and Origin).

#[derive(Debug, Deserialize)]
struct SimExecRequest {
    args: Vec<String>,
    #[serde(default)]
    cwd: Option<String>,
}

#[derive(Debug, Serialize)]
struct SimExecResponse {
    status: i32,
    stdout: String,
    stderr: String,
}

const SIM_DOCKER_SUBCOMMANDS: &[&str] = &["compose", "exec", "cp", "stop", "ps", "--version"];
const SIM_DOCKER_COMPOSE_SUBCOMMANDS: &[&str] =
    &["build", "down", "run", "up", "ps", "stop", "logs", "exec"];
const SIM_DOCKER_FLAGS: &[&str] = &[
    "-c", "-d", "-f", "-p", "-rf", "--rm", "--remove-orphans", "--version",
];

fn sim_host_is_loopback(host: &str) -> bool {
    let trimmed = host.trim();
    let name = if let Some(rest) = trimmed.strip_prefix('[') {
        match rest.split_once(']') {
            Some((inner, _)) => inner,
            None => return false,
        }
    } else {
        trimmed.rsplit_once(':').map(|(h, _)| h).unwrap_or(trimmed)
    };
    if name.eq_ignore_ascii_case("localhost") {
        return true;
    }
    name.parse::<std::net::IpAddr>()
        .map(|ip| ip.is_loopback())
        .unwrap_or(false)
}

fn sim_caller_is_local(peer: Option<std::net::SocketAddr>, headers: &HeaderMap) -> bool {
    let Some(peer) = peer else { return false };
    if !peer.ip().is_loopback() {
        return false;
    }
    let host_ok = headers
        .get(header::HOST)
        .and_then(|h| h.to_str().ok())
        .map(sim_host_is_loopback)
        .unwrap_or(false);
    if !host_ok {
        return false;
    }
    match headers.get(header::ORIGIN) {
        None => true,
        Some(value) => value
            .to_str()
            .map(|origin| {
                let rest = origin
                    .strip_prefix("http://")
                    .or_else(|| origin.strip_prefix("https://"))
                    .unwrap_or("");
                !rest.is_empty() && !rest.contains('/') && sim_host_is_loopback(rest)
            })
            .unwrap_or(false),
    }
}

/// Resolve `path_text` (relative to the data root, or absolute) and accept it
/// only when the canonical path stays inside the canonical data root.
fn sim_path_inside_data_root(path_text: &str) -> Option<PathBuf> {
    let root = data_root().canonicalize().ok()?;
    let candidate = FsPath::new(path_text).to_path_buf();
    let candidate = if candidate.is_absolute() {
        candidate
    } else {
        data_root().join(candidate)
    };
    let canonical = candidate.canonicalize().ok()?;
    if canonical.starts_with(&root) {
        Some(canonical)
    } else {
        None
    }
}

fn sim_args_allowed(req: &SimExecRequest) -> Result<(), String> {
    if req.args.is_empty() || req.args.len() > 64 {
        return Err("Full Sim: expected between 1 and 64 docker arguments".to_string());
    }
    for arg in &req.args {
        if arg.len() > 8192 || arg.contains('\0') || arg.contains('\n') || arg.contains('\r') {
            return Err("Full Sim: invalid docker argument".to_string());
        }
    }
    let first = req.args[0].as_str();
    if !SIM_DOCKER_SUBCOMMANDS.contains(&first) {
        return Err(format!("Full Sim: 'docker {}' is not allowed", first));
    }
    if first == "compose" {
        let ok = req
            .args
            .get(1)
            .map(|s| SIM_DOCKER_COMPOSE_SUBCOMMANDS.contains(&s.as_str()))
            .unwrap_or(false);
        if !ok {
            return Err("Full Sim: 'docker compose' subcommand is not allowed".to_string());
        }
    }
    for arg in &req.args {
        if arg.starts_with('-') && !SIM_DOCKER_FLAGS.contains(&arg.as_str()) {
            return Err(format!("Full Sim: docker flag '{}' is not allowed", arg));
        }
    }
    if first == "cp" {
        let source = req
            .args
            .get(1)
            .map(|s| s.trim_matches('"'))
            .unwrap_or("");
        if sim_path_inside_data_root(source).is_none() {
            return Err(
                crate::app_config::brand_text("Full Sim: docker cp source must be inside the T3000 data folder"),
            );
        }
    }
    Ok(())
}

fn sim_run_with_timeout(cmd: &mut Command) -> std::io::Result<std::process::Output> {
    use std::process::Stdio;
    use std::time::Instant;

    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;

    let deadline = Instant::now() + std::time::Duration::from_secs(15 * 60);
    loop {
        if child.try_wait()?.is_some() {
            return child.wait_with_output();
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err(std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                "docker command timed out",
            ));
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

async fn lvgl_sim_exec(
    connect_info: Option<axum::extract::ConnectInfo<std::net::SocketAddr>>,
    headers: HeaderMap,
    Json(req): Json<SimExecRequest>,
) -> Response {
    if !sim_caller_is_local(connect_info.map(|ci| ci.0), &headers) {
        return (
            StatusCode::FORBIDDEN,
            crate::app_config::brand_text("Full Sim commands are only accepted from the T3000 host machine"),
        )
            .into_response();
    }
    if let Err(reason) = sim_args_allowed(&req) {
        return (StatusCode::BAD_REQUEST, reason).into_response();
    }

    let cwd = match req.cwd.as_deref().map(|c| c.trim_matches('"')) {
        Some(dir) if !dir.is_empty() => match sim_path_inside_data_root(dir) {
            Some(path) => Some(path),
            None => {
                return (
                    StatusCode::BAD_REQUEST,
                    crate::app_config::brand_text("Full Sim: working directory is outside the T3000 data folder"),
                )
                    .into_response();
            }
        },
        _ => None,
    };

    let args = req.args.clone();
    let result = tokio::task::spawn_blocking(move || {
        let mut cmd = Command::new("docker");
        cmd.args(&args);
        if let Some(dir) = cwd {
            cmd.current_dir(dir);
        }
        sim_run_with_timeout(&mut cmd)
    })
    .await;

    let (status, stdout, stderr) = match result {
        Ok(Ok(output)) => (
            output.status.code().unwrap_or(-1),
            String::from_utf8_lossy(&output.stdout).to_string(),
            String::from_utf8_lossy(&output.stderr).to_string(),
        ),
        Ok(Err(e)) => (-1, String::new(), format!("Failed to run docker: {e}")),
        Err(e) => (-1, String::new(), format!("Failed to run docker: {e}")),
    };
    Json(SimExecResponse {
        status,
        stdout,
        stderr,
    })
    .into_response()
}

////////////////////////////////////////////////////////////////////////////////
// Show item in folder — opens OS file explorer at the given path
////////////////////////////////////////////////////////////////////////////////

#[derive(Debug, Deserialize)]
struct ShowItemInFolderBody {
    path: String,
}

#[derive(Debug, Serialize)]
struct ShowItemInFolderResponse {
    success: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

async fn show_item_in_folder(
    peer: Option<axum::extract::ConnectInfo<std::net::SocketAddr>>,
    headers: HeaderMap,
    Json(body): Json<ShowItemInFolderBody>,
) -> Result<Json<ShowItemInFolderResponse>, StatusCode> {
    let host = bridge_caller_is_host(peer, &headers);
    let full_path = resolve_in_data_root(&body.path, host).ok_or(StatusCode::FORBIDDEN)?;

    // On Windows, use "explorer /select,<path>" to select the file in Explorer.
    // On macOS, use "open -R <path>".
    // On Linux, use "xdg-open <dir>" (opens the containing folder).
    #[cfg(target_os = "windows")]
    let result = Command::new("explorer")
        .arg("/select,")
        .arg(full_path.to_string_lossy().as_ref())
        .spawn();

    #[cfg(target_os = "macos")]
    let result = Command::new("open")
        .arg("-R")
        .arg(full_path.to_string_lossy().as_ref())
        .spawn();

    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let result = {
        let dir = if full_path.is_dir() {
            full_path.clone()
        } else {
            full_path.parent().map(|p| p.to_path_buf()).unwrap_or(full_path.clone())
        };
        Command::new("xdg-open")
            .arg(dir.to_string_lossy().as_ref())
            .spawn()
    };

    match result {
        Ok(_) => {
            info!("show_item_in_folder: opened {}", full_path.display());
            Ok(Json(ShowItemInFolderResponse { success: true, error: None }))
        }
        Err(e) => {
            error!("show_item_in_folder: failed to open {}: {}", full_path.display(), e);
            Ok(Json(ShowItemInFolderResponse {
                success: false,
                error: Some(format!("Failed to open folder: {}", e)),
            }))
        }
    }
}

////////////////////////////////////////////////////////////////////////////////
// Detect Python — runs python to find its executable path
////////////////////////////////////////////////////////////////////////////////

#[derive(Debug, Serialize)]
struct DetectPythonResponse {
    #[serde(skip_serializing_if = "Option::is_none")]
    path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

async fn detect_python() -> Json<DetectPythonResponse> {
    let result = tokio::task::spawn_blocking(move || {
        #[cfg(target_os = "windows")]
        let cmd_name = "python";
        #[cfg(not(target_os = "windows"))]
        let cmd_name = "python3";

        match Command::new(cmd_name)
            .args(["-c", "import sys;print(sys.executable)"])
            .output()
        {
            Ok(output) => {
                if output.status.success() {
                    let path = String::from_utf8_lossy(&output.stdout).trim().to_string();
                    if !path.is_empty() {
                        info!("detect_python: found {}", path);
                        Json(DetectPythonResponse { path: Some(path), error: None })
                    } else {
                        Json(DetectPythonResponse { path: None, error: Some("Python returned empty path".into()) })
                    }
                } else {
                    let stderr = String::from_utf8_lossy(&output.stderr);
                    warn!("detect_python: python exited with error: {}", stderr.trim());
                    Json(DetectPythonResponse { path: None, error: Some(format!("Python error: {}", stderr.trim())) })
                }
            }
            Err(e) => {
                warn!("detect_python: python not found: {}", e);
                Json(DetectPythonResponse { path: None, error: Some("Python not found on system".into()) })
            }
        }
    })
    .await
    .unwrap_or_else(|e| {
        error!("detect_python: spawn_blocking failed: {}", e);
        Json(DetectPythonResponse { path: None, error: Some("Internal error".into()) })
    });

    result
}

////////////////////////////////////////////////////////////////////////////////
// Native file dialogs — opens real OS file picker, returns absolute path
////////////////////////////////////////////////////////////////////////////////

#[derive(Debug, Deserialize)]
struct PickFileRequest {
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    filters: Option<Vec<FileFilterDef>>,
    #[serde(default)]
    default_path: Option<String>,
    #[serde(default)]
    file_name: Option<String>,
}

#[derive(Debug, Deserialize)]
struct FileFilterDef {
    name: String,
    extensions: Vec<String>,
}

#[derive(Debug, Serialize)]
struct PickFileResponse {
    #[serde(skip_serializing_if = "Option::is_none")]
    file_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cancelled: Option<bool>,
}

/// Opens a native OS file-open dialog and returns the selected file path.
/// If the user cancels, returns `{ cancelled: true }`.
async fn pick_open_file(
    peer: Option<axum::extract::ConnectInfo<std::net::SocketAddr>>,
    headers: HeaderMap,
    Json(req): Json<PickFileRequest>,
) -> Result<Json<PickFileResponse>, StatusCode> {
    let result = tokio::task::spawn_blocking(move || {
        let mut dialog = rfd::FileDialog::new();

        if let Some(ref title) = req.title {
            dialog = dialog.set_title(title);
        }
        if let Some(ref default_path) = req.default_path {
            dialog = dialog.set_directory(default_path);
        }
        if let Some(ref filters) = req.filters {
            for f in filters {
                dialog = dialog.add_filter(&f.name, &f.extensions.iter().map(|s| s.as_str()).collect::<Vec<_>>());
            }
        }

        dialog.pick_file()
    })
    .await
    .map_err(|e| {
        error!("pick_open_file: spawn_blocking failed: {}", e);
        StatusCode::INTERNAL_SERVER_ERROR
    })?;

    match result {
        Some(path) => {
            if bridge_caller_is_host(peer, &headers) {
                if let Some(parent) = path.parent() {
                    remember_picked_root(parent);
                }
            }
            let path_str = path.to_string_lossy().to_string();
            info!("pick_open_file: selected {}", path_str);
            Ok(Json(PickFileResponse {
                file_path: Some(path_str),
                cancelled: None,
            }))
        }
        None => {
            info!("pick_open_file: cancelled");
            Ok(Json(PickFileResponse {
                file_path: None,
                cancelled: Some(true),
            }))
        }
    }
}

/// Opens a native OS file-save dialog and returns the chosen file path.
/// If the user cancels, returns `{ cancelled: true }`.
async fn pick_save_file(
    peer: Option<axum::extract::ConnectInfo<std::net::SocketAddr>>,
    headers: HeaderMap,
    Json(req): Json<PickFileRequest>,
) -> Result<Json<PickFileResponse>, StatusCode> {
    let result = tokio::task::spawn_blocking(move || {
        let mut dialog = rfd::FileDialog::new();

        if let Some(ref title) = req.title {
            dialog = dialog.set_title(title);
        }
        if let Some(ref default_path) = req.default_path {
            dialog = dialog.set_directory(default_path);
        }
        if let Some(ref file_name) = req.file_name {
            dialog = dialog.set_file_name(file_name);
        }
        if let Some(ref filters) = req.filters {
            for f in filters {
                dialog = dialog.add_filter(&f.name, &f.extensions.iter().map(|s| s.as_str()).collect::<Vec<_>>());
            }
        }

        dialog.save_file()
    })
    .await
    .map_err(|e| {
        error!("pick_save_file: spawn_blocking failed: {}", e);
        StatusCode::INTERNAL_SERVER_ERROR
    })?;

    match result {
        Some(path) => {
            if bridge_caller_is_host(peer, &headers) {
                if let Some(parent) = path.parent() {
                    remember_picked_root(parent);
                }
            }
            let path_str = path.to_string_lossy().to_string();
            info!("pick_save_file: selected {}", path_str);
            Ok(Json(PickFileResponse {
                file_path: Some(path_str),
                cancelled: None,
            }))
        }
        None => {
            info!("pick_save_file: cancelled");
            Ok(Json(PickFileResponse {
                file_path: None,
                cancelled: Some(true),
            }))
        }
    }
}

/// Opens a native OS directory-picker dialog and returns the selected folder path.
async fn pick_directory(
    peer: Option<axum::extract::ConnectInfo<std::net::SocketAddr>>,
    headers: HeaderMap,
    Json(req): Json<PickFileRequest>,
) -> Result<Json<PickFileResponse>, StatusCode> {
    let result = tokio::task::spawn_blocking(move || {
        let mut dialog = rfd::FileDialog::new();

        if let Some(ref title) = req.title {
            dialog = dialog.set_title(title);
        }
        if let Some(ref default_path) = req.default_path {
            dialog = dialog.set_directory(default_path);
        }

        dialog.pick_folder()
    })
    .await
    .map_err(|e| {
        error!("pick_directory: spawn_blocking failed: {}", e);
        StatusCode::INTERNAL_SERVER_ERROR
    })?;

    match result {
        Some(path) => {
            if bridge_caller_is_host(peer, &headers) {
                remember_picked_root(&path);
            }
            let path_str = path.to_string_lossy().to_string();
            info!("pick_directory: selected {}", path_str);
            Ok(Json(PickFileResponse {
                file_path: Some(path_str),
                cancelled: None,
            }))
        }
        None => {
            info!("pick_directory: cancelled");
            Ok(Json(PickFileResponse {
                file_path: None,
                cancelled: Some(true),
            }))
        }
    }
}

////////////////////////////////////////////////////////////////////////////////
// Vacuum database — runs SQLite VACUUM to reclaim disk space
////////////////////////////////////////////////////////////////////////////////

#[derive(Debug, Serialize)]
struct VacuumResponse {
    success: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

async fn vacuum_database(
    peer: Option<axum::extract::ConnectInfo<std::net::SocketAddr>>,
    headers: HeaderMap,
    Json(body): Json<ShowItemInFolderBody>,
) -> Result<Json<VacuumResponse>, StatusCode> {
    let host = bridge_caller_is_host(peer, &headers);
    let full_path = resolve_in_data_root(&body.path, host).ok_or(StatusCode::FORBIDDEN)?;

    info!("vacuum_database: vacuuming {}", full_path.display());

    tokio::task::spawn_blocking(move || {
        match rusqlite::Connection::open(&full_path) {
            Ok(conn) => {
                match conn.execute_batch("VACUUM") {
                    Ok(_) => {
                        info!("vacuum_database: VACUUM completed for {}", full_path.display());
                        Ok(Json(VacuumResponse { success: true, error: None }))
                    }
                    Err(e) => {
                        error!("vacuum_database: VACUUM failed for {}: {}", full_path.display(), e);
                        Ok(Json(VacuumResponse {
                            success: false,
                            error: Some(format!("VACUUM failed: {}", e)),
                        }))
                    }
                }
            }
            Err(e) => {
                error!("vacuum_database: failed to open {}: {}", full_path.display(), e);
                Ok(Json(VacuumResponse {
                    success: false,
                    error: Some(format!("Failed to open database: {}", e)),
                }))
            }
        }
    })
    .await
    .map_err(|e| {
        error!("vacuum_database: spawn_blocking failed: {}", e);
        StatusCode::INTERNAL_SERVER_ERROR
    })?
}

////////////////////////////////////////////////////////////////////////////////
// Store — SQLite-backed persistence (replaces Electron's better-sqlite3)
////////////////////////////////////////////////////////////////////////////////

lazy_static::lazy_static! {
    static ref STORE_DB: Option<Mutex<rusqlite::Connection>> = {
        let db_path = data_root().join("userData").join("storage.db");
        info!("store_db: opening {}", db_path.display());
        match rusqlite::Connection::open(&db_path) {
            Ok(conn) => {
                forbid_attach(&conn);
                if conn.execute_batch("PRAGMA journal_mode=WAL; PRAGMA foreign_keys=ON;").is_err() {
                    warn!("store_db: failed to set pragmas, continuing");
                }
                info!("store_api: SQLite store ready at {}", db_path.display());
                Some(Mutex::new(conn))
            }
            Err(e) => {
                warn!("store_db: failed to open {}: {} — store unavailable", db_path.display(), e);
                None
            }
        }
    };
}

/// The store runs SQL written by the studio frontend; with no attach slots that
/// SQL can only ever reach storage.db, never another file on the machine.
/// Engine-level replacement for the textual `store_exec_refused` check, which an
/// obfuscated `ATT/**/ACH` script slips past.
pub fn forbid_attach(conn: &rusqlite::Connection) {
    unsafe {
        rusqlite::ffi::sqlite3_limit(conn.handle(), rusqlite::ffi::SQLITE_LIMIT_ATTACHED, 0);
    }
}

#[derive(Debug, Deserialize)]
struct StoreRequest {
    action: String,
    #[serde(default)]
    sql: String,
    #[serde(default)]
    params: Vec<Value>,
    #[serde(default)]
    statements: Vec<BatchStatement>,
    /// Optional SQL to run before the main statement (used to fold BEGIN into first DML)
    #[serde(default)]
    prefix: Option<String>,
}

#[derive(Debug, Deserialize)]
struct BatchStatement {
    sql: String,
    #[serde(default)]
    params: Vec<Value>,
}

fn bind_params_returning(stmt: &mut rusqlite::Statement, params: &[Value]) -> Result<usize, StatusCode> {
    bind_params_inner(stmt, params)
}

/// `serde_json` values → rusqlite values, used by every store action.
fn json_params_to_sqlite(params: &[Value]) -> Vec<rusqlite::types::Value> {
    params
        .iter()
        .map(|v| match v {
            Value::Null => rusqlite::types::Value::Null,
            Value::Number(n) => match n.as_i64() {
                Some(i) => rusqlite::types::Value::Integer(i),
                None => rusqlite::types::Value::Real(n.as_f64().unwrap_or(0.0)),
            },
            Value::String(s) => rusqlite::types::Value::Text(s.clone()),
            _ => rusqlite::types::Value::Null,
        })
        .collect()
}

fn bind_params_inner(stmt: &mut rusqlite::Statement, params: &[Value]) -> Result<usize, StatusCode> {
    let converted = json_params_to_sqlite(params);
    let refs: Vec<&dyn rusqlite::types::ToSql> = converted.iter().map(|p| p as &dyn rusqlite::types::ToSql).collect();
    stmt.execute(&refs[..]).map_err(|e| {
        error!("store bind_params: {}", e);
        StatusCode::INTERNAL_SERVER_ERROR
    })
}

async fn store_handler(
    Json(req): Json<StoreRequest>,
) -> Result<Json<Value>, StatusCode> {
    // rusqlite is synchronous and the connection lives behind a std Mutex, so the
    // whole action runs on a blocking thread instead of stalling the runtime.
    match tokio::task::spawn_blocking(move || store_run(req)).await {
        Ok(result) => result,
        Err(e) => {
            error!("store: spawn_blocking failed: {}", e);
            Err(StatusCode::INTERNAL_SERVER_ERROR)
        }
    }
}

fn store_run(req: StoreRequest) -> Result<Json<Value>, StatusCode> {
    // A script that ATTACHes another database can read and write any SQLite file
    // on the machine, so every action is checked before it reaches SQLite.
    let touches_other_databases = store_exec_refused(&req.sql)
        || req.statements.iter().any(|s| store_exec_refused(&s.sql))
        || req.prefix.as_deref().map(store_exec_refused).unwrap_or(false);
    if touches_other_databases {
        warn!("store: refused ATTACH/DETACH script");
        return Err(StatusCode::BAD_REQUEST);
    }

    info!("store: action={} sql={:.80}", req.action, req.sql);
    let store = STORE_DB.as_ref().ok_or_else(|| {
        warn!("store: DB not available");
        StatusCode::SERVICE_UNAVAILABLE
    })?;
    let db = store.lock().map_err(|_| {
        error!("store: mutex poisoned");
        StatusCode::INTERNAL_SERVER_ERROR
    })?;
    match req.action.as_str() {
        "batch" => {
            db.execute_batch("BEGIN IMMEDIATE").map_err(|e| {
                error!("store batch begin: {}", e);
                StatusCode::INTERNAL_SERVER_ERROR
            })?;
            let mut last_insert_rowid: i64 = 0;
            let mut total_changes: i64 = 0;
            for stmt_req in &req.statements {
                let mut stmt = db.prepare(&stmt_req.sql).map_err(|e| {
                    error!("store batch prepare: {}", e);
                    StatusCode::INTERNAL_SERVER_ERROR
                })?;
                let changed = bind_params_returning(&mut stmt, &stmt_req.params)?;
                total_changes += changed as i64;
                last_insert_rowid = db.last_insert_rowid();
            }
            db.execute_batch("COMMIT").map_err(|e| {
                error!("store batch commit: {}", e);
                StatusCode::INTERNAL_SERVER_ERROR
            })?;
            Ok(Json(serde_json::json!({
                "lastInsertRowid": last_insert_rowid,
                "changes": total_changes
            })))
        }
        "run" => {
            // If prefix is set (e.g. "BEGIN IMMEDIATE"), run it first via execute_batch
            if let Some(ref prefix_sql) = req.prefix {
                db.execute_batch(prefix_sql).map_err(|e| {
                    error!("store run prefix: {}", e);
                    StatusCode::INTERNAL_SERVER_ERROR
                })?;
            }
            let mut stmt = match db.prepare(&req.sql) {
                Ok(s) => s,
                Err(e) => {
                    warn!("store run prepare: {}", e);
                    return Ok(Json(serde_json::json!({"lastInsertRowid": 0, "changes": 0, "error": e.to_string()})));
                }
            };
            let params = json_params_to_sqlite(&req.params);
            let params_refs: Vec<&dyn rusqlite::types::ToSql> = params.iter().map(|p| p as &dyn rusqlite::types::ToSql).collect();
            let _changed = stmt.insert(&params_refs[..]).or_else(|_| {
                stmt.execute(&params_refs[..]).map(|n| n as i64)
            }).map_err(|e| {
                error!("store run: {}", e);
                StatusCode::INTERNAL_SERVER_ERROR
            })?;
            // `insert`/`execute` return the number of affected rows, which is not
            // the rowid — better-sqlite3 callers use `lastInsertRowid` to find the
            // row they just inserted.
            Ok(Json(serde_json::json!({
                "lastInsertRowid": db.last_insert_rowid(),
                "changes": db.changes() as i64
            })))
        }
        "get" => {
            let mut stmt = match db.prepare(&req.sql) {
                Ok(s) => s,
                Err(e) => {
                    warn!("store get prepare: {}", e);
                    return Ok(Json(serde_json::Value::Null));
                }
            };
            let params = json_params_to_sqlite(&req.params);
            let params_refs: Vec<&dyn rusqlite::types::ToSql> = params.iter().map(|p| p as &dyn rusqlite::types::ToSql).collect();
            let result = stmt.query_row(&params_refs[..], |row| {
                let col_count = row.as_ref().column_count();
                let mut map = serde_json::Map::new();
                for i in 0..col_count {
                    let name = row.as_ref().column_name(i).unwrap_or("?").to_string();
                    let val: rusqlite::types::Value = row.get(i).unwrap_or(rusqlite::types::Value::Null);
                    map.insert(name, value_to_json(val));
                }
                Ok(serde_json::Value::Object(map))
            }).optional().map_err(|e| {
                error!("store get: {}", e);
                StatusCode::INTERNAL_SERVER_ERROR
            })?;
            Ok(Json(result.unwrap_or(serde_json::Value::Null)))
        }
        "all" => {
            let mut stmt = match db.prepare(&req.sql) {
                Ok(s) => s,
                Err(e) => {
                    warn!("store all prepare: {}", e);
                    return Ok(Json(serde_json::Value::Array(vec![])));
                }
            };
            let params = json_params_to_sqlite(&req.params);
            let params_refs: Vec<&dyn rusqlite::types::ToSql> = params.iter().map(|p| p as &dyn rusqlite::types::ToSql).collect();
            let rows = stmt.query_map(&params_refs[..], |row| {
                let col_count = row.as_ref().column_count();
                let mut map = serde_json::Map::new();
                for i in 0..col_count {
                    let name = row.as_ref().column_name(i).unwrap_or("?").to_string();
                    let val: rusqlite::types::Value = row.get(i).unwrap_or(rusqlite::types::Value::Null);
                    map.insert(name, value_to_json(val));
                }
                Ok(serde_json::Value::Object(map))
            }).map_err(|e| {
                error!("store all: {}", e);
                StatusCode::INTERNAL_SERVER_ERROR
            })?;
            let result: Vec<serde_json::Value> = rows.filter_map(|r| r.ok()).collect();
            Ok(Json(serde_json::Value::Array(result)))
        }
        "exec" => {
            info!("store exec: {:.100}", req.sql);
            if let Err(e) = db.execute_batch(&req.sql) {
                warn!("store exec: {}", e);
                return Ok(Json(serde_json::json!({"ok": false, "error": e.to_string()})));
            }
            Ok(Json(serde_json::json!({"ok": true})))
        }
        _ => Err(StatusCode::BAD_REQUEST),
    }
}

/// True when a store script would reach outside the project database.
///
/// Matching is textual on purpose: `execute_batch` runs whatever it is given, so
/// the check has to happen before the script reaches SQLite.
fn store_exec_refused(sql: &str) -> bool {
    let upper = sql.to_uppercase();
    upper.contains("ATTACH") || upper.contains("DETACH")
}

fn value_to_json(v: rusqlite::types::Value) -> serde_json::Value {
    match v {
        rusqlite::types::Value::Null => serde_json::Value::Null,
        rusqlite::types::Value::Integer(i) => serde_json::Value::Number((i).into()),
        rusqlite::types::Value::Real(f) => serde_json::json!(f),
        rusqlite::types::Value::Text(s) => serde_json::Value::String(s),
        rusqlite::types::Value::Blob(b) => serde_json::Value::Array(b.iter().map(|&x| serde_json::Value::Number(x.into())).collect()),
    }
}

////////////////////////////////////////////////////////////////////////////////
// Design Hub — real project catalog (EEZ + HVAC disk storage)
////////////////////////////////////////////////////////////////////////////////

#[derive(Debug, Serialize)]
struct EezProjectEntry {
    folder: String,
    name: String,
    file_path: String,
    lvgl_version: Option<String>,
    size: u64,
    modified: u64,
    pages: Option<usize>,
    widgets: Option<usize>,
}

#[derive(Debug, Serialize)]
struct EezProjectsResponse {
    projects: Vec<EezProjectEntry>,
}

/// The HVAC drawings root — sibling of `t3-eez` under the T3 WebView data folder
/// (e.g. `<cwd>/ResourceFile/webview/t3web/t3-hvac`).
pub fn hvac_root() -> PathBuf {
    let mut root = data_root();
    if let Some(parent) = root.parent() {
        root = parent.to_path_buf();
    }
    root.join("t3-hvac")
}

/// Restrict a drawing id to a safe folder/file name.
///
/// Returns `None` for names that do not survive cleaning. `..` used to pass
/// through unchanged (`.` is on the allow list), and `hvac_root().join("..")`
/// is the folder that holds every EEZ project and the store database, so a
/// delete on it wiped the whole webview data tree.
pub fn sanitize_id(id: &str) -> Option<String> {
    let cleaned: String = id
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' || c == '.' || c == ' ' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() || trimmed == "." || trimmed == ".." {
        return None;
    }
    Some(trimmed.to_string())
}

/// Folder for one drawing, or `None` when the id cannot name a folder directly
/// under `hvac_root()`.
pub fn hvac_drawing_dir(id: &str) -> Option<PathBuf> {
    let safe = sanitize_id(id)?;
    let root = hvac_root();
    let dir = root.join(&safe);
    // Belt and braces: `safe` is a single component, so the parent must be the root.
    if dir.parent() != Some(root.as_path()) {
        return None;
    }
    Some(dir)
}

fn unix_secs(meta: &std::fs::Metadata) -> u64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// List real EEZ/LVGL projects on disk under `<data_root>/project/`.
async fn list_eez_projects() -> Json<EezProjectsResponse> {
    let project_root = data_root().join("project");
    let mut projects = Vec::new();
    if let Ok(mut dir) = fs::read_dir(&project_root).await {
        while let Ok(Some(entry)) = dir.next_entry().await {
            let Ok(ft) = entry.file_type().await else { continue };
            if !ft.is_dir() {
                continue;
            }
            let folder = entry.file_name().into_string().unwrap_or_default();
            let folder_path = entry.path();

            // Preferred: <folder>/<folder>.eez-project; fallback: first *.eez-project
            let mut project_file: Option<PathBuf> = None;
            let expected = folder_path.join(format!("{}.eez-project", folder));
            if fs::metadata(&expected).await.is_ok() {
                project_file = Some(expected);
            } else if let Ok(mut fd) = fs::read_dir(&folder_path).await {
                while let Ok(Some(fe)) = fd.next_entry().await {
                    if fe.file_name().to_string_lossy().ends_with(".eez-project") {
                        project_file = Some(fe.path());
                        break;
                    }
                }
            }

            if let Some(pf) = project_file {
                let name = pf
                    .file_stem()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_else(|| folder.clone());

                let mut lvgl_version: Option<String> = None;
                let mut pages: Option<usize> = None;
                let mut widgets: Option<usize> = None;
                if let Ok(content) = fs::read_to_string(&pf).await {
                    if let Ok(json) = serde_json::from_str::<Value>(&content) {
                        lvgl_version = json
                            .pointer("/settings/general/lvglVersion")
                            .and_then(|v| v.as_str())
                            .map(|s| s.to_string());
                        pages = json
                            .pointer("/userPages")
                            .and_then(|v| v.as_array())
                            .map(|a| a.len());
                        widgets = json
                            .pointer("/userWidgets")
                            .and_then(|v| v.as_array())
                            .map(|a| a.len());
                    }
                }

                let meta = fs::metadata(&pf).await.ok();
                let size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
                let modified = meta.as_ref().map(unix_secs).unwrap_or(0);

                let rel = pf
                    .strip_prefix(data_root())
                    .unwrap_or(pf.as_path())
                    .to_string_lossy()
                    .replace('\\', "/");

                projects.push(EezProjectEntry {
                    folder,
                    name,
                    file_path: rel,
                    lvgl_version,
                    size,
                    modified,
                    pages,
                    widgets,
                });
            }
        }
    }
    projects.sort_by(|a, b| b.modified.cmp(&a.modified));
    Json(EezProjectsResponse { projects })
}

#[derive(Debug, Serialize)]
struct HvacDrawingEntry {
    id: String,
    name: String,
    updated_at: u64,
    size: u64,
}

#[derive(Debug, Serialize)]
struct HvacDrawingsResponse {
    drawings: Vec<HvacDrawingEntry>,
}

/// List HVAC drawings saved on disk under
/// `<ResourceFile/webview/t3web>/t3-hvac/<id>/<id>.json`.
async fn list_hvac_drawings() -> Json<HvacDrawingsResponse> {
    let root = hvac_root();
    let mut drawings = Vec::new();
    if let Ok(mut dir) = fs::read_dir(&root).await {
        while let Ok(Some(entry)) = dir.next_entry().await {
            let Ok(ft) = entry.file_type().await else { continue };
            if !ft.is_dir() {
                continue;
            }
            let id = entry.file_name().into_string().unwrap_or_default();
            let file = entry.path().join(format!("{}.json", id));
            if fs::metadata(&file).await.is_err() {
                continue;
            }
            let mut name = id.clone();
            if let Ok(content) = fs::read_to_string(&file).await {
                if let Ok(json) = serde_json::from_str::<Value>(&content) {
                    if let Some(n) = json.get("name").and_then(|v| v.as_str()) {
                        name = n.to_string();
                    }
                }
            }
            let meta = fs::metadata(&file).await.ok();
            let size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
            let updated_at = meta.as_ref().map(unix_secs).unwrap_or(0);
            drawings.push(HvacDrawingEntry {
                id,
                name,
                updated_at,
                size,
            });
        }
    }
    drawings.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    Json(HvacDrawingsResponse { drawings })
}

/// Read a single HVAC drawing JSON.
async fn get_hvac_drawing(Path(id): Path<String>) -> Result<axum::response::Response, StatusCode> {
    let safe = sanitize_id(&id).ok_or(StatusCode::BAD_REQUEST)?;
    let dir = hvac_drawing_dir(&id).ok_or(StatusCode::BAD_REQUEST)?;
    let file = dir.join(format!("{}.json", safe));
    match fs::read_to_string(&file).await {
        Ok(content) => Ok(axum::response::Response::builder()
            .header("Content-Type", "application/json")
            .body(axum::body::Body::from(content))
            .unwrap()),
        Err(_) => Err(StatusCode::NOT_FOUND),
    }
}

/// Save an HVAC drawing to disk (`<id>/<id>.json`).
async fn put_hvac_drawing(Path(id): Path<String>, body: String) -> Result<StatusCode, StatusCode> {
    let safe = sanitize_id(&id).ok_or(StatusCode::BAD_REQUEST)?;
    let dir = hvac_drawing_dir(&id).ok_or(StatusCode::BAD_REQUEST)?;
    if let Err(e) = fs::create_dir_all(&dir).await {
        error!("put_hvac_drawing mkdir failed: {} — {:?}", dir.display(), e);
        return Err(StatusCode::INTERNAL_SERVER_ERROR);
    }
    let file = dir.join(format!("{}.json", safe));
    match write_atomic(&file, body.as_bytes()).await {
        Ok(_) => {
            info!("put_hvac_drawing: {} ({} chars)", file.display(), body.len());
            Ok(StatusCode::OK)
        }
        Err(e) => {
            error!("put_hvac_drawing write failed: {} — {:?}", file.display(), e);
            Err(StatusCode::INTERNAL_SERVER_ERROR)
        }
    }
}

/// Delete an HVAC drawing folder.
async fn delete_hvac_drawing(Path(id): Path<String>) -> Result<StatusCode, StatusCode> {
    let dir = hvac_drawing_dir(&id).ok_or(StatusCode::BAD_REQUEST)?;
    match fs::remove_dir_all(&dir).await {
        Ok(_) => {
            info!("delete_hvac_drawing: {}", dir.display());
            Ok(StatusCode::OK)
        }
        Err(e) => {
            if e.kind() == std::io::ErrorKind::NotFound {
                Ok(StatusCode::OK)
            } else {
                error!("delete_hvac_drawing failed: {} — {:?}", dir.display(), e);
                Err(StatusCode::INTERNAL_SERVER_ERROR)
            }
        }
    }
}

////////////////////////////////////////////////////////////////////////////////
// Router
////////////////////////////////////////////////////////////////////////////////

pub fn bridge_routes(router: Router<T3AppState>) -> Router<T3AppState> {
    info!("bridge_api: registering /api/eez-studio/* routes");
    router
        .route("/api/eez-studio/health", get(health))
        // LVGL "Full Sim" Docker commands — the generic /exec route was removed (F1).
        .route("/api/eez-studio/lvgl-sim/exec", post(lvgl_sim_exec))
        .route("/api/eez-studio/detect-python", get(detect_python))
        .route("/api/eez-studio/show-item-in-folder", post(show_item_in_folder))
        .route("/api/eez-studio/pick-open-file", post(pick_open_file))
        .route("/api/eez-studio/pick-save-file", post(pick_save_file))
        .route("/api/eez-studio/pick-directory", post(pick_directory))
        .route("/api/eez-studio/vacuum-database", post(vacuum_database))
        .route("/api/eez-studio/read-text-file", get(read_text_file))
        .route("/api/eez-studio/read-file", get(read_file))
        .route("/api/eez-studio/write-file", post(write_file))
        .route("/api/eez-studio/write-text-file", post(write_text_file))
        .route("/api/eez-studio/make-folder", post(make_folder))
        .route("/api/eez-studio/file-exists", get(file_exists))
        .route("/api/eez-studio/delete-file", delete(delete_file))
        .route("/api/eez-studio/list-files", get(list_files))
        .route("/api/eez-studio/list-files-detailed", get(list_files_detailed))
        .route("/api/eez-studio/file-size", get(file_size))
        .route("/api/eez-studio/stat", get(stat_file))
        .route("/api/eez-studio/is-directory", get(is_directory))
        .route("/api/eez-studio/delete-recursive", delete(delete_recursive))
        .route("/api/eez-studio/proxy-fetch", get(proxy_fetch))
        .route("/api/eez-studio/proxy-fetch-binary", get(proxy_fetch_binary))
        // Device REST proxy — forwards EEZ device calls through this server to
        // avoid browser CORS (the ESP32 device sends no Access-Control-* headers).
        .route("/api/device-rest/:device_ip/*path", any(proxy_device_rest))
        .route("/api/eez-studio/extract-font", post(extract_font))
        .route("/api/eez-studio/store", post(store_handler))
        // Design Hub — real project catalog
        .route("/api/eez-studio/projects", get(list_eez_projects))
        // HVAC drawings disk persistence (<ResourceFile/webview/t3web>/t3-hvac/<id>/<id>.json)
        .route("/api/design-hub/hvac-drawings", get(list_hvac_drawings))
        .route("/api/design-hub/hvac-drawings/:id", get(get_hvac_drawing))
        .route("/api/design-hub/hvac-drawings/:id", put(put_hvac_drawing))
        .route("/api/design-hub/hvac-drawings/:id", delete(delete_hvac_drawing))
        // Mock BACnet device API — simulates ESP32 REST + BACnet fallback
        // Device info summary (lightweight metadata before fetching screens)
        .route("/api/eez-device/device/info", get(bacnet_api_mock::get_device_info))
        // Device list (for "Import from Device" UI)
        .route("/api/eez-device/devices", get(bacnet_api_mock::list_devices))
        // Image/bitmap transfer (images sent separately from screen JSON)
        .route("/api/eez-device/images/push", post(bacnet_api_mock::push_image))
        .route("/api/eez-device/images/push/:panelId", post(bacnet_api_mock::push_image))
        .route("/api/eez-device/images/pull/*rest", get(bacnet_api_mock::pull_image))
        .route("/api/eez-device/images/*rest", delete(bacnet_api_mock::delete_image))
        // Screen deploy transactions (all-or-nothing deploy path)
        .route("/api/eez-device/storage/capacity", get(bacnet_api_mock::get_capacity))
        .route("/api/eez-device/device/status", get(bacnet_api_mock::get_deploy_status))
        .route("/api/eez-device/deploy/begin", post(bacnet_api_mock::begin_deploy))
        .route("/api/eez-device/deploy/:id/file", put(bacnet_api_mock::stage_file))
        .route("/api/eez-device/deploy/:id/commit", post(bacnet_api_mock::commit_deploy))
        .route("/api/eez-device/deploy/:id/abort", post(bacnet_api_mock::abort_deploy))
        .route("/api/eez-device/deploy/:id", get(bacnet_api_mock::get_deploy))
        // Renderer controls: tri-state UI mode + the two debug endpoints the
        // firmware exposes. Both methods live on one path here so a GET and a
        // POST cannot be registered twice.
        .route(
            "/api/eez-device/ui-mode",
            get(bacnet_api_mock::get_ui_mode).post(bacnet_api_mock::set_ui_mode),
        )
        .route("/api/eez-device/ui-screen", post(bacnet_api_mock::goto_screen))
        // Factory reset — the firmware exposes three aliases for the same action.
        .route(
            "/api/eez-device/reset-defaults",
            post(bacnet_api_mock::reset_defaults),
        )
        .route(
            "/api/eez-device/set-default-screens",
            post(bacnet_api_mock::reset_defaults),
        )
        .route(
            "/api/eez-device/load-default-screens",
            post(bacnet_api_mock::reset_defaults),
        )
        .route("/api/eez-device/reboot", post(bacnet_api_mock::reboot))
        .route(
            "/api/eez-device/ui-debug",
            get(bacnet_api_mock::get_ui_debug).post(bacnet_api_mock::set_ui_debug),
        )
        // Specific routes (push/pull) must register before wildcard (:name)
        .route("/api/eez-device/screens/push/:panelId", post(bacnet_api_mock::push_screens_bacnet))
        .route("/api/eez-device/screens/pull/:panelId", post(bacnet_api_mock::pull_screens_bacnet))
        .route("/api/eez-device/screens", get(bacnet_api_mock::get_screens))
        .route("/api/eez-device/screens", put(bacnet_api_mock::put_screens))
        .route("/api/eez-device/screens/:name", get(bacnet_api_mock::get_screen))
        .route("/api/eez-device/screens/:name", put(bacnet_api_mock::put_screen))
        .route("/api/eez-device/screens/:name", patch(bacnet_api_mock::patch_screen))
        .route("/api/eez-device/screens/:name/widgets/:widgetId", patch(bacnet_api_mock::patch_widget))
        .layer(axum::extract::DefaultBodyLimit::max(50 * 1024 * 1024)) // 50 MB — catalog JSON ~6 MB
}

////////////////////////////////////////////////////////////////////////////////
// Data-loss guard — tests
////////////////////////////////////////////////////////////////////////////////
