//! `/api/report/*` and `/api/docs/*` — the REST surface behind Help → Report an Issue.
//!
//! Nothing here needs a GitHub account. The token route is an operator convenience: when
//! `T3000_REPORT_GITHUB_TOKEN` is set and the caller presents `T3000_REPORT_SEND_KEY` as a bearer
//! credential, the issue is filed server-side. Otherwise `send` returns a prefilled URL that the
//! C++ host opens in the default browser, where the user's own GitHub session (or the forum)
//! does the rest.
//!
//! Bundles are written to `T3000_REPORT_DIR` (default
//! `<exe dir>\ResourceFile\webview\t3web\reports`) so the screenshot and the runtime log survive a
//! failed send — the user can drag the files into the issue editor. Keeping them under `t3web`
//! means report data sits with the rest of the WebView runtime state instead of in a stray
//! `reports` folder in the install root.

use std::fs;
use std::path::{Path, PathBuf};

use axum::{
    body::Body,
    extract::Query,
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::{Json, Response},
    routing::{get, post},
    Router,
};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::app_state::T3AppState;
use crate::support::docs_index;
use crate::support::model::{
    BundleResult, ClientContext, DraftResult, ReportInput, SelfCheckResult, SendRequest,
    SendResult, StoredReport, StoredSend,
};
use crate::support::self_check;

/// Public, together with the handlers below, so `tests/support_routes.rs` can
/// drive them without going through the router.
pub type ApiError = (StatusCode, Json<Value>);

fn fail(message: impl Into<String>) -> ApiError {
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(json!({ "error": message.into() })),
    )
}

fn bad_request(message: impl Into<String>) -> ApiError {
    (StatusCode::BAD_REQUEST, Json(json!({ "error": message.into() })))
}

fn not_found(message: impl Into<String>) -> ApiError {
    (StatusCode::NOT_FOUND, Json(json!({ "error": message.into() })))
}

/// Repository the prefilled URL points at.
fn github_repo() -> String {
    std::env::var("T3000_REPORT_GITHUB_REPO")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| "temcocontrols/T3000_Building_Automation_System".to_string())
}

/// Where bundles are written.
///
/// `T3000_REPORT_DIR` wins so support can point a machine at a shared folder. Otherwise the
/// bundle goes to `<runtime>\ResourceFile\webview\t3web\reports`, next to `logs`,
/// `ai-assistant` and `t3-eez` — the same folder the C++ host saves its captures in
/// (`ReportFolder()` in `BacnetWebView.cpp`), so the report data never lands in the install root.
fn report_root() -> PathBuf {
    if let Ok(dir) = std::env::var("T3000_REPORT_DIR") {
        if !dir.trim().is_empty() {
            return PathBuf::from(dir);
        }
    }
    crate::constants::get_t3000_reports_path()
}

/// Folders a screenshot may be read from.
///
/// Two writers produce screenshots: this API copies them into the bundle, and the C++ host saves
/// its capture in the report folder (see `ReportFolder()` in BacnetWebView.cpp). Both are
/// allowed, and nothing else is — the route must not become a file browser. The bare
/// `<exe dir>\reports` and `\reports` entries only keep captures taken by builds that wrote next
/// to the executable previewable.
fn image_roots() -> Vec<PathBuf> {
    let mut candidates = vec![report_root()];
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("reports"));
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("reports"));
    }
    let mut roots: Vec<PathBuf> = Vec::new();
    for candidate in candidates {
        if let Ok(canonical) = candidate.canonicalize() {
            if !roots.contains(&canonical) {
                roots.push(canonical);
            }
        }
    }
    roots
}

/// A screenshot is only served from a folder T3000 writes to: a bundle under `report_root()`, or
/// the `reports` folder the C++ host saves captures into. When the API runs from a different place
/// than T3000.exe (a dev build serving the packaged webview) that folder is not ours, so it is
/// recognised by name instead of by location.
fn is_previewable(path: &Path) -> bool {
    if image_roots().iter().any(|root| path.starts_with(root)) {
        return true;
    }
    path.parent()
        .and_then(|parent| parent.file_name())
        .and_then(|name| name.to_str())
        .map(|name| name.eq_ignore_ascii_case("reports"))
        .unwrap_or(false)
}

fn image_mime(path: &Path) -> Option<&'static str> {
    let extension = path.extension()?.to_str()?.to_lowercase();
    match extension.as_str() {
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "webp" => Some("image/webp"),
        "gif" => Some("image/gif"),
        _ => None,
    }
}

fn url_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len() * 3);
    for byte in input.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*byte as char)
            }
            _ => out.push_str(&format!("%{:02X}", byte)),
        }
    }
    out
}

fn clamp_chars(value: &str, max: usize) -> String {
    if value.chars().count() <= max {
        return value.to_string();
    }
    let mut out: String = value.chars().take(max).collect();
    out.push_str("...");
    out
}

fn kind_label(kind: &str) -> &'static str {
    match kind.to_lowercase().as_str() {
        "bug" => "Bug",
        "feature" => "Feature request",
        "support" => "Support request",
        _ => "Issue",
    }
}

fn labels_for(kind: &str, ctx: &ClientContext) -> Vec<String> {
    let mut labels = vec![match kind.to_lowercase().as_str() {
        "bug" => "bug",
        "feature" => "enhancement",
        "support" => "question",
        _ => "triage",
    }
    .to_string()];
    labels.push("customer-report".to_string());
    let area = ctx.area.trim().to_lowercase();
    if !area.is_empty() && area.len() <= 24 && area.chars().all(|c| c.is_alphanumeric() || c == '-' || c == ' ') {
        labels.push(area.replace(' ', "-"));
    }
    labels
}

fn environment_block(ctx: &ClientContext, attachments: usize) -> String {
    let mut lines = Vec::new();
    lines.push(format!(
        "- T3000 version: {}",
        if ctx.exe_version.trim().is_empty() {
            "unknown (not captured)".to_string()
        } else {
            ctx.exe_version.clone()
        }
    ));
    lines.push(format!(
        "- Windows: {}",
        if ctx.windows_version.trim().is_empty() {
            "unknown".to_string()
        } else {
            ctx.windows_version.clone()
        }
    ));
    lines.push(format!(
        "- Building: {}",
        if ctx.building.trim().is_empty() {
            "(none)".to_string()
        } else {
            ctx.building.clone()
        }
    ));
    lines.push(format!("- Panel: {}", ctx.panel));
    lines.push(format!(
        "- Device: {}",
        match ctx.device_serial {
            Some(serial) if serial > 0 => serial.to_string(),
            _ => "(none selected)".to_string(),
        }
    ));
    if !ctx.area.trim().is_empty() {
        lines.push(format!("- Screen: {}", ctx.area.trim()));
    }
    lines.push(format!("- Screenshots attached: {}", attachments));
    crate::app_config::brand_text(&lines.join("\n"))
}

fn build_body(input: &ReportInput, attachments: usize, bundle_id: Option<&str>) -> String {
    let mut body = String::new();

    body.push_str("### What happened\n\n");
    body.push_str(if input.summary.trim().is_empty() {
        "_Not described._"
    } else {
        input.summary.trim()
    });
    body.push_str("\n\n");

    if !input.details.trim().is_empty() {
        body.push_str("### Details\n\n");
        body.push_str(input.details.trim());
        body.push_str("\n\n");
    }

    if !input.steps.trim().is_empty() {
        body.push_str("### Steps to reproduce\n\n");
        body.push_str(input.steps.trim());
        body.push_str("\n\n");
    }

    if !input.expected.trim().is_empty() {
        body.push_str("### What I expected\n\n");
        body.push_str(input.expected.trim());
        body.push_str("\n\n");
    }

    body.push_str("### Environment\n\n");
    body.push_str(&environment_block(&input.context, attachments));
    body.push_str("\n\n");

    if input.include_logs && !input.log_text.trim().is_empty() {
        body.push_str("### Runtime log (last messages)\n\n```\n");
        body.push_str(clamp_chars(input.log_text.trim(), 4000).as_str());
        body.push_str("\n```\n\n");
    }

    if let Some(id) = bundle_id {
        body.push_str(&format!("<!-- t3000-report: {} -->\n", id));
    }

    body
}

fn build_draft(input: &ReportInput) -> DraftResult {
    let attachments = input.screenshot_paths.len() + input.screenshot_data_urls.len();
    let labels = labels_for(&input.kind, &input.context);
    let body = build_body(input, attachments, None);
    let summary = if input.summary.trim().is_empty() {
        "(no summary)".to_string()
    } else {
        clamp_chars(input.summary.trim(), 90)
    };
    let title = format!("[{}] {}", kind_label(&input.kind), summary);

    // Browsers cap the request line; the full text always lives in the bundle on disk.
    let url_body = clamp_chars(&body, 1200);
    let repo = github_repo();
    let github_url = format!(
        "https://github.com/{repo}/issues/new?title={}&body={}&labels={}",
        url_encode(&title),
        url_encode(&format!(
            "{url_body}\n\n_Full report, screenshot and log are attached from the Report page._"
        )),
        url_encode(&labels.join(","))
    );

    let mailto_url = format!(
        "mailto:support@temcocontrols.com?subject={}&body={}",
        url_encode(&title),
        url_encode(&clamp_chars(&body, 1500))
    );

    let forum_url = format!(
        "https://forums.temcocontrols.com/new-topic?title={}&body={}",
        url_encode(&title),
        url_encode(&clamp_chars(&body, 1500))
    );

    DraftResult {
        title,
        body,
        labels,
        github_url,
        mailto_url,
        forum_url,
    }
}

fn decode_data_url(data_url: &str) -> Option<Vec<u8>> {
    let payload = data_url.split_once(',').map(|(_, rest)| rest).unwrap_or(data_url);
    STANDARD.decode(payload.trim()).ok()
}

/// Most screenshots one report may attach.
const MAX_SCREENSHOTS: usize = 20;

/// A path in `screenshot_paths` may only name a file inside the report folders —
/// the folder the C++ host saves its captures in, and the bundles this API writes
/// (`is_previewable`). Anything else is skipped: the report builder takes paths
/// from the request, so without this it would copy any file on the host disk into
/// a bundle that `/api/report/image` then serves.
fn screenshot_source(path: &str) -> Option<PathBuf> {
    let canonical = PathBuf::from(path).canonicalize().ok()?;
    if !canonical.is_file() || !is_previewable(&canonical) {
        return None;
    }
    Some(canonical)
}

fn write_screenshots(
    input: &ReportInput,
    dir: &Path,
    written: &mut Vec<PathBuf>,
) -> Result<(), String> {
    let mut index = 0usize;
    for path in &input.screenshot_paths {
        if written.len() >= MAX_SCREENSHOTS {
            break;
        }
        let Some(source) = screenshot_source(path) else {
            continue;
        };
        index += 1;
        let ext = source
            .extension()
            .map(|e| e.to_string_lossy().to_string())
            .filter(|e| !e.is_empty() && e.len() <= 8 && e.chars().all(|c| c.is_ascii_alphanumeric()))
            .unwrap_or_else(|| "png".to_string());
        let target = dir.join(format!("screenshot-{}.{}", index, ext));
        fs::copy(&source, &target).map_err(|e| format!("copy {}: {}", source.display(), e))?;
        written.push(target);
    }
    for data_url in &input.screenshot_data_urls {
        if written.len() >= MAX_SCREENSHOTS {
            break;
        }
        let Some(bytes) = decode_data_url(data_url) else {
            continue;
        };
        index += 1;
        let target = dir.join(format!("screenshot-{}.png", index));
        fs::write(&target, bytes).map_err(|e| format!("write {}: {}", target.display(), e))?;
        written.push(target);
    }
    Ok(())
}

// ── handlers ──

pub async fn self_check_handler(Json(ctx): Json<ClientContext>) -> Json<SelfCheckResult> {
    let (suggestions, documents_searched) = self_check::evaluate(&ctx);
    Json(SelfCheckResult {
        matched: !suggestions.is_empty(),
        suggestions,
        documents_searched,
    })
}

pub async fn draft_handler(Json(input): Json<ReportInput>) -> Json<DraftResult> {
    Json(build_draft(&input))
}

pub async fn bundle_handler(Json(input): Json<ReportInput>) -> Result<Json<BundleResult>, ApiError> {
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S").to_string();
    let suffix = uuid::Uuid::new_v4().simple().to_string();
    let id = format!("{}-{}", stamp, &suffix[..6]);

    let root = report_root();
    let dir = root.join(&id);
    fs::create_dir_all(&dir).map_err(|e| fail(format!("create {}: {}", dir.display(), e)))?;

    let mut files: Vec<PathBuf> = Vec::new();
    let mut attachments: Vec<PathBuf> = Vec::new();
    write_screenshots(&input, &dir, &mut attachments).map_err(fail)?;

    let draft = build_draft(&input);
    let markdown = format!("# {}\n\n{}", draft.title, draft.body);
    let markdown_path = dir.join("report.md");
    fs::write(&markdown_path, &markdown).map_err(|e| fail(format!("write report.md: {}", e)))?;
    files.push(markdown_path.clone());

    if input.include_logs && !input.log_text.trim().is_empty() {
        let log_path = dir.join("runtime.log");
        fs::write(&log_path, input.log_text.as_bytes())
            .map_err(|e| fail(format!("write runtime.log: {}", e)))?;
        files.push(log_path);
    }

    let payload = json!({
        "id": id,
        "created": chrono::Local::now().to_rfc3339(),
        "kind": input.kind,
        "title": draft.title,
        "labels": draft.labels,
        "input": input,
    });
    let json_path = dir.join("report.json");
    fs::write(
        &json_path,
        serde_json::to_vec_pretty(&payload).unwrap_or_default(),
    )
    .map_err(|e| fail(format!("write report.json: {}", e)))?;
    files.push(json_path);

    files.extend(attachments.iter().cloned());

    Ok(Json(BundleResult {
        id,
        dir: dir.display().to_string(),
        markdown_path: markdown_path.display().to_string(),
        files: files.iter().map(|p| p.display().to_string()).collect(),
        attachments: attachments.iter().map(|p| p.display().to_string()).collect(),
    }))
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// Whether the caller presented `T3000_REPORT_SEND_KEY` as `Authorization: Bearer <key>`.
///
/// The service listens on every interface and allows any CORS origin, so the GitHub token must
/// never be spent on behalf of an anonymous request. With no key configured, nobody qualifies.
fn is_report_operator(headers: &HeaderMap) -> bool {
    let expected = std::env::var("T3000_REPORT_SEND_KEY").unwrap_or_default();
    let expected = expected.trim();
    if expected.is_empty() {
        return false;
    }
    let presented = headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .map(str::trim)
        .unwrap_or("");
    !presented.is_empty() && constant_time_eq(presented.as_bytes(), expected.as_bytes())
}

pub async fn send_handler(
    headers: HeaderMap,
    Json(req): Json<SendRequest>,
) -> Result<Json<SendResult>, ApiError> {
    let repo = github_repo();
    let bundle_id = req.bundle_id.clone();
    let body = if let Some(bundle) = req.bundle_id.as_deref() {
        format!("{}\n\n<!-- t3000-report: {} -->", req.body, bundle)
    } else {
        req.body.clone()
    };

    let token = std::env::var("T3000_REPORT_GITHUB_TOKEN").unwrap_or_default();
    let operator = is_report_operator(&headers);
    if !token.trim().is_empty() && !operator {
        tracing::warn!("report send without the operator key; returning a browser URL instead of filing");
    }
    if operator && !token.trim().is_empty() {
        let client = reqwest::Client::new();
        let response = client
            .post(format!("https://api.github.com/repos/{}/issues", repo))
            .header("User-Agent", format!("{}-report", crate::app_config::app_slug()))
            .header("Accept", "application/vnd.github+json")
            .header("Authorization", format!("Bearer {}", token.trim()))
            .json(&json!({
                "title": req.title,
                "body": body,
                "labels": req.labels,
            }))
            .send()
            .await;

        match response {
            Ok(res) if res.status().is_success() => {
                let value: Value = res.json().await.unwrap_or_else(|_| json!({}));
                let result = SendResult {
                    ok: true,
                    route: "github".to_string(),
                    issue_number: value.get("number").and_then(|v| v.as_u64()),
                    issue_url: value
                        .get("html_url")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string()),
                    url: None,
                    message: "Report filed on GitHub.".to_string(),
                };
                record_send(bundle_id.as_deref(), &result);
                return Ok(Json(result));
            }
            Ok(res) => {
                let status = res.status();
                let text = res.text().await.unwrap_or_default();
                tracing::warn!("report send failed: {} {}", status, clamp_chars(&text, 400));
            }
            Err(e) => tracing::warn!("report send error: {}", e),
        }
    }

    // No token, or the API call failed: hand the caller a URL it can open.
    let url = format!(
        "https://github.com/{repo}/issues/new?title={}&body={}&labels={}",
        url_encode(&req.title),
        url_encode(&clamp_chars(&body, 1500)),
        url_encode(&req.labels.join(","))
    );
    let result = SendResult {
        ok: true,
        route: "browser".to_string(),
        issue_number: None,
        issue_url: None,
        url: Some(url),
        message: "Open the link to file the report with your own GitHub account.".to_string(),
    };
    record_send(bundle_id.as_deref(), &result);
    Ok(Json(result))
}

/// Write the send outcome back into `<bundle>/report.json`, so the history can show later how the
/// report left T3000. Best effort: a read-only or hand-edited bundle must not fail the send.
fn record_send(bundle_id: Option<&str>, result: &SendResult) {
    let Some(id) = bundle_id else {
        return;
    };
    if id.is_empty() || id.contains("..") || id.contains('/') || id.contains('\\') {
        return;
    }
    let path = report_root().join(id).join("report.json");
    let Ok(text) = fs::read_to_string(&path) else {
        return;
    };
    let Ok(mut value) = serde_json::from_str::<Value>(&text) else {
        return;
    };
    let Some(object) = value.as_object_mut() else {
        return;
    };
    object.insert(
        "send".to_string(),
        json!({
            "route": result.route,
            "issue_number": result.issue_number,
            "issue_url": result.issue_url,
            "at": chrono::Local::now().to_rfc3339(),
        }),
    );
    if let Ok(bytes) = serde_json::to_vec_pretty(&value) {
        let _ = fs::write(&path, bytes);
    }
}

/// `screenshot-*.png` files in a bundle folder.
fn count_screenshots(dir: &Path) -> usize {
    fs::read_dir(dir)
        .map(|entries| {
            entries
                .flatten()
                .filter(|entry| {
                    let name = entry.file_name().to_string_lossy().to_lowercase();
                    name.starts_with("screenshot-") && name.ends_with(".png")
                })
                .count()
        })
        .unwrap_or(0)
}

/// File names inside a bundle folder, sorted, for the history details view.
fn list_files(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .map(|entries| {
            entries
                .flatten()
                .filter(|entry| entry.path().is_file())
                .map(|entry| entry.file_name().to_string_lossy().to_string())
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

pub async fn list_handler() -> Json<Value> {
    let root = report_root();
    let mut items: Vec<StoredReport> = Vec::new();
    if let Ok(entries) = fs::read_dir(&root) {
        for entry in entries.flatten() {
            let dir = entry.path();
            if !dir.is_dir() {
                continue;
            }
            let payload = match fs::read_to_string(dir.join("report.json")) {
                Ok(text) => text,
                Err(_) => continue,
            };
            let value: Value = match serde_json::from_str(&payload) {
                Ok(v) => v,
                Err(_) => continue,
            };
            items.push(StoredReport {
                id: value
                    .get("id")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
                    .to_string(),
                created: value
                    .get("created")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
                    .to_string(),
                kind: value
                    .get("kind")
                    .and_then(|v| v.as_str())
                    .unwrap_or("issue")
                    .to_string(),
                title: value
                    .get("title")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
                    .to_string(),
                dir: dir.display().to_string(),
                summary: value
                    .get("input")
                    .and_then(|input| input.get("summary"))
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
                    .to_string(),
                labels: value
                    .get("labels")
                    .and_then(|v| v.as_array())
                    .map(|labels| {
                        labels
                            .iter()
                            .filter_map(|label| label.as_str())
                            .map(|label| label.to_string())
                            .collect()
                    })
                    .unwrap_or_default(),
                screenshots: count_screenshots(&dir),
                files: list_files(&dir),
                send: value.get("send").map(|send| StoredSend {
                    route: send
                        .get("route")
                        .and_then(|v| v.as_str())
                        .unwrap_or("unknown")
                        .to_string(),
                    issue_number: send.get("issue_number").and_then(|v| v.as_u64()),
                    issue_url: send
                        .get("issue_url")
                        .and_then(|v| v.as_str())
                        .map(|url| url.to_string()),
                    at: send
                        .get("at")
                        .and_then(|v| v.as_str())
                        .unwrap_or_default()
                        .to_string(),
                }),
            });
        }
    }
    items.sort_by(|a, b| b.id.cmp(&a.id));
    Json(json!({ "reports": items, "total": items.len(), "dir": root.display().to_string() }))
}

#[derive(Debug, Deserialize)]
pub struct SearchQuery {
    #[serde(default)]
    pub q: String,
    #[serde(default)]
    pub limit: Option<usize>,
}

pub async fn docs_search_handler(Query(params): Query<SearchQuery>) -> Json<Value> {
    let limit = params.limit.unwrap_or(5).clamp(1, 25);
    let results = docs_index::search(&params.q, limit);
    Json(json!({
        "query": params.q,
        "results": results,
        "total_docs": docs_index::count(),
    }))
}

#[derive(Debug, Deserialize)]
pub struct PageQuery {
    #[serde(default)]
    pub id: String,
}

/// Reads one documentation page. An installed copy ships no markdown, so a page that is not on
/// disk is answered with its GitHub link instead of a dead end the user cannot follow.
pub async fn docs_page_handler(Query(params): Query<PageQuery>) -> Result<Json<Value>, ApiError> {
    let raw = params.id.trim();
    if raw.is_empty() {
        return Err(bad_request("id is required"));
    }
    let id = docs_index::relative_page_id(raw)
        .ok_or_else(|| bad_request("id must be a page id inside the documentation folder"))?;
    let url = docs_index::github_url(&id);
    if let Some((title, markdown)) = docs_index::page(&id) {
        return Ok(Json(json!({
            "id": params.id,
            "title": title,
            "markdown": markdown,
            "url": url,
        })));
    }
    match url {
        Some(url) => Ok(Json(json!({
            "id": params.id,
            "url": url,
            "source": "github",
        }))),
        None => Err(not_found("document not found")),
    }
}

#[derive(Debug, Deserialize)]
pub struct ImageQuery {
    #[serde(default)]
    pub path: String,
}

/// A screenshot is a couple of megabytes at most; refuse anything that would stall the page.
const MAX_IMAGE_BYTES: u64 = 25 * 1024 * 1024;

/// Shown in step 3 so a capture taken by the C++ host (which returns only a path) can be
/// previewed and checked before it is sent.
pub async fn image_handler(Query(params): Query<ImageQuery>) -> Result<Response, ApiError> {
    let raw = params.path.trim();
    if raw.is_empty() {
        return Err(bad_request("path is required"));
    }
    let wanted = PathBuf::from(raw);
    let mime = image_mime(&wanted).ok_or_else(|| {
        bad_request("only png, jpeg, webp and gif screenshots can be previewed")
    })?;
    let path = wanted
        .canonicalize()
        .map_err(|_| not_found("that screenshot is no longer on disk"))?;
    if !is_previewable(&path) {
        return Err((
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "that file is outside the report folders" })),
        ));
    }
    let meta = fs::metadata(&path).map_err(|_| not_found("that screenshot is no longer on disk"))?;
    if !meta.is_file() {
        return Err(not_found("that screenshot is no longer on disk"));
    }
    if meta.len() > MAX_IMAGE_BYTES {
        return Err(bad_request("that screenshot is too large to preview"));
    }
    let bytes = fs::read(&path).map_err(|error| fail(format!("could not read the screenshot: {error}")))?;

    let mut response = Response::new(Body::from(bytes));
    response
        .headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static(mime));
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(response)
}

/// Mount in `server.rs` via `.merge(crate::support::create_support_routes())`.
pub fn create_support_routes() -> Router<T3AppState> {
    Router::new()
        .route("/api/report/self-check", post(self_check_handler))
        .route("/api/report/draft", post(draft_handler))
        .route("/api/report/bundle", post(bundle_handler))
        .route("/api/report/send", post(send_handler))
        .route("/api/report/list", get(list_handler))
        .route("/api/report/image", get(image_handler))
        .route("/api/docs/search", get(docs_search_handler))
        .route("/api/docs/page", get(docs_page_handler))
}
