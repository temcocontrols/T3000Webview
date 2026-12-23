# Security bot-branch analysis

Technical review of the branches the automated agents created for the security remediation work.
Baseline: `main` @ `3d2e73f9` (webview 26.1217.01).

Status (23 Dec 2026): all 37 fix branches are triaged (26 applied, 3 partly applied, 6 skipped as accepted
risk, 1 rejected, 1 duplicate) and the gap items are closed — everything is on `review/security-bot-branches`.
The 73 bot PRs (`#61–#133`) were closed without merging; that branch holds the work.

Per-branch decision table (branch / real bug / disposition / reason / detail): **§12** at the end of this document.
(The former §4 counts table was folded into §12, hence the numbering skips 4.)

## 1. Scope

- **77 `origin/cursor/*` branches**, all authored by *Cursor Agent* on 14–15 Dec 2026:
  **37 fix / implementation branches** and **40 draft-test branches** (`*-tests-*`).
- **PR state**: on 17 Dec 2026 GitHub showed **73 open** PRs = every number `#61` … `#133`;
  58 closed, all of them historical (`≤ #60`, none of them a remediation PR) — nothing of the
  remediation work was merged. All 73 were closed without merging on 23 Dec 2026 (the work is on
  `review/security-bot-branches`, §10). `#61–#116` are the 56 PRs the Security review analysed;
  `#117–#133` (17 PRs, opened 15 Dec) cover the newer batch in §5. Four branches have **no PR**:
  `require-auth-device-writes-5833`, `fdd-routes-require-auth-34cf`, `require-auth-config-routes-ace6`,
  `protect-logging-switch-aef6` (77 branches − 4 = 73 PRs).
- **`origin/Security`** — one docs-only commit: a grouped review of the 56 "Vulnerability Remediation"
  pull requests (PRs #61–#116: 30 draft-test PRs, 26 fix PRs), written against `main` @ `60f73af1`
  (26.1215.01). Its findings are referenced below as *F1 … F30*.
- **19 legacy / product branches** (`feature/*`, `bak/*`, `dev`, `alaa`, `ThatOpen3D`) — unrelated to
  the security work, listed in §9.

The tree since the review base changed **0 files under `api/`** and 45 files under `src/` (the
`feature/t3-v2` merge), so every Rust patch still applies to current `main`; the only file-level overlap
with `main` is `src/t3-react/features/trendlogs/components/TrendChartContent.tsx`
(`require-auth-config-routes-ace6`).

## 2. Method

```powershell
git fetch origin --prune
# branches + authors
git for-each-ref --sort=-committerdate refs/remotes/origin --format='%(refname:short)|%(committerdate:short)|%(authorname)|%(subject)'
# distance to main, and per-branch changed files vs its merge-base
$mb = git merge-base main origin/cursor/<branch>
git diff --stat "$mb..origin/cursor/<branch>"
# conflict surface: files changed by more than one fix branch (§7)
# PR state (read-only): GitHub search  is:pr is:open  → 73,  is:pr is:closed → 58
```

Each fix branch was read as a diff against its merge-base and checked for:

1. **Does the weakness still exist on current `main`?** (route + handler present, input concatenated into SQL,
   path joined without canonical check, response carrying the secret, `dangerouslySetInnerHTML`, …)
2. **Does the patch close it?** (handler removed / value bound / allowlist / canonical prefix check / inert parse)
3. **What does it assume about other branches?** (credential scheme, listener `ConnectInfo`, middleware order)

Verdict vocabulary: **sound** — can merge with its draft tests; **needs change** — direction right, diff does
not close the finding or depends on another fix; **reject** — keep the competing patch.

## 3. Business-logic reality check — real issue or false alarm?

The scanner findings only make sense against how T3000 WebView actually runs. Three properties of the code
decide whether "no authentication" is a defect or a non-issue:

| Property | Verified in code | Consequence |
|---|---|---|
| The API listens on **every interface**: `TcpListener::bind("0.0.0.0:9103")` | `api/src/server.rs:523` | Every route is reachable from any device on the building LAN. |
| **CORS is wide open**: `allow_origin(Any)`, `allow_methods(Any)`, `allow_headers(Any)` | `api/src/server.rs:254-257`, `275-278` | **Any web page** the operator opens in a browser on the same PC can call `http://localhost:9103/...`, set an `Authorization` header, and read the reply. |
| The "credential" is a public constant: server `option_env!("API_SECRET_KEY").unwrap_or("secret")`, client `process.env.LOCAL_API_SECRET_KEY \|\| "secret"` | `api/src/auth.rs`, `src/lib/shared/utils/api.js:27` | The `require_auth` routes are effectively public: the default is literally `secret`, and the value ships in the bundle. |

So in this product an unauthenticated route is **not** "internal": it is public to the LAN *and* to any web
page the operator visits. The two product-intent facts on the other side are:

- the UI is served by the API itself and runs in the operator's own webview on the host — the intended caller
  is the local UI, and every route exists for it;
- the API is a helper for one operator on one PC (there is no multi-user model, no session, no roles).

Against that, the findings fall into four groups.

### 3.1 Real defects (reachable, damage in the normal deployment)

| Finding | Reachability | Why it is real |
|---|---|---|
| F1 studio `exec` (critical) | LAN + web page | Runs an arbitrary program with caller args/cwd. No business case for a web page to start local tools. **Applied (§11.1, loopback-gated variant):** route removed; Full Sim kept behind host-only + docker allowlist. |
| F2 MCP anonymous (critical) | LAN + web page | `/api/mcp` tools reboot, factory-reset and delete controllers. The MCP feature is meant for an MCP client the operator runs, with its own token. **Skipped — accepted risk (§11.2):** external MCP tools are in use and must keep calling it without a header. |
| F3 / F4 device writes, variable updates | LAN + web page | Writing setpoints/points *is* the product's core data; `GET` staying open is acceptable, writes are not. **Skipped — accepted risk (§11.2):** with the shared `secret` still in the bundle the header gate blocks only blind callers (CORS `Any` lets a web page send it, LAN clients can read it from the served JS). |
| F5 panel user / SMTP passwords, reboot, reset | LAN + web page | Responses return stored passwords. No business need to echo a password back to a browser — only "is set". **Partly applied (§11.3):** the password echo is removed; the header/admin-key guard is skipped. |
| F6 FDD routes | LAN + web page | Rule edits and analysis; integrity of diagnostics, not a compromise — medium. **Skipped — accepted risk (§11.2):** same shared-secret gate as F2/F12/F3-F4. |
| F7 developer SQL console | LAN + web page | Runs arbitrary SQL over any SQLite file the process can open. A debugging aid, not a network feature. **Partly applied (§11.8):** databases limited to the listed files, connection read-only, writing statements refused by `stmt.readonly()` — the console itself is kept. |
| F10 shared-DB configuration | LAN + web page | Can read and repoint the shared database (incl. its password) at another server. **Skipped — accepted risk (§11.2):** the gate is the shared secret again; the credential itself is protected by the random DB credential key (F14, applied §11.16). |
| F12 / F13 compiled credential | LAN + web page | `secret` is a public constant → every `require_auth` route is open. This is what makes all the others easy. **Skipped — accepted risk (§11.2):** the UI is served on `0.0.0.0:9103` and is opened from other PCs / phones on the LAN, so a per-installation secret that any LAN client can fetch is not a boundary. |
| F15 AI settings | LAN + web page | Returns the operator's model API key and MCP server keys. The UI only needs "key is set". **Applied (§11.17).** |
| F16 / F17 / F18 SQL concatenation | LAN + web page | Device tables, Haystack tags and FDD rules; the same DB holds controller passwords. **F16 applied (§11.4), F17 applied (§11.5), F18 applied (§11.6).** |
| F20 log viewer traversal | LAN + web page | Reads files outside the log tree. **Applied (§11.12):** `date` must be `YYYY-MM/MMDD`, `file` a bare `*.txt` name, and the resolved folder/file must stay inside the canonical log root — the log page's own requests are unaffected. |
| F21 studio bridge paths | LAN + web page | Read/write/delete outside the design folder; the picked-root half lets a network caller into any folder the operator chose. **Applied (§11.20):** paths confined to the design root; a picked folder is honoured only for a host caller. |
| F22 docs reader | LAN + web page | Page id escapes the docs root → arbitrary file read as the service user. **Applied (§11.11)**, and the reader now answers a page that is not on disk with its GitHub link — an installed copy ships no docs folder, so the leak only existed where a `docs` tree (or `T3000_DOCS_ROOT`) is present. |
| F25 device REST proxy | LAN + web page | Open relay from the T3000 PC to any host/port (including loopback services on the PC). **Applied (§11.21):** literal IPv4, port 80, no redirects, target must be in the device table; residual: the device table itself is still writable anonymously (F3/F4 skipped). |
| F26 – F29 XSS | stored content | Shared projects/drawings/readmes are an engineer-to-engineer workflow, so stored XSS is plausible; with CORS-wide-open the script can drive the API. **Applied (§11.22–§11.25).** |
| F30 FDD trend load DoS | LAN + web page | The API is a 32-bit process: one request can load a device's whole history and take the UI down. **Applied (§11.9):** 744 h clamp + newest 2,880 samples per point (`LIMIT`), `samples_truncated` returned and shown in the FDD panel. |

### 3.2 Real, but low severity — and the local-operator rule is the right shape

| Finding | Why low | Fix fits the product |
|---|---|---|
| F8 / F9 log deletion, activity-log wipe | Destructive, but only data loss of diagnostics; no disclosure or control. | "Operator at the host" (peer is loopback or an own interface address; `Host` and `Origin` local) is exactly the business rule; a web page cannot call it. **Applied (§11.14); F8 is the duplicate.** |
| F14 hostname-derived DB key | Needs local file read first; the ciphertext sits in the local DB which F7/F19 could reach — chained it matters. | Random per-user key (DPAPI on Windows) is the right fix. **Applied (§11.16).** |
| F19 studio store SQL / ATTACH | The studio *is* a local tool; the intended caller is the local UI. `ATTACH` to another SQLite file is a genuine escape. | **Partly applied (§11.7):** `SQLITE_LIMIT_ATTACHED = 0` on the store connection; the loopback/`Origin` gate is skipped — EEZ Studio is edited from other PCs on the LAN (product decision). |
| F23 upload directory creation | Requires the (public) credential today; effect is directory pollution. | Real path bug, small blast radius. **Applied (§11.10).** |
| F24 catalog proxy SSRF | It legitimately needs the internet only. | Public-only resolver + redirect check fits; the `T3_PROXY_ALLOW_PRIVATE` escape hatch keeps local mirrors possible. **Applied (§11.19).** |
| F11 GitHub token | Only when `T3000_REPORT_GITHUB_TOKEN` is configured. | Bearer `T3000_REPORT_SEND_KEY`, operator-set — fine. **Applied (§11.18).** |

### 3.3 False alarm — by design, not a defect

| Scanner finding | Why it is not a defect |
|---|---|
| **AI assistant outbound URLs** (MCP "test server" and caller-supplied assistant endpoint — the gap in §8) | The operator *is* the one choosing the model endpoint; a local LLM such as Ollama on `http://localhost:11434` is a supported setup. Blocking loopback/private targets would break the feature. The real protection is authentication on `/api/ai/*` (missing today), not a URL class block. Treat the URL-SSRF item as a scanner false positive. **Handled (§11.31):** choosing the endpoint / MCP URL is host-only (the `local_operator` guard) and `/api/ai/chat` dials only the operator-saved endpoint — the LAN-caller SSRF is closed while Ollama on the host keeps working. |
| **Device REST proxy to private LAN ranges** | The controllers are private-range devices; the proxy exists to reach them from the browser. The defect is "any host/port", not "private addresses" — the discovered-device + port 80 rule (F25 fix) is the business-correct restriction. |
| **MCP token file under `ai-assistant/`** (part of F2's note) | Only a problem because the developer file browser is open (gap §8). Per business the file browser is a developer tool for the operator on the host — make that host-only rather than moving the token. **Done (§11.33):** `/api/develop/files/list` and `/files/read` are host-only (the `local_operator` guard). |

### 3.4 Product decisions (resolved)

Every decision below is taken; the rows are kept as the rationale record.

| Change | Product question |
|---|---|
| F12 / F13 — per-installation secret, handed out **only on loopback** (`GET /auth/local-token`) | **Decided — skipped (§11.2).** The UI is reached from other PCs and phones on the LAN (`0.0.0.0:9103`), so loopback-only breaks remote login/logout/Modbus writes, and letting the token endpoint answer LAN callers makes the token self-serve — no protection either. Protecting a LAN-open UI needs a user login, not a shared secret. |
| F3/F4/F6/F10 gates + client half | **Decided for F3/F4 — skipped (§11.2).** The other gates follow the same shared-secret argument. Wherever a gate is kept, anything else that calls the API (a script, an integration, the C++ host) has to send the header too. |
| `protect-logging-switch-aef6` — `log.*` keys refused on the generic config writers | **Decided — skipped (§11.2).** The non-auth part (the generic config writer no longer writes log policy) is worth taking later if a client still writes those keys through the generic API. |
| `local-only-activity-log-wipe-8c6e` / `lock-down-develop-sql-console-3b99` | **Decided — applied for F9 (§11.14)**. Same PC only, where "same PC" includes the machine's own LAN address so the host can browse via `http://<pc-ip>:9103`; other PCs keep every read route and lose the clear / purge / raw-SQL routes. |
| HVAC drawing routes — `GET/PUT/DELETE /api/design-hub/hvac-drawings[/:id]` (`api/src/eez_studio/mod.rs`); draft test `hvac-drawing-auth-tests-541e` (PR #122), **no fix branch** | **Decided — skipped, accepted risk.** The missing login again: the four routes have no auth, and the test only requires that an unauthenticated caller be refused. `local_operator` (host-only) is the only gate available and it would break the real cross-browser flow — drawings live in the browser's localStorage with a best-effort disk mirror, and another browser/PC opens a drawing that only exists on disk via `GET .../:id` (403 → "unavailable"). Same exposure class as the rest of `/api` (F2/F12/F3/F4/F6/F10); a login is the real fix. |

**Bottom line.** Of the 30 findings in the Security review, **23 are real defects in the normal
deployment** (§3.1 — the "no auth" family is real here, not scanner noise, because of `0.0.0.0` +
CORS-any + the constant secret) and **7 are real but low-severity** where a host-only rule matches the
product (§3.2). The only genuinely false-alarm family is the **AI assistant / MCP outbound-URL SSRF**
(§3.3), which is by design and should be handled by authentication rather than by blocking private
addresses. Four fixes change behaviour enough to need a product decision before they land (§3.4).

## 5. Fix branches

Finding ids F1–F30 are the Security review's numbering; whether each finding is a real defect, a low-severity
issue or by design is classified in **§3**.

### 5.1 Command execution and route authentication

| Branch | Finding / PR | Verdict | Analysis |
|---|---|---|---|
| `remove-studio-exec-endpoint-a0ec` | F1 (critical) | **applied (§11.1, loopback-gated variant)** | Removes `POST /api/eez-studio/exec`, `exec_command`, `ExecRequest/ExecResponse` (`Command::new(&req.cmd)` with caller args + cwd, no auth) and the `/api/eez-studio/exec` route in `api/src/eez_studio/mod.rs`; `src/t3-eez-bridge/stubs/child-process.ts` stops calling the backend (`runViaBackend` / synchronous-XHR `runSync` now return "command not available"). An allowlist would not close it — the removed route is the right fix. **Rebase the other `eez_studio/mod.rs` patches on this one.** Applied as the loopback-gated Full Sim (`lvgl_sim_exec`): host-only caller + docker argument allowlist instead of deleting the feature. |
| `per-install-api-secret-47c3` | F12 | **skipped — accepted risk** | Not applied: the server is opened from LAN browsers other than the host, and a token handed out to LAN callers protects nothing (§11.2). Technical content for the record: deletes `option_env!("API_SECRET_KEY")` + its fallback and the workflow env entries; first use writes 32 random bytes (hex) to `webview_api_secret.key` beside the webview DB (`0600` on Unix; refuses all authenticated calls when it cannot be created); constant-time compare; bundled UI fetches it from `GET /auth/local-token` (loopback peer + loopback `Host` + loopback or absent `Origin`); client `LocalApiSecretPromise`, `src/lib/vue/api.js`, Modbus upload headers updated. Behaviour change: a browser on another PC can no longer obtain the credential. |
| `stop-shipped-api-key-bypass-d83a` | F13 | **reject** | Removes the bundled key but stores the operator key in `localStorage` (`localApiKey`) with **no UI to enter it**, and rewrites the same `auth.rs` + client files as `per-install-api-secret-47c3`. Keep the test branch `client-shipped-api-secret-tests-9dee` as the regression for F12 instead. |
| `require-mcp-auth-0437` | F2 (critical) | **skipped — accepted risk** | Not applied: external MCP clients (VS Code, `mcp-remote`, operator scripts) call `/api/mcp` directly, so a token requirement would break them until every config gains an `Authorization` header (see §11.2). Technical content for the record: Bearer token (`T3000_MCP_TOKEN` or `ai-assistant/mcp_access_token`) with constant-time compare, fails closed. **Gaps:** (a) the middleware is `route_layer` registered before `.route("/api/mcp/current-device", …)` — in Axum that layer does not cover routes added later, so `POST /api/mcp/current-device` (which writes `ui_device` into the shared device-context file) stays anonymous; (b) the token file is created under the runtime tree that `/api/develop/files/list|read` can read (and on Windows has no restrictive ACL). Length of the token is observable (returns before compare when lengths differ) — minor. |
| `require-auth-device-writes-5833` | F3 + F4 | **skipped — accepted risk** | Not applied (§11.2). Technical content for the record: `require_auth_for_writes` (GET/HEAD/OPTIONS pass, everything else `require_auth`) on `t3_device_routes()`,`require_auth` on the native `POST /api/t3000/ffi/call`; `quasar.config.js` boots `api-auth`, which patches `window.fetch` + `XMLHttpRequest` to add the header for those two paths. **Gap:** `api-auth.ts` sends `process.env.LOCAL_API_SECRET_KEY \|\| "secret"` — the compiled credential from F12/F13; gating writes on a value shipped in the bundle does not change who can call the route. Must send the per-installation secret after F12. Also `GET` stays open (F5 covers reads). |
| `require-auth-panel-secrets-reset-f31d` | F5 | **partly applied (§11.3)** | Applied: `password` dropped from the email-alarm serializer, user responses return `has_password` + empty password, blank password keeps the stored value, users-refresh payload drops `password` and the 500 no longer echoes the C++ body. Skipped: the `secret_route_guard` middleware (generic paths naming `users`/`email` refused unless the dedicated route — F16's table allow-list covers that; reboot/reset need `T3_DEVICE_ADMIN_KEY`, which would disable reboot for everybody). Original analysis for the record: Sound parts: `password` dropped from the email-alarm serializer, user responses return `has_password` + empty password, blank password keeps the stored value, users-refresh payload drops `password`, generic table paths naming `users`/`email` refused unless the dedicated route, reboot/reset need `T3_DEVICE_ADMIN_KEY` (`x-t3-device-admin-key`) which is rejected if it equals the API credential. **Gaps:** `has_api_key` still compares against the compiled `api_secret()`; the router is mounted with `.nest("/api/t3_device", …)` and there is no HTTP test through the nest (its `classify` is only unit-tested with pre-stripped paths `/users/42`). |
| `fdd-routes-require-auth-34cf` | F6 | **skipped — accepted risk** | Not applied (§11.2). Technical content for the record: `require_auth` as `route_layer` on `create_fdd_routes` (right shape), and the single client helper `src/t3-react/features/fdd/services/fddApi.ts::req()` adds `Authorization: process.env.LOCAL_API_SECRET_KEY ?? ''` — that fallback is a bug too (empty header vs the `"secret"` server default → 401 in local builds; should be `|| 'secret'`). No pull request. |
| `protect-logging-switch-aef6` | (new batch, no PR) | **skipped — accepted risk** | Not applied (§11.2). Technical content for the record: gates `PUT /api/logs/settings`, `POST /api/logs/profile/apply\|disable`, `PUT /api/logs/enabled` and blocks `log.*` keys on the generic config writers. **Gap:** introduces `configured_secret()` that reads `API_SECRET_KEY` from the env **or falls back to `option_env!`** — the compiled credential again, duplicating the auth module. Should reuse `require_auth` (per-installation secret). |
| `require-auth-config-routes-ace6` | F10 | **skipped — accepted risk** | Not applied (§11.2). Technical content for the record: `require_auth` on `/api/config/*` (`server_db/config_api.rs`) and 7 client callers switched to a new `localApiFetch()` helper. **Gap:** `localApiFetch` sends `LOCAL_API_SECRET_KEY \|\| 'secret'`; must send the per-installation secret. One textual conflict with current `main`: `TrendChartContent.tsx` (import line). |
| `local-only-activity-log-wipe-8c6e` | F9 | **applied (§11.14)** | New `api/src/local_operator.rs`: peer address must be this machine (loopback **or** one of the PC's own interface addresses), `Host` must be loopback / our host name / an own address, `Origin` loopback or absent; `route_layer` on its own router for `/api/flows/clear-all` + `/api/flows/purge` and for `/api/develop/logs/clear` + `/api/develop/database/query`; listener already serves `into_make_service_with_connect_info` (from F1). |
| `restrict-log-deletion-to-local-operator-c524` | F8 | duplicate | Adds a **second** `api/src/local_operator.rs` (peer + `Origin`, **no** `Host` check) and wraps `/api/develop/logs/clear` plus `/api/flows/purge\|clear-all`. Not taken — its routes are already covered by F9 (§11.14). |
| `lock-down-develop-sql-console-3b99` | F7 | **partly applied (§11.8)** | Applied: `resolve_database_file()` (one bare file name with a database extension, regular file, no symlink, inside the DB folder), read-only open flags, `prepare_read_only()` (`stmt.readonly()`). The `POST /api/develop/database/query` route and the SQL console are **kept** — the console only runs read-only statements now. Original analysis for the record: Removes `POST /api/develop/database/query` and `execute_query`; `list_tables` accepts only one normal file name with a DB extension, refuses symlinks, opens read-only with `SQLITE_OPEN_NOFOLLOW`. Left open (schema disclosure only): `GET /database/list` returns absolute paths and `GET /database/tables` returns names + row counts. |
| `confine-studio-bridge-paths-04d2` | F21 | **applied (§11.20, option A — picked folder is host-only)** | Relative half is sound: `resolve_path` returns `None` unless the result stays under the design root, `..` popped, drive/UNC components rejected, call sites return 403. **Gaps handled:** (a) a folder picked in the native dialog (`PICKED_ROOTS`) is honoured only for a caller on the host machine; (b) `exec_command` is not re-added — merged by hand onto F1. |
| `store-sql-loopback-only-a864` | F19 | **partly applied (§11.7)** | Applied: `SQLITE_LIMIT_ATTACHED = 0` on the store connection (with its unit test), so `ATTACH` fails in SQLite instead of in the textual `store_exec_refused` filter. Skipped: the loopback peer / `Origin` refusal on `store_handler` (`EEZ Studio` is edited from other PCs). Original analysis for the record: `store_handler` requires a loopback peer and loopback `Origin` (missing peer = refusal), and sets `SQLITE_LIMIT_ATTACHED = 0` on the store connection so `ATTACH` fails in SQLite instead of in a text filter; listener records peer addresses. Residual (by design): a loopback caller can still run SQL against `storage.db`. |
| `restrict-client-ping-to-registered-clients-1713` | PR #133 | **applied (§11.15)** | `/api/...` client ping only dials addresses present in the registered-client table (`registry_service.rs`), on the webview port, and the legacy heartbeat only accepts an `ip_address` matching the sender's socket address. |

### 5.2 Secrets and key management

| Branch | Finding / PR | Verdict | Analysis |
|---|---|---|---|
| `random-db-credential-key-d32d` | F14 | **applied (§11.16)** | Replaces the hostname-derived AES key with a random 32-byte key stored per user outside the runtime folder (DPAPI-wrapped `db_credential_key.dpapi` on Windows; `0600` `db_credential_key.bin` elsewhere); decryption tries the new key and falls back to the hostname key only to re-encrypt legacy rows (`migrate_legacy_encrypted_secrets`); race on creation reads the winner. Does not authenticate the config API (F10). |
| `hide-ai-provider-secrets-aa49` | F15 | **applied (§11.17)** | `GET /api/ai/settings` returns `api_key_set` instead of `api_key`; MCP server list returns `has_api_key`; `PUT` keeps the stored key only when the new key is omitted **and** provider + endpoint are unchanged (so a partial body cannot retarget a key); log line no longer prints the settings object; chat panel keeps its own copy per provider/endpoint. The routes remain unauthenticated (they no longer disclose keys). |
| `report-send-operator-key-a0b1` | F11 | **applied (§11.18)** | `POST /api/report/send` uses `T3000_REPORT_GITHUB_TOKEN` only when the caller also presents `T3000_REPORT_SEND_KEY` as a bearer token (constant-time); when unset it returns a browser URL instead of filing. Key is an env var, never in the bundle. |

### 5.3 Injection

| Branch | Finding / PR | Verdict | Analysis |
|---|---|---|---|
| `device-table-sql-injection-fix-0192` | F16 | **applied (§11.4)** | Table names in the generic CRUD path must match `get_valid_table_names()` exactly; search text and serials become `?` parameters; insert/update column names must match a column the DB reports and be alphanumeric/underscore. `count_records` still concatenates the table name but only from fixed callers. Does **not** add authentication (title overstates it). |
| `point-tag-sql-injection-fix-8003` | F17 | **applied (§11.5)** | `get_point_tags` / `search_points`: serials, point types and tag names bound with `?`, `IN` lists built from placeholders. `reseed_standard_tags` (both copies: `haystack/` and `t3_device/`) parameterized too (§11.34). |
| `fdd-rules-sql-parameters-bd3e` | F18 | **applied (§11.6)** | `api/src/fdd/rules.rs` inserts/updates/deletes/filters/finding persistence bound; `UPDATE` column clauses are fixed strings; `SELECT` list is `SELECT_COLS`; `IN` lists use `?` markers. The same diff parameterizes the trend-history query in `api/src/fdd/series.rs` — `bound-fdd-trend-history-load-f2a1` edits the same function and still concatenates it (see 5.7). |
| `flow-payload-path-containment-5ddf` | PR #131 | **applied (§11.13)** | Flow payload read/delete only accepts paths inside the flow log directory (`api/src/logging/flow_api.rs`). Same file as F8/F9 — the `local_operator` changes were merged on top (§11.13 / §11.14). |
| `bound-font-extract-codepoints-0601` | PR #128 | **applied (§11.29)** | Bounds the code-point span per `extract-font` request in `api/src/eez_studio/mod.rs` before materializing ranges: bounds must be integers in `0..=U+10FFFF`, inverted ranges refused (400), and one budget of 32768 code points per request (ranges + symbols + all font entries, before dedup) charged before anything is pushed (413). |
| `font-glyph-bitmap-oob-fix-f82c` | PR #129 | **applied (§11.30)** | Glyph bitmap copy in `api/src/eez_studio/font_extract.rs` uses FreeType `pitch` and pixel mode instead of assuming a flat buffer: only 8-bit gray bitmaps are copied (row by row, negative pitch handled, buffer length checked against `|pitch| * rows`); other modes / null / too-small buffers skip the glyph. |

### 5.4 Path traversal

| Branch | Finding / PR | Verdict | Analysis |
|---|---|---|---|
| `log-viewer-path-traversal-fix-ca3c` | F20 | **applied (§11.12)** | `date` must be `YYYY-MM/MMDD` digits; `file` a single `*.txt` name (no separators / drive prefix / dot segment); day dir resolved only if every component is a real dir (not a link) and the canonical path stays under the canonical log root; file opened only if `symlink_metadata` says regular file and the opened handle's identity matches (Windows: length + timestamps, weaker but the allowlist is the control); `clear_logs` uses `file_type()` (no link following). Does not authenticate the reader (F8). |
| `docs-page-traversal-fix-63ef` | F22 | **applied (§11.11)** | `relative_page_id` (no slash / backslash / colon / control chars / trailing dot or space, so `..` fails) + `resolve_inside` (canonical docs root, rejects symlink escape) used by the HTTP docs reader **and** the MCP docs tool (`api/src/mcp/dispatch.rs`). On top of the branch: a page that is not on disk returns its GitHub link instead of 404/error (installed copies ship no docs folder; the web app already reads markdown from GitHub raw), and `DOCS_CONFIG.githubRawUrl` now points at `main` instead of the stale `feature/lvgl-svg-renderer` branch. |
| `upload-path-confinement-fix-aa71` | F23 | **applied (§11.10)** | `safe_sub_dir` accepts only normal components (parent/root/prefix → error before any `create_dir_all`); `create_sub_dirs` creates one level at a time and reuses an entry only when `symlink_metadata` says real dir; file opened with `create_new`. Route still behind `require_auth` (real credential only after F12). |

### 5.5 Server-side request forgery

| Branch | Finding / PR | Verdict | Analysis |
|---|---|---|---|
| `catalog-proxy-ssrf-fix-62f3` | F24 | **applied (§11.19)** | Dedicated client: `no_proxy`, custom `PublicOnlyResolver` (refuses the connect if any resolved address is blocked), literal IPs classified before the resolver; blocked ranges include loopback, private, link-local, unspecified, broadcast, multicast, documentation, `0.0.0.0/8`, `100.64.0.0/10`, `198.18.0.0/15`, `240/4` + IPv6 equivalents and IPv4 embedded in IPv6 (mapped, compatible, NAT64); redirects followed only when the next target passes the same check, max 10; 32 MiB body cap unchanged. Operator escape hatch `T3_PROXY_ALLOW_PRIVATE`. |
| `device-proxy-discovered-only-17f0` | F25 | **applied (§11.21, residual noted)** | Target must be a literal IPv4, port fixed at 80, redirects off, host names / embedded ports / `x-device-port` removed, and the address must exist in `DEVICES`. **Residual:** `DEVICES` is still writable by anonymous callers (F3/F4 skipped; F16 only parameterised the SQL), so the allowlist is only as strong as the device table — loopback/link-local/multicast and every port other than 80 stay blocked regardless. |

### 5.6 Cross-site scripting (front end)

| Branch | Finding / PR | Verdict | Analysis |
|---|---|---|---|
| `escape-drawing-background-color-0377` | F26 | **applied (§11.22)** | `drawingToSvg` passes `backgroundColor` through the existing `escapeXml` before `fill="…"`; the attribute is double-quoted. |
| `sanitize-project-markdown-0e9c` | F27 | **applied (§11.23)** | `sanitizeMarkdownHtml` parses in `createHTMLDocument()` and runs DOMPurify 3.2.6 with a formatting allowlist (`a`, `img` allowed; attributes `alt/class/href/id/src/title`; data- and ARIA- off; `href`/`src` must pass the safe-URL check which strips scheme-obfuscating chars); falls back to escaping when DOMPurify is unavailable. Used by the dashboard markdown widget, readme, docs browser and wizard; `openLink` allows only http/https/mailto. Protocol-relative URLs (`//host`) still pass the safe-URL check — links/images only, no script. |
| `hvac-symbol-color-xss-fix-3e68` | F28 | **applied (§11.24)** | Built-in template parsed first; placeholder values written with `setAttribute`; `SetFillColor`/`SetStrokeColor` accept only `SanitizeColor` values (hex, rgb/rgba, hsl/hsla, local `url(#id)`, single keyword), opacity/width only finite numbers; invalid → template default. Both `src/lib/t3-hvac` and `src/lib/vue/T3000/Hvac` copies updated. `srcSymbolSvg` is still concatenated into the template before parsing — it comes from `ToolSvgData.GetSvgDataString(symbolName)`, a fixed `switch` over built-in SVG strings, so no drawing data reaches it. |
| `clipboard-paste-xss-fix-612d` | F29 | **applied (§11.25)** | Pasted HTML parsed with `DOMParser` (no browsing context) instead of the jQuery HTML constructor; text written into clipboard HTML goes through `EscapeHTMLText` (`& < > " '`). Both copies of `T3Clipboard.ts` updated. |
| `dashboard-table-xss-fix-bb29` | PR #132 | **applied (§11.26)** | New `eez-studio-shared/sanitize-tabulator.ts` (`sanitizeTabulatorHtml` / `sanitizeTabulatorOptions`) applied in the dashboard widget and the instrument history tabulator. |
| `tabulator-print-header-xss-fix-018a` | PR #130 | **applied (§11.27)** | Print header/footer inserted as `textContent` and the print window markup sanitized (`src/lib/eez-studio/home/print.html`). The `tabulator.tsx` overlap with `dashboard-table-xss-fix-bb29` was resolved by taking the `textContent` version on top of the options sanitizer. |
| `dashboard-archive-limits-3b58` | PR #124 | **applied (§11.28)** | `browser-polyfill.ts`'s `decompress` shim caps the archive (64 MiB), entry count (1000), total unpacked size (128 MiB, declared and actual) and per-entry ratio (100× above 1 MiB), with bounds-checked central-directory offsets; `open-projects-manager.ts` refuses a project URL whose origin differs from the page's. |

### 5.7 Denial of service

| Branch | Finding / PR | Verdict | Analysis |
|---|---|---|---|
| `bound-fdd-trend-history-load-f2a1` | F30 | **applied (§11.9)** | Cap is right: `effective_range_hours()` clamps to 31 days; each point reads at most `MAX_SAMPLES_PER_POINT + 1` (2,881) rows and keeps 2,880, sets `samples_truncated`, response tells the client. **Gap:** the SQL is built with `format!` for parent id / timestamp / limit — `fdd-rules-sql-parameters-bd3e` edits the same function and replaces that concatenation with bound parameters without the `LIMIT`. Whichever merges second drops the other's change: take the parameterized query **and** the `LIMIT` + flag. |

## 6. Draft-test branches (40)

Written to **fail** on current `main`; they belong with their fix, not on their own.

| Branch | Files | Rule / pair |
|---|---|---|
| `ai-settings-disclosure-tests-9a65` | `api/tests/ai_settings_disclosure.rs` | F15 / `hide-ai-provider-secrets-aa49` — taken with the fix (§11.17) |
| `auth-bypass-tests-42ed` | `api/tests/auth_bypass.rs` | F12 / `per-install-api-secret-47c3` |
| `catalog-proxy-ssrf-tests-87db` (2 commits) | `api/tests/catalog_proxy_ssrf.rs` | F24 / `catalog-proxy-ssrf-fix-62f3` — taken with the fix (§11.19) |
| `client-shipped-api-secret-tests-9dee` | `api/tests/client_shipped_api_secret_harness/*` (7 files) | F13 regression for F12 (#67) |
| `clipboard-paste-xss-tests-0277` | `test/security/clipboard-html-paste.*` | F29 / `clipboard-paste-xss-fix-612d` — taken with the fix (§11.25) |
| `config-route-auth-tests-6704` | `api/tests/config_authorization.rs`, `api/Cargo.toml` | F10 / `require-auth-config-routes-ace6` (no PR) — test PR #117, not used, gate skipped |
| `dashboard-archive-expansion-tests-8271` | `test/vitest/__tests__/dashboard-archive-expansion.test.ts` + `vitest.config.mjs` | `dashboard-archive-limits-3b58` (PR #124) — test PR #121, taken with the fix (§11.28) |
| `dashboard-table-xss-tests-8da5` | `test/vitest/__tests__/dashboard-table-html-xss.test.tsx` + harness | `dashboard-table-xss-fix-bb29` (PR #132) — test PR #127, taken with the fix (§11.26) |
| `db-backend-auth-tests-e36e` | `api/tests/db_backend_auth.rs` | F10 (gate skipped — §11.2) |
| `design-hub-background-xss-tests-801b` | `test/vitest/__tests__/design-hub-background-xss.test.tsx` | F26 / `escape-drawing-background-color-0377` — taken with the fix (§11.22) |
| `develop-log-clear-auth-tests-db71` | `api/tests/develop_log_clear_auth.rs` | F8 (duplicate — covered by F9 §11.14) |
| `develop-log-path-traversal-tests-5f99` | `api/log_traversal_tests/*` | F20 / `log-viewer-path-traversal-fix-ca3c` (not used — F20 applied §11.12) |
| `develop-sql-console-tests-f27a` | `api/tests/develop_database_console.rs` | F7 / `lock-down-develop-sql-console-3b99` |
| `device-proxy-ssrf-tests-1322` | `api/tests/device_rest_ssrf.rs` | F25 / `device-proxy-discovered-only-17f0` (not taken — the branch's own `api/tests/eez_studio/main.rs` covers it, §11.21) |
| `device-route-auth-tests-be35` | `api/src/t3_device/device_control_auth_tests.rs` | F3 / `require-auth-device-writes-5833` (not used — F3/F4 skipped) |
| `device-table-sqli-tests-f5c9` | `api/tests/device_table_sql_injection.rs` | F16 / `device-table-sql-injection-fix-0192` |
| `docs-page-traversal-tests-24a0` | `api/tests/docs_page_path_traversal.rs` | F22 / `docs-page-traversal-fix-63ef` |
| `eez-studio-exec-authz-tests-4d1d` | `api/tests/eez_studio_exec_authz.rs` | F1 / `remove-studio-exec-endpoint-a0ec` |
| `fdd-route-auth-tests-e377` | `api/tests/fdd_route_auth.rs` | F6 / `fdd-routes-require-auth-34cf` (not used — F6 skipped) |
| `fdd-sql-injection-tests-e47c` | `api/tests/fdd_sql_injection.rs` | F18 / `fdd-rules-sql-parameters-bd3e` |
| `fdd-unbounded-trend-load-tests-ee97` | `api/tests/fdd_unbounded_trend_load.rs` | F30 / `bound-fdd-trend-history-load-f2a1` |
| `flow-log-clear-auth-tests-f725` | `api/tests/flow_log_clear_auth.rs` | F9 / `local-only-activity-log-wipe-8c6e` (not used — applied §11.14) |
| `flow-payload-path-tests-d4b1` | `api/tests/flow_payload_path_security.rs` | `flow-payload-path-containment-5ddf` (PR #131) — test PR #118 (not used — applied §11.13) |
| `font-bitmap-oob-tests-fca1` | `api/tests/font_bitmap_oob/*` | `font-glyph-bitmap-oob-fix-f82c` (PR #129) — test PR #125, taken with the fix (§11.30) |
| `font-extract-bounds-tests-69f9` | `api/tests/font_extract_bounds.rs` | `bound-font-extract-codepoints-0601` (PR #128) — test PR #119, taken with the fix (§11.29) |
| `hostname-derived-db-key-tests-916a` | `api/tests/hostname_derived_db_key.rs` | F14 / `random-db-credential-key-d32d` — taken with the fix (§11.16) |
| `hvac-drawing-auth-tests-541e` | `api/tests/hvac_drawing_authorization.rs` | `/api/design-hub/hvac-drawings` auth (PR #122) — not used, accepted risk (§3.4 / §11.2 decision) |
| `logging-switch-auth-tests-02bb` | `api/tests/logging_switch_auth.rs` | `protect-logging-switch-aef6` (no PR) — test PR #120, not used, gate skipped |
| `markdown-xss-tests-95bc` | `test/vitest/__tests__/markdown-xss.vitest.test.tsx` + stubs | F27 / `sanitize-project-markdown-0e9c` — taken with the fix (§11.23) |
| `mcp-unauth-control-tests-2855` | `api/tests/mcp_unauthenticated_control.rs` | F2 / `require-mcp-auth-0437` (not used — F2 skipped) |
| `open-panel-route-auth-tests-adf1` | `api/tests/open_device_routes_auth.rs` | F5 / `require-auth-panel-secrets-reset-f31d` (guard half skipped — §11.3) |
| `ping-client-ssrf-tests-b990` | `api/tests/ping_client_ssrf.rs` | `restrict-client-ping-to-registered-clients-1713` (PR #133) — test PR #123, taken with the fix (§11.15) |
| `point-tag-sql-injection-tests-ff5c` | `api/tests/point_tag_sql_injection.rs` | F17 / `point-tag-sql-injection-fix-8003` |
| `report-send-authz-tests-0c07` | `api/tests/report_send_authorization.rs` + `.sh` | F11 / `report-send-operator-key-a0b1` (not used — applied §11.18) |
| `store-sql-exec-tests-ec80` | `api/tests/eez_store_sql_guard.rs` | F19 / `store-sql-loopback-only-a864` |
| `studio-path-traversal-tests-1f29` | `api/tests/eez_studio_path_traversal.rs` | F21 / `confine-studio-bridge-paths-04d2` (not used — applied §11.20) |
| `symbol-color-xss-tests-e0fc` | `test/vitest/__tests__/symbol-color-xss.test.ts` | F28 / `hvac-symbol-color-xss-fix-3e68` — taken with the fix (§11.24) |
| `tabulator-print-header-xss-tests-2118` | `test/vitest/__tests__/tabulator-print-header-xss.test.ts` + runner | `tabulator-print-header-xss-fix-018a` (PR #130) — test PR #126, taken with the fix (§11.27) |
| `upload-path-confinement-tests-2ca6` | `api/tests/upload_path_confinement.rs` | F23 / `upload-path-confinement-fix-aa71` |
| `variable-update-auth-tests-efef` | `api/tests/variable_point_update_auth.rs` | F4 / `require-auth-device-writes-5833` (not used — F3/F4 skipped) |

## 7. Cross-branch conflict map

Files changed by more than one fix branch — these cannot be merged as independent pull requests:

| File | Branches |
|---|---|
| `api/src/eez_studio/mod.rs` | `remove-studio-exec-endpoint-a0ec`, `confine-studio-bridge-paths-04d2`, `store-sql-loopback-only-a864`, `catalog-proxy-ssrf-fix-62f3`, `device-proxy-discovered-only-17f0`, `bound-font-extract-codepoints-0601` |
| `api/src/auth.rs` | `per-install-api-secret-47c3`, `stop-shipped-api-key-bypass-d83a`, `require-auth-device-writes-5833`, `require-auth-panel-secrets-reset-f31d`, `protect-logging-switch-aef6` |
| `api/src/server.rs` | `per-install-api-secret-47c3`, `store-sql-loopback-only-a864`, `local-only-activity-log-wipe-8c6e`, `restrict-log-deletion-to-local-operator-c524`, `restrict-client-ping-to-registered-clients-1713` |
| `api/src/t3_develop/mod.rs` | `lock-down-develop-sql-console-3b99`, `local-only-activity-log-wipe-8c6e`, `restrict-log-deletion-to-local-operator-c524` |
| `api/src/logging/flow_api.rs` | `local-only-activity-log-wipe-8c6e`, `restrict-log-deletion-to-local-operator-c524`, `flow-payload-path-containment-5ddf` |
| `api/src/t3_device/routes.rs` | `device-table-sql-injection-fix-0192`, `require-auth-device-writes-5833`, `require-auth-panel-secrets-reset-f31d` |
| `api/src/fdd/series.rs` | `fdd-rules-sql-parameters-bd3e`, `bound-fdd-trend-history-load-f2a1` |
| `api/src/lib.rs` | `local-only-activity-log-wipe-8c6e`, `restrict-log-deletion-to-local-operator-c524` |
| `api/src/local_operator.rs` | `local-only-activity-log-wipe-8c6e`, `restrict-log-deletion-to-local-operator-c524` (**two different modules with the same name**) |
| `api/src/server_db/config_api.rs` | `protect-logging-switch-aef6`, `require-auth-config-routes-ace6` |
| `src/lib/shared/utils/api.js`, `src/lib/vue/api.js`, `src/t3-vue/pages/ModbusRegister/IndexPage.vue` | `per-install-api-secret-47c3`, `stop-shipped-api-key-bypass-d83a` |
| `src/lib/eez-studio/project-editor/flow/components/widgets/dashboard/tabulator.tsx` | `dashboard-table-xss-fix-bb29`, `tabulator-print-header-xss-fix-018a` |

Two files also changed on `main` after the review base: `TrendChartContent.tsx` (overlap with
`require-auth-config-routes-ace6`). `api/` has no changes since the review base.

## 8. Gaps — closed without a branch

These findings had no bot branch; each was implemented directly on `review/security-bot-branches` (§11.31–§11.34).

| Gap | Where | What was done |
|---|---|---|
| AI assistant SSRF | `api/src/ai/routes.rs` — MCP "test server" POST and caller-supplied assistant endpoints | **Fixed without a branch (§11.31).** Host-only guard (`require_local_operator`) on the URL-choosing routes (`PUT /api/ai/settings`, add/test/activate MCP server); `/api/ai/chat` dials only the operator-saved endpoint, never `req.settings.endpoint`. Ollama on the host and chat from other LAN PCs still work. |
| Screenshot path read | `api/src/support/routes.rs` — `write_screenshots` copies any path in `screenshot_paths` | **Fixed without a branch (§11.32).** A `screenshot_paths` entry is only copied when it canonicalizes to a file inside the report folders (the same `is_previewable` rule `image_handler` already enforces); at most 20 screenshots per report; the copied extension is restricted to short ASCII alphanumerics. |
| Developer file browser | `GET /api/develop/files/list` and `/api/develop/files/read` (`api/src/t3_develop/file_browser/routes.rs`) | **Fixed without a branch (§11.33).** Host-only (`require_local_operator`), same rule as the SQL console and log clear: the file browser is a developer tool for the operator at the PC. |
| Follow-ups noted in the review | `GET /database/list` absolute paths; `reseed_standard_tags` quote-doubling; `srcSymbolSvg` concatenation; device table API still unauthenticated after F16 | **Done (§11.34):** `GET /database/list` no longer returns the absolute path; `reseed_standard_tags` (both copies) uses bound parameters. Left as noted: `srcSymbolSvg` comes from a fixed switch over built-in SVG strings (no drawing data), and the device table API stays unauthenticated because F3/F4 were skipped (§11.2). |

## 9. Non-cursor branches (untouched by the security work)

| Branch | Last commit | State |
|---|---|---|
| `Security` | 2026-12-15 | 1 commit ahead of `main`: `docs/security/*.md` (the F1–F30 review). Docs only. |
| `feature/t3-v2` | 2026-12-17 | merged into `main` (26.1217.01) |
| `feature/lvgl-svg-renderer`, `feature/t3-eez-studio`, `feature/t3-hvac`, `feature/t3-was-web`, `feature/t3-mobile`, `feature/t3-netcore`, `feature/new-ui`, `feature/new-ui-test`, `feature/bug-fix-250304`, `feature/weld-tool` | 2025-04 … 2026-11 | behind `main` (0 ahead except `feature/t3-netcore` +5, `feature/new-ui-test` +24) |
| `bak/t3-was-web-260319`, `-260605`, `-260814` | 2026-03 … 2026-08 | backups, behind `main` |
| `dev` (2024-05), `alaa` (2025-07), `ThatOpen3D` (2025-01) | old | behind `main` |

## 10. Application order on `review/security-bot-branches`

All items below are applied; the list records the order they were landed in and where each is documented.

1. `remove-studio-exec-endpoint-a0ec` + test `eez-studio-exec-authz-tests-4d1d` (F1).
2. ~~`per-install-api-secret-47c3`~~ — **skipped (§11.2)**. The shared credential stays as it is; the gates
   below still send it from the client and are a speed bump, not a lock.
3. Gate group **closed**: F5's secret-hiding half applied (§11.3); the guard halves and the other gates
   (F2, F12, F3/F4, F6, F10, `protect-logging-switch-aef6`) are skipped (§11.2).
4. Injection: **`device-table-sql-injection-fix-0192` applied (§11.4)**, **`point-tag-sql-injection-fix-8003` applied (§11.5)**,
   **`fdd-rules-sql-parameters-bd3e` applied (§11.6)**, `store-sql-loopback-only-a864` **partly applied (§11.7 — ATTACH limit only)**, `lock-down-develop-sql-console-3b99` **partly applied (§11.8 — read-only console kept)**.
5. ~~`bound-fdd-trend-history-load-f2a1`~~ — **applied (§11.9)**: merged onto the F18 parameterized `load_series`
   (bound parameters + 744 h clamp + newest-2,880 `LIMIT`), plus the amber hint on the FDD page.
6. Path: **`upload-path-confinement-fix-aa71` applied (§11.10)**, **`docs-page-traversal-fix-63ef` applied (§11.11)**,
   **`log-viewer-path-traversal-fix-ca3c` applied (§11.12)**, **`flow-payload-path-containment-5ddf` applied (§11.13)**, **`confine-studio-bridge-paths-04d2` applied (§11.20, picked folder is host-only)**.
7. **`catalog-proxy-ssrf-fix-62f3` applied (§11.19)**, **`device-proxy-discovered-only-17f0` applied (§11.21, device-table write auth still open)**.
8. **`random-db-credential-key-d32d` applied (§11.16)**, **`hide-ai-provider-secrets-aa49` applied (§11.17)**, **`report-send-operator-key-a0b1` applied (§11.18)**.
9. Front-end (independent of the API): **`escape-drawing-background-color-0377` applied (§11.22)**, **`sanitize-project-markdown-0e9c` applied (§11.23)**, **`hvac-symbol-color-xss-fix-3e68` applied (§11.24)**, **`clipboard-paste-xss-fix-612d` applied (§11.25)**, **`dashboard-table-xss-fix-bb29` applied (§11.26)**, **`tabulator-print-header-xss-fix-018a` applied (§11.27)**, **`dashboard-archive-limits-3b58` applied (§11.28)**.
10. **`local-only-activity-log-wipe-8c6e` applied (§11.14)** — one `local_operator` module, also on `/api/develop/logs/clear` and
    `/api/develop/database/query` (F8 is its duplicate, not taken).
    **`restrict-client-ping-to-registered-clients-1713` applied (§11.15)**; **`bound-font-extract-codepoints-0601` applied (§11.29)**; **`font-glyph-bitmap-oob-fix-f82c` applied (§11.30)**; **AI endpoint guard applied (§11.31)**; **screenshot path read applied (§11.32)**; **developer file browser host-only applied (§11.33)**; **follow-ups applied (§11.34)**; **font size/bpp bound applied (§11.35)**.

### Verification (23 Dec 2026, branch head `64c6f99b`)

`cargo check --manifest-path api/Cargo.toml --tests` clean. Rust suites, all green:
`ai_endpoint_guard` 3/3, `ai_settings_disclosure` 3/3, `develop_database_viewer_guard` 2/2,
`develop_files_guard` 1/1, `eez_bridge_guards` 11/11, `eez_store_attach_guard` 1/1,
`local_operator_guard` 3/3, `support_routes` 9/9, `font_extract_bounds` 7/7, `font_bitmap_oob` 2/2,
`hostname_derived_db_key` 2/2.

Environment-bound, not code failures:
- `ping_client_ssrf` 4/5 — the fifth test binds a probe on `127.0.0.2:9103` and fails (os error 10013)
  while `T3000.exe` holds `0.0.0.0:9103` on the test PC; re-run with the app closed.
- `catalog_proxy_ssrf` 0/9 — the harness needs `sudo` to build its proxy lab (Linux only).

Front end: vitest `dashboard-archive-expansion` + `symbol-color-xss` + `markdown-xss` +
`design-hub-background-xss` 27/27; `dashboard-table-html-xss` + `tabulator-print-header-xss` 8/8
(needs `CHROME_PATH`); `node test/security/clipboard-html-paste.test.mjs` pass.

## 11. Applied changes (by entry)

Each entry: what changed, the paired test branch (taken / not taken / added), and the compile state at the time.

### F1 / PR #95 — `remove-studio-exec-endpoint-a0ec`

Applied as in the branch: the `/api/eez-studio/exec` route and `exec_command` / `ExecRequest` /
`run_with_timeout` are removed from `api/src/eez_studio/mod.rs`, and the client stub no longer calls the backend.

Follow-up added so the one affected business feature keeps working:

- **`POST /api/eez-studio/lvgl-sim/exec`** (`api/src/eez_studio/mod.rs`) — the LVGL **Full Sim** Docker build.
  Docker only: `args[0]` in `compose | exec | cp | stop | ps | --version`; `compose` subcommand in
  `build | down | run | up | ps | stop | logs | exec`; flags limited to
  `-c -d -f -p -rf --rm --remove-orphans --version`; `cwd` and the `docker cp` source must resolve inside the
  T3000 data root; the caller must be loopback (peer + loopback `Host` + loopback/absent `Origin`); 15-minute
  timeout. No program name is ever taken from the caller.
- `api/src/server.rs` — served with `into_make_service_with_connect_info` so the peer address is available.
- `src/t3-eez-bridge/stubs/child-process.ts` — forwards only `docker` to the new endpoint; every other command
  still reports "not available" (the "Execute Command" flow action and the yarn extension install are gone on
  purpose — the action was a second path to the same RCE).

Compile state: `cargo check --manifest-path api/Cargo.toml --tests` passes, `npm run typecheck` → *no regressions*.

### 11.2 Skipped — accepted risk

#### F2 / PR #74 — `require-mcp-auth-0437`

**Decision: not applied.** `/api/mcp` stays unauthenticated, so external MCP clients (VS Code, Claude via
`mcp-remote`, operator scripts) keep working with the config they already have. A bearer token would require
every one of them to add an `Authorization` header first.

Accepted exposure: any PC on the LAN — and any web page open in a browser on the T3000 host (CORS is `Any`) —
can call `/api/mcp` and therefore the destructive tools (`t3000_device_control` reboot / `reset_defaults`,
`t3000_device_delete`, `t3000_point_write`, …) and rewrite `/api/mcp/current-device`.

If this is ever revisited, the branch content is sound (token in `T3000_MCP_TOKEN` or
`ai-assistant/mcp_access_token`, constant-time compare, fails closed) but needs three fixes first:
(a) move the `/api/mcp/current-device` routes **above** the `route_layer` — today the layer is registered
before them so they would stay open; (b) accept the local API secret as well as the bearer token (the T3000 UI
posts to `/api/mcp/current-device` from `deviceTreeStore.ts:1169/1194` without any header), and add that
header to those two fetches; (c) the token file sat under the runtime tree that the developer file browser
(`/api/develop/files/*`, §8) could read — **now closed**: the file browser is host-only since §11.33. A cheaper
alternative that
needs no client change is the loopback/`Host`/`Origin` gate used for Full Sim in §11.1, which blocks web pages
and other PCs but keeps local MCP clients working.

#### F12 / PR #92 — `per-install-api-secret-47c3`

**Decision: not applied.** Deployment fact that settles it: the bundled UI is started by T3000 as a Rust server
on `localhost:9103` and is opened **from this PC, from other PCs on the LAN and from phones** at
`http://<pc>:9103`. A per-installation secret is only worth something if it can be obtained locally; the moment
`GET /api/auth/local-token` answers LAN callers (needed, or remote browsers lose `localApi`), anyone on the LAN
can fetch the same token and the gate equals today's. So the branch can keep the LAN working or keep the token
meaningful — never both.

What the loopback-only version would have broken on remote browsers: legacy `LoginPage.vue`
(`POST /api/login`, `POST /api/user`), `UserTopBar.vue` (`POST /api/logout`) and
`ModbusRegister/IndexPage.vue` — Modbus register create/delete/settings writes and the Modbus file upload
(`Authorization` is `null` until the token resolves). Everything else (device tables, trend, FDD, EEZ studio,
mobile) is not behind `require_auth` on main and would be unaffected.

Kept for the record: the branch itself is sound (32 random bytes from `OsRng`, `webview_api_secret.key` beside
the webview DB with `create_new`, `0600` on Unix, constant-time compare, fails closed, `GET
/api/auth/local-token` gated on loopback peer + loopback `Host` + loopback/absent `Origin`, plus an unrelated
hardening of `POST /api/login` so `open::that` only accepts the configured `REMOTE_API_URL`). The
`allowed_login_url` fix is worth taking separately.

What replaces it, per §3.2 and §3.4: loopback (`local_operator`) gates on the features that are local tools
(developer SQL console F7, log deletion F8/F9, studio store SQL F19, Full Sim — done), an `Origin`/`Host`
guard on state-changing routes so a foreign web page cannot drive `localhost:9103` (the real vector in the
F12 row, since CORS is `Any`), and a real user login if protection against other LAN users is ever needed.
The shared `secret` credential stays as it is; the gate branches still send it from the client wherever they are applied, so they remain a speed bump rather than a lock.

#### F3 + F4 — `require-auth-device-writes-5833` (no PR)

**Decision: not applied.** The branch itself is sound: `require_auth_for_writes` (GET/HEAD/OPTIONS pass,
everything else `require_auth`) as a `route_layer` at the end of `t3_device_routes()`, `require_auth` on
`POST /api/t3000/ffi/call`, and `src/boot/api-auth.ts` (booted right after `eez-polyfill`) which monkey-patches
`window.fetch` + `XMLHttpRequest` to add `Authorization: <LOCAL_API_SECRET_KEY || "secret">` for URLs on
`window.location.hostname | localhost | 127.0.0.1` port 9103 whose path is `/api/t3_device…` or
`/api/t3000/ffi/call`. Every gated write in `src/` uses an absolute `hostname:9103` URL, so the patch would
have covered this PC, other PCs and phones.

Why it is skipped anyway: with F12 skipped the value it checks is still the compiled constant, and the two
callers that matter pass it trivially — a foreign web page can set the header because CORS is
`allow_origin(Any) + allow_methods(Any) + allow_headers(Any)` (`api/src/server.rs:254-257`; the preflight is
answered by the `CorsLayer` before the route), and a LAN client can read `"secret"` out of the JS bundle the
same server hands out. What the gate does block is only blind callers (scanners, a curl/Postman user with the
URL), at the cost of breaking any external script that POSTs to `/api/t3_device` or `/api/t3000/ffi/call`, of
documenting a header in `docs/t3000/api-reference/*.md`, and of a 93-line global fetch/XHR patch in the app
boot path.

If it is ever revisited: `api-auth.ts` also needs `url.port === window.location.port` (any UI served from
another port/proxy would otherwise get 401), and the test branches
`device-route-auth-tests-be35` / `variable-update-auth-tests-efef` stay unused.

#### F6 — `fdd-routes-require-auth-34cf` (no PR)

**Decision: not applied.** `route_layer(from_fn(require_auth))` on `create_fdd_routes()` would cover all five
`/api/fdd/*` routes (rules CRUD, toggle, analyze, faults), and the only client caller —
`src/t3-react/features/fdd/services/fddApi.ts::req()` — gets the `Authorization` header in the same branch.

Skipped for the same reason as F2/F12/F3-F4: the shared `secret` is in the bundle and CORS lets any header
through, so a web page or LAN client passes; it only stops blind callers, and the FDD routes' worst case is rule
edits / findings wipe, not controller control. The branch also has a client bug worth remembering:
`process.env.LOCAL_API_SECRET_KEY ?? ''` sends an empty header when the variable is absent at build time, while
the server default is `"secret"` → every FDD call would 401 in a local build (`|| 'secret'`, as in
`src/lib/shared/utils/api.js`, is what it should be). Test branch `fdd-route-auth-tests-e377` stays unused.

#### F10 — `require-auth-config-routes-ace6` (no PR — its test branch `config-route-auth-tests-6704` is PR #117)

**Decision: not applied.** `require_auth` on `/api/config/*` (`api/src/server_db/config_api.rs`) plus a
`localApiFetch()` helper on 7 client callers (sends `LOCAL_API_SECRET_KEY || 'secret'`). Same shared-secret
argument: the value is in the bundle and CORS lets the header through, so the gate only stops blind callers. The
real exposure in the F10 row — the shared database password readable and the target repointable — is better
handled by F14 `random-db-credential-key-d32d` (random per-user key instead of the hostname-derived one), which
was applied in §11.16. Test branches `config-route-auth-tests-6704` (#117) and `db-backend-auth-tests-e36e` stay
unused.

#### `protect-logging-switch-aef6` (no PR — its test branch `logging-switch-auth-tests-02bb` is PR #120, no finding id)

**Decision: not applied.** Gates `PUT /api/logs/settings`, `POST /api/logs/profile/apply|disable`,
`PUT /api/logs/enabled` and blocks `log.*` keys on the generic config writers; its `configured_secret()` even
falls back to `option_env!` (the compiled credential), duplicating `auth.rs`. Same shared-secret argument.
The non-auth half — the generic config writer refusing `log.*` keys — is worth taking later if any client still
writes log policy through the generic API. Test branch `logging-switch-auth-tests-02bb` (#120) stays unused.

### 11.3 Applied — F5 / PR #94 `require-auth-panel-secrets-reset-f31d` (secret-hiding half only)

Taken from the branch (4 files, no auth, no client half needed):

- `api/src/entity/t3_device/email_alarms.rs` — `#[serde(skip_serializing)]` on `password`: the SMTP password is
  never serialized again (`GET /devices/:sn/settings/email`, `email-alarms`).
- `api/src/t3_device/email_settings_routes.rs` — an empty password on update means "keep the stored one".
- `api/src/t3_device/users_update_routes.rs` — `GET /users/:serial` returns `password: ""` plus
  `has_password: bool`; `update_user_full` treats a blank password for a named user as "keep stored" (blank
  name still clears the slot, so delete works).
- `api/src/t3_device/users_refresh_routes.rs` — `password` removed from the FFI refresh items, and the 500
  error no longer echoes the whole C++ response body (`Full response: …`).
- `src/t3-react/features/settings/components/EmailSettingsTab.tsx` — placeholder "Leave blank to keep current" on
  the two password inputs (the field is no longer pre-filled).

Not taken: `secret_route_guard.rs` (`Authorization` on the dedicated users/email routes, `x-t3-device-admin-key`
for reboot / reset-defaults, 403 for generic table paths naming users/email) and the `auth.rs` helper refactor.
Reasons: the shared-secret caveat (§11.2), the UI sends no `Authorization` on those saves, and the admin-key
requirement would refuse every reboot while `T3_DEVICE_ADMIN_KEY` is unset. The generic-table path to the
`USERS`/`EMAIL_ALARMS` tables is closed by F16 (`device-table-sql-injection-fix-0192`) instead: every generic
handler validates the table against `get_valid_table_names()`, which contains neither.

Behaviour notes: the email-settings and panel-user password boxes now show empty (typing sets a new password,
leaving blank keeps the stored one); an existing panel user goes straight to "Type new password" because the
current password can no longer be verified client-side; a refresh-saved **new** user row is stored with
`password: None` (`users_refresh_routes.rs`, `save_users_to_db`). `refresh_email_settings` still passes the C++
items through unstripped (C++ side not implemented yet). `has_password` is returned but not yet used by the UI.

Compile state: `cargo check --manifest-path api/Cargo.toml --tests` passes, `npm run typecheck` → *no
regressions*.

### 11.4 Applied — F16 `device-table-sql-injection-fix-0192`

Taken as-is from the branch (`api/src/t3_device/routes.rs`, +173/−68):

- `allowlisted_table()` — a requested table must match `get_valid_table_names()` exactly, else `400`;
  `bind_placeholder()`, `table_column_names()` (PRAGMA / information_schema) and `resolve_payload_columns()`
  (insert/update keys must be real columns).
- Values bound instead of interpolated in `get_table_data` (search), `get_table_records` (table + search),
  `get_device_table_data` (serial), `create/update/delete_table_record` (keys, values, id),
  `get_device_capacity` and `count_records` / `count_records_with_desc` (serial).

Business check that was done before applying: every table the UI asks for is in the allow-list (`ALARMS`,
`ARRAYS`, `PID_TABLE`, `HOLIDAYS`, `SCHEDULES`, `TRENDLOG_INPUTS`, `INPUTS`/`OUTPUTS`/`VARIABLES`, `PROGRAMS`,
`GRAPHICS`, `MONITORDATA`, plus the legacy Dashboard DB page's `DEVICES`, `TRENDLOGS`, `TRENDLOG_DATA`, …), so
no page changes behaviour. What does change: unknown table names → `400`, and `USERS` / `EMAIL_ALARMS` are no
longer reachable through the generic endpoints (they are not in the allow-list) — that closes the "generic dump"
door left open by the F5 secret-hiding change for the local SQLite backend.

Residual (note only): the MSSQL center-DB branch of `get_table_data` / `get_table_records` / `export_table`
still runs through `mssql_generic_crud`, whose `VALID_TABLES` contains `USERS` and `EMAIL_ALARMS` — its SQL is
parameterized, but the generic dump of those two tables remains possible in a server + center-DB install.

Paired test branch `device-table-sqli-tests-f5c9` (`api/tests/device_table_sql_injection.rs`) was not taken.
Compile state: `cargo check --manifest-path api/Cargo.toml --tests` passes, `npm run typecheck` → *no
regressions*.

### 11.5 Applied — F17 `point-tag-sql-injection-fix-8003`

Taken as-is from the branch (`api/src/haystack/tags_service.rs`, +27/−23):

- new `placeholders(n)` helper → `?,?,…`
- `get_point_tags` — `serial_numbers` (i32) bound into `IN (?,…)`, `point_type` bound as `AND point_type = ?`
  (previously `AND point_type = '{pt}'` with the caller's string interpolated; route
  `POST /api/haystack/point-tags/read`, plus MCP tools)
- `search_points` — SQL built incrementally; `device_serials`, `point_types`, `tag_filter` bound through
  `Vec<sea_orm::Value>` (previously `IN ('a','b')` with caller strings interpolated; MCP
  `t3000_haystack_search_points`)
- both still run on `DatabaseBackend::Sqlite` as before

Database: `tags_routes.rs::get_haystack_db` uses `state.local_config_conn` = `establish_t3_device_connection()`
→ the same local `webview_t3_device.db`; no other database touched.

Business check: inputs are already typed (`&[i32]`, `Option<&str>`, `Vec<String>`), so results are identical for
valid input; a quote in a point type or tag name no longer breaks the query and an injected `point_type` can no
longer read other rows out of the device DB. Worth noting that with F2 skipped `/api/mcp` stays open, so the MCP
Haystack tools were reachable without auth — this closes the injection on that path too.

Leftover noted by the branch: `reseed_standard_tags` in the same file still builds `INSERT`s by doubling quotes —
parameterized in §11.34 (both copies). Paired test branch `point-tag-sql-injection-tests-ff5c`
(`api/tests/point_tag_sql_injection.rs`) was not taken. Compile state: `cargo check --manifest-path
api/Cargo.toml --tests` passes, `npm run typecheck` → *no regressions*.

### 11.6 Applied — F18 `fdd-rules-sql-parameters-bd3e`

Taken as-is from the branch (2 files, +106/−117):

- `api/src/fdd/rules.rs` — new `stmt()` helper, `INSERT_RULE_SQL` / `insert_rule_stmt()`, and `?` placeholders
  everywhere (`ensure_schema` seeds, `list_rules` category filter, `get_rule_any`, `create_rule`,
  `update_rule` column clauses as fixed `col = ?` strings, `delete_rule` incl. findings, `import_rules`,
  `persist_finding`, `list_findings` incl. `LIMIT ?`).
- `api/src/fdd/series.rs` — `load_series` (trend history for `/api/fdd/analyze`) parent and detail queries
  parameterized (`serial`, `point_type`, `point_index`, `parent_id`, `start`).

Database: `fdd/routes.rs::get_db` uses `state.local_config_conn` = `establish_t3_device_connection()` → the
same local `webview_t3_device.db` (FDD_RULES, FDD_FINDINGS, TRENDLOG_DATA, TRENDLOG_DATA_DETAIL). No other
database touched.

Business check: same queries and same values as before (string values, `enabled` 1/0, JSON columns serialized
the same way, limit bound as an integer); results and ordering unchanged. Fixes the quote/JSON-injection paths
(rules CRUD, findings, `analyze` trend query).

Landing note: this branch edits the same `load_series` as F30 `bound-fdd-trend-history-load-f2a1` and does
**not** add the 31-day/LIMIT cap — F30 still has to be rebased onto this (parameters + cap +
`samples_truncated`). Paired test branch `fdd-sql-injection-tests-e47c` (`api/tests/fdd_sql_injection.rs`) was
not taken. Compile state: `cargo check --manifest-path api/Cargo.toml --tests` passes,
`npm run typecheck` → *no regressions*.

### 11.7 Partly applied — F19 `store-sql-loopback-only-a864` (ATTACH limit only)

Applied (hand-added from the branch): `forbid_attach(conn)` in `api/src/eez_studio/mod.rs` —
`sqlite3_limit(conn.handle(), SQLITE_LIMIT_ATTACHED, 0)` — called right after the store's
`rusqlite::Connection::open` so the studio's `storage.db` connection can never `ATTACH` another file. Plus the
integration test `api/tests/eez_store_attach_guard.rs::store_connection_cannot_attach_other_files` (an
obfuscated `ATT/**/ACH` script now fails inside SQLite). The existing textual `store_exec_refused()` check
stays unchanged.

Not taken: the loopback-peer / `Origin` refusal on `store_handler` (and the `ConnectInfo` extractor it needs).
Reason: EEZ Studio projects are edited from other PCs on the LAN as well, and that gate would 403 the store for
every non-loopback browser (remote PCs, phones, and the host when opened through its LAN IP). Product decision
taken with the operator.

Effect: no route blocked, no response shape changed, no client change — local PC, other PC and `ip:xx` access all
behave as before. The only difference is that a real `ATTACH` statement fails at the SQLite engine level instead
of slipping past the substring filter.

`api/src/server.rs`'s `into_make_service_with_connect_info` hunk from this branch was already in the tree from
F1. Compile state: `cargo check --manifest-path api/Cargo.toml --tests` passes, `npm run typecheck` → *no
regressions*.

### 11.8 Partly applied — F7 `lock-down-develop-sql-console-3b99` (read-only console kept)

The branch removes `POST /api/develop/database/query` entirely; that would take the Developer → Database Viewer
page's SQL console and per-table column list with it (`DatabaseViewerPage.tsx` → `getTableSchema()` and
`executeQuery()`). Instead the endpoint is kept and locked down in
`api/src/t3_develop/database_viewer/routes.rs`:

- `resolve_database_file(name)` (taken from the branch) — only one bare file name with a `.db` / `.db3` /
  `.sqlite` extension, a regular file (symlink rejected), directly inside the database directory. Used by both
  `list_tables` and `execute_query`. `../…`, sub-paths, `./x`, trailing slash, absolute paths → 404
  "Database not found".
- `open_read_only(path)` — `SQLITE_OPEN_READ_ONLY | SQLITE_OPEN_NOFOLLOW | SQLITE_OPEN_NO_MUTEX` **plus
  `SQLITE_LIMIT_ATTACHED = 0`** for both handlers (was read-write `Connection::open`), so nothing can write and
  no statement can reach a second file. The attach limit is needed because `sqlite3_stmt_readonly()` reports
  `ATTACH` as read-only (found by the guard test) — the limit is what refuses it.
- `prepare_read_only(conn, sql)` — prepares the statement and refuses it unless SQLite reports it read-only
  (`sqlite3_stmt_readonly`); a writing statement returns 400
  "Only read-only queries (SELECT, PRAGMA, EXPLAIN) are allowed". No keyword blacklist — comments, casing and
  `SELECT 1; UPDATE …` tricks cannot get a write past a check SQLite itself performs on the compiled statement.
- `list_databases` uses the shared `has_database_extension()` (same extensions as before).

Database Viewer page after this: database list, table list + row counts, column schema (`PRAGMA table_info`,
`SELECT COUNT(*)`) and `SELECT` queries work exactly as before; `INSERT/UPDATE/DELETE/DDL/ATTACH/VACUUM` from
the console are refused and shown in the Messages tab; a crafted `?database=../webview_t3_device.db` is 404. No
front-end change, route still registered, no auth/loopback change (remote PCs keep working).

New integration test `api/tests/develop_database_viewer_guard.rs` (resolver + read-only statement guard).
Paired test branch `develop-sql-console-tests-f27a` (`api/tests/develop_database_console.rs`) was not taken.
Compile state: `cargo check --manifest-path api/Cargo.toml --tests` passes, `npm run typecheck` → *no
regressions*.

### 11.9 Applied — F30 `bound-fdd-trend-history-load-f2a1` (+ FDD truncation hint)

Merged by hand onto the F18-parameterized `load_series` (the branch was cut from main before F18):

- `api/src/fdd/series.rs`
  - `MAX_RANGE_HOURS = 744` (31 days), `MAX_SAMPLES_PER_POINT = 2880`, `effective_range_hours()`, `Series { samples, truncated }`
  - parent query unchanged (F18 bindings)
  - detail query: `SELECT Value, LoggingTime_Fmt FROM (SELECT … WHERE ParentId = ? AND LoggingTime_Fmt >= ? ORDER BY LoggingTime_Fmt DESC LIMIT ?) ORDER BY LoggingTime_Fmt`, values `[parent_id, start, MAX_SAMPLES_PER_POINT + 1]` — newest 2,880 kept, the extra row sets `truncated`
  - `(ParentId, LoggingTime_Fmt DESC)` (`IDX_TRENDLOG_DETAIL_PARENT_TIME`) means SQLite stops after the LIMIT rows, so a 30-day window is cheap once the LIMIT is there — the 31-day range clamp is a sanity bound, not the performance driver (answer to the "should we downsize to 15 days" question: no, 30 days is fine).
- `api/src/fdd/mod.rs` and `api/src/mcp/tools.rs` taken from the branch: `analyze()` clamps the window, returns `samples_truncated` and `max_samples_per_point`; MCP tool description updated.
- `src/t3-react/features/fdd/services/fddApi.ts` — `AnalyzeResult` gains `samples_truncated?` / `max_samples_per_point?`.
- `src/t3-react/features/fdd/pages/FddPage.tsx` — when `samples_truncated` is true the device panel shows an amber line: "Trend history was cut to the newest N samples per point (about 2 days at 1-minute logging) — the analysis covers a shorter window than the selected X h."

Behaviour: FDD page ranges 24/48/72/168/720 h unchanged and no clamp applies (all ≤ 744). Same DB (`webview_t3_device.db`, TRENDLOG_DATA / TRENDLOG_DATA_DETAIL). Requests asking for more than 31 days are clamped; a point with more than 2,880 samples in the window keeps the newest 2,880 and the response/UI say so.

Paired test branch `fdd-unbounded-trend-load-tests-ee97` (`api/tests/fdd_unbounded_trend_load.rs`) was not taken.
Compile state: `cargo check --manifest-path api/Cargo.toml --tests` passes, `npm run typecheck` → *no
regressions*.

### 11.10 Applied — F23 `upload-path-confinement-fix-aa71`

Taken as-is from the branch (`api/src/file/routes.rs`, +63/−20; the file was untouched by other changes):

- `safe_sub_dir(raw)` — splits the `path` query into plain folder names; rejects `..`, root / UNC / drive
  prefixes; drops `.`. Validation now runs **before** `uploads_root` / any `create_dir_all`.
- `create_sub_dirs(root, parts)` — walks one level at a time; reuses an entry only when it is a real directory
  (`symlink_metadata`, so a symlink/junction/file → 400 "Invalid upload path"); handles the `AlreadyExists` race.
- collision loop uses `fs::symlink_metadata(...).is_ok()`; the file is written with
  `OpenOptions::new().write(true).create_new(true)` (no overwrite, no link following).
- `file_path` (the URL stored in `files`) is rebuilt from the validated parts, so it is normalised.

Before: `uploads_root.join(sub_dir)` → `fs::create_dir_all(&candidate)` → `canonicalize()` → `starts_with`
check — the directory tree was created **before** the check, so `?path=../../../../Temp/x` or an absolute path
left folders behind and then answered 400.

Caller in the app: the Modbus Register page image upload only
(`ModbusRegister/IndexPage.vue:455/492` → `FileUploadS3.vue:74` → `POST /api/file?path=modbus-register/devices`).
Same folder, URL, DB row and response as before; invalid paths are rejected before anything is created.
Paired test branch `upload-path-confinement-tests-2ca6` (`api/tests/upload_path_confinement.rs`) was not taken.
Compile state: `cargo check --manifest-path api/Cargo.toml --tests` passes, `npm run typecheck` → *no
regressions*.

### 11.11 Applied — F22 `docs-page-traversal-fix-63ef` (+ GitHub links instead of a dead end)

Taken from the branch, then extended. The branch's validation is unchanged:

- `relative_page_id(id)` — rejects empty, leading `/`, empty segments, `:` (drive / ADS) and control chars, a
  trailing `.` or space (Windows trims those, so `.. ` becomes `..`). `..` therefore never reaches the join.
- `resolve_inside(root, relative)` — canonical root, then canonical target, accepted only when it is a file
  **inside** that root, so symlinks cannot leave the docs folder.
- `docs_index::page` and the MCP `t3000_doc_read` tool both go through them; `t3000_doc_read` no longer strips
  `..` by string replace (`..` inside a name is not a path segment anyway).

Added because an installed copy ships **no** `docs` folder — the web app reads its markdown from GitHub
(`useMarkdownContent.ts` fetches `/docs/<page>.md`, then falls back to `githubRawUrl`), so on a user machine
the old code answered 404 for every page instead of pointing anywhere:

- `docs_index::github_url(id)` — `https://github.com/temcocontrols/T3000Webview/blob/main/docs/<id>.md`
  (validated through `relative_page_id` first).
- `GET /api/docs/page` — invalid id → 400; page on disk → `{id, title, markdown, url}`; not on disk →
  `{id, url, source: "github"}` instead of 404.
- MCP `t3000_report_docs_page` — same shape; a page that is not on disk returns the link plus a note telling
  the caller to share it, instead of `document not found`.
- MCP `t3000_doc_read` — response gains `url`, and the "not found" error carries the GitHub link.
- `src/t3-react/config/constants.ts` — `DOCS_CONFIG.githubRawUrl` pointed at the stale branch
  `feature/lvgl-svg-renderer`; now `main`.
- `api/tests/support_routes.rs` — `docs_page_reports_a_missing_document` became
  `docs_page_links_to_github_when_the_page_is_not_on_disk` + `docs_page_rejects_ids_that_leave_the_docs_folder`
  (5 traversal ids → 400).

Paired test branch `docs-page-traversal-tests-24a0` (`api/tests/docs_page_path_traversal.rs`) was not taken.
Compile state: `cargo check --manifest-path api/Cargo.toml --tests` passes, `npm run typecheck` → *no
regressions*.

### 11.12 Applied — F20 `log-viewer-path-traversal-fix-ca3c`

Taken from the branch as-is (`api/src/t3_develop/system_logs/routes.rs` is untouched by this review, so no
merge was needed).

- `parse_date_param(date)` — only `YYYY-MM/MMDD` (a 7-char `YYYY-MM` dir name plus a 4-digit day); the shape
  `get_dates` emits. Anything else → **400** on `/logs/files`.
- `is_log_file_name(file)` — a bare `*.txt` name (`len > 4`, not starting with `.`, only alphanumerics and
  `- _ . space`), so no separators, drive prefixes or dot segments.
- `is_real_dir` + `resolve_day_dir` — both `YYYY-MM` and `MMDD` must be real directories (not a symlink or
  junction) and the canonical day directory must start with the canonical log root.
- `open_log_file` + `file_identity` — `symlink_metadata` must say regular file, and the opened handle's identity
  (unix `dev`+`ino`; Windows length + modified/created) must match what was checked, so a component swapped for a
  link between the check and the open is refused instead of followed. `get_content` reads through that handle.
- `get_files` and `clear_logs` now use `entry.file_type()` (does not follow links), so a linked directory is never
  listed into and never recursed into by the clear button.

Why the UI keeps working — verified against the only callers (`FileLogsTab.tsx` lines 127/149/174 for
`/dates`, `/files?date=`, `/content?date=&file=`; `LogsPage.tsx:736` for `POST /clear`):

- `date` is the `path` field of the `/dates` response, which `get_dates` builds as `format!("{}/{}", year_month, day)`
  from an `is_year_month_dir` match plus 4 digits — exactly what `parse_date_param` accepts.
- `file` is a name returned by `get_files`, which only ever lists `*.txt`; generated names are
  `T3_Webview_API_HHHH.txt` / `T3_Webview_Initialize_HHHH.txt` (`api/src/logger.rs`) and `<uuid>_<seq>.txt`
  (`api/src/logging/flow.rs`) — all inside the allowlist.
- A bare `date=YYYY-MM` is now rejected, but nothing produces it. When a request fails, the tab shows an empty
  list (it only checks `response.ok`), so there is no error box.

Paired test branch `develop-log-path-traversal-tests-5f99` (`api/log_traversal_tests/*`) was not taken.
Compile state: `cargo check --manifest-path api/Cargo.toml --tests` passes, `npm run typecheck` → *no
regressions*.

### 11.13 Applied — `flow-payload-path-containment-5ddf` (PR #131)

Taken from the branch as-is (`api/src/logging/flow_api.rs` was untouched by this review; F8/F9 do not touch it yet).

- `resolve_payload_path(stored)` — canonicalise the flow log root (`get_t3000_log_path()`) and the stored path
  (so `..` and symlinks are resolved), require the result to be strictly inside the root and a regular file.
- `same_file` — unix `dev` + `ino`; Windows length + created + modified.
- `read_payload_file(stored)` — open the resolved path, compare the opened handle's identity with the checked
  metadata (a swap between check and open is rejected), then read through the handle. `get_payload` uses it.
- `remove_payload_file(stored)` — re-check the metadata and identity, then `remove_file`. `purge_flows` and
  `clear_all_flows` use it for both `T3_FLOW_PAYLOAD.file_path` and `T3_FLOW_STEP.payload_ref`.

Reachability today: `payload_ref` is only written by `api/src/logging/flow.rs:194` with a path built by
`write_detail_file` under the log root, and nothing in the API inserts into `T3_FLOW_PAYLOAD`; `flow_id` in these
queries already goes through `esc()`. So this is containment for the data path — it matters once a row can be
written by something else (F16 SQLi, the F7 console, F19 `ATTACH` — all closed in this review).

Behaviour difference: a payload row pointing outside the log root (or a missing file) now answers **404**
"no offloaded payload for this step" on `GET /api/flows/:flow_id/payload/:seq` where a missing file used to answer
**500** `could not read payload file: ...`; `FlowLogTab.tsx:400-402` only prints `Error <status>: <text>`, so the
page is unchanged. Normal payloads (written by `write_detail_file`, always under the log root) still read, and
`clear-all` / `purge` still delete every payload the app wrote; rows outside the root are skipped and not counted
in `deleted_payloads`.

Paired test branch `flow-payload-path-tests-d4b1` (`api/tests/flow_payload_path_security.rs`) was not taken.
Compile state: `cargo check --manifest-path api/Cargo.toml --tests` passes, `npm run typecheck` → *no
regressions*.

### 11.14 Applied — F9 `local-only-activity-log-wipe-8c6e` (+ the `local_operator` module)

New `api/src/local_operator.rs` with `require_local_operator`, used as a `route_layer` over its own
`Router::new()` that is merged into the route table, so only these four routes are gated:

| Route | Where |
|---|---|
| `POST /api/flows/clear-all`, `POST /api/flows/purge` | `api/src/logging/flow_api.rs` `flow_routes()` |
| `POST /api/develop/logs/clear`, `POST /api/develop/database/query` | `api/src/t3_develop/mod.rs` `create_develop_routes()` |

The rule (differs from the branch, see below):

- **peer** (`ConnectInfo<SocketAddr>`) must be this machine — loopback (`127.0.0.1`, `::1`, `::ffff:127.0.0.1`)
  **or** one of the PC's own interface addresses (`own_interface_addrs`: the routing address of an unconnected
  UDP socket — binding sends nothing — plus the addresses the machine name resolves to);
- **`Host`** must be `localhost`, the machine's own host name, or one of those addresses (port optional);
- **`Origin`**, when present, must be `http://`/`https://` with the same authority; `null` and any other host
  are refused.

Why the change from the branch: the branch accepted loopback only, so an operator on the **host** who opens
the UI through the PC's own LAN address (`http://192.168.1.50:9103`) would have been refused as "another PC" —
that connection's peer is the host's own address, while a real other PC connects with *its* address, which is
not ours, so the peer check still refuses it. DNS rebinding and cross-site posts stay blocked by the `Host`
and `Origin` checks.

Effect: viewing logs, listing flows, reading payloads and the database viewer's list/tables stay open to the
LAN as before; clear logs / clear flows / purge / raw SQL answer **403** from any other PC (they merely
printed the error before). `server.rs` already served `into_make_service_with_connect_info` from F1, so the
branch's one-line server change was not needed.

`api/tests/local_operator_guard.rs` comes from the branch (HTTP-level: network peer → 403, loopback → 200,
plus unit tests for authorities, origins and own-address handling).
F8 `restrict-log-deletion-to-local-operator-c524` is the weaker duplicate of this module and was not taken.
Compile state: `cargo check --manifest-path api/Cargo.toml --tests` passes, `npm run typecheck` → *no
regressions*.

### 11.15 Applied — `restrict-client-ping-to-registered-clients-1713` (PR #133)

Taken from the branch as-is (`api/src/server_db/registry_service.rs` was untouched on this branch; the
`server.rs` part of the branch — `into_make_service_with_connect_info` — is already there from F1).

- `registered_client_addr(state, q)` — refuses unless `server_db_enabled`, refuses any `port` other than
  `CLIENT_WEBVIEW_PORT = 9103`, parses `q.ip` as an IP address, requires that IP to exist in
  `SERVER_CLIENT_REGISTRY` (MSSQL `mssql_find_ips` or the SeaORM query), and builds the `SocketAddr` from the
  **stored** IP plus 9103 — no DNS lookup and nothing caller-supplied is dialled.
- `ping_client` returns `(StatusCode, Json<PingClientResponse>)`: not registered → **403** "Target is not a
  registered client"; a failed connect → generic "Not reachable" instead of the OS error text.
- `receive_heartbeat` takes `Option<ConnectInfo<SocketAddr>>` and requires the claimed `ip_address` to equal
  the peer address (`to_canonical()`, so an IPv4-mapped IPv6 peer matches), otherwise **403** — so a caller
  cannot plant a target in the registry for the ping route.

Reachability today: the route is unauthenticated and CORS is `Any`, so any LAN client or visited web page could
use the T3000 PC as a TCP port scanner (`?ip=<internal host>&port=<any>`) and read the connect result.

UI: the Ping button on Network Topology (`NetworkTopologyWidget.tsx:728-742`) calls `pingClient(entry.ip_address)`
— a registry entry, port 9103 — so it keeps working. A non-2xx answer is caught and shown as a failed ping.
No in-repo caller of `POST /api/database/server/heartbeat` exists (it is the legacy endpoint external clients
use); a client must now report its own address, which is what it sends today.

Paired test branch `ping-client-ssrf-tests-b990` (`api/tests/ping_client_ssrf.rs`) was **taken** with the fix.
Compile state: `cargo check --manifest-path api/Cargo.toml --tests` passes, `npm run typecheck` → *no
regressions*.

Residual (checked on the branch against the PR's own "Not fixed here" list):
- `POST /api/database/backend/test` (`api/src/server_db/db_backend_routes.rs:143`) still takes `host` / `port`
  from the request body and dials them in `test_mssql_connection` (`:282`), with no auth and no `local_operator`
  gate — `db_backend_routes()` is merged into the router unguarded (`api/src/server.rs:315`). Same SSRF class,
  **still open**, not part of this finding.
- The EEZ Studio proxy named there is already guarded on this branch: `/api/eez-studio/proxy-fetch` and
  `proxy-fetch-binary` (F24, §11.19) check every URL with `proxy_url_allowed` + `proxy_check_resolved`
  (`api/src/eez_studio/mod.rs:763`) and re-check each redirect hop.
- The ping route itself stays unauthenticated, like the rest of `/api` (F2 / F12 / F3 / F4 / F6 / F10, §11.2).

### 11.16 Applied — F14 `random-db-credential-key-d32d`

Taken from the branch (`api/src/server_db/db_backend_config.rs`, `db_backend_routes.rs`, `api/Cargo.toml`).

The defect: `derive_encryption_key()` built the AES-256 key by repeating the machine hostname to 32 bytes, so
`DB_BACKEND_CONFIG.password` / `connection_url` (the customer's SQL Server / MySQL / Postgres password) could be
decrypted from any copy of the local database — the hostname is published by `GET /api/database/server/registry`
and is guessable on the LAN anyway.

The fix:

- `credential_key()` — random 32 bytes from `OsRng`, cached in a `OnceLock`, created with `create_new` so two
  processes racing end up with the same key.
- Stored outside the runtime tree: Windows `%LOCALAPPDATA%\T3000\db_credential_key.dpapi` wrapped with DPAPI
  (`CryptProtectData`, `CRYPTPROTECT_UI_FORBIDDEN`); Unix `$XDG_CONFIG_HOME/T3000/db_credential_key.bin` (or
  `~/.config/...`), mode `0600`. Requires the `dpapi` + `wincrypt` winapi features in `api/Cargo.toml`.
- `decrypt_password` tries the new key first, then the legacy hostname key; `migrate_legacy_encrypted_secrets`
  (called from `load_full_config_for_type`) re-encrypts any row that still decrypts with the hostname key.
- A row that decrypts with neither key is left untouched, as before.

Operational consequence: the stored credential is now bound to the user profile. Copying the DB to another PC, or
running the API under a different Windows account than the one that saved the config, no longer decrypts — the
operator re-types the password on the Database Configuration page (`/t3000/database/config`). Only
`db_backend_config.rs` / `db_backend_routes.rs` read those columns.

Paired test branch `hostname-derived-db-key-tests-916a` (`api/tests/hostname_derived_db_key.rs`) was **taken**
with the fix, including its 8 dev-dependency entries in `api/Cargo.toml`.
Compile state: `cargo check --manifest-path api/Cargo.toml --tests` passes, `npm run typecheck` → *no
regressions*.

Assertion adapted on the branch (23 Dec 2026): `unauthenticated_status_and_sql_routes_do_not_reveal_shared_password`
expected `POST /api/develop/database/query` → **200**, but that console is host-only on this branch
(F7 §11.8 + F9 §11.14) and the test router carries no `ConnectInfo`, so the caller is refused with **403**.
The test now accepts the 403 and checks that the refusal body carries none of the stored secrets —
`cargo test --manifest-path api/Cargo.toml --test hostname_derived_db_key` → 2/2 pass.

### 11.17 Applied — F15 `hide-ai-provider-secrets-aa49`

Taken from the branch (`api/src/ai/routes.rs`, `src/t3-react/features/ai-chat/components/ChatPanel.tsx`).

The defect: `GET /api/ai/settings` returned the stored settings object including `api_key` in plain text, and
`GET /api/ai/mcp-servers` returned every tool-server `api_key`; `PUT /api/ai/settings` logged the whole body with
`info!("[AI] Settings updated: {:?}")`, so the key also landed in the log files the log page serves. All of these
routes are unauthenticated, the server listens on `0.0.0.0:9103` and CORS is `Any` — any LAN client or visited web
page could read the operator's provider key and MCP tokens.

The fix: `redact_settings()` removes `api_key` and adds `api_key_set` on both the normal and the empty-settings
responses; the MCP list returns `{id, name, url, enabled, has_api_key}`; the log line prints only provider and
model; a `PUT` without a key keeps the stored one only when provider and endpoint are unchanged; `ChatPanel` seeds
its `apiKey` from the per-provider `localStorage` cache (matched on endpoint) instead of the server response.

Behaviour consequence: the key is no longer handed to a browser that has never seen it. The browser that saved
the key keeps working from its own `localStorage`; a different browser / cleared storage shows an empty key field.
`ToolsDrawer` / `useMcpServers` never read `api_key` back from the list, so the MCP UI is unchanged.
Residual: `ai_settings.json` still stores the key in plain text and `/api/ai/*` is still unauthenticated.

Added on top of the branch (`api/src/ai/session.rs::resolve_api_key`): a chat request that arrives without an
`api_key` (that fresh browser) now uses the **stored** key — but only when the request's provider and endpoint
equal the stored ones, so a caller can never point the stored key at another server. The key still never leaves
the server; it is only used for the provider call. Result: a new browser can chat with the configured provider
without re-typing the key, while the settings drawer still asks for the key once before saving (it is the only
place that edits it).

Paired test branch `ai-settings-disclosure-tests-9a65` (`api/tests/ai_settings_disclosure.rs`) was **taken** with
the fix.
Compile state: `cargo check --manifest-path api/Cargo.toml --tests` passes, `npm run typecheck` → *no
regressions*.

### 11.18 Applied — F11 `report-send-operator-key-a0b1`

Applied by hand: F22 had already edited `api/src/support/routes.rs` and `api/tests/support_routes.rs`, so the
branch diff was merged as hunks (the `send_handler` half only, nothing of the docs reader touched).

- `is_report_operator(&HeaderMap)` — true only when `T3000_REPORT_SEND_KEY` is set and the request carries
  `Authorization: Bearer <key>` (constant-time compare); with no key configured nobody qualifies.
- `send_handler` now takes the `HeaderMap`. It files the GitHub issue server-side only when **both** the token
  (`T3000_REPORT_GITHUB_TOKEN`) and the operator key are present; otherwise it logs a warning and returns the
  prefilled browser URL — the same fallback as when no token is configured at all.
- Doc comment in `api/src/support/mod.rs` and the module header in `routes.rs` say so; the two `send_handler`
  call sites in `api/tests/support_routes.rs` pass an empty `HeaderMap`.

Why: the route is unauthenticated, the server listens on `0.0.0.0:9103` and CORS is `Any`, so with
`T3000_REPORT_GITHUB_TOKEN` set any LAN client or visited web page could file issues on the operator's GitHub
account. No file in this repository sets that token — it is an operator/deployment variable — and the C++ host /
`reportApi.ts` never send an `Authorization` header, so in practice the flag-off path (prefilled browser URL,
`ReportPage.tsx:470-480`) is what the UI already uses; with the token set the outcome changes from "filed
server-side" to "browser URL opens", which is the intended trade-off.

Paired test branch `report-send-authz-tests-0c07` (`api/tests/report_send_authorization.rs` + `.sh`) was not taken.
Compile state: `cargo check --manifest-path api/Cargo.toml --tests` passes, `npm run typecheck` → *no
regressions*.

### 11.19 Applied — F24 `catalog-proxy-ssrf-fix-62f3` (checks kept, system proxy stays usable)

Merged into `api/src/eez_studio/mod.rs` by hand (that file also carries F1). The branch's changes:

- `PublicOnlyResolver` (`reqwest::dns::Resolve`) — resolves the host, refuses when **any** answer is a blocked
  address, and returns the checked addresses so the client connects to exactly those (no check-then-connect gap).
- `proxy_url_allowed(url)` — scheme must be `http`/`https`; literal IPs are classified there, host names by the
  resolver.
- Redirect policy re-checks every hop with `proxy_url_allowed`, max 10 hops (replaced below by the manual
  `proxy_get` loop so the resolved-address check also runs on each hop).
- `is_blocked_ipv4` / `is_blocked_ip` extended: `0.0.0.0/8`, `100.64/10`, `198.18/15`, `240/4`, multicast,
  `fec0::/10`, and IPv4 embedded in IPv6 (mapped `::ffff:`, compatible `::`, NAT64 `64:ff9b::`).

Added on top of the branch: the **system proxy stays enabled** (the branch set `.no_proxy()` unconditionally, which
would have broken catalog / examples / extension downloads on a PC that reaches the internet only through an HTTP
proxy — this dev machine: `127.0.0.1:7892`). Because a proxy resolves host names itself, the checks moved in front
of the request:

- `proxy_get(url)` — the client no longer follows redirects (`Policy::none()`); each hop is checked with
  `proxy_url_allowed` (scheme + literal IP) and `proxy_check_resolved`, which resolves the host with
  `tokio::net::lookup_host` and refuses when **any** address is blocked. Max `PROXY_MAX_REDIRECTS = 10` hops,
  `Location` resolved relative to the current URL.
- `PublicOnlyResolver` stays installed as the second gate for the direct (no-proxy) case.
- `T3_PROXY_ALLOW_PRIVATE` remains the operator escape hatch: it skips the blocked-address checks (LAN mirror,
  dev Gitea) and is the only way a private target is allowed.

So both paths work out of the box: a PC with direct internet connects directly (resolver-checked), a PC behind a
system proxy goes through the proxy (pre-resolved and checked), and a private target is refused in both.

Reachability: `/api/eez-studio/proxy-fetch` and `/proxy-fetch-binary` are unauthenticated, the server listens on
`0.0.0.0:9103` and CORS is `Any`, so any LAN client or visited web page could ask T3000 to fetch an internal URL
(`http://nas.local:5000/…`, `http://169.254.169.254/…`) and read the body back.

Business impact: GitHub / `envox.hr` catalog, examples, extension downloads unchanged; an internal mirror or dev
Gitea is refused (403) unless `T3_PROXY_ALLOW_PRIVATE` is set; `proxy_device_rest` is untouched (it builds its
own `no_proxy` client already).

Paired test branch `catalog-proxy-ssrf-tests-87db` (`api/tests/catalog_proxy_ssrf.rs`) was **taken** with the fix.
Compile state: `cargo check --manifest-path api/Cargo.toml --tests` passes, `npm run typecheck` → *no
regressions*.

### 11.20 Applied — F21 `confine-studio-bridge-paths-04d2` (option A: picked folder is host-only)

Merged into `api/src/eez_studio/mod.rs` by hand: the branch's base still carries `exec_command`, and that file also
holds F1/F19/F24, so only the `resolve_path` hunks and their call sites were taken.

- `resolve_path(base, user_path) -> Option<PathBuf>` + `resolve_path_for(base, user_path, allow_picked)` — relative
  paths have `..` popped and must stay under the design root; any `Prefix` / `RootDir` component or a component
  that `push` would treat as a drive (`component_escapes`) is refused. An **absolute** path is accepted only when it
  is lying under a folder picked in a native dialog (`PICKED_ROOTS`) **and** the caller is on the host machine.
- `resolve_in_data_root(user_path, allow_picked)` wraps it against `data_root()` and logs the refusal.
- `bridge_caller_is_host(peer, headers)` → `crate::local_operator::caller_is_host` (new public helper in
  `api/src/local_operator.rs`: peer must be this machine's address and `Host` / `Origin` local).
- Every file handler (`read-text-file`, `read-file`, `write-file`, `write-text-file`, `make-folder`, `file-exists`,
  `delete-file`, `list-files`, `list-files-detailed`, `file-size`, `delete-recursive`, `stat`, `is-directory`,
  `show-item-in-folder`, `vacuum-database`) now takes `ConnectInfo` + `HeaderMap`, computes the flag and returns
  **403** (or the "not there" JSON for the boolean routes) when the path is refused. The extractors sit before the
  `Json` body extractor so the handler trait still holds.
- Note from the PR #78 review: `vacuum-database` is confined and host-only, but it still opens with
  `rusqlite::Connection::open`, which creates a missing file — inside the design root, or under a picked root for a
  host caller only.
- The three pickers (`pick-open-file`, `pick-save-file`, `pick-directory`) call `remember_picked_root` only for a
  host caller.

Behaviour (checked against the callers): device import writes `project/<panel>_SN<serial>/…` relative; project
open/read/delete and the bridge `index.ts` fs shim all use paths relative to `t3-eez` — unchanged. Absolute paths
(`?path=C:\Windows\win.ini`, `D:\…`, `\\server\share\…`, `C:file`) → **403**. A hand-typed absolute path is refused
as well (only a picked one is accepted, and only for the host). `extract_font` sends font bytes, not a path, and is
untouched. A `T3_PROXY_ALLOW_PRIVATE`-style bypass was deliberately not added here.

`api/tests/eez_bridge_guards.rs` was updated to the branch's version (the assertions now expect `Option<PathBuf>`
and cover the picked-root path). `studio-path-traversal-tests-1f29` (`api/tests/eez_studio_path_traversal.rs`) was
not taken.
Compile state: `cargo check --manifest-path api/Cargo.toml --tests` passes, `npm run typecheck` → *no
regressions*.

### 11.21 Applied — F25 `device-proxy-discovered-only-17f0` (residual noted)

Merged into `api/src/eez_studio/mod.rs` by hand (the file carries F1/F19/F21/F24). `api/tests/eez_studio/main.rs`
comes from the branch (it was untouched on our side).

- `device_ip` must parse as a bare `Ipv4Addr`; host names, `<ip>:port` and the `x-device-port` header are no longer
  accepted.
- `device_ip_eligible(ip)` refuses loopback, link-local, unspecified, broadcast and multicast.
- `is_discovered_device(&state, ip)` requires the address to be a row in the `DEVICES` table (the state connection,
  or a fresh device DB connection).
- Target is `http://{ip}:80/` + path + original query (`DEVICE_REST_PORT` fixed at 80); the client does not follow
  redirects (`Policy::none()`), `no_proxy` and the 120 s budget are kept.
- Refusals: 400 "device proxy target must be a device IPv4 address", 403 "device proxy target is not a discovered
  device".

Normal deploy/import/reset from Design Hub unchanged — `device-rest-client.ts:290` already sends a bare device IP
from the device list on port 80. Refused: host names, embedded ports, `x-device-port`, loopback/link-local targets,
and IPs that are not device rows.

Residual (the review's "needs change" point): `DEVICES` is still writable by an anonymous caller through the generic
device-table API (`get_valid_table_names()` includes `"DEVICES"`, and the F3/F4 auth gate was skipped), so an
attacker could add a device row and relay to that IP on port 80. Loopback/link-local/multicast, redirects and every
other port stay blocked regardless.

Paired test branch `device-proxy-ssrf-tests-1322` (`api/tests/device_rest_ssrf.rs`) was not taken; the branch's
`api/tests/eez_studio/main.rs` covers the new behaviour.
Compile state: `cargo check --manifest-path api/Cargo.toml --tests` passes, `npm run typecheck` → *no
regressions*.

### 11.22 Applied — F26 `escape-drawing-background-color-0377`

`src/t3-react/features/design-hub/services/shapePreview.tsx`: `drawingToSvg` now writes
`fill="${escapeXml(bg)}"` (was `fill="${bg}"`). Every shape field already went through `escapeXml`; the background
colour was the one value concatenated raw into the SVG string that `DrawingPreview.tsx:33` and
`CompareDrawings.tsx:35` insert with `dangerouslySetInnerHTML`.

A drawing with `backgroundColor: "red\" onload=\"alert(1)"` produced `<rect … fill="red" onload="alert(1)"/>` in the
preview, i.e. script running in whoever opened that project. After the escaping the same value is an invalid colour
text; valid colours (`#ffffff`, `rgb(...)`, `transparent`) are byte-identical.

Paired test branch `design-hub-background-xss-tests-801b`
(`test/vitest/__tests__/design-hub-background-xss.test.tsx`) was **taken** with the fix.
Compile state: `npm run typecheck` → *no regressions*.

### 11.23 Applied — F27 `sanitize-project-markdown-0e9c`

Taken from the branch: new `src/lib/eez-studio/eez-studio-shared/markdown-html.ts` and the four call sites
(`doc-markdown.ts`, readme `navigation.tsx`, dashboard `markdown.tsx`, `Wizard.tsx`). All five files were untouched
on this branch; `dompurify` 3.2.6 was already a dependency.

- `sanitizeMarkdownHtml(html)` — parses in `document.implementation.createHTMLDocument("")` (no browsing context),
  then DOMPurify with a formatting allowlist (`a b blockquote br code del div em h1-h6 hr i img li ol p pre s span
  strong sub sup table tbody td th thead tr u ul`; attributes `alt class href id src title`; data- and ARIA
  attributes off). `href`/`src` must pass `isSafeUrl` after stripping the characters browsers ignore inside a scheme,
  so `javascript:` (also obfuscated) is dropped. Falls back to HTML-escaping when DOMPurify is unavailable.
- readme `openLink` only forwards `https?:` / `mailto:` to `shell.openExternal`.
- All four Showdown call sites wrap the converted HTML.

Why: Showdown keeps raw HTML, and the converted string was inserted with `dangerouslySetInnerHTML` — an
`<img src=x onerror=…>` in a dashboard Markdown widget or a project readme ran script in whoever opened the project.
Visible change: a `style="…"` attribute in hand-written markdown HTML is now stripped (not in the allowlist);
formatting, links and images are unchanged.

Paired test branch `markdown-xss-tests-95bc` (`test/vitest/__tests__/markdown-xss.vitest.test.tsx` + `test/vitest/stubs/*`
+ the `.gitignore` entry for `test/vitest/generated/`) was **taken** with the fix.
Compile state: `npm run typecheck` → *no regressions*.

### 11.24 Applied — F28 `hvac-symbol-color-xss-fix-3e68`

Taken from the branch: both copies of `Basic/B.Symbol.ts` (`src/lib/t3-hvac` and `src/lib/vue/T3000/Hvac`).

- `RebuildSymbol` parses the built-in template first and then runs `Symbol.ApplyPlaceholders(root, groups)`, which
  replaces placeholders inside already-parsed attribute values with `setAttributeNS` — the colour is attribute data,
  never markup. `srcSymbolSvg` still comes from `ToolSvgData.GetSvgDataString(symbolName)` (a fixed switch over
  built-in SVG strings; unknown name → `""`), so no drawing data reaches the template.
- `Symbol.SanitizeColor` accepts `#hex` (3–8), `rgb()/rgba()`, `hsl()/hsla()` with numeric arguments, `url(#id)` and
  a single keyword (`red`, `none`, `currentColor`, `transparent`); `Symbol.SanitizeNumber` requires a finite number.
  Invalid values fall back to the placeholder default from the template.
- `ReplacePlaceholder` uses `split().join()` instead of `new RegExp(placeholder)`.
- `SetFillColor` also applies the colour to `solidFills` only when the sanitized value starts with `#`, as before.

Why: fill/stroke colours and opacities come from the drawing and were spliced into the SVG string before
`DOMParser` parsed it — a quote in a colour (`"#ff0000\" onload=\"…"`) added an event handler that ran when the
drawing was displayed. Visible change: only values that are not a recognised colour syntax fall back to the
symbol's default colour.

Paired test branch `symbol-color-xss-tests-e0fc` (`test/vitest/__tests__/symbol-color-xss.test.ts`) was **taken**
with the fix.
Compile state: `npm run typecheck` → *no regressions*.

### 11.25 Applied — F29 `clipboard-paste-xss-fix-612d`

Taken from the branch: both copies of `Opt/Clipboard/T3Clipboard.ts` (`src/lib/t3-hvac` and `src/lib/vue/T3000/Hvac`).

- `GetHTMLAsObject(htmlString)` parses with `new DOMParser().parseFromString("<html><body>" + cleaned +
  "</body></html>", "text/html")` and returns `$(Array.from(inertDocument.body.childNodes))` — a document without a
  browsing context, so nothing in the pasted markup loads or fires. Before, `$("<html><body>…</body></html>")`
  built the fragment with a detached `<div>.innerHTML` of the **live** document, where `<img src=x onerror=…>` in
  HTML copied from another application starts loading and fires its handler.
- New `T3Clipboard.EscapeHTMLText(text)` (`& < > " '` → entities), applied to the text a Text shape puts into the
  clipboard HTML (`GetCutCopyHTML`), so copied text can no longer break out as markup.

Scope checked: `GetHTMLAsObject` has exactly two callers, both `T3Clipboard.Paste()` in the same files; its result
is only passed to `GetHeaderFromHTML` (a stub returning `""`) and compared against `null`. Nothing else in `src`
calls it, so no other library is affected.

Paired test branch `clipboard-paste-xss-tests-0277` (`test/security/clipboard-html-paste.test.mjs` +
`clipboard-html-paste-harness.ts`) was **taken** with the fix and run:
`CHROME_PATH=… node test/security/clipboard-html-paste.test.mjs` → `ok chrome-react`, `ok chrome-vue`,
`ok firefox-ua-react`, `ok firefox-ua-vue`, "pasted clipboard HTML did not run".
Compile state: `npm run typecheck` → *no regressions*.

### 11.26 Applied — `dashboard-table-xss-fix-bb29` (PR #132)

Taken from the branch: new `src/lib/eez-studio/eez-studio-shared/sanitize-tabulator.ts`, used by
`project-editor/flow/components/widgets/dashboard/tabulator.tsx` and
`instrument/window/history/items/tabulator.tsx`.

- `sanitizeTabulatorHtml(value)` — DOMPurify (own instance) but only when the string starts with markup
  (`/<[a-zA-Z!/?]/`), so plain values are untouched.
- `sanitizeTabulatorOptions(options)` — walks data/column definitions/configuration recursively, sanitizes strings
  and object keys, keeps non-plain objects and functions (persistence callbacks) as they are, and swaps the
  `"link"` formatter for `safeLinkFormatter`, which strips an `href` whose scheme is not http/https/mailto/tel.
- `dashboard/tabulator.tsx` — `options` and the `persistenceReaderFunc` result go through
  `sanitizeTabulatorOptions`.
- `instrument/.../tabulator.tsx` — the stored options parsed from the history item go through
  `sanitizeTabulatorOptions` (and its `persistenceReaderFunc` result).

Why: Tabulator writes data, column titles, group headers, footerElement, placeholder, langs and print
header/footer with `innerHTML` (`html`/`lookup`/`money`/`tickCross` formatters), so a shared project's cell value
like `<img src=x onerror=…>` ran script in whoever opened the dashboard.

Paired test branch `dashboard-table-xss-tests-8da5` (`test/vitest/__tests__/dashboard-table-html-xss.test.tsx`,
`chrome-html-handlers.mjs`, `dashboard-table-xss-entry.ts`, plus `test/vitest/setup-file.js` and `vitest.config.mjs`
with the eez-studio aliases/stubs) was **taken** with the fix. Harness tweaks for Windows: honour `CHROME_PATH`
instead of a hard-coded `google-chrome`, run `npx.cmd` through a shell. `npx vitest run
test/vitest/__tests__/dashboard-table-html-xss.test.tsx` → 6/6 pass.
Compile state: `npm run typecheck` → *no regressions*.

### 11.27 Applied — `tabulator-print-header-xss-fix-018a` (PR #130)

- `src/lib/eez-studio/home/print.html` — before the received markup is attached, it is parsed in an inert
  `DOMParser` document, blocked elements are removed (`script`, `iframe`, `frame`, `frameset`, `object`, `embed`,
  `applet`, `link`, `meta`, `base`, `form`, `noscript`, `template`, SVG animation elements), `on*` attributes,
  `srcdoc` and URL attributes with a scheme other than `http(s)`/`data:image/` are stripped, then the nodes are
  imported and `replaceChildren(...)` is used instead of `document.body.innerHTML = …` (that window has Node
  integration).
- `dashboard/tabulator.tsx` — `printHeader` / `printFooter` are assigned with `textContent` (the branch's version,
  kept over `sanitizeTabulatorHtml` from §11.26; the now-unused import was dropped).

Paired test branch `tabulator-print-header-xss-tests-2118` (`test/vitest/__tests__/tabulator-print-header-xss.test.ts`,
`print-xss-run.mjs`, `print-xss-browser-entry.ts`) was **taken** with the fix; the runner now honours `CHROME_PATH`
and tolerates Chrome holding its temp profile on Windows during cleanup. `npx vitest run
test/vitest/__tests__/tabulator-print-header-xss.test.ts` → 2/2 pass (the runner reports `markupRan: false`,
`execCalls: []` for both header and footer in the dashboard and in the print document). Running all five XSS test
files together: 30 tests pass.
Compile state: `npm run typecheck` → *no regressions*.

### 11.28 Applied — `dashboard-archive-limits-3b58` (PR #124)

- `src/t3-eez-bridge/bridge/browser-polyfill.ts` — the `require("decompress")` shim is bounded:
  `MAX_ARCHIVE_BYTES = 64 MiB`, `MAX_ENTRIES = 1000`, `MAX_TOTAL_UNCOMPRESSED_BYTES = 128 MiB` (checked against the
  central directory's declared sizes and against the bytes actually written), `MAX_COMPRESSION_RATIO = 100` per
  entry once it passes `RATIO_CHECK_THRESHOLD_BYTES = 1 MiB`. Each entry's output stream is counted while it is
  copied, the reader is cancelled and the entry refused ("Archive entry expands beyond the allowed size") as soon
  as the per-entry or total limit is crossed; writer errors are swallowed with `.catch`. Central-directory bounds
  are clamped (`cdEnd = min(cdOffset + cdSize, data.length)`) and a local-header offset past the end is skipped.
  Normal project / debug-info archives are unchanged; `decompress` is required in exactly two places
  (`open-projects-manager.ts`, `debug-info-runtime.ts`).
- `src/lib/eez-studio/project-editor/store/open-projects-manager.ts` — `_loadProject`'s URL branch refuses a
  project fetched from another origin (`isSameOriginUrl`: `new URL(url).origin === globalThis.location?.origin`,
  `"null"` origin rejected); local files via the bridge are untouched.

Paired test branch `dashboard-archive-expansion-tests-8271` (`test/vitest/__tests__/dashboard-archive-expansion.test.ts`,
plus two aliases — `main/settings`, `sha256` — and the `webview-dashboard-decompress` plugin in `vitest.config.mjs`)
was **taken** with the fix; the config additions were merged by hand into the config already carrying §11.26/§11.27.
`npx vitest run test/vitest/__tests__/dashboard-archive-expansion.test.ts` → 5/5 pass (remote and local bombs
refused, master project and imported archive refused, a small local archive still unpacks).
Compile state: `npm run typecheck` → *no regressions*.

### 11.29 Applied — `bound-font-extract-codepoints-0601` (PR #128)

- `api/src/eez_studio/mod.rs` — `extract_font` no longer materialises caller ranges before checking them.
  `MAX_EXTRACT_CODEPOINTS = 32_768`, `MAX_UNICODE_CODEPOINT = 0x10FFFF`, `range_bound()` rejects any bound
  that is not an integer in `0..=U+10FFFF` (400), and `collect_requested_codepoints()` charges every range
  span (`to - from + 1`) and every `symbols` char against one shared budget **before** pushing — summed over
  all ranges, symbols and font entries, pre-dedup — returning `413 Payload Too Large` when exceeded (and `400`
  for an inverted range). The per-entry sorted/deduped vector is then fed to `process_font` as before; nothing
  changes for requests inside the budget.

Paired test branch `font-extract-bounds-tests-69f9` (`api/tests/font_extract_bounds.rs`) was **taken** with the
fix. `cargo test --manifest-path api/Cargo.toml --test font_extract_bounds` → 5/5 pass (a 26-point ASCII span
still extracts 26 glyphs; spans of 20 M code points, a later chunk/range, a `2^32` truncated end and a 20 M
`symbols` string are refused without expanding: RSS growth under 48 MiB, reply under 5 s).
Compile state: `cargo check --manifest-path api/Cargo.toml --tests` → clean.

**Residual:** the route is still unauthenticated, and the code-point cap does not bound the `size` argument —
rasterising a single glyph at an absurd pixel size is still expensive. Follow-up, not in this branch — **handled
in §11.35** (size ≤ 512 px, bpp in 1/2/4/8, code-point budget scaled by `size²`).

### 11.30 Applied — `font-glyph-bitmap-oob-fix-f82c` (PR #129)

- `api/src/eez_studio/font_extract.rs` — the glyph bitmap is no longer read as a flat `width * height` slice.
  New `unsafe fn gray_bitmap_rows(bitmap)`: accepts only `FT_PIXEL_MODE_GRAY` (8-bit), rejects null buffer or
  `|pitch| < width`, uses `stride = |pitch|` and `len = stride * rows` (checked), copies `width` bytes per row
  and reverses row order for a negative pitch. A glyph that cannot be copied is logged to stderr and pushed as an
  empty glyph (advance 0, no pixels) instead of reading arbitrary memory — the same shape as the existing
  load-failure path. Outline fonts render as 8-bit gray, so their pixels are unchanged (and rows are now sliced
  by pitch rather than assumed packed); only monochrome/embedded-bitmap glyphs change, and their old output was
  heap bytes.

Paired test branch `font-bitmap-oob-tests-fca1` (`api/tests/font_bitmap_oob/` — standalone crate compiling the
real `font_extract.rs`) was **taken** with the fix. `cargo test --manifest-path api/tests/font_bitmap_oob/Cargo.toml`
→ 2/2 pass (a blank monochrome glyph returns no bytes past its bitmap; an 8-bit gray glyph returns exactly its
bitmap bytes).
Compile state: `cargo check --manifest-path api/Cargo.toml --tests` → clean.

### 11.31 Applied (no branch) — AI assistant endpoint guard (gap §8, option 1)

- `api/src/ai/routes.rs` — `ai_routes()` splits the URL-choosing routes into an `operator_only` router behind
  `crate::local_operator::require_local_operator` (peer is loopback or an own interface address, local `Host`,
  local/absent `Origin`): `PUT /api/ai/settings`, `POST /api/ai/mcp-servers`, `POST /api/ai/mcp-servers/test`,
  `PATCH /api/ai/mcp-servers/{id}/activate`, `POST /api/ai/activate-mcp-server`. Reading (`GET` settings,
  sessions, tools, server list) and chat stay as they were.
- `api/src/ai/session.rs` — new `stored_endpoint_for(provider)`: the chat endpoint is the one saved through the
  host-only settings page, and only when the saved provider matches the request's; anything else is "not
  configured". `create_or_resume(req, endpoint)` now takes that endpoint (never `req.settings.endpoint`), so the
  server cannot be pointed at a URL chosen by the caller. The request's `api_key` is still accepted (it can only
  authenticate against the saved endpoint). A side effect: the report page's AI draft (`aiDraft.ts`), which
  posts `/api/ai/chat` without `settings`, now works off the saved endpoint.
- `api/src/ai/types.rs` — `ChatRequest.settings` doc: `endpoint` ignored.

New test `api/tests/ai_endpoint_guard.rs` (3/3 pass): a chat request with a URL of its own is refused with
"not configured" and that URL is never dialled; with saved settings the saved endpoint (not the request's) is
dialled; the five URL-choosing routes return 403 without a host peer and the target is never contacted, while
`GET /api/ai/settings` still returns 200. Existing `api/tests/ai_settings_disclosure.rs` still passes (3/3).

Known unrelated leftover: the `{id}`-style routes in `ai_routes` (`/api/ai/sessions/{id}`,
`/api/ai/mcp-servers/{id}/delete`, `/api/ai/mcp-servers/{id}/activate`) use axum 0.8 path syntax while this
crate is axum 0.7 (`:id`) — they match only the literal `{id}` and return 404 for real ids (the client uses the
POST alternatives). Not changed here.
Compile state: `cargo check --manifest-path api/Cargo.toml --tests` → clean.

### 11.32 Applied (no branch) — report screenshot path confinement (gap §8)

- `api/src/support/routes.rs` — `write_screenshots()` no longer copies whatever path a caller puts in
  `screenshot_paths`. New `screenshot_source()` canonicalizes the path and requires a regular file inside the
  report folders (`is_previewable`, the same rule `GET /api/report/image` already applies: the report root /
  `<exe dir>\reports` / a folder named `reports` for dev builds where T3000.exe lives elsewhere). Anything else
  is skipped, same as a missing file. Before this a request could copy any file on the host into the bundle and
  read it back through `/api/report/image` (when it had an image extension) — a LAN-reachable file read.
- Also on the copy path: at most `MAX_SCREENSHOTS = 20` attachments per report (paths and pasted images
  together), and the extension kept on the bundle file must be ≤ 8 ASCII alphanumeric chars, else `png`.

Test `api/tests/support_routes.rs`: the existing round-trip test now plants its screenshot inside the report
folder (where the host puts captures), and a new `bundle_only_copies_screenshots_from_the_report_folders` proves a
file outside the report folders (temp dir, `C:/Windows/win.ini`, `../../Windows/win.ini`) is not copied while a
capture inside the report folder still is. `cargo test --test support_routes` → 9/9 pass.
Compile state: `cargo check --manifest-path api/Cargo.toml --tests` → clean.

### 11.33 Applied (no branch) — developer file browser host-only (gap §8)

- `api/src/t3_develop/mod.rs` — `/files/list` and `/files/read` moved into the `operator_only` router
  (`crate::local_operator::require_local_operator`, same as `/database/query` and `/logs/clear`). The file browser
  reads the whole runtime tree (databases, logs, `ai-assistant/settings.json` with the provider key,
  `mcp-servers.json` with server tokens), so it is the operator's developer tool on the PC. The path-containment
  check in the handlers (canonical path stays under the runtime root) is unchanged.
- `src/t3-react/features/develop/pages/FileBrowserPage.tsx` — a refused request now shows the server's `error`
  message ("This action is only allowed from the T3000 host machine") for both the list and the read.

New test `api/tests/develop_files_guard.rs` → 1/1 pass: a LAN caller (peer `192.168.1.20`, host `192.168.1.5`) gets
403 for list and read and neither the file content nor the listing is disclosed; a request with no peer address
is refused; the host (`127.0.0.1`, host `localhost`) still lists and reads.
Compile state: `cargo check --manifest-path api/Cargo.toml --tests` → clean.

### 11.34 Applied (no branch) — review follow-ups (gap §8)

- `api/src/haystack/tags_service.rs` and `api/src/t3_device/haystack_tags_service.rs` — `reseed_standard_tags`
  inserts tags and tag relations with `Statement::from_sql_and_values` (`?` / bound values) instead of
  doubling single quotes into a `format!` string. Same rows, same `INSERT OR IGNORE` semantics, same count.
- `api/src/t3_develop/database_viewer/routes.rs` — `GET /api/develop/database/list` no longer returns the
  absolute `path` of each database file (it leaked the install/user path); `name`, `size`, `modified` stay.
  `src/t3-react/features/develop/services/databaseApi.ts` drops the unused `path` field from `DatabaseInfo`.

Left as noted in the review: `srcSymbolSvg` is built from a fixed switch over built-in SVG strings (no drawing
input reaches it); the device-table API stays unauthenticated because F3/F4 were skipped by decision (§11.2).
Compile state: `cargo check --manifest-path api/Cargo.toml --tests` → clean; `npm run typecheck` → *no
regressions*.

### 11.35 Applied (no branch) — font extract size and bpp bounds (§11.29 residual)

- `api/src/eez_studio/mod.rs` — `extract_font` now validates `args.size` (must be `1..=512` px, else `400`;
  absent → `16`) and `args.bpp` (must be `1 | 2 | 4 | 8`, else `400`; absent → `4`). A `bpp` above 8 made
  `p >> (8 - bpp)` underflow (debug panic) and an unbounded `size` let one request ask FreeType for a
  multi-gigabyte bitmap.
- The code-point budget now scales with the font size: `MAX_EXTRACT_PIXELS = 32768 × 32²`; `extract_budget(size)`
  returns `MAX_EXTRACT_CODEPOINTS` for `size <= 32` px and `min(32768, max(1, MAX_EXTRACT_PIXELS / size²))`
  above it (64 px → 8192 code points, 256 px → 512, 512 px → 128). Normal requests (≤ 32 px, any range inside
  the 32768 budget) are unchanged.

`api/tests/font_extract_bounds.rs` gained two tests → 7/7 pass: `unsupported_size_and_bpp_are_refused`
(100000 px, 0 px, bpp 3 → 400) and `large_font_size_shrinks_the_codepoint_budget` (500 code points at 512 px →
413 without rasterizing; the same span at 32 px → 200).
Compile state: `cargo check --manifest-path api/Cargo.toml --tests` → clean.

## 12. Summary — every bot branch and its disposition

`PR`, `Branch` and the GitHub PR title for the 73 bot PRs (`#61–#133`), all closed without merging on 23 Dec 2026 — PR head SHA matched to the branch tip with `git ls-remote` (22 Dec 2026). The GitHub pull-request page shows the `PR title`, not the branch name; the branch (`cursor/<name>`) is only visible inside the PR, so search the title words to find it.

`Real bug`, `Disposition`, `Reason` and `Summary detail` are the per-branch decision for the 37 fix branches — `Disposition` `Yes` means *closed without merging*, and the bracketed qualifier names the exception (rejected / won't fix / duplicate); the 40 draft-test rows point at §6 (`Summary detail` is that table's files + rule/pair).

| PR | Branch | GitHub PR title | Real bug | Disposition | Reason | Summary detail |
|---|---|---|---|---|---|---|
| #61 | `db-backend-auth-tests-e36e` | Test unauthenticated shared-database configuration changes | — | Yes | draft-test branch — see §6 | `api/tests/db_backend_auth.rs` — F10 (gate skipped — §11.2) |
| #62 | `develop-log-clear-auth-tests-db71` | Test unauthenticated developer log deletion | — | Yes | draft-test branch — see §6 | `api/tests/develop_log_clear_auth.rs` — F8 (duplicate — covered by F9 §11.14) |
| #63 | `mcp-unauth-control-tests-2855` | Add failing tests for unauthenticated MCP device control | — | Yes | draft-test branch — see §6 | `api/tests/mcp_unauthenticated_control.rs` — F2 / `require-mcp-auth-0437` (not used — F2 skipped) |
| #64 | `device-table-sqli-tests-f5c9` | Add failing tests for device-table SQL injection | — | Yes | draft-test branch — see §6 | `api/tests/device_table_sql_injection.rs` — F16 / `device-table-sql-injection-fix-0192` |
| #65 | `variable-update-auth-tests-efef` | Test that variable point updates require authorization | — | Yes | draft-test branch — see §6 | `api/tests/variable_point_update_auth.rs` — F4 / `require-auth-device-writes-5833` (not used — F3/F4 skipped) |
| #66 | `develop-sql-console-tests-f27a` | Failing tests: unauthenticated developer SQL console | — | Yes | draft-test branch — see §6 | `api/tests/develop_database_console.rs` — F7 / `lock-down-develop-sql-console-3b99` |
| #67 | `client-shipped-api-secret-tests-9dee` | Test that a client-shipped API credential cannot authorize changes | — | Yes | draft-test branch — see §6 | `api/tests/client_shipped_api_secret_harness/*` (7 files) — F13 regression for F12 (#67) |
| #68 | `design-hub-background-xss-tests-801b` | Add failing tests for stored drawing background XSS | — | Yes | draft-test branch — see §6 | `test/vitest/__tests__/design-hub-background-xss.test.tsx` — F26 / `escape-drawing-background-color-0377` — taken with the fix (§11.22) |
| #69 | `store-sql-exec-tests-ec80` | Test unauthenticated studio store SQL | — | Yes | draft-test branch — see §6 | `api/tests/eez_store_sql_guard.rs` — F19 / `store-sql-loopback-only-a864` |
| #70 | `escape-drawing-background-color-0377` | Stop imported Design Hub drawings from running script through their background color | Yes (XSS) — F26 | Yes | fix applied | background colour escaped before `fill="…"` |
| #71 | `stop-shipped-api-key-bypass-d83a` | Stop anyone who loads the web UI from uploading files and changing the user and Modbus records | Yes — F13 | Yes (rejected) | stores key in localStorage, no UI to enter it | removes the shipped key without adding a way to supply one |
| #72 | `device-route-auth-tests-be35` | Add failing tests for unauthenticated device control routes | — | Yes | draft-test branch — see §6 | `api/src/t3_device/device_control_auth_tests.rs` — F3 / `require-auth-device-writes-5833` (not used — F3/F4 skipped) |
| #73 | `open-panel-route-auth-tests-adf1` | Add failing tests for open panel password and reset routes | — | Yes | draft-test branch — see §6 | `api/tests/open_device_routes_auth.rs` — F5 / `require-auth-panel-secrets-reset-f31d` (guard half skipped — §11.3) |
| #74 | `require-mcp-auth-0437` | Stop anonymous network clients from rebooting, factory-resetting, or deleting controllers through the MCP endpoint | Yes (critical) — F2 | Yes (won't fix) | would break external MCP clients | bearer token on `/api/mcp` |
| #75 | `develop-log-path-traversal-tests-5f99` | Test developer log routes against path traversal | — | Yes | draft-test branch — see §6 | `api/log_traversal_tests/*` — F20 / `log-viewer-path-traversal-fix-ca3c` (not used — F20 applied §11.12) |
| #76 | `catalog-proxy-ssrf-tests-87db` | Add failing tests for catalog proxy SSRF | — | Yes | draft-test branch — see §6 | `api/tests/catalog_proxy_ssrf.rs` — F24 / `catalog-proxy-ssrf-fix-62f3` — taken with the fix (§11.19) |
| #77 | `studio-path-traversal-tests-1f29` | Test studio file bridge absolute path confinement | — | Yes | draft-test branch — see §6 | `api/tests/eez_studio_path_traversal.rs` — F21 / `confine-studio-bridge-paths-04d2` (not used — applied §11.20) |
| #78 | `lock-down-develop-sql-console-3b99` | Stop anyone on the network from reading or changing device databases through the developer SQL console | Yes — F7 | Yes | partly applied — console kept | DB allowlist + read-only connection + `stmt.readonly()` |
| #79 | `log-viewer-path-traversal-fix-ca3c` | Stop anyone on the network from reading arbitrary files through the developer log viewer | Yes — F20 | Yes | fix applied | date/file name format checks + canonical containment under the log root |
| #80 | `store-sql-loopback-only-a864` | Stop network clients from running SQL on the studio store and reading other SQLite files | Yes (low) — F19 | Yes | partly applied — loopback gate skipped | `SQLITE_LIMIT_ATTACHED = 0` on the store connection |
| #81 | `hostname-derived-db-key-tests-916a` | Add failing tests for hostname-derived database password key | — | Yes | draft-test branch — see §6 | `api/tests/hostname_derived_db_key.rs` — F14 / `random-db-credential-key-d32d` — taken with the fix (§11.16) |
| #82 | `device-table-sql-injection-fix-0192` | Stop unauthenticated clients from reading or rewriting the device database through the table API | Yes — F16 | Yes | fix applied | table/column allowlist + bound `?` parameters in generic device CRUD |
| #83 | `auth-bypass-tests-42ed` | Test that compile-time webview API credentials are refused | — | Yes | draft-test branch — see §6 | `api/tests/auth_bypass.rs` — F12 / `per-install-api-secret-47c3` |
| #84 | `markdown-xss-tests-95bc` | Failing tests: unsanitized markdown HTML in the project dashboard | — | Yes | draft-test branch — see §6 | `test/vitest/__tests__/markdown-xss.vitest.test.tsx` + stubs — F27 / `sanitize-project-markdown-0e9c` — taken with the fix (§11.23) |
| #85 | `restrict-log-deletion-to-local-operator-c524` | Stop network clients from deleting the T3000 webview's diagnostic logs | Yes (low) — F8 | Yes (duplicate) | F9 already covers those routes | second `local_operator` module (no `Host` check) |
| #86 | `eez-studio-exec-authz-tests-4d1d` | Add failing tests for unauthenticated studio command execution | — | Yes | draft-test branch — see §6 | `api/tests/eez_studio_exec_authz.rs` — F1 / `remove-studio-exec-endpoint-a0ec` |
| #87 | `device-proxy-ssrf-tests-1322` | Add failing tests for unrestricted device REST proxy | — | Yes | draft-test branch — see §6 | `api/tests/device_rest_ssrf.rs` — F25 / `device-proxy-discovered-only-17f0` (not taken — the branch's own `api/tests/eez_studio/main.rs` covers it, §11.21) |
| #88 | `sanitize-project-markdown-0e9c` | Stop opened projects from running scripts through dashboard markdown and readme text | Yes (XSS) — F27 | Yes | fix applied | DOMPurify sanitizer + http/https/mailto links for markdown, readme, docs, wizard |
| #89 | `confine-studio-bridge-paths-04d2` | Stop network callers from reading or overwriting any file on the T3000 PC through the studio file bridge | Yes — F21 | Yes | fix applied | bridge file paths confined to the design root; picked folder host-only |
| #90 | `catalog-proxy-ssrf-fix-62f3` | Stop the catalog download proxy from reading internal web services | Yes (low) — F24 | Yes | fix applied | public-only DNS resolver, IP classification, manual redirect check; system proxy kept |
| #91 | `random-db-credential-key-d32d` | Stop anyone who knows the PC name from decrypting the shared database password | Yes (low) — F14 | Yes | fix applied | hostname-derived AES key replaced by a random per-user key (DPAPI), legacy rows re-encrypted |
| #92 | `per-install-api-secret-47c3` | Stop anyone with a copy of the webview binary from controlling the T3000 webview service | Yes — F12 | Yes (won't fix) | needs a user login, not a shared secret (LAN UI) | per-install secret + loopback token endpoint would be self-serve or break remote browsers |
| #93 | `device-proxy-discovered-only-17f0` | Stop the device proxy from relaying requests to arbitrary hosts on the building network | Yes — F25 | Yes | fix applied | literal IPv4, port 80, no redirects, target must exist in `DEVICES` |
| #94 | `require-auth-panel-secrets-reset-f31d` | Stop unauthenticated callers from reading panel and SMTP passwords or rebooting/factory-resetting controllers | Yes — F5 | Yes | partly applied — guard half skipped (no login) | password echo removed; header/admin-key guard not taken |
| #95 | `remove-studio-exec-endpoint-a0ec` | Stop anyone on the network or any web page from running programs on the T3000 PC | Yes (critical) — F1 | Yes | fix applied on `review/security-bot-branches` | `POST /api/eez-studio/exec` ran a caller-chosen program; route removed, Full Sim kept as host-only docker endpoint |
| #96 | `point-tag-sql-injection-tests-ff5c` | Add failing tests for point-type SQL injection in tag lookup | — | Yes | draft-test branch — see §6 | `api/tests/point_tag_sql_injection.rs` — F17 / `point-tag-sql-injection-fix-8003` |
| #97 | `flow-log-clear-auth-tests-f725` | Test unauthorized activity-log wipe | — | Yes | draft-test branch — see §6 | `api/tests/flow_log_clear_auth.rs` — F9 / `local-only-activity-log-wipe-8c6e` (not used — applied §11.14) |
| #98 | `fdd-sql-injection-tests-e47c` | Add failing tests for fault-detection rule SQL injection | — | Yes | draft-test branch — see §6 | `api/tests/fdd_sql_injection.rs` — F18 / `fdd-rules-sql-parameters-bd3e` |
| #99 | `report-send-authz-tests-0c07` | Add failing tests for unauthenticated support-report issue filing | — | Yes | draft-test branch — see §6 | `api/tests/report_send_authorization.rs` + `.sh` — F11 / `report-send-operator-key-a0b1` (not used — applied §11.18) |
| #100 | `docs-page-traversal-tests-24a0` | Add failing tests for documentation page path traversal | — | Yes | draft-test branch — see §6 | `api/tests/docs_page_path_traversal.rs` — F22 / `docs-page-traversal-fix-63ef` |
| #101 | `fdd-unbounded-trend-load-tests-ee97` | Add failing tests for unbounded fault-analysis trend loads | — | Yes | draft-test branch — see §6 | `api/tests/fdd_unbounded_trend_load.rs` — F30 / `bound-fdd-trend-history-load-f2a1` |
| #102 | `symbol-color-xss-tests-e0fc` | Add failing tests for unsanitized HVAC symbol colors | — | Yes | draft-test branch — see §6 | `test/vitest/__tests__/symbol-color-xss.test.ts` — F28 / `hvac-symbol-color-xss-fix-3e68` — taken with the fix (§11.24) |
| #103 | `fdd-route-auth-tests-e377` | Test that fault-diagnostics routes reject unauthenticated callers | — | Yes | draft-test branch — see §6 | `api/tests/fdd_route_auth.rs` — F6 / `fdd-routes-require-auth-34cf` (not used — F6 skipped) |
| #104 | `clipboard-paste-xss-tests-0277` | Add failing tests for pasted clipboard HTML execution | — | Yes | draft-test branch — see §6 | `test/security/clipboard-html-paste.*` — F29 / `clipboard-paste-xss-fix-612d` — taken with the fix (§11.25) |
| #105 | `point-tag-sql-injection-fix-8003` | Stop point-tag lookups from leaking controller passwords through crafted point types | Yes — F17 | Yes | fix applied | bound parameters in point-tag queries (and `reseed_standard_tags`) |
| #106 | `hvac-symbol-color-xss-fix-3e68` | Stop shared HVAC drawings from running script through symbol colors | Yes (XSS) — F28 | Yes | fix applied | colour values validated, placeholders via `setAttribute`, both HVAC copies |
| #107 | `upload-path-confinement-tests-2ca6` | Test that file upload does not create directories outside uploads | — | Yes | draft-test branch — see §6 | `api/tests/upload_path_confinement.rs` — F23 / `upload-path-confinement-fix-aa71` |
| #108 | `local-only-activity-log-wipe-8c6e` | Stop anyone on the network from erasing the activity log | Yes (low) — F9 | Yes | fix applied | host-only `local_operator` guard on flows purge/clear-all, develop logs/clear, database/query |
| #109 | `ai-settings-disclosure-tests-9a65` | Add failing tests for unauthenticated AI credential disclosure | — | Yes | draft-test branch — see §6 | `api/tests/ai_settings_disclosure.rs` — F15 / `hide-ai-provider-secrets-aa49` — taken with the fix (§11.17) |
| #110 | `clipboard-paste-xss-fix-612d` | Stop pasted clipboard HTML from running scripts in the HVAC designer | Yes (XSS) — F29 | Yes | fix applied | pasted HTML parsed with `DOMParser`; exported text through `EscapeHTMLText` |
| #111 | `fdd-rules-sql-parameters-bd3e` | Stop fault-detection rule requests from reading controller passwords out of the local database | Yes — F18 | Yes | fix applied | bound parameters across FDD rules CRUD, filters and trend query |
| #112 | `bound-fdd-trend-history-load-f2a1` | Stop fault-analysis requests from loading a device's entire trend history into memory | Yes (DoS) — F30 | Yes | fix applied | 744 h clamp + newest 2880 `LIMIT` per point + `samples_truncated` flag |
| #113 | `docs-page-traversal-fix-63ef` | Stop the docs reader from returning markdown files outside the docs folder | Yes — F22 | Yes | fix applied | page id validated + canonical docs root; missing page returns its GitHub link |
| #114 | `upload-path-confinement-fix-aa71` | Stop file uploads from creating folders outside the uploads directory | Yes (low) — F23 | Yes | fix applied | `safe_sub_dir` (no `..`/root/prefix), no symlink reuse, `create_new` |
| #115 | `hide-ai-provider-secrets-aa49` | Stop the AI assistant from handing out the operator's model API key and tool-server tokens | Yes — F15 | Yes | fix applied | `/api/ai/settings` returns `api_key_set`, MCP list `has_api_key`; settings no longer logged |
| #116 | `report-send-operator-key-a0b1` | Stop anyone on the network from filing GitHub issues with the operator's token | Yes (low) — F11 | Yes | fix applied | GitHub token used only with the `T3000_REPORT_SEND_KEY` bearer; otherwise a browser URL |
| #117 | `config-route-auth-tests-6704` | Add failing tests for unauthenticated application configuration access | — | Yes | draft-test branch — see §6 | `api/tests/config_authorization.rs`, `api/Cargo.toml` — F10 / `require-auth-config-routes-ace6` (no PR) — test PR #117, not used, gate skipped |
| #118 | `flow-payload-path-tests-d4b1` | Add failing tests for unchecked activity-log payload paths | — | Yes | draft-test branch — see §6 | `api/tests/flow_payload_path_security.rs` — `flow-payload-path-containment-5ddf` (PR #131) — test PR #118 (not used — applied §11.13) |
| #119 | `font-extract-bounds-tests-69f9` | Test unbounded codepoint spans in font extraction | — | Yes | draft-test branch — see §6 | `api/tests/font_extract_bounds.rs` — `bound-font-extract-codepoints-0601` (PR #128) — test PR #119, taken with the fix (§11.29) |
| #120 | `logging-switch-auth-tests-02bb` | Add failing tests for unauthenticated activity-log switch | — | Yes | draft-test branch — see §6 | `api/tests/logging_switch_auth.rs` — `protect-logging-switch-aef6` (no PR) — test PR #120, not used, gate skipped |
| #121 | `dashboard-archive-expansion-tests-8271` | Test unbounded dashboard archive expansion | — | Yes | draft-test branch — see §6 | `test/vitest/__tests__/dashboard-archive-expansion.test.ts` + `vitest.config.mjs` — `dashboard-archive-limits-3b58` (PR #124) — test PR #121, taken with the fix (§11.28) |
| #122 | `hvac-drawing-auth-tests-541e` | Test unauthenticated access to HVAC design drawings | — | Yes | draft-test branch — see §6 | `api/tests/hvac_drawing_authorization.rs` — `/api/design-hub/hvac-drawings` auth (PR #122) — not used, accepted risk (§3.4 / §11.2 decision) |
| #123 | `ping-client-ssrf-tests-b990` | Add failing tests for unauthenticated client-ping SSRF | — | Yes | draft-test branch — see §6 | `api/tests/ping_client_ssrf.rs` — `restrict-client-ping-to-registered-clients-1713` (PR #133) — test PR #123, taken with the fix (§11.15) |
| #124 | `dashboard-archive-limits-3b58` | Stop a tiny dashboard file from crashing the designer tab | Yes (DoS + cross-origin) | Yes | fix applied | archive caps (64 MiB / 1000 / 128 MiB / 100×) + same-origin check on project URLs |
| #125 | `font-bitmap-oob-tests-fca1` | Add failing tests for glyph bitmap over-reads in font extraction | — | Yes | draft-test branch — see §6 | `api/tests/font_bitmap_oob/*` — `font-glyph-bitmap-oob-fix-f82c` (PR #129) — test PR #125, taken with the fix (§11.30) |
| #126 | `tabulator-print-header-xss-tests-2118` | Test unsanitized table print header and footer | — | Yes | draft-test branch — see §6 | `test/vitest/__tests__/tabulator-print-header-xss.test.ts` + runner — `tabulator-print-header-xss-fix-018a` (PR #130) — test PR #126, taken with the fix (§11.27) |
| #127 | `dashboard-table-xss-tests-8da5` | Failing tests: dashboard table HTML injection | — | Yes | draft-test branch — see §6 | `test/vitest/__tests__/dashboard-table-html-xss.test.tsx` + harness — `dashboard-table-xss-fix-bb29` (PR #132) — test PR #127, taken with the fix (§11.26) |
| #128 | `bound-font-extract-codepoints-0601` | Stop a single unauthenticated request from exhausting T3000 memory via font extraction | Yes (DoS) | Yes | fix applied | 32 768 code-point budget + bound validation; extended with size ≤ 512 px, bpp ∈ {1,2,4,8}, budget scaled by `size²` |
| #129 | `font-glyph-bitmap-oob-fix-f82c` | Stop font extraction from leaking T3000 process memory through crafted bitmap fonts | Yes (OOB read) | Yes | fix applied | glyph bitmap copied by FreeType pitch/pixel mode (8-bit gray only); bad glyphs skipped |
| #130 | `tabulator-print-header-xss-fix-018a` | Stop crafted EEZ projects from running code when a table is printed | Yes (XSS) | Yes | fix applied | print header/footer as `textContent`; `print.html` markup sanitised |
| #131 | `flow-payload-path-containment-5ddf` | Stop network callers from reading or deleting arbitrary files through activity-log payload paths | Yes (path) | Yes | fix applied | flow payload read/delete limited to the flow log directory |
| #132 | `dashboard-table-xss-fix-bb29` | Stop crafted dashboard projects from running scripts in the T3000 webview through table cells | Yes (XSS) | Yes | fix applied | `sanitize-tabulator.ts` for dashboard widget + history tabulator |
| #133 | `restrict-client-ping-to-registered-clients-1713` | Stop the webview from probing arbitrary internal hosts and ports for anyone who asks | Yes (SSRF) | Yes | fix applied | client ping only dials registered clients on port 9103; heartbeat checks peer IP |
| — | `require-auth-device-writes-5833` | — (no PR) | Yes — F3+F4 | Yes (won't fix) | gate checks the compiled constant key | device writes / FFI call would require a header that ships in the bundle |
| — | `fdd-routes-require-auth-34cf` | — (no PR) | Yes — F6 | Yes (won't fix) | same shared-secret issue | `require_auth` on `/api/fdd/*` |
| — | `protect-logging-switch-aef6` | — (no PR) | Yes (small) | Yes (won't fix) | same; falls back to the compiled key | gates log settings routes, blocks `log.*` via generic config writer |
| — | `require-auth-config-routes-ace6` | — (no PR) | Yes — F10 | Yes (won't fix) | same; credential protected by F14 | `require_auth` on `/api/config/*` |

All 40 draft-test branches were closed the same way — see the draft-test branch table in §6.
Count: 37 fix branches — 26 applied, 3 partly applied, 6 skipped (accepted risk), 1 rejected, 1 duplicate.

## 13. Close comments posted on the PRs (tracking)

One row per PR. **Comment written** = the text is ready in this doc (see the
`###` block for that PR below); **Posted** = the comment is on the PR and the PR is closed without merging.
All 73 bot PRs were closed without merging on 23 Dec 2026 — the `Outcome` column records the decision for each.
Every comment says the same three things: what the bug was, what was applied on `review/security-bot-branches`,
and where it is recorded in this file.

| PR | Branch | Comment written | Posted | Outcome |
|---|---|---|---|---|
| #61 | `db-backend-auth-tests-e36e` | 2026-12-22 | 2026-12-23 | close without merging — draft-test branch, tests not taken; F10 accepted risk (§11.2) |
| #62 | `develop-log-clear-auth-tests-db71` | 2026-12-22 | 2026-12-23 | close without merging — draft-test branch, tests not taken; F8 duplicate of F9, already gated (§11.14) |
| #63 | `mcp-unauth-control-tests-2855` | 2026-12-22 | 2026-12-23 | close without merging — draft-test branch, tests not taken; F2 accepted risk (§11.2) |
| #64 | `device-table-sqli-tests-f5c9` | 2026-12-22 | 2026-12-23 | close without merging — draft-test branch, tests not taken; F16 fix already applied (§11.4) |
| #65 | `variable-update-auth-tests-efef` | 2026-12-22 | 2026-12-23 | close without merging — draft-test branch, tests not taken; F4 accepted risk (§11.2) |
| #66 | `develop-sql-console-tests-f27a` | 2026-12-22 | 2026-12-23 | close without merging — draft-test branch, tests not taken; F7 applied (read-only console, §11.8) + F9 host-only (§11.14) |
| #67 | `client-shipped-api-secret-tests-9dee` | 2026-12-22 | 2026-12-23 | close without merging — draft-test branch, tests not taken; F12/F13 accepted risk (§11.2) |
| #68 | `design-hub-background-xss-tests-801b` | 2026-12-22 | 2026-12-23 | close without merging — tests **taken** with the fix, byte-identical file on the branch (§11.22) |
| #69 | `store-sql-exec-tests-ec80` | 2026-12-22 | 2026-12-23 | close without merging — draft-test branch, tests not taken; F19 partly applied (ATTACH limit only, §11.7) |
| #70 | `escape-drawing-background-color-0377` | 2026-12-22 | 2026-12-23 | close without merging — fix applied on `review/security-bot-branches`, diff identical to this PR (§11.22) |
| #71 | `stop-shipped-api-key-bypass-d83a` | 2026-12-22 | 2026-12-23 | close without merging — fix **rejected**: needs the operator to enter a key by hand, no UI for it (F13, §11.2) |
| #72 | `device-route-auth-tests-be35` | 2026-12-22 | 2026-12-23 | close without merging — draft-test branch, tests not taken; F3 accepted risk (§11.2), secret-echo half fixed by F5 (§11.3) |
| #73 | `open-panel-route-auth-tests-adf1` | 2026-12-22 | 2026-12-23 | close without merging — draft-test branch, tests not taken; F5 secret-hiding half applied (§11.3), guard half skipped |
| #74 | `require-mcp-auth-0437` | 2026-12-22 | 2026-12-23 | close without merging — fix **skipped** (accepted risk): a bearer token makes every MCP client add a header (F2, §11.2) |
| #75 | `develop-log-path-traversal-tests-5f99` | 2026-12-22 | 2026-12-23 | close without merging — draft-test branch, tests not taken; F20 already applied (§11.12) |
| #76 | `catalog-proxy-ssrf-tests-87db` | 2026-12-22 | 2026-12-23 | close without merging — tests **taken** with the fix, byte-identical file on the branch (§11.19) |
| #77 | `studio-path-traversal-tests-1f29` | 2026-12-22 | 2026-12-23 | close without merging — draft-test branch, tests not taken; F21 already applied (§11.20) |
| #78 | `lock-down-develop-sql-console-3b99` | 2026-12-22 | 2026-12-23 | close without merging — fix **partly applied**: console kept read-only + host-only (§11.8, §11.14) |
| #79 | `log-viewer-path-traversal-fix-ca3c` | 2026-12-22 | 2026-12-23 | close without merging — fix applied as-is on `review/security-bot-branches` (§11.12) |
| #80 | `store-sql-loopback-only-a864` | 2026-12-22 | 2026-12-23 | close without merging — fix **partly applied**: ATTACH limit only, loopback gate skipped (§11.7) |
| #81 | `hostname-derived-db-key-tests-916a` | 2026-12-22 | 2026-12-23 | close without merging — tests **taken** with the fix, byte-identical file on the branch (§11.16) |
| #82 | `device-table-sql-injection-fix-0192` | 2026-12-22 | 2026-12-23 | close without merging — fix applied as-is on `review/security-bot-branches` (§11.4) |
| #83 | `auth-bypass-tests-42ed` | 2026-12-22 | 2026-12-23 | close without merging — draft-test branch, tests not taken; F12 accepted risk (§11.2) |
| #84 | `markdown-xss-tests-95bc` | 2026-12-22 | 2026-12-23 | close without merging — tests **taken** with the fix, byte-identical files on the branch (§11.23) |
| #85 | `restrict-log-deletion-to-local-operator-c524` | 2026-12-22 | 2026-12-23 | close without merging — **duplicate** of F9, already gated by `local_operator` (§11.14) |
| #86 | `eez-studio-exec-authz-tests-4d1d` | 2026-12-22 | 2026-12-23 | close without merging — draft-test branch, tests not taken; F1 endpoint already removed (§11.1) |
| #87 | `device-proxy-ssrf-tests-1322` | 2026-12-22 | 2026-12-23 | close without merging — draft-test branch, tests not taken; F25 already applied (§11.21) |
| #88 | `sanitize-project-markdown-0e9c` | 2026-12-22 | 2026-12-23 | close without merging — fix applied, tests #84 taken with it (§11.23) |
| #89 | `confine-studio-bridge-paths-04d2` | 2026-12-22 | 2026-12-23 | close without merging — fix applied (picked folder host-only, §11.20) |
| #90 | `catalog-proxy-ssrf-fix-62f3` | 2026-12-22 | 2026-12-23 | close without merging — fix applied (system proxy kept), tests #76 taken (§11.19) |
| #91 | `random-db-credential-key-d32d` | 2026-12-22 | 2026-12-23 | close without merging — fix applied, tests #81 taken with it (§11.16) |
| #92 | `per-install-api-secret-47c3` | 2026-12-22 | 2026-12-23 | close without merging — fix **skipped** (accepted risk): LAN browsers could fetch the token too (F12, §11.2) |
| #93 | `device-proxy-discovered-only-17f0` | 2026-12-22 | 2026-12-23 | close without merging — fix applied (discovered devices only, §11.21) |
| #94 | `require-auth-panel-secrets-reset-f31d` | 2026-12-22 | 2026-12-23 | close without merging — fix **partly applied**: password hiding only (§11.3) |
| #95 | `remove-studio-exec-endpoint-a0ec` | 2026-12-22 | 2026-12-23 | close without merging — fix applied as-is, route removed (§11.1) |
| #96 | `point-tag-sql-injection-tests-ff5c` | 2026-12-22 | 2026-12-23 | close without merging — draft-test branch, tests not taken; F17 already applied (§11.5) |
| #97 | `flow-log-clear-auth-tests-f725` | 2026-12-22 | 2026-12-23 | close without merging — draft-test branch, tests not taken; F9 already applied (§11.14) |
| #98 | `fdd-sql-injection-tests-e47c` | 2026-12-22 | 2026-12-23 | close without merging — draft-test branch, tests not taken; F18 already applied (§11.6) |
| #99 | `report-send-authz-tests-0c07` | 2026-12-22 | 2026-12-23 | close without merging — draft-test branch, tests not taken; F11 already applied (§11.18) |
| #100 | `docs-page-traversal-tests-24a0` | 2026-12-22 | 2026-12-23 | close without merging — draft-test branch, tests not taken; F22 already applied (§11.11) |
| #101 | `fdd-unbounded-trend-load-tests-ee97` | 2026-12-22 | 2026-12-23 | close without merging — draft-test branch, tests not taken; F30 already applied (§11.9) |
| #102 | `symbol-color-xss-tests-e0fc` | 2026-12-22 | 2026-12-23 | close without merging — tests **taken** with the fix, byte-identical file on the branch (§11.24) |
| #103 | `fdd-route-auth-tests-e377` | 2026-12-22 | 2026-12-23 | close without merging — draft-test branch, tests not taken; F6 accepted risk (§11.2) |
| #104 | `clipboard-paste-xss-tests-0277` | 2026-12-22 | 2026-12-23 | close without merging — tests **taken** with the fix, byte-identical files on the branch (§11.25) |
| #105 | `point-tag-sql-injection-fix-8003` | 2026-12-22 | 2026-12-23 | close without merging — fix applied as-is on `review/security-bot-branches` (§11.5) |
| #106 | `hvac-symbol-color-xss-fix-3e68` | 2026-12-22 | 2026-12-23 | close without merging — fix applied to both HVAC copies, tests #102 taken (§11.24) |
| #107 | `upload-path-confinement-tests-2ca6` | 2026-12-22 | 2026-12-23 | close without merging — draft-test branch, tests not taken; F23 already applied (§11.10) |
| #108 | `local-only-activity-log-wipe-8c6e` | 2026-12-22 | 2026-12-23 | close without merging — fix applied as-is, widened to the host's own addresses (§11.14) |
| #109 | `ai-settings-disclosure-tests-9a65` | 2026-12-22 | 2026-12-23 | close without merging — tests **taken** with the fix, byte-identical file on the branch (§11.17) |
| #110 | `clipboard-paste-xss-fix-612d` | 2026-12-22 | 2026-12-23 | close without merging — fix applied to both HVAC copies, tests #104 taken (§11.25) |
| #111 | `fdd-rules-sql-parameters-bd3e` | 2026-12-22 | 2026-12-23 | close without merging — fix applied as-is on `review/security-bot-branches` (§11.6) |
| #112 | `bound-fdd-trend-history-load-f2a1` | 2026-12-22 | 2026-12-23 | close without merging — fix applied by hand on top of F18 (§11.9) |
| #113 | `docs-page-traversal-fix-63ef` | 2026-12-22 | 2026-12-23 | close without merging — fix applied and extended (GitHub link fallback, §11.11) |
| #114 | `upload-path-confinement-fix-aa71` | 2026-12-22 | 2026-12-23 | close without merging — fix applied as-is on `review/security-bot-branches` (§11.10) |
| #115 | `hide-ai-provider-secrets-aa49` | 2026-12-22 | 2026-12-23 | close without merging — fix applied, tests #109 taken with it (§11.17) |
| #116 | `report-send-operator-key-a0b1` | 2026-12-22 | 2026-12-23 | close without merging — fix applied by hand (operator key + token, §11.18) |
| #117 | `config-route-auth-tests-6704` | 2026-12-22 | 2026-12-23 | close without merging — draft-test branch, tests not taken; F10 accepted risk (§11.2) |
| #118 | `flow-payload-path-tests-d4b1` | 2026-12-22 | 2026-12-23 | close without merging — draft-test branch, tests not taken; payload containment already applied (§11.13) |
| #119 | `font-extract-bounds-tests-69f9` | 2026-12-22 | 2026-12-23 | close without merging — tests **taken** with the fix and extended for size/bpp (§11.29, §11.35) |
| #120 | `logging-switch-auth-tests-02bb` | 2026-12-22 | 2026-12-23 | close without merging — draft-test branch, tests not taken; `protect-logging-switch-aef6` has no PR, gate skipped (§11.2) |
| #121 | `dashboard-archive-expansion-tests-8271` | 2026-12-22 | 2026-12-23 | close without merging — tests **taken** with the fix (§11.28) |
| #122 | `hvac-drawing-auth-tests-541e` | 2026-12-22 | 2026-12-23 | close without merging — draft-test branch, tests not taken; no fix branch, accepted risk (§3.4) |
| #123 | `ping-client-ssrf-tests-b990` | 2026-12-22 | 2026-12-23 | close without merging — tests **taken** with the fix (§11.15) |
| #127 | `dashboard-table-xss-tests-8da5` | 2026-12-22 | 2026-12-23 | close without merging — tests **taken** with the fix (§11.26) |
| #126 | `tabulator-print-header-xss-tests-2118` | 2026-12-22 | 2026-12-23 | close without merging — tests **taken** with the fix (§11.27) |
| #125 | `font-bitmap-oob-tests-fca1` | 2026-12-22 | 2026-12-23 | close without merging — tests **taken** with the fix (§11.30) |
| #133 | `restrict-client-ping-to-registered-clients-1713` | 2026-12-23 | 2026-12-23 | close without merging — fix **applied** (§11.15); tests #123 taken with it |
| #132 | `dashboard-table-xss-fix-bb29` | 2026-12-23 | 2026-12-23 | close without merging — fix **applied** (§11.26); tests #127 taken with it |
| #131 | `flow-payload-path-containment-5ddf` | 2026-12-23 | 2026-12-23 | close without merging — fix **applied** (§11.13); tests #118 not taken |
| #124 | `dashboard-archive-limits-3b58` | 2026-12-23 | 2026-12-23 | close without merging — fix **applied** (§11.28); tests #121 taken with it |
| #130 | `tabulator-print-header-xss-fix-018a` | 2026-12-23 | 2026-12-23 | close without merging — fix **applied** (§11.27); tests #126 taken with it |
| #129 | `font-glyph-bitmap-oob-fix-f82c` | 2026-12-23 | 2026-12-23 | close without merging — fix **applied** (§11.30); tests #125 taken with it |
| #128 | `bound-font-extract-codepoints-0601` | 2026-12-23 | 2026-12-23 | close without merging — fix **applied** (§11.29, extended §11.35); tests #119 taken with it |

### #61 `db-backend-auth-tests-e36e`

Comment posted on the PR, then closed without merging:

```markdown
Draft tests only — no product code. Closing without merging: the tests are not taken, because the underlying
finding (F10) was not fixed — it is accepted risk.

**Finding (F10):** the shared-database configuration routes on `/api/database/backend/*`
(`api/src/server_db/config_api.rs`) accept unauthenticated callers, so anyone on the LAN — or any web page open on
the T3000 host, since CORS is `Any` — can save or activate a shared-database backend, rewrite `setting.ini`
`[ServerDatabase]`, open a connection named in the request, and read that configuration back.

**Why it is not fixed:** without a user login the only gate available is the shared `LOCAL_API_SECRET_KEY`, which
ships in the JS bundle and is let straight through by the wide-open CORS. It would stop blind callers only and
would break every other client that does not send the header, so `require-auth-config-routes-ace6`
(`require_auth` on `/api/config/*`) stays unapplied.

**What reduces the exposure instead:** F14 was applied on branch `review/security-bot-branches` —
`random-db-credential-key-d32d` replaces the hostname-derived AES key with a random 32-byte per-user key (DPAPI
wrapped on Windows, `0600` file elsewhere) and re-encrypts legacy rows, so knowing the PC name no longer decrypts
the stored database password. A real login on `/api` is the fix for the whole F2/F12/F3/F4/F6/F10 family.

**This branch:** `api/tests/db_backend_auth.rs` (1 new file, 516 lines) stays unused — not taken onto
`review/security-bot-branches`. Leaving `GET /api/database/backend/scan` uncalled is the right call: that handler
sweeps local subnets.

Review record: `docs/t3000/security/security-branch-review.md` §11.2 (decision) and §6 (draft-test table).
```

### #62 `develop-log-clear-auth-tests-db71`

Comment posted on the PR, then closed without merging:

```markdown
Draft tests only — no product code. Closing without merging: this is F8, the duplicate of F9, and the route is
already gated on `review/security-bot-branches`.

**Finding (F8):** `POST /api/develop/logs/clear` is mounted on the production router with no authorization and
deletes every file under the webview log directory, so any PC on the LAN could wipe the T3000 diagnostic logs.

**Already fixed on the branch (F9, §11.14):** `local-only-activity-log-wipe-8c6e` added `api/src/local_operator.rs`
(`require_local_operator`) as a `route_layer` on its own router, covering `POST /api/develop/logs/clear` and
`POST /api/develop/database/query` in `api/src/t3_develop/mod.rs` plus `POST /api/flows/clear-all` and
`POST /api/flows/purge` in `api/src/logging/flow_api.rs`. The rule is "operator at the host": the peer must be this
machine (loopback **or** one of the PC's own interface addresses), `Host` must be local, `Origin` local or absent —
any other PC gets 403 before the handler runs, so the log files are never touched. Reading logs, listing flows and
the database viewer stay open to the LAN as before.

**This branch:** `api/tests/develop_log_clear_auth.rs` stays unused — it was not taken onto
`review/security-bot-branches`; the guard's own HTTP-level tests came with F9 as
`api/tests/local_operator_guard.rs`. Same outcome for the duplicate fix branch #85
`restrict-log-deletion-to-local-operator-c524` and the sibling test branch #97 `flow-log-clear-auth-tests-f725`.

Review record: `docs/t3000/security/security-branch-review.md` §11.14 and §6.
```

### #63 `mcp-unauth-control-tests-2855`

Comment posted on the PR, then closed without merging:

```markdown
Draft tests only — no product code. Closing without merging: the tests are not taken, because finding F2 was not
fixed — it is accepted risk.

**Finding (F2, critical):** `POST /api/mcp` answers JSON-RPC `tools/call` with no credential, so any PC on the LAN —
and any web page open on the T3000 host, since CORS is `Any` — can drive the destructive MCP tools these tests
cover: `t3000_device_delete`, `t3000_device_control` (`reboot`, `reset_defaults`), `t3000_settings_write`,
`t3000_point_write` (OUTPUT and INPUT) and `t3000_point_write_batch`. The task / memory / rule / alarm / scan tools
listed as not covered are on the same unauthenticated endpoint.

**Why it is not fixed:** the endpoint exists to be called by external clients — VS Code, Claude via `mcp-remote`,
operator scripts — with the configuration they already have; a bearer token (the fix branch #74,
`require-mcp-auth-0437`) would make every one of them add an `Authorization` header first. The token check itself is
sound (token in `T3000_MCP_TOKEN` or `ai-assistant/mcp_access_token`, constant-time compare, fails closed) but it
still needs the `/api/mcp/current-device` routes moved above the `route_layer` and the local API secret accepted
alongside the bearer (the T3000 UI's two `deviceTreeStore.ts` fetches send no header). The third blocker — the
developer file browser being able to read the token file — is closed on the branch: `/api/develop/files/*` is
host-only since §11.33.

**Cheaper alternative on the record:** the loopback / `Host` / `Origin` gate used for Full Sim (§11.1), which keeps
local MCP clients working and refuses web pages and other PCs.

**This branch:** `api/tests/mcp_unauthenticated_control.rs` stays unused — not taken onto
`review/security-bot-branches`. Its sibling fix branch #74 closes the same way.

Review record: `docs/t3000/security/security-branch-review.md` §11.2 (decision) and §6 (draft-test table).
```

### #64 `device-table-sqli-tests-f5c9`

Comment posted on the PR, then closed without merging:

```markdown
Draft tests only — no product code. Closing without merging: the fix these tests guard is already applied on
`review/security-bot-branches` (F16, §11.4); the test branch itself was not taken.

**Finding (F16, SQL injection through unsanitized identifiers):** `POST`, `PUT`, `DELETE` and `GET` under
`/api/t3_device` interpolated the table name, search text, serial and JSON field names into SQL, so an
unauthenticated caller could read or rewrite rows of any table in the device database — including the `USERS`
password column — and a serial filter could return another device's rows.

**Applied on the branch (`device-table-sql-injection-fix-0192`, +173/−68 in `api/src/t3_device/routes.rs`):**

- `allowlisted_table()` — a requested table must match `get_valid_table_names()` exactly, else `400`; `USERS` and
  `EMAIL_ALARMS` are not in that list, so they are no longer reachable through the generic endpoints.
- `bind_placeholder()`, `table_column_names()` (PRAGMA / information_schema) and `resolve_payload_columns()` —
  insert/update keys must be real columns of the table.
- Values bound with `?` instead of interpolated in `get_table_data`, `get_table_records`,
  `get_device_table_data`, `create/update/delete_table_record`, `get_device_capacity` and `count_records` /
  `count_records_with_desc`.

That covers each case these tests check: a search value or table segment cannot change the rows a `SELECT`/`COUNT`
returns, a table segment or field name cannot copy or rewrite user rows, a delete only removes the addressed id,
and the legacy table search no longer returns the password column.

**Known residual (noted in §11.4):** the MSSQL center-DB branch of `get_table_data` / `get_table_records` /
`export_table` still runs through `mssql_generic_crud`, whose `VALID_TABLES` contains `USERS` and `EMAIL_ALARMS` —
its SQL is parameterised, but a generic dump of those two tables remains possible in a server + center-DB install.
Also unchanged: the device table API itself is still unauthenticated after F16 (that is F3/F4, skipped §11.2).

**This branch:** `api/tests/device_table_sql_injection.rs` stays unused — not taken onto
`review/security-bot-branches`.

Review record: `docs/t3000/security/security-branch-review.md` §11.4 and §6.
```

### #65 `variable-update-auth-tests-efef`

Comment posted on the PR, then closed without merging:

```markdown
Draft tests only — no product code. Closing without merging: the tests are not taken, because finding F4 was not
fixed — it is accepted risk, skipped together with F3 (§11.2).

**Finding (F4, missing authorization on variable point updates):** nothing on the device write routes checks who is
calling, so an anonymous request can change a stored variable's value, label or auto/manual mode — via
`PUT /api/t3_device/variables/:serial/:index/db`, `PUT /api/t3_device/variables/:serial/:index` (native
`UPDATE_WEBVIEW_LIST`), `POST /api/t3_device/variables/:serial/batch_save`, `POST /api/t3000/ffi/call` with update
action 16, and `POST /api/t3_device/VARIABLES` / `variable-points`. The same missing check applies to the input,
output, program, schedule, holiday, pid, alarm, graphics, user and settings update routes.

**Why it is not fixed:** without a user login the only gate available is the compiled `LOCAL_API_SECRET_KEY`, and
that value buys nothing against the callers that matter — CORS is `allow_origin(Any) + allow_methods(Any) +
allow_headers(Any)`, so a foreign web page can send the header, and a LAN client can read `"secret"` out of the JS
bundle the same server hands out. The gate (`require_auth_for_writes`, `require_auth` on `/api/t3000/ffi/call`, plus
a global fetch/XHR patch in `src/boot/api-auth.ts`) would stop blind callers only, at the cost of breaking
external scripts that POST to `/api/t3_device` or `/api/t3000/ffi/call`. A real login on `/api` is the fix for the
whole F2/F12/F3/F4/F6/F10 family.

**This branch:** `api/tests/variable_point_update_auth.rs` stays unused — not taken onto
`review/security-bot-branches`. Its fix branch `require-auth-device-writes-5833` (no PR) and the sibling test
branch #72 `device-route-auth-tests-be35` close the same way.

Review record: `docs/t3000/security/security-branch-review.md` §11.2 (decision) and §6 (draft-test table).
```

### #66 `develop-sql-console-tests-f27a`

Comment posted on the PR, then closed without merging:

```markdown
Draft tests only — no product code. Closing without merging: the console is already locked down on
`review/security-bot-branches` (F7, §11.8, plus F9, §11.14); the test branch itself was not taken.

**Finding (F7):** `POST /api/develop/database/query` ran arbitrary SQL over any SQLite file the process could open,
with no authorization and no path check, and `GET /api/develop/database/tables` took the same database name — so
any caller could read or change rows in a database, or point at a file outside the database directory.

**Applied on the branch (`lock-down-develop-sql-console-3b99`, `api/src/t3_develop/database_viewer/routes.rs`):**

- `resolve_database_file(name)` — one bare file name with a `.db` / `.db3` / `.sqlite` extension, a regular file
  (symlink rejected), directly inside the database directory. `../…`, nested parents, `./x`, absolute paths and
  symlinks → 404 "Database not found". Used by both `list_tables` and `execute_query`.
- `open_read_only(path)` — `SQLITE_OPEN_READ_ONLY | SQLITE_OPEN_NOFOLLOW | SQLITE_OPEN_NO_MUTEX` plus
  `SQLITE_LIMIT_ATTACHED = 0` for both handlers (was a read-write `Connection::open`), so nothing can be written and
  no statement can `ATTACH` a second file.
- `prepare_read_only(conn, sql)` — prepares the statement and refuses it unless SQLite itself reports it read-only
  (`sqlite3_stmt_readonly`): `INSERT` / `UPDATE` (with or without `RETURNING`) / `DELETE` / DDL are answered 400
  "Only read-only queries (SELECT, PRAGMA, EXPLAIN) are allowed". No keyword blacklist, so comments, casing and
  `SELECT 1; UPDATE …` cannot get a write past the check.
- Because the file must already exist, a path that does not exist cannot create one.

**Additionally, since F9 (§11.14):** `POST /api/develop/database/query` is mounted in the `operator_only` router
behind `require_local_operator`, so any caller that is not on the T3000 host gets 403 before the handler runs.
Reading routes (`/database/list`, `/database/tables`, the log viewer) stay open to the LAN as before; `/database/list`
no longer returns absolute paths (§11.34 note).

New guard test on the branch: `api/tests/develop_database_viewer_guard.rs` (resolver + read-only statement guard).

**This branch:** `api/tests/develop_database_console.rs` stays unused — not taken onto
`review/security-bot-branches`.

Review record: `docs/t3000/security/security-branch-review.md` §11.8, §11.14 and §6.
```

### #67 `client-shipped-api-secret-tests-9dee`

Comment posted on the PR, then closed without merging:

```markdown
Draft tests only — no product code. Closing without merging: the credential these tests want refused is still
accepted by design — finding F12/F13 is accepted risk (§11.2) — and the harness was not taken.

**Finding (F12 / F13, authentication bypass through a client-shipped secret):** the API credential is a constant in
the bundle the webview serves (`"secret"`), so `require_auth` protects nothing — anyone who loads the UI can read it,
and CORS `allow_origin(Any) + allow_methods(Any) + allow_headers(Any)` lets a foreign web page send it. The protected
routes (file, user, Modbus writes …) therefore accept a caller with no real identity.

**Why it is not fixed:** the UI is opened from this PC **and from other PCs and phones** on the LAN
(`http://<pc>:9103`). A per-installation secret is only worth something if it can be obtained locally, so the token
endpoint would have to answer LAN callers too — and then anyone on the LAN can fetch it and the gate equals today's
(fix branch #92 `per-install-api-secret-47c3`, skipped). Removing the bundled key instead (#71
`stop-shipped-api-key-bypass-d83a`) stores the operator key in `localStorage` with no UI to enter it, so that was
rejected. `api/src/auth.rs` is unchanged on the branch.

**What was done instead on `review/security-bot-branches`:** loopback (`local_operator`) gates on the features that
are local tools — developer SQL console (F7, §11.8), log deletion (F9, §11.14), studio store SQL (F19, §11.7),
developer file browser (§11.33), Full Sim (§11.1); the stored-password echo is gone (F5, §11.3); the shared
database password key is random per user (F14, §11.16). A real user login on `/api` is the fix for the whole
F2/F12/F3/F4/F6/F10 family, and that is where this finding ends up.

**This branch:** `api/tests/client_shipped_api_secret_harness/` (7 files) stays unused — not taken onto
`review/security-bot-branches`. Its sibling test branch #83 `auth-bypass-tests-42ed` closes the same way.

Review record: `docs/t3000/security/security-branch-review.md` §11.2 (decision) and §6 (draft-test table).
```

### #68 `design-hub-background-xss-tests-801b`

Comment posted on the PR, then closed without merging:

```markdown
Tests taken — merged into `review/security-bot-branches` together with the fix they belong to (F26, §11.22).
Closing this PR without merging: the file is already on the branch.

**What is on the branch:** `test/vitest/__tests__/design-hub-background-xss.test.tsx` — the same file as this PR
(290 lines, identical content) — added in commit `23cc299c fix(security): escape the drawing background colour in
Design Hub SVG previews`, next to the one-line fix in
`src/t3-react/features/design-hub/services/shapePreview.tsx` (`fill="${bg}"` → `fill="${escapeXml(bg)}"`).

**Cases:** the normal-colour case (`#1a73e8`) still renders a preview in both `DrawingPreview` and `CompareDrawings`,
and the hostile `backgroundColor` payloads are driven through `importFile` and through an `importHub` backup restore,
then rendered in the hub preview, the compare view and a saved snapshot — no handler runs.

**Finding (F26, stored XSS):** an imported JSON drawing or restored Design Hub backup can carry a `backgroundColor`
that closes the `fill="…"` attribute of the SVG the previews insert with `dangerouslySetInnerHTML`, so script ran in
the T3000 origin for whoever opened the project. The fix escapes the background colour through the same `escapeXml`
already used for shape fill and stroke; valid colours (`#ffffff`, `rgb(...)`, `transparent`) are byte-identical, the
payload becomes an invalid colour text.

`ProjectCard` mounts `DrawingPreview` only when the drawing has shapes (covered through `DrawingPreview` itself); the
HVAC canvas assigns the colour to a canvas/paper.js fill and is not this HTML sink.

Review record: `docs/t3000/security/security-branch-review.md` §11.22 and §6.
```

### #69 `store-sql-exec-tests-ec80`

Comment posted on the PR, then closed without merging:

```markdown
Draft tests only — no product code. Closing without merging: the store endpoint is only **partly** locked down on
`review/security-bot-branches` (F19, §11.7), and the test branch was not taken.

**Finding (F19, arbitrary SQL through unauthenticated store scripts):** `POST /api/eez-studio/store` runs
caller-supplied SQL against the studio's `storage.db` with no authorization — `exec`, `run` (statement and prefix),
`get`, `all`, `batch` — and the only guard was a substring filter (`store_exec_refused`), which an
`ATT/**/ACH`-style script walks straight past, so a caller could read or modify the store database or attach
another SQLite file.

**Applied on the branch (`store-sql-loopback-only-a864`, `api/src/eez_studio/mod.rs`):**

- `forbid_attach(conn)` — `sqlite3_limit(conn.handle(), SQLITE_LIMIT_ATTACHED, 0)` called right after the store's
  `Connection::open`, so the connection can never `ATTACH` a second file; the refusal now comes from the SQLite
  engine instead of a string check.
- Guard test `api/tests/eez_store_attach_guard.rs::store_connection_cannot_attach_other_files` (an obfuscated
  `ATT/**/ACH` script fails inside SQLite).

**Not taken (decided with the operator):** the loopback-peer / `Origin` refusal on `store_handler`. EEZ Studio
projects are edited from other PCs on the LAN as well, so that gate would 403 the store for every non-loopback
browser (remote PCs, phones, and the host opened through its LAN IP). `exec` / `run` / `get` / `all` / `batch`
therefore still run caller SQL from the LAN — that is the accepted part of F19, and the tests that require anonymous
SQL to be refused outright would still fail on the branch.

**This branch:** `api/tests/eez_store_sql_guard.rs` stays unused — not taken onto
`review/security-bot-branches`. Its fix branch #80 `store-sql-loopback-only-a864` closes the same way.

Review record: `docs/t3000/security/security-branch-review.md` §11.7 and §6.
```

### #70 `escape-drawing-background-color-0377`

Comment posted on the PR, then closed without merging:

```markdown
Fixed and applied on branch `review/security-bot-branches` — closing this PR without merging. The change on the
branch is identical to this PR's diff: `shapePreview.tsx` blob `2ee7e8af → 00dc3c8b`, the single line
`fill="${bg}"` → `fill="${escapeXml(bg)}"`, committed as `23cc299c fix(security): escape the drawing background
colour in Design Hub SVG previews`.

**Bug (F26, stored XSS):** `drawingToSvg` in `src/t3-react/features/design-hub/services/shapePreview.tsx` wrote the
drawing's `backgroundColor` into the SVG string raw. Every other shape field already went through `escapeXml`; this
one value reached `dangerouslySetInnerHTML` verbatim (`DrawingPreview.tsx:33`, `CompareDrawings.tsx:35`). A crafted
colour such as `red"><img src=x onerror=…>` closed the attribute and ran in the T3000 origin the next time an
operator viewed the hub, from where it could read the hub drawings kept in `localStorage` and call the local device
APIs.

**What was applied:** `fill="${escapeXml(bg)}"` inside the double-quoted attribute — the same escaper already used
for shape fill and stroke. Valid colours (hex, names, `rgb()`, `transparent`) are byte-identical; the payload
becomes an invalid colour text. The only callers are `DrawingPreview` and `CompareDrawings`, so nothing else changes
behaviour. No stored-data, schema or config change — a clean revert restores the old behaviour.

**Tests:** the paired test branch `design-hub-background-xss-tests-801b` (PR #68) was taken with the fix — its file
is on the branch byte-identical: `test/vitest/__tests__/design-hub-background-xss.test.tsx`. Verification on the
branch: `npm run typecheck` → no regressions.

**The two "not fixed here" items, checked:**

- `src/t3-vue/components/Hvac/CanvasShape.vue` (gStep / gHexagon) does interpolate `settings.fillColor` /
  `settings.bgColor` unescaped, but the sink is `paper.project.importSVG(svgStr)`, and paper.js parses that string
  with `new DOMParser().parseFromString(svg, 'image/svg+xml')` (`node_modules/paper/dist/paper-full.js:15619`) and
  then walks the inert XML tree to build canvas items — no HTML document, no `innerHTML`, nothing written back to
  the DOM. A payload cannot execute there; the worst case is paper.js throwing on an unknown element. Left as is.
- `dangerouslySetInnerHTML` in the previews stays, but everything it receives is now escaped. Rendering with React
  SVG elements instead would remove the sink entirely — hardening, not part of this fix.

Review record: `docs/t3000/security/security-branch-review.md` §11.22.
```

### #71 `stop-shipped-api-key-bypass-d83a`

Comment posted on the PR, then closed without merging:

```markdown
Not applied — closing without merging. The direction is right, but the client half leaves no way for an operator to
supply the key, so this fix was **rejected** (F13, accepted risk — see the F12/F13 decision in §11.2).

**Finding (F13, authentication bypass through the client-shipped API secret):** `require_auth` in `api/src/auth.rs`
compared the `Authorization` header with a key set at build time, or with a hardcoded fallback when none was set, and
the web client inlined the same key into its JavaScript (`src/lib/shared/utils/api.js`, `src/lib/vue/api.js`,
`src/t3-vue/pages/ModbusRegister/IndexPage.vue`). The listener serves that client unauthenticated, so anyone who can
reach `:9103` can read the key from the page and replay it — upload files into the web directory,
read/replace/delete the local user record, and create/change/delete Modbus registers, settings, devices and mappings.

**Why it is not taken:** `require_auth` reading `API_SECRET_KEY` at runtime and failing closed when it is unset is
the right server side, but the client would send only a key the operator has stored in `localStorage` under
`localApiKey` — and there is **no UI to enter it**. On any install that does not set `API_SECRET_KEY` at runtime,
`LoginPage.vue`, `UserTopBar.vue` and `ModbusRegister/IndexPage.vue` (the `localApi` callers) would get 401 with no
way to fix it from the app. A key shared with a browser the LAN can load is also not a per-install secret (F12,
§11.2): a login is the real fix, and it is out of scope here.

**What is applied instead on `review/security-bot-branches`:** loopback (`local_operator`) gates on the local-tool
features — developer SQL console (F7, §11.8), log deletion (F9, §11.14), studio store SQL (F19, §11.7), developer
file browser (§11.33), Full Sim (§11.1); the stored-password echo is gone (F5, §11.3); the shared database password
key is random per user (F14, §11.16).

**Rotation still applies** (the PR's "Not fixed here" section, kept on the record): the old fallback in `api/src/auth.rs`
and both `api.js` files, and the `api/.env-example` placeholder, remain in git history. Any deployment whose key was
one of those, or that inlined a key into a shipped bundle, must rotate it. There is still no operator login or
session issuance.

Related: the test branches #67 `client-shipped-api-secret-tests-9dee` and #83 `auth-bypass-tests-42ed` were not taken
either.

Review record: `docs/t3000/security/security-branch-review.md` §11.2 and §6.
```

### #72 `device-route-auth-tests-be35`

Comment posted on the PR, then closed without merging:

```markdown
Draft tests only — no product code. Closing without merging: the request-level auth gate these tests require is the
F3/F4 pair, skipped as accepted risk (§11.2), and the test file was not taken.

**Finding (F3, missing authentication on the device control routes):** the `/api/t3_device/*` routes accept an
anonymous caller — `GET /api/t3_device/users/{serial}` returned the stored panel user credential on `main`, `PUT` of a
schedule / output / user / email settings changed the stored row, and `POST` reboot and factory reset reached the
panel library — because the only credential is the shared `secret` that ships in the bundle (F12/F13).

**What is fixed on `review/security-bot-branches`:**

- The stored passwords are no longer handed out even without auth: `GET /users/:serial` returns `password: ""` plus
  `has_password`, `email_alarms.password` is `#[serde(skip_serializing)]` (the email settings routes never serialize
  it), a blank password on update means "keep the stored one", and the FFI refresh items no longer carry it
  (F5, §11.3).
- The generic-table path to `USERS` / `EMAIL_ALARMS` is closed: every generic handler validates the table against
  `get_valid_table_names()`, which contains neither (F16, §11.4).

**What is not fixed (accepted risk, §11.2):** without a user login the only gate available is the compiled
`LOCAL_API_SECRET_KEY`, and CORS `allow_origin(Any) + allow_headers(Any)` lets a web page send it while a LAN client
can read `"secret"` out of the served JS bundle. So the `PUT` writes and the reboot / factory-reset commands are
still open to an anonymous caller; the fix branch `require-auth-device-writes-5833` (no PR) was not applied.
`GET /api/user` was only ever protected by that same shared key.

**This branch:** `api/src/t3_device/device_control_auth_tests.rs` stays unused — not taken onto
`review/security-bot-branches`. Its sibling test branch #65 `variable-update-auth-tests-efef` (F4) closes the same
way.

Review record: `docs/t3000/security/security-branch-review.md` §11.2, §11.3, §11.4 and §6.
```

### #73 `open-panel-route-auth-tests-adf1`

Comment posted on the PR, then closed without merging:

```markdown
Draft tests only — no product code. Closing without merging: the guard half of this finding (an `Authorization` /
admin-key requirement on these routes) was deliberately skipped (§11.3), and the test file was not taken.

**Finding (F5, open panel password and reset routes):** the panel-user, email-settings and reboot / factory-reset
routes on `/api/t3_device` answered without any credential, returned the stored panel user password and the SMTP
password, let a caller replace them, and passed reboot / factory reset to the panel library. The ordinary API
credential the older file and user routes use is the shared `secret` that ships in the bundle (F12/F13), so it is no
protection either.

**What is fixed on `review/security-bot-branches` (secret-hiding half, §11.3):**

- `GET /api/t3_device/devices/:serial/settings/email` and `.../email-alarms` never serialize the SMTP password
  (`#[serde(skip_serializing)]`); an empty password on update means "keep the stored one".
- `GET /api/t3_device/users/:serial` returns `password: ""` plus `has_password`; a blank password for a named user
  keeps the stored one (a blank name still clears the slot, so delete still works).
- `POST /users/:serial/refresh` and `.../settings/email/refresh` no longer carry the password in the FFI refresh
  items, and the 500 error no longer echoes the whole C++ response body.
- `GET /api/t3_device/USERS` and `/EMAIL_ALARMS` are refused: every generic handler validates the table against
  `get_valid_table_names()`, which contains neither (F16, §11.4).

So no route returns a stored password any more — the secret half of these tests is satisfied without any auth.

**What is not fixed:** the routes are still callable without a credential. `PUT` of email settings / users and
`POST /devices/:serial/reboot` / `reset-defaults` stay open — the branch's guard (`Authorization` on the dedicated
users/email routes plus an `x-t3-device-admin-key` for reboot / reset-defaults) was not taken, because the shared
`secret` is not a real credential (§11.2) and the admin-key requirement would refuse every reboot while
`T3_DEVICE_ADMIN_KEY` is unset. A user login is the real fix.

**This branch:** `api/tests/open_device_routes_auth.rs` stays unused — not taken onto
`review/security-bot-branches`. Its fix branch #94 `require-auth-panel-secrets-reset-f31d` closes the same way.

Review record: `docs/t3000/security/security-branch-review.md` §11.3, §11.4 and §6.
```

### #74 `require-mcp-auth-0437`

Comment posted on the PR, then closed without merging:

```markdown
Not applied — closing without merging. The branch is sound and stays on the record for a revisit, but F2 was skipped
as accepted risk (§11.2): `/api/mcp` exists to be called by external clients (Claude Desktop through `mcp-remote`,
VS Code Copilot, operator scripts) with the configuration they already have, and a bearer token makes every one of
them add an `Authorization` header first.

**Finding (F2, critical — missing authorization on the MCP control tools):** `POST /api/mcp` is mounted on the main
server (`0.0.0.0:9103` by default) and accepted `tools/call` from anyone who could reach the port — a session was
created automatically and the only safeguard was `confirm: true` in the request body. Any client on the network
could call `t3000_device_control` to reboot or factory-reset a controller, `t3000_device_delete` to drop a device
record, or change point values and stored settings.

**What the branch does (kept for the record):** `Authorization: Bearer <token>` on the `/api/mcp` POST, GET and
DELETE routes, ahead of session creation and tool dispatch; a random 64-hex token generated on first start into
`<runtime>/ResourceFile/webview/t3web/ai-assistant/mcp_access_token` (`0600` on Unix) or taken from
`T3000_MCP_TOKEN`; constant-time compare; every request refused when the token cannot be stored; the setup snippets
in `McpServerPage.tsx` updated. Not reusing `require_auth` is the right call — its key is fixed at compile time with
a publicly known default. The in-app AI chat is unaffected (it calls `mcp::execute_tool` directly).

**Before it could be taken** (recorded in §11.2):

- `/api/mcp/current-device` is left outside the gate (the PR says on purpose), because the device tree posts to it
  with no header (`deviceTreeStore.ts:1169/1194`) — either the local API secret has to be accepted alongside the
  bearer, or those two fetches get the header;
- the token file sat under the runtime tree the developer file browser could read — **that is now closed**: the file
  browser is host-only since §11.33.

**What is applied instead on `review/security-bot-branches`:** the loopback (`local_operator`) gates on the
local-tool features (developer SQL console §11.8, log deletion §11.14, studio store SQL §11.7, developer file
browser §11.33, Full Sim §11.1) and the AI endpoint guard (§11.31) — the chat endpoint is now the saved one, never a
URL chosen by the caller. A login on `/api` is the real fix for F2 and the rest of the family.

**"Not fixed here" — status on the branch:**

- `DELETE /api/t3_device/devices/:id` and the other REST device writes: still unauthenticated — that is F3/F4,
  skipped (§11.2).
- `/api/ai/chat` still reaches the tools through the configured LLM without auth; §11.31 pins the endpoint to the
  saved settings so a caller cannot point it elsewhere.
- `api/src/auth.rs` still falls back to the hardcoded default when `API_SECRET_KEY` is unset at build time — F12/F13,
  accepted risk (§11.2). The key still needs to be set and rotated.

**Tests:** the paired test branch #63 `mcp-unauth-control-tests-2855` (`api/tests/mcp_unauthenticated_control.rs`)
was not taken either; it closes the same way.

Review record: `docs/t3000/security/security-branch-review.md` §11.2 and §6.
```

### #75 `develop-log-path-traversal-tests-5f99`

Comment posted on the PR, then closed without merging:

```markdown
Draft tests only — no product code. Closing without merging: the confinement these tests require is already applied
on `review/security-bot-branches` (F20, §11.12); the test crate was not taken.

**Finding (F20, path traversal in the developer log viewer):** `GET /api/develop/logs/content` and
`GET /api/develop/logs/files` joined the `date` / `file` query parameters onto the log root without validating them,
so parent segments, an absolute path, a percent-encoded separator or a symlinked directory returned or listed a file
outside the log root — with no credential at all.

**Applied on the branch (`log-viewer-path-traversal-fix-ca3c`, `api/src/t3_develop/system_logs/routes.rs`):**

- `parse_date_param(date)` — only `YYYY-MM/MMDD`, the shape `get_dates` emits; anything else is 400 on `/logs/files`.
- `is_log_file_name(file)` — a bare `*.txt` name (alphanumerics and `- _ . space` only), so no separators, drive
  prefixes or dot segments.
- `is_real_dir` + `resolve_day_dir` — both `YYYY-MM` and `MMDD` must be real directories (not a symlink or junction),
  and the canonical day directory must start with the canonical log root.
- `open_log_file` + `file_identity` — `symlink_metadata` must say regular file, and the opened handle's identity
  (unix `dev`+`ino`; Windows length + timestamps) must match what was checked, so a component swapped for a link
  between check and open is refused instead of followed. `get_content` reads through that handle.
- `get_files` and `clear_logs` use `entry.file_type()`, so a linked directory is never listed into or recursed into.

A log file that really lives in the log root is still readable exactly as before: the UI callers
(`FileLogsTab.tsx`, `LogsPage.tsx`) pass only what `/dates` and `/files` returned, which is the same shape the
validators accept.

**Not in this fix:** the log *reader* stays unauthenticated (a read-only log view); the destructive side —
`POST /api/develop/logs/clear` — is host-only on the branch via §11.14.

**This branch:** `api/log_traversal_tests/` stays unused — not taken onto `review/security-bot-branches`. Its fix
branch #79 `log-viewer-path-traversal-fix-ca3c` closes the same way.

Review record: `docs/t3000/security/security-branch-review.md` §11.12 and §6.
```

### #76 `catalog-proxy-ssrf-tests-87db`

Comment posted on the PR, then closed without merging:

```markdown
Tests taken — merged into `review/security-bot-branches` together with the fix they belong to (F24, §11.19).
Closing this PR without merging: the file is already on the branch.

**What is on the branch:** `api/tests/catalog_proxy_ssrf.rs` — the same file as this PR (487 lines, identical
content) — taken with `catalog-proxy-ssrf-fix-62f3` (PR #90) in `api/src/eez_studio/mod.rs`.

**Finding (F24, SSRF through the catalog proxy):** `/api/eez-studio/proxy-fetch` and
`/api/eez-studio/proxy-fetch-binary` fetched any URL the caller named, so a hostname that resolves to a blocked
address, a public URL that redirects to one, an IPv4-mapped literal or a name whose second lookup is loopback got the
internal body back.

**Fix on the branch:**

- `PublicOnlyResolver` (`reqwest::dns::Resolve`) — resolves the host, refuses when **any** answer is a blocked
  address, and returns the checked addresses so the client connects to exactly those (no check-then-connect gap).
- `proxy_url_allowed(url)` — the scheme must be http/https; literal IPs are classified there, host names by the
  resolver.
- `proxy_get(url)` — redirects are followed manually (`Policy::none()`): every hop is checked with
  `proxy_url_allowed` plus `proxy_check_resolved`, which resolves again and so catches the second-lookup case; max
  10 hops, `Location` resolved relative to the current URL.
- `is_blocked_ipv4` / `is_blocked_ip` extended: `0.0.0.0/8`, `100.64/10`, `198.18/15`, `240/4`, multicast,
  `fec0::/10`, and IPv4 embedded in IPv6 (mapped `::ffff:`, compatible `::`, NAT64 `64:ff9b::`).

One deliberate difference from the branch: the **system proxy stays enabled** — the fix branch called `.no_proxy()`
unconditionally, which would break catalog downloads on a PC that only reaches the internet through an HTTP proxy.
Because a proxy resolves names itself, the checks moved in front of the request instead; `PublicOnlyResolver` stays
as the second gate for the direct case. `T3_PROXY_ALLOW_PRIVATE` remains the operator escape hatch for a LAN mirror.

**This branch:** `api/tests/catalog_proxy_ssrf.rs` stays unused as a separate PR — it is on the branch already. Its
fix branch #90 `catalog-proxy-ssrf-fix-62f3` closes the same way.

Review record: `docs/t3000/security/security-branch-review.md` §11.19 and §6.
```

### #77 `studio-path-traversal-tests-1f29`

Comment posted on the PR, then closed without merging:

```markdown
Draft tests only — no product code. Closing without merging: the confinement these tests require is already applied
on `review/security-bot-branches` (F21, §11.20); the test file was not taken.

**Finding (F21, path traversal through absolute paths in the studio file bridge):** the studio file routes joined a
caller path onto the design-data root, and on Windows a drive-letter path replaces that root — so with no
`Authorization` header, read, write, delete, list, stat, vacuum and the command working directory could touch files
outside the design folder.

**Applied on the branch (`confine-studio-bridge-paths-04d2`, `api/src/eez_studio/mod.rs`):**

- `resolve_path(base, user_path)` + `resolve_path_for(base, user_path, allow_picked)` — relative paths have `..`
  popped and must stay under the design root; any `Prefix` / `RootDir` component (drive letter, UNC share,
  `C:file`) or a component that `push` would treat as a drive is refused. An absolute path is accepted only when it
  lies under a folder picked in a native dialog (`PICKED_ROOTS`) **and** the caller is on the host.
- `bridge_caller_is_host(peer, headers)` — the peer must be this machine's address and `Host` / `Origin` local
  (`local_operator::caller_is_host`).
- Every file handler — `read-text-file`, `read-file`, `write-file`, `write-text-file`, `make-folder`, `file-exists`,
  `delete-file`, `list-files`, `list-files-detailed`, `file-size`, `delete-recursive`, `stat`, `is-directory`,
  `show-item-in-folder`, `vacuum-database` — takes `ConnectInfo` + `HeaderMap` and answers 403 (or the "not there"
  JSON for the boolean routes) when the path is refused.
- The three pickers record a picked root only for a host caller. `extract_font` sends bytes, not a path, so it is
  untouched.

`show-item-in-folder`, which the PR's test run does not call, goes through the same resolution and takes the same 403 path, so
it can no longer hand an outside folder to the OS file manager. A hand-typed absolute path is refused as well — only
a picked one is accepted, and only from the host. Relative paths (device import `project/<panel>_SN<serial>/…`, the
`t3-eez` fs shim) behave exactly as before; `api/tests/eez_bridge_guards.rs` was updated to the new signature and
covers the picked-root path.

**This branch:** `api/tests/eez_studio_path_traversal.rs` stays unused — not taken onto
`review/security-bot-branches`. Its fix branch #89 `confine-studio-bridge-paths-04d2` closes the same way.

Review record: `docs/t3000/security/security-branch-review.md` §11.20 and §6.
```

### #78 `lock-down-develop-sql-console-3b99`

Comment posted on the PR, then closed without merging:

```markdown
Partly applied on `review/security-bot-branches` — closing without merging. This PR deletes the SQL console route;
on the branch the console is kept (the Developer → Database Viewer page uses it) but locked down, and the route is
host-only. F7, §11.8 plus §11.14.

**Finding (F7, unauthenticated SQL console):** `/api/develop` is mounted with no authentication, and
`POST /api/develop/database/query` ran any SQL the caller sent against a SQLite file, returning the rows (including
password columns) and allowing `UPDATE` / `INSERT` / `DELETE ... RETURNING`. The database name was joined onto the
database folder unchecked, so `../x.sqlite`, an absolute path or a symlink opened other SQLite files;
`/database/tables` had the same path problem and could create an empty file for a missing path.

**What is applied (`lock-down-develop-sql-console-3b99`, `api/src/t3_develop/database_viewer/routes.rs`):**

- `resolve_database_file(name)` — one bare file name with a `.db` / `.db3` / `.sqlite` extension, a regular file
  (symlink rejected), directly inside the database directory. `../…`, nested parents, `./x`, absolute paths and
  symlinks → 404 "Database not found". Used by both `list_tables` and `execute_query`.
- `open_read_only(path)` — `SQLITE_OPEN_READ_ONLY | SQLITE_OPEN_NOFOLLOW | SQLITE_OPEN_NO_MUTEX` plus
  `SQLITE_LIMIT_ATTACHED = 0` for both handlers (was a read-write `Connection::open`), so nothing can be written and
  no statement can `ATTACH` a second file.
- `prepare_read_only(conn, sql)` — prepares the statement and refuses it unless SQLite itself reports it read-only
  (`sqlite3_stmt_readonly`); writes answer 400 "Only read-only queries (SELECT, PRAGMA, EXPLAIN) are allowed". No
  keyword blacklist, so comments, casing and `SELECT 1; UPDATE …` tricks cannot get a write past a check SQLite
  performs on the compiled statement.
- The file must already exist and is opened without create, so a missing path cannot create one.

**Additionally, since F9 (§11.14):** `POST /api/develop/database/query` sits in the `operator_only` router behind
`require_local_operator`, so a caller that is not on the T3000 host gets 403 before the handler runs. On `main` the
route answered anyone.

**Why the route is not deleted** (the difference from this PR): removing it takes the Developer → Database Viewer
page's SQL console and its column schema with it (`DatabaseViewerPage.tsx` → `getTableSchema()` /
`executeQuery()`). With the resolver, the read-only connection and the host-only gate in place, the console keeps
working for the operator at the PC and can no longer read, write or reach anything else.

**"Not fixed here" — status on the branch:**

- `api/src/eez_studio/mod.rs` `vacuum_database` — now confined (`resolve_in_data_root`: relative paths stay under the
  design root, absolute paths only under a picked root) **and** host-only (`bridge_caller_is_host`), both from F21
  (§11.20). It still opens with `rusqlite::Connection::open`, so a path that does not exist inside the allowed root
  would be created as an empty database and then VACUUMed — note only: host callers, inside the design root, or
  under a folder the host picked.
- the other `/api/develop` routes: `files/list` and `files/read` are host-only since §11.33; `logs/*` stay open to
  the LAN as a read-only log view (only `logs/clear` is host-only, §11.14).

**Tests:** the paired test branch #66 `develop-sql-console-tests-f27a` was not taken; the guard on the branch is
`api/tests/develop_database_viewer_guard.rs` (resolver + read-only statement guard).

Review record: `docs/t3000/security/security-branch-review.md` §11.8, §11.14, §11.20 and §6.
```

### #79 `log-viewer-path-traversal-fix-ca3c`

Comment posted on the PR, then closed without merging:

```markdown
Applied on `review/security-bot-branches` (F20, §11.12) — closing without merging. The fix was taken from this branch
essentially as-is; the paired test crate (#75) was not taken.

**Finding (F20, path traversal in the developer log viewer):** `GET /api/develop/logs/content` joined the caller's
`date` and `file` onto the log directory and returned whatever file that path opened, and `/api/develop/logs/files`
listed the folder the same way — neither route requires authentication and the server binds `0.0.0.0`, so `../`
segments, an absolute path, percent-encoded separators or a symlink under the log folder reached any file the T3000
process can open, including `setting.ini` and the device database.

**Applied on the branch (`log-viewer-path-traversal-fix-ca3c`, `api/src/t3_develop/system_logs/routes.rs`):**

- `parse_date_param(date)` — only `YYYY-MM/MMDD`, the value `/dates` returns; anything else is 400 on `/logs/files`.
- `is_log_file_name(file)` — a bare `*.txt` name (alphanumerics and `- _ . space` only), so no separators, drive
  prefixes or dot segments.
- `is_real_dir` + `resolve_day_dir` — both `YYYY-MM` and `MMDD` must be real directories (not a symlink or junction),
  and the canonical day directory must start with the canonical log root.
- `open_log_file` + `file_identity` — `symlink_metadata` must say regular file, and the opened handle's identity
  (unix `dev`+`ino`; on Windows size + timestamps, since std has no stable file index) must match what was checked,
  so a component swapped between the check and the open is refused instead of followed. `get_content` reads from
  that handle.
- `get_files` and `clear_logs` use `entry.file_type()`, so a linked folder is never listed into and — the related gap
you found while retrying — `clear_logs` no longer descends into links under the log root.

The only in-repo caller (`FileLogsTab.tsx` / `SystemLogsPage.tsx`) sends `date` from `/dates` and `file` from
`/files`, so the UI is unaffected; a symlinked log file is simply no longer listed or served.

**"Not fixed here" — status on the branch:**

- `file_browser::read_file` (`api/src/t3_develop/file_browser/routes.rs`) — still canonicalises and then reads by path,
  with the whole runtime folder as its root. On the branch it is **host-only** (`require_local_operator`, §11.33), so
  only the operator at the PC reaches it; the read-after-check window stays as a note for that host tool.
- the developer routes are still unauthenticated, with two exceptions now on the branch: `POST /api/develop/logs/clear`
  and `POST /api/develop/database/query` are host-only since §11.14, and `files/list` / `files/read` since §11.33.
  The log *reader* stays open as a read-only view by decision.

**Tests:** the paired test crate `api/log_traversal_tests/` (PR #75) was not taken onto `review/security-bot-branches`.

Review record: `docs/t3000/security/security-branch-review.md` §11.12, §11.14, §11.33 and §6.
```

### #80 `store-sql-loopback-only-a864`

Comment posted on the PR, then closed without merging:

```markdown
Partly applied on `review/security-bot-branches` (F19, §11.7) — closing without merging. The engine-level ATTACH limit
was taken; the loopback / `Origin` gate on the store handler was not, by a decision taken with the operator.

**Finding (F19, arbitrary SQL through the unauthenticated store endpoint):** `POST /api/eez-studio/store` runs
whatever SQL the caller sends, including multi-statement scripts, against the studio's `storage.db`, with no
authentication on `0.0.0.0:9103`. The only guard was a substring check for `ATTACH` / `DETACH`, which `ATT/**/ACH`
gets past — letting any caller attach another SQLite file the service account can open, such as a device database at
a known path, and read panel credentials from it.

**What is applied (`store-sql-loopback-only-a864`, `api/src/eez_studio/mod.rs`):**

- `forbid_attach(conn)` — `sqlite3_limit(conn.handle(), SQLITE_LIMIT_ATTACHED, 0)` right after the store's
  `Connection::open`, so SQLite itself refuses `ATTACH` however it is spelled, before any file is opened. The textual
  `store_exec_refused()` check is kept as a cheap first gate, not as the control.
- Guard test `api/tests/eez_store_attach_guard.rs::store_connection_cannot_attach_other_files` — an obfuscated
  `ATT/**/ACH` script now fails inside SQLite.

**What is not taken — and why:** the loopback-peer / `Origin` refusal on `store_handler`, plus the `ConnectInfo`
extractor and `server_start` change it needs. EEZ Studio projects are opened from other PCs on the LAN as well as the
host, so that gate would 403 the store for every non-loopback browser — remote PCs, phones, and the host opened
through its LAN IP — and the studio would quietly fall back to in-memory storage. That is the accepted part of F19:
`exec` / `run` / `get` / `all` / `batch` still execute caller SQL from the LAN. A login on `/api` is the real fix.

**"Not fixed here" — status on the branch:**

- other `bridge_routes`: `/api/eez-studio/exec` was **removed** (F1, §11.1); the only remaining exec route is
  `POST /api/eez-studio/lvgl-sim/exec` (Full Sim), and it is host-only via `sim_caller_is_local`. `write-file`,
  `delete-recursive` and the rest of the bridge still carry no `Authorization`, but every handler takes `ConnectInfo` +
  `HeaderMap` and refuses a path outside the design root — absolute paths only under a folder the host picked
  (F21, §11.20).
- `t3_device/routes.rs` table routes: fixed — F16 (§11.4): table allowlist (`get_valid_table_names()`), column
  checks, and `?` parameters for search, serial and payload values.
- `auth.rs` fallback default: unchanged — F12/F13 accepted risk (§11.2). `API_SECRET_KEY` still needs to be set
  and rotated.

**Tests:** the paired test branch #69 (`api/tests/eez_store_sql_guard.rs`) was not taken; it requires anonymous SQL
to be refused outright, which is exactly the part that was kept open.

Review record: `docs/t3000/security/security-branch-review.md` §11.7, §11.4, §11.20 and §6.
```

### #81 `hostname-derived-db-key-tests-916a`

Comment posted on the PR, then closed without merging:

```markdown
Tests taken — merged into `review/security-bot-branches` together with the fix they belong to (F14, §11.16).
Closing this PR without merging: the file is already on the branch.

**What is on the branch:** `api/tests/hostname_derived_db_key.rs` — the same file as this PR (437 lines, identical
content) — taken with `random-db-credential-key-d32d` (PR #91); the dev-dependencies it needs (`aes-gcm`, `base64`,
`hostname`) are in `api/Cargo.toml`.

**Finding (F14, hostname-derived database password key):** shared-database passwords and connection URLs are stored
in the local device database encrypted with an AES-256-GCM key built by repeating the machine hostname to 32 bytes.
The hostname is not a secret — `GET /api/database/server/status` returns it unauthenticated — so the stored password
could be recovered from any copy of the database, and from the ciphertext the developer SQL console returned.

**What is applied (`random-db-credential-key-d32d`, `api/src/server_db/db_backend_config.rs`, `db_backend_routes.rs`):**

- `credential_key()` — random 32 bytes from `OsRng`, cached in a `OnceLock`, created with `create_new` so two
  processes racing end up with the same key.
- Stored outside the runtime tree: Windows `%LOCALAPPDATA%\T3000\db_credential_key.dpapi` wrapped with DPAPI
  (`CryptProtectData`, `CRYPTPROTECT_UI_FORBIDDEN`); Unix `$XDG_CONFIG_HOME/T3000/db_credential_key.bin`, mode `0600`.
- `decrypt_password` tries the new key first, then the legacy hostname key; `migrate_legacy_encrypted_secrets`
  (from `load_full_config_for_type`) re-encrypts any row that still decrypts with the hostname key, so an existing
  install migrates on first read. A row that decrypts with neither key is left untouched, as before.

Operational consequence: the stored credential is now bound to the user profile — copying the database to another PC,
or running the API under a different Windows account, no longer decrypts it, and the operator re-types the password on
the Database Configuration page (`/t3000/database/config`).

Review record: `docs/t3000/security/security-branch-review.md` §11.16 and §6.
```

### #82 `device-table-sql-injection-fix-0192`

Comment posted on the PR, then closed without merging:

```markdown
Applied on `review/security-bot-branches` (F16, §11.4) — closing without merging. The fix was taken from this branch
as-is: `api/src/t3_device/routes.rs`, +173/−68, the same numbers as this PR. The paired test branch #64 was not taken.

**Finding (F16, SQL injection through unsanitized identifiers):** the generic device-table routes under
`/api/t3_device` — `GET/POST /:table`, `GET /:table/count`, `PUT/DELETE /:table/:id`, the legacy `/tables` search and
`/devices/:serial/table/:table` — pasted the table segment, the `search` text, the serial and JSON field names into
the SQL. With no authentication on the routes and the server listening on all interfaces, anyone who could reach the
port could select any table (including `USERS` with its password column), UNION other columns into the result, copy
rows, rewrite every user name or delete every schedule.

**What is applied:**

- `allowlisted_table(table)` — the table segment is mapped onto `get_valid_table_names()` and only that constant goes
  into the SQL; anything else is 400. `USERS` / `EMAIL_ALARMS` are not in the list.
- `table_column_names()` (PRAGMA / information_schema) + `resolve_payload_columns()` — insert/update JSON keys must be
  a column the database reports for that table, and only the database's own column name is used.
- `bind_placeholder(backend, n)` — `?` for SQLite, `$n` for Postgres; search text, serial numbers, ids and all values
  are bound parameters in `get_table_data`, `get_table_records`, `get_device_table_data`,
  `create/update/delete_table_record`, `get_device_capacity` and `count_records` / `count_records_with_desc`.

Behaviour, checked against the UI before applying: every table the pages ask for is in the allowlist (`ALARMS`,
`ARRAYS`, `PID_TABLE`, `HOLIDAYS`, `SCHEDULES`, `TRENDLOG_INPUTS`, `INPUTS`/`OUTPUTS`/`VARIABLES`, `PROGRAMS`,
`GRAPHICS`, `MONITORDATA`, plus the legacy Dashboard DB page's `DEVICES`, `TRENDLOGS`, `TRENDLOG_DATA`, …). Unknown
table names now return 400, and `USERS` / `EMAIL_ALARMS` are no longer reachable through the generic endpoints — that
also closes the generic-dump door the F5 password-hiding change left open on the local SQLite backend.

**Known residual (noted in §11.4):** the MSSQL center-DB branch of `get_table_data` / `get_table_records` /
`export_table` still runs through `mssql_generic_crud`, whose `VALID_TABLES` contains `USERS` and `EMAIL_ALARMS` — its
SQL is parameterised, but a generic dump of those two tables remains possible in a server + center-DB install.

**"Not fixed here" — status on the branch:** `/api/t3_device` still has no authentication — that is F3/F4, skipped by decision
(§11.2); a login on `/api` is the real fix.

**Tests:** the paired test branch #64 (`api/tests/device_table_sql_injection.rs`) was not taken; it closes the same
way.

Review record: `docs/t3000/security/security-branch-review.md` §11.4 and §6.
```

### #83 `auth-bypass-tests-42ed`

Comment posted on the PR, then closed without merging:

```markdown
Draft tests only — no product code. Closing without merging: the credential these tests want refused is still
accepted by design — F12 is accepted risk (§11.2) — and the test file was not taken.

**Finding (F12, compile-time API secret in the webview service):** `require_auth` in `api/src/auth.rs` checks the
`Authorization` header against `option_env!("API_SECRET_KEY")` with a hardcoded fallback, while the web client inlines
the same value into the bundle that server serves — so every route behind `require_auth` answers anyone who loads the
page, and because CORS is `Any` a foreign web page can send the same header. The routes named here — user
read/replace/delete/logout/last-pull/login, file list/fetch/delete/upload, and the Modbus register, settings, device
and product-device mapping writes — therefore accept a caller with no real identity.

**Why it is not fixed:** the UI is opened from this PC **and from other PCs and phones** on the LAN
(`http://<pc>:9103`). A per-installation secret is only worth something if it can be obtained locally, so the token
endpoint would have to answer LAN callers too — and then anyone on the LAN can fetch it and the gate equals today's
(fix branch #92 `per-install-api-secret-47c3`, skipped). Removing the bundled key instead (#71
`stop-shipped-api-key-bypass-d83a`) stores the operator key in `localStorage` with no UI to enter it, so it was
rejected. `api/src/auth.rs` is unchanged on the branch.

**One part of this test is a separate, real gap:** `POST /api/login` still hands the caller-supplied `url` straight to
the system opener (`open::that(params.url)` in `api/src/user/routes.rs`) with no allowlist, so any caller can make the
T3000 PC open an arbitrary URL or protocol handler. The fix branch has `allowed_login_url` for it; that was not taken
and is recorded as a follow-up worth doing on its own (§11.2).

**What was done instead on `review/security-bot-branches`:** loopback (`local_operator`) gates on the local-tool
features — developer SQL console (F7, §11.8), log deletion (F9, §11.14), studio store SQL (F19, §11.7), developer file
browser (§11.33), Full Sim (§11.1); the stored-password echo is gone (F5, §11.3); the shared database password key is
random per user (F14, §11.16); the AI chat endpoint is pinned to the saved settings (§11.31). A real user login on
`/api` is the fix for the whole F2/F12/F3/F4/F6/F10 family.

**This branch:** `api/tests/auth_bypass.rs` stays unused — not taken onto `review/security-bot-branches`. Its sibling
test branch #67 `client-shipped-api-secret-tests-9dee` closes the same way.

Review record: `docs/t3000/security/security-branch-review.md` §11.2 and §6.
```

### #84 `markdown-xss-tests-95bc`

Comment posted on the PR, then closed without merging:

```markdown
Tests taken — merged into `review/security-bot-branches` together with the fix they belong to (F27, §11.23).
Closing this PR without merging: the files are already on the branch.

**What is on the branch:** `test/vitest/__tests__/markdown-xss.vitest.test.tsx` (311 lines) plus the four stubs it needs
— `test/vitest/stubs/eez-object.ts`, `electron.cjs`, `property-groups.ts`, `widget-base.tsx` — every one identical to
this PR's version. `.gitignore` already ignores `test/vitest/generated/` on the branch, which is where the test bundles
its sources.

**Finding (F27, XSS through unsanitized markdown):** `MarkdownWidget.render` and the project readme panel convert
project text with Showdown and assign the resulting HTML to the page; Showdown 2.1.0 keeps raw HTML, so an
`<img onerror=…>`, a `<script>` element or a `javascript:` link in a project's widget text or readme ran script in the
T3000 origin for whoever opened the project.

**Fix on the branch (`sanitize-project-markdown-0e9c`, §11.23):** new
`src/lib/eez-studio/eez-studio-shared/markdown-html.ts` with `sanitizeMarkdownHtml(html)` — parsed in a detached
`document.implementation.createHTMLDocument("")`, then DOMPurify with a formatting allowlist (`a b blockquote br code
del div em h1-h6 hr i img li ol p pre s span strong sub sup table tbody td th thead tr u ul`; attributes `alt class
href id src title`; data- and ARIA attributes off), plus `isSafeUrl` on `href` / `src` (characters browsers ignore
inside a scheme are stripped first, so obfuscated `javascript:` is dropped). It is applied at all four Showdown call
sites: the dashboard `markdown.tsx`, the readme `navigation.tsx`, `doc-markdown.ts` and `Wizard.tsx`. `dompurify`
3.2.6 was already a dependency.

Visible change: a `style="…"` attribute in hand-written markdown HTML is stripped (not in the allowlist); formatting,
links and images are unchanged.

**"Left untested" — status on the branch:** the wizard platform description (`Wizard.tsx`) and the documentation browser
(`doc-markdown.ts`) were sanitised anyway — they share the same helper.

Review record: `docs/t3000/security/security-branch-review.md` §11.23 and §6.
```

### #85 `restrict-log-deletion-to-local-operator-c524`

Comment posted on the PR, then closed without merging:

```markdown
Not taken — closing without merging: this is the duplicate F8, and the same routes are already gated on
`review/security-bot-branches` by F9 (`local-only-activity-log-wipe-8c6e`, §11.14).

**Finding (F8, unauthenticated log deletion):** `POST /api/develop/logs/clear` deleted every file under the webview
log directory with no credential check, and `POST /api/flows/clear-all` / `/api/flows/purge` were open the same way —
any PC on the LAN, or a web page open on the host, could wipe the logs operators use to investigate controller and
service changes.

**Already fixed on the branch (F9, §11.14):** new `api/src/local_operator.rs` with `require_local_operator` used as a
`route_layer` on its own router, covering `POST /api/develop/logs/clear` and `POST /api/develop/database/query`
(`api/src/t3_develop/mod.rs`) plus `POST /api/flows/clear-all` and `POST /api/flows/purge`
(`api/src/logging/flow_api.rs`). A refused request answers 403 before the handler runs.

The rule differs from this PR in two ways, both deliberate:

- the peer may be **this machine** — loopback or one of the PC's own interface addresses — so the host operator who
  opens the UI through `http://<pc-ip>:9103` is not locked out, while a real other PC (whose address is not ours) still
  is; a loopback-only rule would have refused the host's own LAN address;
- `Host` must be local as well (loopback / own host name / own address), and `Origin`, when present, must be local —
  the `Host` check is what stops DNS rebinding.

`server.rs` already serves `into_make_service_with_connect_info` (from F1), so the listener change was not needed.

**Tests:** `api/tests/local_operator_guard.rs` came with F9 (HTTP-level: network peer → 403, loopback → 200, plus unit
tests for authorities, origins and own-address handling). The paired test branch #62 was not taken.

**"Not fixed here" — status on the branch:** `/api/develop/database/query` and `/api/develop/logs/clear` are
host-only (§11.14), `/api/develop/files/list` and `/files/read` are host-only since §11.33. The log *reader*
(`logs/get`, `/dates`, `/files`, `/content`) stays open to the LAN as a read-only view — by decision.

Review record: `docs/t3000/security/security-branch-review.md` §11.14, §11.33 and §6.
```

### #86 `eez-studio-exec-authz-tests-4d1d`

Comment posted on the PR, then closed without merging:

```markdown
Draft tests only — no product code. Closing without merging: the endpoint these tests attack is gone from
`review/security-bot-branches` (F1, §11.1), and the test file was not taken.

**Finding (F1, arbitrary command execution through the studio bridge):** `POST /api/eez-studio/exec` launched the
program named in the request body with caller-supplied arguments and working directory, on the main listener with no
credential check — any PC on the LAN, or any web page open on the host (CORS is `Any`), could start a program on the
T3000 PC.

**What is applied (F1, `remove-studio-exec-endpoint-a0ec`):** the route and its `exec_command` / `ExecRequest` /
`run_with_timeout` are **removed** from `api/src/eez_studio/mod.rs` — there is no `/api/eez-studio/exec` route left in
the tree, so the marker-file test has nothing to call. The client stub no longer calls the backend.

The one affected business feature was kept deliberately, as a narrower route:

- `POST /api/eez-studio/lvgl-sim/exec` — the LVGL **Full Sim** Docker build. Docker only, `args[0]` is one of
  `compose | exec | cp | stop | ps | --version`, `compose` subcommands and flags from fixed lists, `cwd` and the
  `docker cp` source must resolve inside the T3000 data root, and the caller must be on the host
  (`sim_caller_is_local`: peer + local `Host` + local/absent `Origin`). No program name is ever taken from the
  caller.
- `src/t3-eez-bridge/stubs/child-process.ts` forwards only `docker` to that route; every other command still reports
  "not available" — the "Execute Command" flow action and the yarn extension install are gone on purpose, the action
  was a second path to the same RCE.

`api/src/server.rs` now serves `into_make_service_with_connect_info` so the peer address is available to that gate.

**"Left untested" — status on the branch:** `detect_python` and `show_item_in_folder` still exist, and neither takes a program name
from the request; `show-item-in-folder` is confined to the design root and host-only as well (F21, §11.20).

**This branch:** `api/tests/eez_studio_exec_authz.rs` stays unused — not taken onto `review/security-bot-branches`.
Its fix branch #95 `remove-studio-exec-endpoint-a0ec` closes the same way.

Review record: `docs/t3000/security/security-branch-review.md` §11.1 (F1) and §6.
```

### #87 `device-proxy-ssrf-tests-1322`

Comment posted on the PR, then closed without merging:

```markdown
Draft tests only — no product code. Closing without merging: the restriction these tests require is already applied
on `review/security-bot-branches` (F25, §11.21); the test file was not taken.

**Finding (F25, SSRF through the unrestricted device proxy):** `/api/device-rest/:device_ip/*path` forwarded a caller's
request to `http://<device_ip>:<port>` with the port taken from the request (`x-device-port` or an embedded
`ip:port`), accepted host names, and answered with the target's body — no credential, on the main listener. So a
caller could reach loopback services on the T3000 PC and any other host the PC can reach.

**Applied (`device-proxy-discovered-only-17f0`, `api/src/eez_studio/mod.rs`):**

- `device_ip` must parse as a bare `Ipv4Addr` — host names (`localhost`), `<ip>:port` and the `x-device-port` header
  are no longer accepted.
- `device_ip_eligible(ip)` refuses loopback, link-local, unspecified, broadcast and multicast.
- `is_discovered_device(&state, ip)` requires the address to be a row in the `DEVICES` table — a routable address that
  is not a device, and a private / shared / benchmarking address that is not a device, answer 403.
- The target is `http://{ip}:80/` + path + original query (`DEVICE_REST_PORT` fixed at 80, so caller-supplied ports
  are gone); the client does not follow redirects (`Policy::none()`), keeps `no_proxy` and the 120 s budget.
- Refusals: 400 "device proxy target must be a device IPv4 address", 403 "device proxy target is not a discovered
  device".

Normal deploy/import/reset from Design Hub is unchanged: `device-rest-client.ts:290` already sends a bare device IP
from the device list on port 80.

**Known residual (in §11.21):** `DEVICES` is still writable by an anonymous caller through the generic device-table
API (`get_valid_table_names()` includes `"DEVICES"`, and the F3/F4 auth gate was skipped §11.2), so an attacker could
add a device row and then relay to that IP on port 80. Loopback / link-local / multicast, redirects and every other
port stay blocked regardless.

**`proxy_fetch` / `proxy_fetch_binary`** are the separate F24 route — fixed in §11.19 (`PublicOnlyResolver` +
hop checks).

**Tests:** `api/tests/device_rest_ssrf.rs` (this PR) was not taken; the fix branch's own `api/tests/eez_studio/main.rs`
is on the branch and covers the new behaviour.

Review record: `docs/t3000/security/security-branch-review.md` §11.21 and §6.
```

### #88 `sanitize-project-markdown-0e9c`

Comment posted on the PR, then closed without merging:

```markdown
Applied on `review/security-bot-branches` (F27, §11.23) — closing without merging. The fix was taken from this branch:
the new `sanitizeMarkdownHtml` module and the four call sites. The paired test branch #84 was taken as well.

**Finding (F27, XSS through unsanitized markdown):** the dashboard markdown widget and the project readme panel
convert project text to HTML with Showdown and insert it with `dangerouslySetInnerHTML`. Showdown keeps raw HTML, so a
`.eez-project` carrying `<img onerror>`, `<script>` or a `javascript:` link ran script as the operator in the
application origin — where the desktop shell's window also has Node integration enabled. The same pattern was used by
the wizard's platform description and the documentation browser.

**Applied on the branch:**

- New `src/lib/eez-studio/eez-studio-shared/markdown-html.ts` — `sanitizeMarkdownHtml(html)` parses in an inert
  `document.implementation.createHTMLDocument("")` (so a `<script>` never runs during DOMPurify's own parse — the
  happy-dom `DOMParser` problem the tests found), then runs DOMPurify with a formatting allowlist (`a b blockquote br
  code del div em h1-h6 hr i img li ol p pre s span strong sub sup table tbody td th thead tr u ul`; attributes
  `alt class href id src title`; data- and ARIA attributes off, no `style`), falling back to HTML-escaping when
  DOMPurify is unavailable.
- `isSafeUrl` on `href` / `src`: `http(s)`, `mailto` or relative only — characters browsers ignore inside a scheme are
  stripped first, so obfuscated `javascript:` and the `data:` image URLs DOMPurify allows by default are dropped.
- All four Showdown call sites wrap the converted HTML: dashboard `markdown.tsx`, readme `navigation.tsx`,
  `doc-markdown.ts`, `Wizard.tsx`. The readme link handler now passes only `http(s)` / `mailto` to
  `shell.openExternal`.
- `dompurify` 3.2.6 was already a dependency; no schema, config or lockfile change.

Visible change: raw HTML outside the allowlist and inline `style` (including Showdown's table alignment styles) is
stripped; headings, emphasis, code, lists, quotes, tables, web/mail/relative links and relative images still render.

**"Not fixed here" — status on the branch:**

- `src/lib/eez-studio/main/window.ts` still sets `nodeIntegration: true`, `webSecurity: false` and
  `contextIsolation: false` — unchanged, and still a real hardening item: any *other* injection would still reach Node.
  Worth a separate change.
- `POST /api/eez-studio/exec` — **removed** on the branch (F1, §11.1), together with `exec_command` / `ExecRequest`;
  the only exec route left is the host-only Full Sim `lvgl-sim/exec`.

**Tests:** `test/vitest/__tests__/markdown-xss.vitest.test.tsx` and its four stubs are on the branch, identical to
PR #84 (311 lines).

Review record: `docs/t3000/security/security-branch-review.md` §11.23 and §6.
```

### #89 `confine-studio-bridge-paths-04d2`

Comment posted on the PR, then closed without merging:

```markdown
Applied on `review/security-bot-branches` (F21, §11.20) — closing without merging. The confinement was taken from this
branch (option A: a picked folder is host-only); the paired test branch #77 was not taken.

**Finding (F21, path traversal through absolute paths in the studio file bridge):** `resolve_path` capped `..`
segments but joined everything else onto the design folder, and on Windows a drive path such as `C:\…\secret.txt`
replaces the base entirely — so with the bridge routes unauthenticated on `0.0.0.0:9103`, a caller could read,
overwrite, create, delete or VACUUM any file the T3000 process can access, including `setting.ini` and the device
database.

**Applied on the branch (`confine-studio-bridge-paths-04d2`, `api/src/eez_studio/mod.rs`):**

- `resolve_path(base, user_path)` + `resolve_path_for(base, user_path, allow_picked)` — relative paths have `..` popped
  and must stay under the design root; `Prefix` / `RootDir` components (drive letter, UNC share, `C:file`) and
  components `PathBuf::push` would treat as a drive (`inside/C:secret`) are refused. An absolute path is accepted only
  under a folder picked in a native dialog (`PICKED_ROOTS`) **and** only for a caller on the host.
- `resolve_in_data_root(user_path, allow_picked)` wraps it against `data_root()` and logs the refusal.
- `bridge_caller_is_host(peer, headers)` — the peer must be this machine's address and `Host` / `Origin` local.
- Every file handler (`read-text-file`, `read-file`, `write-file`, `write-text-file`, `make-folder`, `file-exists`,
  `delete-file`, `list-files`, `list-files-detailed`, `file-size`, `delete-recursive`, `stat`, `is-directory`,
  `show-item-in-folder`, `vacuum-database`) takes `ConnectInfo` + `HeaderMap` and answers 403 (or the "not there" JSON
  for the boolean routes) when the path is refused.
- The three pickers record a picked root only for a host caller.

Relative and `/userData/...` paths from `src/t3-eez-bridge` resolve exactly as before — rejecting every absolute path
would have broken the native pickers whose absolute results the frontend feeds back in.
`api/tests/eez_bridge_guards.rs` was updated to the new signature and covers the picked-root path.

**"Not fixed here" — status on the branch:**

- `POST /api/eez-studio/exec` — **removed** (F1, §11.1) together with `exec_command` / `ExecRequest`; the only exec
  route left is the host-only Full Sim `lvgl-sim/exec`, which does not take a program name from the caller.
- `api/src/t3_develop/system_logs/routes.rs` (the log viewer) — fixed by F20 (§11.12): `date` must be `YYYY-MM/MMDD`,
  `file` a bare `*.txt` name, both directories real (no symlink or junction), the canonical day directory under the
  canonical log root, and the opened handle's identity re-checked before reading.
- the bridge routes still have no `Authorization` and still listen on all interfaces — the confinement and the
  host-only rule for absolute paths are the control; a login on `/api` is the real fix (F2/F12/F3/F4/F6/F10 family,
  §11.2).

**Tests:** `api/tests/eez_studio_path_traversal.rs` was not taken; the guard is `api/tests/eez_bridge_guards.rs` on the
branch.

Review record: `docs/t3000/security/security-branch-review.md` §11.20, §11.1, §11.12 and §6.
```

### #90 `catalog-proxy-ssrf-fix-62f3`

Comment posted on the PR, then closed without merging:

```markdown
Applied on `review/security-bot-branches` (F24, §11.19) — closing without merging. The checks were taken from this
branch, with one deliberate change: the system HTTP proxy stays enabled. The paired test branch #76 was taken as well.

**Finding (F24, SSRF through the catalog proxy):** `GET /api/eez-studio/proxy-fetch` and
`/api/eez-studio/proxy-fetch-binary` download any URL server-side (up to 32 MB) with no auth on `0.0.0.0:9103`, and the
allowlist blocked only literal private IPs — so a hostname resolving to `127.0.0.1` / `10.x` / `169.254.x`, a public URL
that redirects there, or an IPv4-mapped literal like `[::ffff:127.0.0.1]` got internal pages back.

**Applied on the branch (`catalog-proxy-ssrf-fix-62f3`, `api/src/eez_studio/mod.rs`):**

- `PublicOnlyResolver` (`reqwest::dns::Resolve`) — resolves the host, refuses when **any** answer is a blocked
  address, and hands back the checked addresses so reqwest connects to exactly those (no second lookup after the
  check).
- `proxy_url_allowed(url)` — scheme must be `http` / `https`; literal IPs are classified there, host names by the
  resolver.
- `proxy_get(url)` — redirects are followed manually (`Policy::none()`): each hop is checked with `proxy_url_allowed`
  and `proxy_check_resolved`, which resolves again with `tokio::net::lookup_host` and refuses when any answer is
  blocked; `PROXY_MAX_REDIRECTS = 10` hops, `Location` resolved relative to the current URL.
- `is_blocked_ipv4` / `is_blocked_ip`: loopback, private, link-local, CGNAT `100.64/10`, `198.18/15`, `240/4`,
  `0.0.0.0/8`, multicast, `fec0::/10`, and IPv4 embedded in IPv6 (mapped `::ffff:`, compatible `::`, NAT64
  `64:ff9b::`) classified by that IPv4 address.
- `T3_PROXY_ALLOW_PRIVATE` still disables all of it (LAN mirror / dev Gitea escape hatch).

**The one deliberate difference from this PR:** the client does **not** call `.no_proxy()` unconditionally. On a PC
that reaches the internet only through an HTTP proxy (this dev machine: `127.0.0.1:7892`), that would have broken
catalog / examples / extension downloads. Because a proxy resolves host names itself, the address check moved in front
of the request instead (`proxy_url_allowed` + `proxy_check_resolved` per hop), and `PublicOnlyResolver` stays installed
as the second gate for the direct (no-proxy) case. Downloads still work behind a system proxy and are still checked
on every hop.

**"Not fixed here" — status on the branch:**

- `/api/device-rest/:device_ip/*path` — fixed separately (F25, §11.21): bare IPv4 only, port fixed at 80,
  `x-device-port` gone, loopback / link-local / multicast refused, the target must be a row in `DEVICES`, no redirects
  (`Policy::none()`). Residual noted there: `DEVICES` is still writable through the anonymous generic table API, so the
  discovered-device requirement alone can be bypassed by adding a row.
- these routes are still unauthenticated — accepted (F12/F13 family, §11.2); a login on `/api` is the real fix.

**Tests:** `api/tests/catalog_proxy_ssrf.rs` and its dev-dependencies are on the branch, identical to PR #76 (487
lines).

Review record: `docs/t3000/security/security-branch-review.md` §11.19, §11.21 and §6.
```

### #91 `random-db-credential-key-d32d`

Comment posted on the PR, then closed without merging:

```markdown
Applied on `review/security-bot-branches` (F14, §11.16) — closing without merging. The fix was taken from this branch
(`db_backend_config.rs`, `db_backend_routes.rs`, the winapi features in `api/Cargo.toml`). The paired test branch #81
was taken as well.

**Finding (F14, hostname-derived database password key):** the shared central database password and connection URL
are stored AES-256-GCM encrypted in the local device database, with the key built by repeating the machine hostname to
32 bytes. `GET /api/database/server/status` returns that hostname without credentials, and the ciphertext could be read
through the unauthenticated SQL console or from a copied database file — so anyone could rebuild the key, decrypt the
password and sign in to the central database.

**Applied on the branch:**

- `credential_key()` — 32 random bytes from the OS RNG, cached in a `OnceLock`, created with `create_new` so two
  processes racing end up with the same key; if the key cannot be loaded, encryption fails instead of falling back to a
  weak key.
- Stored outside the runtime folder: Windows `%LOCALAPPDATA%\T3000\db_credential_key.dpapi`, wrapped with DPAPI
  (`CryptProtectData`, `CRYPTPROTECT_UI_FORBIDDEN`) so only the same user on the same machine can unwrap it; elsewhere
  `$XDG_CONFIG_HOME/T3000/db_credential_key.bin` (or `~/.config/...`) with mode `0600`.
- `decrypt_password` tries the new key first, then the legacy hostname key only to re-encrypt;
  `migrate_legacy_encrypted_secrets`, called from `load_full_config_for_type`, rewrites any row that still decrypts
  with the hostname key. A row that decrypts with neither is left untouched, as before.
- `save_config`, `load_active_config`, `load_all_configs` and `load_full_config_for_type` keep their signatures and
  results; the load calls now also rewrite legacy rows.

Operational consequence: the stored credential is bound to the user profile — a config DB copied to another machine or
another Windows account cannot decrypt its passwords there, and the operator re-types the password on the Database
Configuration page (`/t3000/database/config`). A revert restores the hostname key, but old code cannot read rows that
were already re-encrypted.

**"Not fixed here" — status on the branch:**

- Anything stored before this change was exposed to whoever had the hostname and the database, and old copies stay
  decryptable — still rotate the shared-database account password if it may have been exposed.
- `GET /api/database/server/status` is still unauthenticated (it no longer reveals the key).
  `POST /api/develop/database/query` is **host-only** on the branch since F9 (§11.14) and read-only since F7 (§11.8),
  so it can no longer be used from another PC to read the ciphertext. A login on `/api` is the real fix (F12/F13
  family).

**Tests:** `api/tests/hostname_derived_db_key.rs` and the dev-dependencies it needs (`aes-gcm`, `base64`, `hostname`)
are on the branch, identical to PR #81 (437 lines).

Review record: `docs/t3000/security/security-branch-review.md` §11.16, §11.8, §11.14 and §6.
```

### #92 `per-install-api-secret-47c3`

Comment posted on the PR, then closed without merging:

```markdown
Not applied — closing without merging. The branch is sound and stays on the record for a revisit, but F12 was skipped
as accepted risk (§11.2): the UI is opened from other PCs and phones on the LAN (`http://<pc>:9103`), and a
per-installation secret only helps if the token can be obtained locally — so `GET /api/auth/local-token` would have to
answer LAN callers too, and then anyone on the LAN can fetch it and the gate equals today's.

**Finding (F12, compile-time API secret in the webview service):** the protected routes (`/api/user`, `/api/login`,
`/api/logout`, `/api/files`, `/api/file`, the Modbus register mutations) check the `Authorization` header against
`API_SECRET_KEY` captured at compile time, or against the fixed fallback literal in `api/src/auth.rs` when it is unset;
the release workflows compile that secret into the DLL. With the service on `0.0.0.0:9103`, anyone who extracts the
value from a released binary (or reaches a build that used the fallback) can read and replace the stored user record
including its token, upload or delete files, and rewrite Modbus register definitions.

**What the branch does (kept for the record):** `require_auth` compared in constant time against a random 32-byte
secret generated on first run into `webview_api_secret.key` beside the webview DB (`create_new`, `0600` on Unix, fails
closed); nothing secret compiled in, no fallback; the bundled UI fetches it from `GET /api/auth/local-token`, which
answers only a loopback peer with a loopback `Host` and a loopback/absent `Origin`; the workflows stop passing
`API_SECRET_KEY` / `LOCAL_API_SECRET_KEY` into builds.

**Before it could be taken:** the bundled UI has to keep working from LAN browsers — either the token endpoint answers
them (no gain), or `LoginPage.vue`, `UserTopBar.vue` and `ModbusRegister/IndexPage.vue` stop needing it behind
`require_auth`. A user login is the real fix for F12 and the rest of the family.

**What is applied instead on `review/security-bot-branches`:** loopback (`local_operator`) gates on the local-tool
features — developer SQL console (F7, §11.8), log deletion (F9, §11.14), studio store SQL (F19, §11.7), developer file
browser (§11.33), Full Sim (§11.1); the stored-password echo is gone (F5, §11.3); the shared database password key is
random per user (F14, §11.16); the AI chat endpoint is pinned to the saved settings (§11.31).

**"Not fixed here" — status on the branch:**

- `src/vite-env.d.ts:6` still declares `VITE_LOCAL_API_SECRET_KEY` — unchanged, unused and harmless; the
  `LOCAL_API_SECRET_KEY` repository secret should still be rotated, since removing it from the build does not revoke
  it and it remains in already-published DLLs.
- the `allowed_login_url` half of this branch (`POST /api/login` opening only the `REMOTE_API_URL` origin) was **not**
  taken — `api/src/user/routes.rs` still passes the caller's `url` to `open::that`. Recorded in §11.2 as a follow-up
  worth doing on its own.

**Tests:** the paired test branch #83 `auth-bypass-tests-42ed` (`api/tests/auth_bypass.rs`) was not taken either; it
closes the same way.

Review record: `docs/t3000/security/security-branch-review.md` §11.2 and §6.
```

### #93 `device-proxy-discovered-only-17f0`

Comment posted on the PR, then closed without merging:

```markdown
Applied on `review/security-bot-branches` (F25, §11.21) — closing without merging. The fix was taken from this branch
(`api/src/eez_studio/mod.rs`, merged by hand because the file also carries F1/F19/F21/F24); its test
`api/tests/eez_studio/main.rs` came across with it. The paired test branch #87 was not taken.

**Finding (F25, SSRF through the device proxy):** `/api/device-rest/<ip>[:port]/<path>` forwarded the caller's method,
path, query and body to whatever host and port the caller named (in the URL or the `x-device-port` header) and returned
the status and body. With no authentication on `0.0.0.0:9103`, anyone who could reach the T3000 PC could send requests
to, and read responses from, any host and port the PC can reach — other controllers, gateways, internal admin pages and
loopback services on the PC itself.

**Applied on the branch:**

- `device_ip` must parse as a bare `Ipv4Addr` — host names, `<ip>:port` and the `x-device-port` header are no longer
  accepted.
- `device_ip_eligible(ip)` refuses loopback, link-local, unspecified, broadcast and multicast.
- `is_discovered_device(&state, ip)` requires the address to be a row in the `DEVICES` table — an undiscovered address
  answers 403.
- The target is `http://{ip}:80/` + path + original query (`DEVICE_REST_PORT` fixed at 80); the client does not follow
  redirects (`Policy::none()`), keeps `no_proxy` and the 120 s budget.
- Refusals: 400 "device proxy target must be a device IPv4 address", 403 "device proxy target is not a discovered
  device".

Behaviour: `device-rest-client.ts:290` already sends a bare device IP from the device list on port 80, so the frontend
is unchanged for devices in `DEVICES`. Pointing the proxy at a mock device on `localhost` or a non-80 port no longer
works — that is the point.

**Known residual (noted in §11.21):** `DEVICES` is still writable by an anonymous caller through the generic
device-table API (`get_valid_table_names()` includes `"DEVICES"`, F3/F4 auth skipped §11.2), so someone could add a
device row and then relay to that IP on port 80. Loopback / link-local / multicast, redirects and every other port stay
blocked regardless.

**"Not fixed here" — status on the branch:** `proxy-fetch` / `proxy-fetch-binary` are fixed separately in §11.19 —
`PublicOnlyResolver` refuses any non-public answer, each redirect hop is re-checked, IPv4-embedded IPv6 literals are
classified by that IPv4, and `T3_PROXY_ALLOW_PRIVATE` remains the operator escape hatch.

**Tests:** `api/tests/device_rest_ssrf.rs` (PR #87) was not taken; `api/tests/eez_studio/main.rs` from this branch is on
the branch and covers the new behaviour.

Review record: `docs/t3000/security/security-branch-review.md` §11.21, §11.19 and §6.
```

### #94 `require-auth-panel-secrets-reset-f31d`

Comment posted on the PR, then closed without merging:

```markdown
Partly applied on `review/security-bot-branches` (F5, §11.3) — closing without merging. The password-hiding half was
taken; the `Authorization` / admin-key guard was not. The paired test branch #73 was not taken.

**Finding (F5, open panel password and reset routes):** the `/api/t3_device` router is mounted without the
`require_auth` layer, so anyone on the LAN could read panel user names and passwords (`GET /users/{serial}`) and the
SMTP password (`GET /devices/{serial}/settings/email`, `/email-alarms`), overwrite them, and `POST
/devices/{serial}/reboot` / `/reset-defaults` — a factory reset wipes the controller's configuration. The generic
table routes (`/USERS`, `/EMAIL_ALARMS`, `/tables?table=`, `/export/:table`, …) exposed the same rows.

**What is applied (secret-hiding half, §11.3 — taken from this branch):**

- `api/src/entity/t3_device/email_alarms.rs` — `#[serde(skip_serializing)]` on `password`: the SMTP password is never
  serialized again, and an empty password on update means "keep the stored one".
- `api/src/t3_device/users_update_routes.rs` — `GET /users/:serial` returns `password: ""` plus `has_password: bool`;
  a blank password for a named user keeps the stored one (a blank name still clears the slot, so delete works).
- `api/src/t3_device/users_refresh_routes.rs` — `password` removed from the FFI refresh items, and the 500 error no
  longer echoes the whole C++ response body.
- `src/t3-react/features/settings/components/EmailSettingsTab.tsx` — placeholder "Leave blank to keep current" on the
  two password inputs (no longer pre-filled).
- the generic-table door to those two tables is closed after all: **F16 (§11.4)** validates every generic table against
  `get_valid_table_names()`, which contains neither `USERS` nor `EMAIL_ALARMS` — those paths answer 400.

**What is not taken — and why:** `secret_route_guard.rs` from this branch (`Authorization` on the dedicated users /
email routes, `x-t3-device-admin-key` for reboot / reset-defaults, 403 on any generic path naming the users or email
tables). Reasons on the record: the shared `secret` is not a real credential (§11.2 — it ships in the browser bundle
and CORS lets a web page send it); the UI sends no `Authorization` on those saves (`SettingsPage.tsx`,
`SettingsPageMobile.tsx`); and the admin-key requirement would refuse every reboot while `T3_DEVICE_ADMIN_KEY` is
unset. So the `PUT` writes and `reboot` / `reset-defaults` stay open to an anonymous caller — but no route returns a
stored password any more.

**"Not fixed here" — status on the branch:**

- `/api/mcp` (`api/src/mcp/dispatch.rs` `t3000_device_control`) can still reboot / factory-reset and its settings
  reader still lists the `EMAIL_ALARMS` `Password` column — F2 accepted risk (§11.2), unchanged.
- `api/src/auth.rs` still falls back to a compiled-in default when `API_SECRET_KEY` is unset — F12/F13 accepted risk
  (§11.2). Deployments must set it.
- the rest of `/api/t3_device` (point writes, device CRUD) is still unauthenticated — F3/F4 skipped (§11.2). A user
  login on `/api` is the real fix for F2/F12/F3/F4/F6/F10 alongside F5.

**This branch:** `api/tests/open_device_routes_auth.rs` stays unused — not taken onto
`review/security-bot-branches`.

Review record: `docs/t3000/security/security-branch-review.md` §11.3, §11.4 and §6.
```

### #95 `remove-studio-exec-endpoint-a0ec`

Comment posted on the PR, then closed without merging:

```markdown
Applied on `review/security-bot-branches` (F1, §11.1) — closing without merging. The removal was taken from this branch
as-is; the paired test branch #86 was not taken (the route no longer exists, so there is nothing left to test).

**Finding (F1, arbitrary command execution through the studio bridge):** `POST /api/eez-studio/exec` started whatever
program the JSON body named, with arguments and working directory from the same body — on the main listener
(`0.0.0.0:9103`, CORS any origin), with no authentication and no allowlist. Anyone who could reach the port — or any
web page open in a browser that could reach it — could run a program as the T3000 process.

**Applied on the branch:**

- `POST /api/eez-studio/exec`, `exec_command`, `ExecRequest` and `run_with_timeout` are removed from
  `api/src/eez_studio/mod.rs`; no `/api/eez-studio/exec` route remains anywhere in `api/src`.
- `src/t3-eez-bridge/stubs/child-process.ts` no longer calls the backend — every command reports "not available".
- An executable allowlist was rejected for the same reason as in this PR: `docker`, `make`, `cmake`, `gcc`, `emcc` run
  arbitrary code through their arguments or working directory.

**One follow-up added so the affected feature still works:** the LVGL **Full Sim** Docker build has its own narrow
route, `POST /api/eez-studio/lvgl-sim/exec` — Docker only, `args[0]` one of `compose | exec | cp | stop | ps |
--version`, `compose` subcommands and flags from fixed lists, `cwd` and the `docker cp` source must resolve inside the
T3000 data root, and the caller must be on the host (`sim_caller_is_local`: peer + local `Host` + local/absent
`Origin`). No program name is ever taken from the caller. `child-process.ts` forwards only `docker` there; the
"Execute Command" flow action and the yarn extension install are gone on purpose — the action was a second path to
the same RCE.

`api/src/server.rs` now serves `into_make_service_with_connect_info` so the peer address is available for that gate.

**"Not fixed here" — status on the branch:**

- the other `/api/eez-studio/*` routes have no `Authorization`, but every file handler now resolves its path against
  the design root and refuses anything outside it — `resolve_path` rejects drive/UNC prefixes and drive-like
  components, an absolute path is accepted only under a folder the host picked in a native dialog and only from the
  host, and the handlers answer 403 on refusal (F21, §11.20). The studio store runs read-only statements only and has
  `SQLITE_LIMIT_ATTACHED = 0` (F19, §11.7, §11.8).
- the server-wide any-origin CORS policy is unchanged — F12/F13 accepted risk (§11.2); a login on `/api` is the fix.

**This branch:** `api/tests/eez_studio_exec_authz.rs` stays unused — not taken onto `review/security-bot-branches`.

Review record: `docs/t3000/security/security-branch-review.md` §11.1 (F1), §11.20, §11.7 and §6.
```

### #96 `point-tag-sql-injection-tests-ff5c`

Comment posted on the PR, then closed without merging:

```markdown
Draft tests only — no product code. Closing without merging: the injection these tests target is already fixed on
`review/security-bot-branches` (F17, §11.5); the test file was not taken.

**Finding (F17, SQL injection through an unsanitized point type in tag lookup):** an unauthenticated caller could
supply a `point_type` (and, on the search tool, a tag filter) that was interpolated into the point-tag SELECT —
`AND point_type = '{pt}'` in `get_point_tags` and `IN ('a','b')` in `search_points` — so a crafted value could read
credential columns out of the device database. Both routes are reachable without auth:
`POST /api/haystack/point-tags/read` and the MCP `t3000_haystack_search_points` tool (with F2 skipped, `/api/mcp` is
open).

**Applied on the branch (`point-tag-sql-injection-fix-8003`, `api/src/haystack/tags_service.rs`, +27/−23):**

- new `placeholders(n)` helper → `?,?,…`;
- `get_point_tags` — `serial_numbers` (i32) bound into `IN (?,…)`, `point_type` bound as `AND point_type = ?`;
- `search_points` — SQL built incrementally, `device_serials`, `point_types` and `tag_filter` bound through
  `Vec<sea_orm::Value>`;
- both still run on `DatabaseBackend::Sqlite` against the same local `webview_t3_device.db`; the inputs are already
  typed (`&[i32]`, `Option<&str>`, `Vec<String>`), so results for valid input are identical, and a quote in a point
  type or tag name no longer breaks the query.

**"Not covered" — status on the branch:** the copies in `api/src/t3_device/haystack_tags_service.rs` and
`haystack_tags_routes.rs` are still not part of the built crate — `api/src/t3_device/mod.rs` declares neither module —
so they are dead code. Their `reseed_standard_tags` was parameterised anyway as a follow-up (§11.34, both copies).

**This branch:** `api/tests/point_tag_sql_injection.rs` stays unused — not taken onto `review/security-bot-branches`.
Its fix branch #105 `point-tag-sql-injection-fix-8003` closes the same way.

Review record: `docs/t3000/security/security-branch-review.md` §11.5 and §6.
```

### #97 `flow-log-clear-auth-tests-f725`

Comment posted on the PR, then closed without merging:

```markdown
Draft tests only — no product code. Closing without merging: the routes these tests attack are already gated on
`review/security-bot-branches` (F9, §11.14); the test file was not taken.

**Finding (F9, unauthenticated activity-log wipe):** `POST /api/flows/clear-all` answered 200 to any caller on
`0.0.0.0:9103` and deleted `T3_FLOW`, `T3_FLOW_STEP`, `T3_FLOW_PAYLOAD`, the local `T3_APP_LOG` rows and the payload
files they name; `POST /api/flows/purge` (with `older_than_days` 0) deleted completed flows and their payload files;
`POST /api/develop/logs/clear` deleted log files. None of the three checked who was calling.

**Applied on the branch (`local-only-activity-log-wipe-8c6e`, §11.14):** new `api/src/local_operator.rs` with
`require_local_operator`, used as a `route_layer` on its own router that is merged into the route table, so only these
routes are gated:

- `POST /api/flows/clear-all` and `POST /api/flows/purge` (`api/src/logging/flow_api.rs`, `operator_only` router);
- `POST /api/develop/logs/clear` and `POST /api/develop/database/query` (`api/src/t3_develop/mod.rs`).

The rule is "operator at the host": the peer must be this machine — loopback **or** one of the PC's own interface
addresses — `Host` must be `localhost`, the machine's own host name or one of those addresses (port optional), and
`Origin`, when present, must be the same authority (`null` and any other host are refused). A refused request answers
**403 before the handler runs**, so no row and no payload file is touched. `api/src/server.rs` already serves
`into_make_service_with_connect_info` (from F1), so no listener change was needed.

Reading stays as before: listing flows, reading payloads, the log viewer and the database viewer's list/tables remain
open to the LAN.

**Tests:** the guard's own HTTP-level tests came with F9 — `api/tests/local_operator_guard.rs` (network peer → 403,
loopback → 200, plus unit tests for authorities, origins and own-address handling). This PR's
`api/tests/flow_log_clear_auth.rs` was not taken.

Review record: `docs/t3000/security/security-branch-review.md` §11.14 and §6.
```

### #98 `fdd-sql-injection-tests-e47c`

Comment posted on the PR, then closed without merging:

```markdown
Draft tests only — no product code. Closing without merging: the injection these tests target is already fixed on
`review/security-bot-branches` (F18, §11.6); the test file was not taken.

**Finding (F18, SQL injection through interpolated fields in fault-detection rules):** the FDD rules HTTP handlers and
the MCP tools that share the same SQL builders concatenated the category filter and JSON fields (`required_roles`,
`params`) into the statement — as did the column clauses on create/update and the `LIMIT` — so a crafted category or
field value could read columns out of `USERS`, `WIFI_SETTINGS` or `EMAIL_ALARMS` in the same local database.

**Applied on the branch (`fdd-rules-sql-parameters-bd3e`, taken as-is from PR #111):**

- `api/src/fdd/rules.rs` — new `stmt()` helper, `INSERT_RULE_SQL` / `insert_rule_stmt()`, and `?` placeholders
  everywhere: `ensure_schema` seeds, `list_rules` category filter, `get_rule_any`, `create_rule`, `update_rule`
  (column clauses as fixed `col = ?` strings), `delete_rule` incl. findings, `import_rules`, `persist_finding`,
  `list_findings` incl. `LIMIT ?`.
- `api/src/fdd/series.rs` — `load_series` (trend history for `/api/fdd/analyze`) parent and detail queries
  parameterized (`serial`, `point_type`, `point_index`, `parent_id`, `start`).
- Same queries, same values, same ordering as before (string values, `enabled` 1/0, JSON columns serialized the same
  way, the limit bound as an integer) — results for valid input are unchanged.
- On top of this branch's version, F30 (§11.9) adds the 744 h clamp and newest-2880 `LIMIT` to `load_series` with the
  `samples_truncated` flag — both are on the branch together.

**This branch:** `api/tests/fdd_sql_injection.rs` stays unused — not taken onto `review/security-bot-branches`. Its fix
branch #111 `fdd-rules-sql-parameters-bd3e` closes the same way.

Review record: `docs/t3000/security/security-branch-review.md` §11.6, §11.9 and §6.
```

### #99 `report-send-authz-tests-0c07`

Comment posted on the PR, then closed without merging:

```markdown
Draft tests only — no product code. Closing without merging: the guard these tests require is already applied on
`review/security-bot-branches` (F11, §11.18); the test files were not taken.

**Finding (F11, unauthenticated support-report issue filing):** `POST /api/report/send` filed a GitHub issue with the
configured report token (`T3000_REPORT_GITHUB_TOKEN`) on the operator's behalf for any caller — the route is
unauthenticated, the server listens on `0.0.0.0:9103` and CORS is `Any`, so any LAN client or visited web page could
cause a `POST /repos/<configured-repo>/issues` carrying its own title, body and labels.

**Applied on the branch (`report-send-operator-key-a0b1`, `api/src/support/routes.rs`):**

- `is_report_operator(&HeaderMap)` — true only when `T3000_REPORT_SEND_KEY` is set **and** the request carries
  `Authorization: Bearer <key>` (constant-time compare); with no key configured nobody qualifies.
- `send_handler` now takes the `HeaderMap` and files the issue server-side only when **both** the token and the
  operator key are present; otherwise it logs a warning and returns the prefilled browser URL — the same fallback it
  already used when no token is configured.
- The two `send_handler` call sites in `api/tests/support_routes.rs` pass an empty `HeaderMap`.

Operational note: nothing in this repository sets `T3000_REPORT_GITHUB_TOKEN` (an operator/deployment variable) and
the C++ host / `reportApi.ts` send no `Authorization` header, so in practice the flag-off path (prefilled browser URL,
`ReportPage.tsx:470-480`) is what the UI already used; with the token set, the outcome changes from "filed
server-side" to "browser URL opens" — the intended trade-off.

**This branch:** `api/tests/report_send_authorization.rs` and `api/tests/run_report_send_authorization.sh` stay unused —
not taken onto `review/security-bot-branches`. Its fix branch #116 `report-send-operator-key-a0b1` closes the same way.

Review record: `docs/t3000/security/security-branch-review.md` §11.18 and §6.
```

### #100 `docs-page-traversal-tests-24a0`

Comment posted on the PR, then closed without merging:

```markdown
Draft tests only — no product code. Closing without merging: the confinement these tests require is already applied on
`review/security-bot-branches` (F22, §11.11); the test file was not taken.

**Finding (F22, path traversal through the page id in the documentation reader):** the docs reader joined the caller's
page id onto the docs folder without validating it, so a parent-directory id or an absolute id returned markdown from
outside the docs root — on `GET /api/docs/page` and the MCP documentation tools, both reachable without auth.

**Applied on the branch (`docs-page-traversal-fix-63ef`, `api/src/docs_index.rs`):**

- `relative_page_id(id)` — rejects empty, leading `/`, empty segments, `:` (drive / ADS) and control characters, and a
  trailing `.` or space (Windows trims those, so `.. ` would become `..`). `..` therefore never reaches the join.
- `resolve_inside(root, relative)` — canonical root, then canonical target, accepted only when it is a **file inside**
  that root, so a symlink cannot leave the docs folder either.
- `GET /api/docs/page`, the MCP `t3000_report_docs_page` tool and `t3000_doc_read` all go through them;
  `t3000_doc_read` no longer strips `..` by string replace (`..` inside a name is not a path segment anyway).

An invalid id answers **400**. A page that lives inside the docs root still reads exactly as before — and an installed
copy ships no `docs` folder, so a page not on disk now returns `{id, url, source: "github"}` with the GitHub link
instead of a 404 (§11.11).

**This branch:** `api/tests/docs_page_path_traversal.rs` stays unused — not taken onto `review/security-bot-branches`.
Its fix branch #113 `docs-page-traversal-fix-63ef` closes the same way.

Review record: `docs/t3000/security/security-branch-review.md` §11.11 and §6.
```

### #101 `fdd-unbounded-trend-load-tests-ee97`

Comment posted on the PR, then closed without merging:

```markdown
Draft tests only — no product code. Closing without merging: the bound these tests require is already applied on
`review/security-bot-branches` (F30, §11.9); the test file was not taken.

**Finding (F30, unbounded trend load in fault analysis):** `POST /api/fdd/analyze` and the MCP `t3000_fdd_analyze` tool
accept a caller-supplied history window and loaded every matching `TRENDLOG_DATA_DETAIL` row into one in-memory map —
neither route requires authentication, so a request could pull the whole stored history into memory (3,000 / 12,000
samples and growing).

**Applied on the branch (`bound-fdd-trend-history-load-f2a1`, `api/src/fdd/series.rs`):**

- `MAX_RANGE_HOURS = 744` (31 days) and `effective_range_hours()` — a larger window is clamped to that;
  `MAX_SAMPLES_PER_POINT = 2_880`.
- The detail query is a sub-select `… ORDER BY LoggingTime_Fmt DESC LIMIT ?` read back in ascending order with
  `[parent_id, start, MAX_SAMPLES_PER_POINT + 1]`, so the newest 2,880 samples per point are kept and the extra row
  sets `truncated`. The `(ParentId, LoggingTime_Fmt DESC)` index lets SQLite stop after the LIMIT rows.
- `analyze()` in `api/src/fdd/mod.rs` (and the MCP tool in `api/src/mcp/tools.rs`) returns `samples_truncated` and
  `max_samples_per_point`; `fddApi.ts` types them and `FddPage.tsx` shows an amber line when the history was cut.

A short history inside a normal window is still analyzed in full: the FDD page's 24/48/72/168/720 h ranges are all
≤ 744 and not clamped; only requests beyond 31 days, or a point with more than 2,880 samples in the window, are cut —
and the response and UI say so.

Landing note: this change was merged by hand onto the F18-parameterized `load_series` (§11.6) — the branch was cut
from main before F18 — so both are on the branch together.

**This branch:** `api/tests/fdd_unbounded_trend_load.rs` stays unused — not taken onto `review/security-bot-branches`.
Its fix branch #112 `bound-fdd-trend-history-load-f2a1` closes the same way.

Review record: `docs/t3000/security/security-branch-review.md` §11.9, §11.6 and §6.
```

### #102 `symbol-color-xss-tests-e0fc`

Comment posted on the PR, then closed without merging:

```markdown
Tests taken — merged into `review/security-bot-branches` together with the fix they belong to (F28, §11.24).
Closing this PR without merging: the file is already on the branch.

**What is on the branch:** `test/vitest/__tests__/symbol-color-xss.test.ts` — the same file as this PR (243 lines,
identical content) — taken with `hvac-symbol-color-xss-fix-3e68` (PR #106).

**Finding (F28, XSS through unsanitized symbol colors in HVAC graphics):** the designer revives an `SvgSymbol` from
the drawing (`SeedDocument` → `InitDataStore` → `plainToInstance`) and paints it with `CreateShape`; fill, stroke and
opacity values from that drawing were spliced into the SVG string before `DOMParser` parsed it — a quote in a colour
(`"#ff0000\" onload=\"…"`) added an event handler that ran when the drawing was displayed.

**Fix on the branch (both copies of `Basic/B.Symbol.ts`: `src/lib/t3-hvac` and `src/lib/vue/T3000/Hvac`):**

- `RebuildSymbol` parses the built-in template first, then `Symbol.ApplyPlaceholders(root, groups)` writes the values
  into already-parsed attributes with `setAttributeNS` — the colour is attribute data, never markup. `srcSymbolSvg`
  still comes from the fixed switch over built-in SVG strings (`ToolSvgData.GetSvgDataString`), so no drawing data
  reaches the template.
- `Symbol.SanitizeColor` accepts `#hex` (3–8), `rgb()/rgba()`, `hsl()/hsla()` with numeric arguments, `url(#id)` and a
  single keyword (`red`, `none`, `currentColor`, `transparent`); `Symbol.SanitizeNumber` requires a finite number.
  Invalid values fall back to the template default.
- `ReplacePlaceholder` uses `split().join()` instead of `new RegExp(placeholder)`.

Visible change: only values that are not a recognised colour syntax fall back to the symbol's default colour — an
ordinary colour or opacity fraction renders exactly as before.

Review record: `docs/t3000/security/security-branch-review.md` §11.24 and §6.
```

### #103 `fdd-route-auth-tests-e377`

Comment posted on the PR, then closed without merging:

```markdown
Draft tests only — no product code. Closing without merging: the request-level auth gate these tests require is the
F6 finding, skipped as accepted risk (§11.2), and the test file was not taken.

**Finding (F6, missing authorization on the fault-diagnostics routes):** `DELETE /api/fdd/faults`, `POST /api/fdd/rules`,
`PUT /api/fdd/rules/{rule_id}`, `POST /api/fdd/rules/{rule_id}/toggle`, `DELETE /api/fdd/rules/{rule_id}`,
`GET /api/fdd/rules`, `GET /api/fdd/faults` and `POST /api/fdd/analyze` all run without any credential — an anonymous
caller, or a web page on the host, could read the rule catalog and stored findings, insert/replace/toggle/delete rules
(including `ECON-6` and `SAT-HIGH`), clear fault history and persist new findings.

**Why it is not fixed:** the same reason as F2/F12/F3/F4 — the only gate available is the shared `secret` that ships
in the bundle, and CORS `allow_any_origin` + `allow_headers(Any)` lets any web page or LAN client pass it. It would
stop blind callers only, and the worst case for these routes is rule edits and a findings wipe, not controller
control. The fix branch `fdd-routes-require-auth-34cf` has **no PR** and stays unapplied; a real login on `/api` is
the fix for this and the whole family.

Recorded for when it is revisited: the branch's client half is wrong as written — `process.env.LOCAL_API_SECRET_KEY ?? ''`
sends an empty header when the variable is unset at build time while the server default is `"secret"`, so every FDD
call would 401 in a local build (`|| 'secret'`, as in `src/lib/shared/utils/api.js`, is what it should be).

**This branch:** `api/tests/fdd_route_auth.rs` stays unused — not taken onto `review/security-bot-branches`.

Review record: `docs/t3000/security/security-branch-review.md` §11.2 and §6.
```

### #104 `clipboard-paste-xss-tests-0277`

Comment posted on the PR, then closed without merging:

```markdown
Tests taken — merged into `review/security-bot-branches` together with the fix they belong to (F29, §11.25).
Closing this PR without merging: the files are already on the branch.

**What is on the branch:** `test/security/clipboard-html-paste.test.mjs` (322 lines) and
`test/security/clipboard-html-paste-harness.ts` (192 lines) — identical to this PR's versions — taken with
`clipboard-paste-xss-fix-612d` (PR #110). They were run: `node test/security/clipboard-html-paste.test.mjs` →
`ok chrome-react`, `ok chrome-vue`, `ok firefox-ua-react`, `ok firefox-ua-vue`, "pasted clipboard HTML did not run".

**Finding (F29, XSS through pasted HTML in the drawing clipboard):** `T3Clipboard.GetHTMLAsObject` built the pasted
fragment with `$("<html><body>…</body></html>")` — a detached `<div>.innerHTML` of the **live** document — so an
`<img src=x onerror=…>` in HTML copied from another application started loading and ran its handler, which could then
call the local controller the same way the page's own scripts do. Both shipped engines (`src/lib/t3-hvac` and
`src/lib/vue/T3000/Hvac`) were affected, through all three paste paths: `PasteChrome` (also used by Safari), `PasteFF`
and `PasteUsingAsynchClipboardAPIDoPaste`.

**Fix on the branch (`clipboard-paste-xss-fix-612d`, both copies of `Opt/Clipboard/T3Clipboard.ts`):**

- `GetHTMLAsObject(htmlString)` parses with
  `new DOMParser().parseFromString("<html><body>" + cleaned + "</body></html>", "text/html")` and returns
  `$(Array.from(inertDocument.body.childNodes))` — a document without a browsing context, so nothing in the pasted
  markup loads or fires.
- New `T3Clipboard.EscapeHTMLText(text)` (`& < > " '` → entities) applied to the text a Text shape puts into the
  clipboard HTML (`GetCutCopyHTML`), so copied text can no longer break out as markup.

`GetHTMLAsObject` has exactly two callers, both `T3Clipboard.Paste()` in the same files; nothing else in `src` calls it.

**"Not covered" — status on the branch:** `PasteIE` and `OnCBEvent` share the same `GetHTMLAsObject`, so they get the
same inert parse — no separate change was needed.

Review record: `docs/t3000/security/security-branch-review.md` §11.25 and §6.
```

### #105 `point-tag-sql-injection-fix-8003`

Comment posted on the PR, then closed without merging:

```markdown
Applied on `review/security-bot-branches` (F17, §11.5) — closing without merging. The fix was taken from this branch
as-is: `api/src/haystack/tags_service.rs`, +27/−23. The paired test branch #96 was not taken.

**Finding (F17, SQL injection through an unsanitized point type in tag lookup):** `get_point_tags` and
`search_points` pasted caller-supplied point types and tag names into SQLite queries inside single quotes,
unescaped, so a value that closes the quote can append a `UNION SELECT` over any table in the local device database.
`POST /api/haystack/point-tags/read` passes the JSON `pointType` straight through, and `search_points` receives raw
`point_types` / `tags` from the MCP tool `t3000_haystack_search_points`; neither route requires authentication, so
anyone who can reach `:9103` could read the `Password` columns of `USERS`, `WIFI_SETTINGS` and `EMAIL_ALARMS`.

**Applied on the branch:**

- new `placeholders(n)` helper → `?,?,…`;
- `get_point_tags` — `serial_numbers` (i32) bound into `IN (?,…)`, `point_type` bound as `AND point_type = ?`;
- `search_points` — SQL built incrementally, `device_serials`, `point_types` and `tag_filter` bound through
  `Vec<sea_orm::Value>`;
- only the placeholder count is formatted into the SQL. No allow-list of point types: `batch_update_point_tags` stores
  whatever type the caller writes, so an allow-list could hide existing rows — binding removes the injection whatever
  the value is. A value containing a quote now matches literally instead of erroring or injecting; exact equality and
  `IN` semantics for well-formed input are unchanged.

**"Not fixed here" — status on the branch:**

- the Haystack and MCP routes still require no authentication and the service still binds all interfaces — F2/F12
  accepted risk (§11.2); a login on `/api` is the fix.
- `api/src/t3_device/haystack_tags_service.rs` still interpolates (`point_type = '{}'` at `:294`), but
  `api/src/t3_device/mod.rs` declares neither that module nor `haystack_tags_routes`, so it is not compiled — dead
  code. Its `reseed_standard_tags` was parameterised as a follow-up (§11.34).
- `api/src/mcp/dispatch.rs` still formats the point type into brick-class queries, but only after mapping it to
  `INPUT` / `OUTPUT` / `VARIABLE` (`:442`), and anything else answers "Invalid point_type: … Use INPUT, OUTPUT or
  VARIABLE" (`:458`).

**Tests:** the paired test branch #96 (`api/tests/point_tag_sql_injection.rs`) stays unused — not taken onto
`review/security-bot-branches`.

Review record: `docs/t3000/security/security-branch-review.md` §11.5, §11.34 and §6.
```

### #106 `hvac-symbol-color-xss-fix-3e68`

Comment posted on the PR, then closed without merging:

```markdown
Applied on `review/security-bot-branches` (F28, §11.24) — closing without merging. The fix was taken from this branch
for both copies of `Basic/B.Symbol.ts` (`src/lib/t3-hvac` and `src/lib/vue/T3000/Hvac`). The paired test branch #102
was taken as well (9 cases, identical file on the branch).

**Finding (F28, XSS through unsanitized symbol colors in HVAC graphics):** `B.Symbol` pasted a drawing's fill colour,
stroke colour and opacities into the built-in SVG markup for symbols such as LEDs, boilers and pumps, then parsed that
string and inserted the nodes into the page. A colour containing a quote could close the attribute and add an SVG
`<image>` whose `onerror` handler runs — script in the webview origin, which is the T3000 service on `:9103`, so it
can call the local device API as the operator.

**Applied on the branch:**

- Only the built-in template is parsed as markup. `RebuildSymbol` parses it first and then
  `Symbol.ApplyPlaceholders(root, groups)` substitutes the placeholder values inside already-parsed attributes with
  `setAttributeNS` — so they can no longer create elements or attributes. `srcSymbolSvg` still comes from the fixed
  switch over built-in SVG strings (`ToolSvgData.GetSvgDataString`; unknown name → `""`), so no drawing data reaches
  the template.
- `Symbol.SanitizeColor` accepts `#hex` (3–8), `rgb()/rgba()`, `hsl()/hsla()` with numeric arguments, `url(#id)` and a
  single keyword (`red`, `none`, `currentColor`, `transparent`); `Symbol.SanitizeNumber` requires a finite number.
  Anything else falls back to the template default.
- `ReplacePlaceholder` uses `split().join()` instead of `new RegExp(placeholder)`.
- `SetFillColor` applies the colour to `solidFills` only when the sanitized value starts with `#`, as before.

Behaviour: a value that is not plain paint syntax (or a non-numeric opacity) renders with the symbol's default colour —
an ordinary colour or opacity fraction renders exactly as before. `SetFillColor` no longer throws on a non-string
colour, and `GetSvgSymbol()` still returns a string (serialized from the parsed tree).

Not verified at the time of the merge: rendering in the real WebView2 host, saved drawings that use colour formats
outside the accepted syntax, and the legacy Vue entry under the default Vitest config — the tests run under happy-dom.

**Tests:** `test/vitest/__tests__/symbol-color-xss.test.ts` and its 9 cases are on the branch, identical to PR #102.

Review record: `docs/t3000/security/security-branch-review.md` §11.24 and §6.
```

### #107 `upload-path-confinement-tests-2ca6`

Comment posted on the PR, then closed without merging:

```markdown
Draft tests only — no product code. Closing without merging: the confinement these tests require is already applied on
`review/security-bot-branches` (F23, §11.10); the test file was not taken.

**Finding (F23, file upload creates directories outside uploads):** `POST /api/file` joined the `path` query onto the
uploads root and called `create_dir_all` **before** the containment check, so a parent-directory query, a
percent-encoded one, an absolute path or a symlink inside the uploads root left folders outside `<SPA_DIR>/uploads`
behind even when the handler then answered 400.

**Applied on the branch (`upload-path-confinement-fix-aa71`, `api/src/file/routes.rs`, +63/−20):**

- `safe_sub_dir(raw)` — splits the query into plain folder names; rejects `..`, root / UNC / drive prefixes and drops
  `.`. Validation now runs **before** `uploads_root` or any `create_dir_all`.
- `create_sub_dirs(root, parts)` — walks one level at a time; reuses an entry only when it is a real directory
  (`symlink_metadata`, so a symlink, junction or file → 400 "Invalid upload path"); handles the `AlreadyExists` race.
- The collision loop uses `fs::symlink_metadata(...).is_ok()`, and the file is written with
  `OpenOptions::new().write(true).create_new(true)` — no overwrite, no link following.
- `file_path` (the URL stored in `files`) is rebuilt from the validated parts, so it is normalised.

Caller in the app — the Modbus Register page image upload only (`ModbusRegister/IndexPage.vue` →
`FileUploadS3.vue` → `POST /api/file?path=modbus-register/devices`). Same folder, URL, DB row and response as before;
invalid paths are rejected before anything is created.

**This branch:** `api/tests/upload_path_confinement.rs` stays unused — not taken onto `review/security-bot-branches`. Its
fix branch #114 `upload-path-confinement-fix-aa71` closes the same way.

Review record: `docs/t3000/security/security-branch-review.md` §11.10 and §6.
```

### #108 `local-only-activity-log-wipe-8c6e`

Comment posted on the PR, then closed without merging:

```markdown
Applied on `review/security-bot-branches` (F9, §11.14) — closing without merging. The `local_operator` guard was taken
from this branch with one deliberate change (the host's own LAN addresses count as "this machine"); its
`api/tests/local_operator_guard.rs` came across with it.

**Finding (F9, unauthenticated activity-log wipe):** `POST /api/flows/clear-all` deleted every flow, step and payload
row, the payload files and the local `T3_APP_LOG` — and the central SQL Server `T3_APP_LOG` when shared-database mode
is connected — with no caller check on `0.0.0.0:9103`. `POST /api/flows/purge`, `POST /api/develop/logs/clear` and
`POST /api/develop/database/query` (any SQL) did the same / could do the same.

**Applied on the branch (`local-only-activity-log-wipe-8c6e`):** new `api/src/local_operator.rs` with
`require_local_operator`, used as a `route_layer` on its own router merged into the route table, so only these four
routes are gated:

- `POST /api/flows/clear-all`, `POST /api/flows/purge` (`api/src/logging/flow_api.rs`, `operator_only` router);
- `POST /api/develop/logs/clear`, `POST /api/develop/database/query` (`api/src/t3_develop/mod.rs`).

A refused request answers **403 before the handler runs**, so no row and no payload file is touched.

**The one deliberate change from this PR:** the peer may be **this machine** — loopback or one of the PC's own
interface addresses — not loopback only. Opened through the PC's own LAN IP (`http://<pc-ip>:9103`), the host operator
would have been refused as "another PC" by a loopback-only rule; a real other PC still connects with its own address,
which is not ours. `Host` must be local (loopback / own host name / own address), and `Origin`, when present, must be
local — those are what stop DNS rebinding and a cross-site form post.

`api/src/server.rs` already serves `into_make_service_with_connect_info` (from F1), so the listener change was not
needed.

**"Not fixed here" — status on the branch:**

- the developer file browser (`GET /api/develop/files/list`, `/files/read`) is **host-only** since §11.33 — it reads
  the whole runtime tree, so it got the same guard.
- the device-write routes on `/api/t3_device` still have no caller check — that is F3/F4, skipped by decision
  (§11.2); a login on `/api` is the fix.

**Tests:** `api/tests/local_operator_guard.rs` is on the branch (HTTP-level: network peer → 403, loopback → 200, plus
unit tests for authorities, origins and own-address handling). The paired test branch #97 was not taken.

Review record: `docs/t3000/security/security-branch-review.md` §11.14, §11.33 and §6.
```

### #109 `ai-settings-disclosure-tests-9a65`

Comment posted on the PR, then closed without merging:

```markdown
Tests taken — merged into `review/security-bot-branches` together with the fix they belong to (F15, §11.17).
Closing this PR without merging: the file is already on the branch.

**What is on the branch:** `api/tests/ai_settings_disclosure.rs` — the same file as this PR (313 lines, identical
content) — taken with `hide-ai-provider-secrets-aa49` (PR #115).

**Finding (F15, credential disclosure through the AI settings routes):** `GET /api/ai/settings` returned the stored
settings object with `api_key` in plain text and `GET /api/ai/mcp-servers` returned every tool-server `api_key`;
`PUT /api/ai/settings` logged the whole body (`info!("[AI] Settings updated: {:?}")`), so the key also landed in the
log files the log page serves. All of these routes are unauthenticated, the server listens on `0.0.0.0:9103` and CORS
is `Any`.

**Fix on the branch (`hide-ai-provider-secrets-aa49`):**

- `redact_settings()` removes `api_key` and adds `api_key_set` on both the normal and the empty-settings responses;
  the MCP server list returns `{id, name, url, enabled, has_api_key}`; the log line prints only provider and model.
- A `PUT` without a key keeps the stored one only when provider and endpoint are unchanged; `ChatPanel` seeds its
  `apiKey` from the per-provider `localStorage` cache (matched on endpoint) instead of the server response.
- Added on top: `api/src/ai/session.rs::resolve_api_key` — a chat request that arrives without an `api_key` uses the
  **stored** key, but only when the request's provider and endpoint equal the stored ones, so a caller can never point
  the stored key at another server. The key still never leaves the server.

Behaviour: the key is no longer handed to a browser that has never seen it — the browser that saved it keeps working
from its own `localStorage`, a fresh browser shows an empty field but can still chat with the configured provider.
`ToolsDrawer` / `useMcpServers` never read `api_key` back from the list, so the MCP UI is unchanged.

**Residual (noted in §11.17):** `ai_settings.json` still stores the key in plain text, and `/api/ai/*` is still
unauthenticated — on the branch the settings-writing AI routes are host-only since §11.31 (`PUT /api/ai/settings`,
`POST /api/ai/mcp-servers`, …), and a login on `/api` is the fix for the rest (F12/F13 family, §11.2).

Review record: `docs/t3000/security/security-branch-review.md` §11.17, §11.31 and §6.
```

### #110 `clipboard-paste-xss-fix-612d`

Comment posted on the PR, then closed without merging:

```markdown
Applied on `review/security-bot-branches` (F29, §11.25) — closing without merging. The fix was taken from this branch
for both copies of `Opt/Clipboard/T3Clipboard.ts` (`src/lib/t3-hvac` and `src/lib/vue/T3000/Hvac`). The paired test
branch #104 was taken as well (4 cases, identical files on the branch; all pass).

**Finding (F29, XSS through pasted HTML in the drawing clipboard):** the HVAC drawing view registers a page-wide paste
listener; when it opens, the listener stores the clipboard's `text/html`, and `T3Clipboard.Paste` passes that HTML to
`GetHTMLAsObject`, which parsed it with the jQuery HTML constructor **in the live page**. An element event handler in
that HTML — e.g. `<img onerror>` — then ran in the webview origin and could call the local controller API the way the
page itself does. The React and the legacy Vue engines had the same code.

**Applied on the branch:**

- `GetHTMLAsObject(htmlString)` parses with
  `new DOMParser().parseFromString("<html><body>" + cleaned + "</body></html>", "text/html")` and returns
  `$(Array.from(inertDocument.body.childNodes))` — a document with no browsing context, so its scripts, event handlers
  and image loads never run. Before, `$("<html><body>…</body></html>")` built the fragment with a detached
  `<div>.innerHTML` of the live document.
- New `T3Clipboard.EscapeHTMLText(text)` (`& < > " '` → entities) applied to the text a Text shape puts into the
  clipboard HTML (`GetCutCopyHTML`), so the engine text clipboard — which can come from pasted plain text — can no
  longer break out as markup before the IE copy branches write it with `.html()`.

`GetHTMLAsObject` has exactly two callers, both `T3Clipboard.Paste()` in the same files; `Paste` only checks the
result for null and passes it to `GetHeaderFromHTML`, which ignores it and returns `""` — the paste flow is unchanged.

Behaviour: copied text containing `<`, `>`, `&` or quotes is now entity-encoded in the `text/html` clipboard format.
Not verified at the time of the merge: real Firefox / Safari / IE (Chromium with a Firefox user agent was used), the
IE-only copy branch, and the embedded T3000 host webview.

**Tests:** `test/security/clipboard-html-paste.test.mjs` (322 lines) and `clipboard-html-paste-harness.ts` (192 lines)
are on the branch, identical to PR #104.

Review record: `docs/t3000/security/security-branch-review.md` §11.25 and §6.
```

### #111 `fdd-rules-sql-parameters-bd3e`

Comment posted on the PR, then closed without merging:

```markdown
Applied on `review/security-bot-branches` (F18, §11.6) — closing without merging. The fix was taken from this branch
as-is: `api/src/fdd/rules.rs` + `api/src/fdd/series.rs`. The paired test branch #98 was not taken.

**Finding (F18, SQL injection through interpolated fields in fault-detection rules):** `api/src/fdd/rules.rs` built
statements by pasting request text into SQL — the `category` filter on `GET /api/fdd/rules` unescaped, and rule
create/update/import put the `required_roles` and `params` JSON inside quoted literals without escaping. These routes
and the MCP tools sharing the code are unauthenticated on `:9103`, so a caller could read other tables in the same
database, including the `Password` columns of `USERS`, `WIFI_SETTINGS` and `EMAIL_ALARMS`, and run extra statements
that change those rows.

**Applied on the branch:**

- Every `FDD_RULES` and `FDD_FINDINGS` statement now passes values as bound parameters through
  `Statement::from_sql_and_values` — the category filter, all rule text and JSON columns, rule ids, the findings
  filters and `LIMIT`. Only constant DDL is still sent as a plain string. New `stmt()` helper, `INSERT_RULE_SQL` /
  `insert_rule_stmt()`, and fixed `col = ?` clauses for create/update.
- `api/src/fdd/series.rs` — the trendlog lookups that interpolated a stored `point_type` string are bound too
  (`serial`, `point_type`, `point_index`, `parent_id`, `start`).
- Parameters instead of the existing `replace('\'', "''")` escaping, for the reason given in the PR: escaping has to
  be remembered for every field and the JSON fields were the ones missed. Stored values and query results are the same
  for normal input; handler signatures are unchanged.

On top of this branch's version, F30 (§11.9) adds the 744 h clamp and newest-2880 `LIMIT` to `load_series` with the
`samples_truncated` flag — both are on the branch together.

**"Not fixed here" — status on the branch:**

- the FDD routes still have no authentication, and the server still binds all interfaces with permissive CORS —
  F6/F12 accepted risk (§11.2); a login on `/api` is the fix.
- `api/src/mcp/dispatch.rs` still builds SQL with `format!` (`t3000_settings_read` / `t3000_settings_write`, around
  `:3504` and `:3601–3645`), outside the FDD code and not reviewed here. What guards it today: the table and column list
  come from a fixed category → `(table, columns)` match, `serial` is an `i32` parsed from JSON, field names must be in
  the category's allowlist, and string values are quote-escaped (`s.replace('\'', "''")`). One consequence worth noting
  separately: the `email` category's column list includes `Password`, so the MCP settings reader still returns the SMTP
  password (F5 guard half skipped, §11.3; F2 accepted risk, §11.2).

**Tests:** the paired test branch #98 (`api/tests/fdd_sql_injection.rs`) stays unused — not taken onto
`review/security-bot-branches`.

Review record: `docs/t3000/security/security-branch-review.md` §11.6, §11.9 and §6.
```

### #112 `bound-fdd-trend-history-load-f2a1`

Comment posted on the PR, then closed without merging:

```markdown
Applied on `review/security-bot-branches` (F30, §11.9) — closing without merging. The fix was merged by hand onto the
F18-parameterized `load_series` (the branch was cut from main before F18). The paired test branch #101 was not taken.

**Finding (F30, unbounded trend load in fault analysis):** `POST /api/fdd/analyze` and the MCP tool `t3000_fdd_analyze`
took a caller-supplied `rangeHours` and loaded every `TRENDLOG_DATA_DETAIL` row after the window start into an
in-memory map, with no row limit — on an unauthenticated route with the listener on all interfaces. Repeating it across
devices grows memory in the 32-bit T3000 host process until the building webview stops responding; even inside the
default 24-hour window a dense series was loaded in full.

**Applied on the branch (`bound-fdd-trend-history-load-f2a1`, `api/src/fdd/series.rs`):**

- `MAX_RANGE_HOURS = 744` (31 days) and `effective_range_hours()` — a larger `rangeHours` is treated as 744 and the
  echoed `range_hours` reflects that.
- `MAX_SAMPLES_PER_POINT = 2_880` — the detail query is a sub-select `… ORDER BY LoggingTime_Fmt DESC LIMIT ?` read
  back in ascending order with `[parent_id, start, MAX_SAMPLES_PER_POINT + 1]`, so the newest 2,880 samples per mapped
  point are kept and the extra row sets `truncated`. A role map holds at most one point per role, so one request's
  working set is bounded.
- `analyze()` in `api/src/fdd/mod.rs` and the MCP tool in `api/src/mcp/tools.rs` return `samples_truncated` and
  `max_samples_per_point`; `fddApi.ts` types them and `FddPage.tsx` shows an amber line when history was cut.

A range cap alone was not enough — dense history inside a short window still loaded in full — which is why the row
limit is there too. Callers checked: `run_analyze` (`api/src/fdd/routes.rs`) and the MCP dispatch are the only callers
of `fdd::analyze`. The FDD page's 24/48/72/168/720 h ranges are all ≤ 744 and are not clamped.

Not verified at the time of the merge: real device sampling rates (whether 2,880 per point is enough for long windows),
the frontend's handling of the new fields, and a Windows build.

**"Not fixed here" — status on the branch:** `TrendlogDataService::execute_history_query`
(`api/src/t3_device/trendlog_data_service.rs`) still uses a caller-supplied `request.limit` verbatim in
`LIMIT {}` (`:333–334`) with only a 50,000 default when it is absent (`:332`) — no upper bound. Unchanged, still open.

**Tests:** `api/tests/fdd_unbounded_trend_load.rs` (PR #101) was not taken; the bound is on the branch without it.

Review record: `docs/t3000/security/security-branch-review.md` §11.9, §11.6 and §6.
```

### #113 `docs-page-traversal-fix-63ef`

Comment posted on the PR, then closed without merging:

```markdown
Applied on `review/security-bot-branches` (F22, §11.11) — closing without merging. The validation is taken from this
branch unchanged, and extended for an installed copy that ships no `docs` folder. The paired test branch #100 was not
taken.

**Finding (F22, path traversal through the page id in the documentation reader):** `docs_index::page` joined the
caller's page `id` onto the docs root, added `.md` and read that file without checking the result — `../` segments or
an absolute path (which replaces the root in `Path::join`) returned any `.md` file the service account could read.
`GET /api/docs/page` and the MCP tool `t3000_report_docs_page` both passed the id straight through; the routes are
merged without `require_auth` on a listener bound to `0.0.0.0`.

**Applied on the branch (`docs-page-traversal-fix-63ef`, `api/src/docs_index.rs`):**

- `relative_page_id(id)` — rejects empty, leading `/`, empty segments, `:` (drive / ADS) and control characters, and a
  trailing `.` or space (Windows trims those, so `.. ` would become `..`). `..` therefore never reaches the join.
- `resolve_inside(root, relative)` — canonical root, then canonical target, accepted only when it is a file **inside**
  that root. Both the in-memory index hit and the fallback for pages added after startup go through it, which also
  catches a symlink inside the docs tree pointing outside — the gap found while retrying the technique.
- `GET /api/docs/page`, the MCP `t3000_report_docs_page` tool and `t3000_doc_read` all use them; `t3000_doc_read` no
  longer strips `..` with a string replace (which also closes drive-letter paths on Windows) — a path that used to be
  rewritten is now refused.

An invalid id answers **400** on the HTTP route. Ids made of normal segments (the UI and `search` return them, e.g.
`t3000/page`) resolve as before.

**Extension added on top:** an installed copy ships **no** `docs` folder — the web app reads its markdown from GitHub
(`useMarkdownContent.ts` fetches `/docs/<page>.md`, then falls back to `githubRawUrl`) — so on a user machine the old
code answered 404 for every page. Now `docs_index::github_url(id)` (validated through `relative_page_id` first) gives
`https://github.com/temcocontrols/T3000Webview/blob/main/docs/<id>.md`, a page not on disk returns
`{id, url, source: "github"}` on the HTTP route and the link plus a note to the MCP tools, and
`DOCS_CONFIG.githubRawUrl` points at `main` instead of the stale `feature/lvgl-svg-renderer` branch.
`api/tests/support_routes.rs` was updated for the new shape.

Not verified at the time of the merge: Windows path behaviour (drive letters, `\\?\` canonical paths) and external
callers of the MCP tools — the crate only builds on Windows and the test run used local shims.

**Tests:** `api/tests/docs_page_path_traversal.rs` (PR #100) was not taken.

Review record: `docs/t3000/security/security-branch-review.md` §11.11 and §6.
```

### #114 `upload-path-confinement-fix-aa71`

Comment posted on the PR, then closed without merging:

```markdown
Applied on `review/security-bot-branches` (F23, §11.10) — closing without merging. The fix was taken from this branch
as-is: `api/src/file/routes.rs`, +63/−20. The paired test branch #107 was not taken.

**Finding (F23, path traversal through early directory creation in file upload):** `POST /api/file` joined the `path`
query onto `<SPA_DIR>/uploads` and ran `create_dir_all` on the result, and only then canonicalised and checked that it
stayed inside the root. `../x`, a percent-encoded `..` or an absolute path got a 400 response — but the folder it
named had already been created, anywhere the T3000 webview process can write.

**Applied on the branch:**

- `safe_sub_dir(raw)` validates the query **before anything touches the disk** — splits it into plain folder names,
  rejects `..` and root / UNC / drive prefixes, drops `.`.
- `create_sub_dirs(root, parts)` creates folders one level at a time under the canonical uploads root and reuses an
  existing entry only when `symlink_metadata` reports a real directory, so a symlink or junction inside uploads is
  never followed; the `AlreadyExists` race is handled.
- The stored file is opened with `OpenOptions::new().write(true).create_new(true)` — an existing link at the final name
  is never written through; the collision loop uses `fs::symlink_metadata(...).is_ok()`.
- `file_path` (the URL stored in `files`) is rebuilt from the cleaned segments, so `a/./b/` is stored as
  `/uploads/a/b/`.
- The canonicalise-and-compare step after creation was dropped on purpose: any check that runs after `create_dir_all`
  still leaves the folders behind.

A `path` containing `..` anywhere, or an absolute path, now gets 400 even if it would have resolved back inside
uploads. Caller in the repo: `src/t3-vue/components/Hvac/FileUploadS3.vue` (default `files`) is unaffected;
`ModbusRegister/IndexPage.vue` posts without `path`.

Not verified at the time of the merge: real Windows/NTFS junction and symlink semantics (the tests ran cross-compiled
for `x86_64-pc-windows-gnu` under Wine) and external API clients.

**"Not fixed here" — status on the branch:** `api/src/eez_studio/mod.rs` `make_folder` / `write_text_file` /
`write_atomic` — since F21 (§11.20) each of those handlers resolves its path with `resolve_in_data_root` first (rejects
`Prefix` / `RootDir` components — drive letters, UNC shares, `C:file` — and `..` escapes; an absolute path is accepted
only under a folder the host picked in a native dialog, and only from the host) and answers 403 on refusal. What is
left as written: `create_dir_all` (`write_atomic` `:417`, `make_folder` `:523`) does not re-check components with
`symlink_metadata`, so a symlink already inside the allowed root would be followed — same class as the upload fix,
noted for a follow-up.

**Tests:** `api/tests/upload_path_confinement.rs` (PR #107) was not taken.

Review record: `docs/t3000/security/security-branch-review.md` §11.10, §11.20 and §6.
```

### #115 `hide-ai-provider-secrets-aa49`

Comment posted on the PR, then closed without merging:

```markdown
Applied on `review/security-bot-branches` (F15, §11.17) — closing without merging. The fix was taken from this branch
(`api/src/ai/routes.rs`, `src/t3-react/features/ai-chat/components/ChatPanel.tsx`) plus one addition; the paired test
branch #109 was taken as well (3 tests, identical file on the branch).

**Finding (F15, credential disclosure through the AI settings routes):** the AI assistant saves the operator's
language-model API key in `settings.json` and each MCP server's bearer token in `mcp-servers.json`;
`GET /api/ai/settings` returned the stored `api_key` and `GET /api/ai/mcp-servers` returned each server's `api_key` —
neither route checks authentication, the AI routes are merged without `require_auth` and the server binds `0.0.0.0`.
`PUT /api/ai/settings` also wrote the whole settings body, key included, to the service log.

**Applied on the branch:**

- `redact_settings()` drops `api_key` and adds `api_key_set` on both the normal and the empty-settings responses; the
  MCP server list returns `{id, name, url, enabled, has_api_key}`; the `PUT` log line prints only provider and model.
- A save that arrives without a key keeps the stored key **only if provider and endpoint are unchanged** — otherwise a
  caller could point the stored key at an endpoint they control.
- `ChatPanel` keeps the key this browser already saved for the same provider and endpoint (its per-provider
  `localStorage` cache) instead of taking it from the server response; `aiDraft.ts` never sent it and
  `useMcpServers` never read it from the list.

**Added on top:** `api/src/ai/session.rs::resolve_api_key` — a chat request that arrives without an `api_key` (a
browser that has never seen the key) uses the **stored** key, but only when the request's provider and endpoint equal
the stored ones. The key still never leaves the server; it is only used for the provider call. So a fresh browser can
chat with the configured provider without re-typing the key, while the settings drawer still asks for it once before
saving.

**"Not fixed here" — status on the branch:**

- the settings-writing AI routes are **host-only** since §11.31 (`PUT /api/ai/settings`, `POST /api/ai/mcp-servers`,
  `POST /api/ai/mcp-servers/test`, `PATCH /api/ai/mcp-servers/{id}/activate`, `POST /api/ai/activate-mcp-server` behind
  `require_local_operator`), and the chat endpoint is pinned to the saved settings so a caller cannot point it
  elsewhere; chat itself is still unauthenticated — F2/F12 accepted risk (§11.2), a login on `/api` is the fix.
- keys are still stored in plaintext JSON under the webview data directory (noted in §11.17), not in an OS secret
  store.
- keys already written to existing API logs remain there and should be rotated.

**Tests:** `api/tests/ai_settings_disclosure.rs` and its 3 tests are on the branch, identical to PR #109.

Review record: `docs/t3000/security/security-branch-review.md` §11.17, §11.31 and §6.
```

### #116 `report-send-operator-key-a0b1`

Comment posted on the PR, then closed without merging:

```markdown
Applied on `review/security-bot-branches` (F11, §11.18) — closing without merging. Applied by hand: F22 had already
edited `api/src/support/routes.rs` and `api/tests/support_routes.rs`, so only the `send_handler` hunks were merged. The
paired test branch #99 was not taken.

**Finding (F11, unauthenticated support-report issue filing):** with `T3000_REPORT_GITHUB_TOKEN` set,
`POST /api/report/send` filed a GitHub issue with that token, taking the title, body and labels from the request and
doing no authentication check — on `0.0.0.0:9103` with CORS open to any origin. Anyone who could reach the port could
publish any content they chose, as the operator's GitHub identity, in the repository named by
`T3000_REPORT_GITHUB_REPO`.

**Applied on the branch:**

- `is_report_operator(&HeaderMap)` — true only when `T3000_REPORT_SEND_KEY` is set **and** the request carries
  `Authorization: Bearer <key>` (constant-time compare); with no key configured nobody qualifies.
- `send_handler` now takes the `HeaderMap`. It files the issue server-side only when **both** the token and the operator
  key are present; otherwise it logs a warning and returns the prefilled `github.com/.../issues/new` URL — the same
  fallback it already used when no token is configured, and the token is never used on that path.
- The direct `send_handler` calls in `api/tests/support_routes.rs` pass an empty `HeaderMap`.
- The existing `require_auth` middleware was not reused, for the reason in the PR: it checks a compile-time key with a
  fixed default value.

Operational note: nothing in this repository sets `T3000_REPORT_GITHUB_TOKEN` (an operator/deployment variable) and
the only in-repo caller, `reportApi.send` in `src/t3-react/features/report/services/reportApi.ts`, sends no
`Authorization` header — so in practice the flag-off path (prefilled browser URL, `ReportPage.tsx:470-480`) is what the
UI already used; with the token set, the outcome changes from "filed server-side" to "browser URL opens".

Not verified at the time of the merge: whether the C++ host or any deployment can supply `T3000_REPORT_SEND_KEY` — CI
runs the API tests on Windows only and the Linux build needed local uncommitted stubs.

**"Not fixed here" — status on the branch:** as stated — a deployment that relies on server-side filing must set
`T3000_REPORT_SEND_KEY` and give it to whatever calls the route; the web UI does not send it today.

**Tests:** `api/tests/report_send_authorization.rs` + `.sh` (PR #99) were not taken; `api/tests/support_routes.rs` was
updated for the new `send_handler` signature.

Review record: `docs/t3000/security/security-branch-review.md` §11.18 and §6.
```

### #117 `config-route-auth-tests-6704`

Comment posted on the PR, then closed without merging:

```markdown
Draft tests only — no product code. Closing without merging: the request-level gate these tests require is the F10
finding, skipped as accepted risk (§11.2), and the test file was not taken.

**Finding (F10, unauthenticated application configuration access):** the `/api/config/*` routes read, replace, import,
export and delete stored settings — operator graphics, the sampling interval, rediscover interval, history — and the
router `create_t3_app` builds applies none of the authentication middleware used by the file and user routes. A
caller with no server secret gets the stored rows and can change them.

**Why it is not fixed:** the available gate is the shared `LOCAL_API_SECRET_KEY` — it ships in the bundle and CORS
lets the header through, so it only stops blind callers while breaking every other client that does not send it.
F10's fix branch `require-auth-config-routes-ace6` has **no PR** and stays unapplied; a real login on `/api` is the fix
for the whole F2/F12/F3/F4/F6/F10 family.

**What reduces the real exposure instead:** F14 `random-db-credential-key-d32d` (§11.16) replaces the
hostname-derived AES key with a random 32-byte per-user key (DPAPI-wrapped on Windows, `0600` elsewhere) and
re-encrypts legacy rows — so the shared-database password stored through these routes is no longer recoverable from the
hostname. Also on the branch: F16's table allowlist closes the generic-table path to `USERS` / `EMAIL_ALARMS`
(§11.4), and the loopback gates cover the local-tool routes (developer SQL console §11.8, log deletion §11.14, studio
store SQL §11.7, developer file browser §11.33, Full Sim §11.1).

**This branch:** `api/tests/config_authorization.rs` (and its `api/Cargo.toml` entry) stays unused — not taken onto
`review/security-bot-branches`.

Review record: `docs/t3000/security/security-branch-review.md` §11.2 and §6.
```

### #118 `flow-payload-path-tests-d4b1`

Comment posted on the PR, then closed without merging:

```markdown
Draft tests only — no product code. Closing without merging: the containment these tests require is already applied on
`review/security-bot-branches` (§11.13); the test file was not taken.

**Finding (arbitrary file read/delete through unchecked payload paths in the activity log):** a caller could store a
filesystem path on an activity-log step (`payload_ref`) or payload row (`file_path`), then
`GET /api/flows/{flow_id}/payload/{seq}` returned that file — and `POST /api/flows/clear-all` /
`POST /api/flows/purge` deleted every stored path.

**Applied on the branch (`flow-payload-path-containment-5ddf`, PR #131, §11.13 — taken as-is, `api/src/logging/flow_api.rs`):**

- `resolve_payload_path(stored)` — canonicalises the flow log root (`get_t3000_log_path()`) and the stored path (so
  `..` and symlinks resolve), requires the result to be strictly inside the root and a regular file.
- `same_file(a, b)` — unix `dev` + `ino`; Windows length + created + modified.
- `read_payload_file(stored)` — opens the resolved path, compares the opened handle's identity with the checked
  metadata (a swap between check and open is rejected), then reads through the handle; `get_payload` uses it.
- `remove_payload_file(stored)` — the same checks before `remove_file`, so `clear-all` / `purge` skip a path that is
  not a regular file inside the log directory instead of deleting it.

The check is on the canonical result, not on the string: `..` text that resolves inside the log directory still works,
and a symlink inside the directory is refused because its canonical target leaves the root.

Two related points are closed on the branch as well: the generic device-table API (the write path named in the
finding) no longer reaches those rows — `get_valid_table_names()` contains no `T3_FLOW*` table, so any such request is
400 (F16, §11.4) — and `POST /api/flows/clear-all` / `/api/flows/purge` are host-only since F9 (§11.14).

**This branch:** `api/tests/flow_payload_path_security.rs` stays unused — not taken onto `review/security-bot-branches`.
Its fix branch #131 `flow-payload-path-containment-5ddf` closes the same way.

Review record: `docs/t3000/security/security-branch-review.md` §11.13, §11.4, §11.14 and §6.
```

### #119 `font-extract-bounds-tests-69f9`

Comment posted on the PR, then closed without merging:

```markdown
Tests taken — merged into `review/security-bot-branches` together with the fix they belong to (§11.29), and extended.
Closing this PR without merging: the file is already on the branch.

**What is on the branch:** `api/tests/font_extract_bounds.rs` — this PR's 351 lines unchanged, plus the two tests added
with the §11.35 size/bpp follow-up (`unsupported_size_and_bpp_are_refused`,
`large_font_size_shrinks_the_codepoint_budget`) — taken with `bound-font-extract-codepoints-0601` (PR #128).

**Finding (DoS through unbounded code-point ranges in font extraction):** `POST /api/eez-studio/extract-font` is
mounted without authentication; the handler walked every code point in each caller-supplied range (and every character
of `symbols`) into a vector before rasterising it, so a span of tens of millions of code points was fully allocated.

**Fix on the branch (`api/src/eez_studio/mod.rs`):**

- `extract_font` no longer materialises the ranges before checking them: `MAX_EXTRACT_CODEPOINTS = 32_768`,
  `MAX_UNICODE_CODEPOINT = 0x10FFFF`; `range_bound()` rejects any bound that is not an integer in `0..=U+10FFFF`
  (400) — so a JSON integer above `u32::MAX` cannot truncate into a wide span — and `collect_requested_codepoints()`
  charges every range span (`to - from + 1`) and every `symbols` char against one shared budget **before** pushing,
  summed over all ranges, symbols and font entries, pre-dedup; over budget answers `413 Payload Too Large`, an inverted
  range `400`.
- Nothing changes for requests inside the budget: a 26-point ASCII span still extracts 26 glyphs.
- §11.35 follow-up on the same handler: `args.size` must be `1..=512` px (else 400, absent → 16) and `args.bpp` must
  be `1 | 2 | 4 | 8` (else 400, absent → 4); the code-point budget scales with the font size
  (`MAX_EXTRACT_PIXELS = 32768 × 32²`, `extract_budget(size)` → 8192 at 64 px, 512 at 256 px, 128 at 512 px). That
  closes the residual the §11.29 note left open (a multi-gigabyte bitmap from one absurd `size`, and a `bpp > 8`
  underflow).

**Tests run on the branch:** `cargo test --manifest-path api/Cargo.toml --test font_extract_bounds` → 5/5 pass (a
26-point ASCII span still extracts 26 glyphs; spans of 20 M code points, a later chunk/range, a `2^32` truncated end
and a 20 M `symbols` string are refused without expanding: RSS growth under 48 MiB, reply under 5 s); with the §11.35
tests the file is 7/7.

**Residual:** the route itself is still unauthenticated — F2/F12 accepted risk (§11.2).

Review record: `docs/t3000/security/security-branch-review.md` §11.29, §11.35 and §6.
```

### #120 `logging-switch-auth-tests-02bb`

Comment posted on the PR, then closed without merging:

```markdown
Draft tests only — no product code. Closing without merging: these tests require a request-level gate on the activity-log switch routes, and the branch that adds it (`protect-logging-switch-aef6`) was **not applied** — skipped as accepted risk (§11.2). The test file was not taken onto `review/security-bot-branches`.

**Finding:** an unauthenticated caller can turn the global activity log off (`PUT /api/logs/enabled`), replace category policy (`PUT /api/logs/settings`, `POST /api/logs/profile/apply`, `POST /api/logs/profile/disable`) or write the same `log.*` keys through the generic config API (`POST /api/config`, `POST /api/config/bulk`, `DELETE /api/config/log.global.enabled`, `DELETE /api/config/bulk`, `POST /api/config/import`, `POST /api/config/migrate-localstorage`). After that, non-error activity rows and new flow rows are no longer stored — the audit trail can be switched off remotely.

**Why not fixed:** same shared-secret argument as F2 / F12 / F3 / F4 / F6 / F10 (§11.2). The only gate available is `auth.rs::require_auth`, whose key is the compiled `LOCAL_API_SECRET_KEY` with a public default, and the gate branch's own `configured_secret()` even falls back to `option_env!` — i.e. to that same compiled credential. The key ships in the bundle and CORS lets the header through, so it stops only blind callers, while breaking clients that send no header (the UI sends none). The log routes live in `api/src/logging/sync_health.rs` and `/api/config/*` in `api/src/server_db/config_api.rs`; neither is behind `require_auth`.

**Note for a revisit:** the non-auth half of the skipped branch — the generic config writer refusing `log.*` keys — is worth taking later if any client still writes log policy through the generic API.

**What is on the branch instead:** loopback (`local_operator`) gates on the local-tool routes — SQL console (§11.8), log deletion (§11.14), studio store SQL (§11.7), developer file browser (§11.33), Full Sim (§11.1) — plus the F14 per-user random DB credential key (§11.16) and the F16 table allowlist (§11.4).

**This branch:** `api/tests/logging_switch_auth.rs` stays unused — not taken onto `review/security-bot-branches`.

Review record: `docs/t3000/security/security-branch-review.md` §11.2 and §6.
```

### #121 `dashboard-archive-expansion-tests-8271`

Comment posted on the PR, then closed without merging:

```markdown
Tests and fix are both already on `review/security-bot-branches`. Closing without merging because the tests landed together with the fix branch (`dashboard-archive-limits-3b58`, PR #124) rather than on their own.

**Finding:** a few-kilobyte `.eez-dashboard` archive can declare/produce an 8 MiB (or far larger) unpacked body, so opening it exhausts the designer tab — denial of service through unbounded archive expansion.

**Applied on `review/security-bot-branches` (§11.28, `dashboard-archive-limits-3b58`):**
- `src/t3-eez-bridge/bridge/browser-polyfill.ts` — the `require("decompress")` shim is bounded: `MAX_ARCHIVE_BYTES = 64 MiB`, `MAX_ENTRIES = 1000`, `MAX_TOTAL_UNCOMPRESSED_BYTES = 128 MiB` (checked against the central directory's declared sizes **and** the bytes actually written), `MAX_COMPRESSION_RATIO = 100` per entry once it passes `RATIO_CHECK_THRESHOLD_BYTES = 1 MiB`. Each entry's output stream is counted while copied; the reader is cancelled and the entry refused ("Archive entry expands beyond the allowed size") as soon as a per-entry or total limit is crossed. Central-directory bounds are clamped and a local-header offset past the end is skipped.
- `src/lib/eez-studio/project-editor/store/open-projects-manager.ts` — `_loadProject`'s URL branch refuses a project fetched from another origin (`isSameOriginUrl`), so the remote-URL cases cannot be pointed at a third-party host. Local files via the bridge are untouched.

**Tests from this PR — taken** into `review/security-bot-branches`: `test/vitest/__tests__/dashboard-archive-expansion.test.ts`, plus the two aliases it needs (`main/settings`, `sha256`) and the `webview-dashboard-decompress` plugin in `vitest.config.mjs` (merged by hand into the config already carrying §11.26/§11.27). `npx vitest run test/vitest/__tests__/dashboard-archive-expansion.test.ts` → 5/5 pass — remote and local bombs refused, master project and imported archive refused, a small local archive still unpacks.

**Not covered: `loadDebugInfo`** (`src/lib/eez-studio/project-editor/flow/runtime/debug-info-runtime.ts`) — noted in the PR description as out of scope, but it goes through the same bounded `decompress` shim (the shim is required in exactly two places, `open-projects-manager.ts` and `debug-info-runtime.ts`), so it inherits the caps.

Review record: `docs/t3000/security/security-branch-review.md` §11.28 and §6.
```

### #122 `hvac-drawing-auth-tests-541e`

Comment posted on the PR, then closed without merging:

```markdown
Draft tests only — no product code. Closing without merging: there is no fix branch paired with this one, and the gate these tests require was **decided against** — accepted risk, recorded in the review (§3.4, §11.2 decision table). The test file was not taken onto `review/security-bot-branches`.

**Finding:** the design-hub HVAC drawing routes have no authorization. `GET/PUT/DELETE /api/design-hub/hvac-drawings` and `/api/design-hub/hvac-drawings/:id` (`api/src/eez_studio/mod.rs:2515–2518`, handlers `list_hvac_drawings` / `get_hvac_drawing` / `put_hvac_drawing` / `delete_hvac_drawing`) let any caller list, read, create, replace or delete a drawing stored on the station, with no auth extractor on the handlers.

**Why not fixed:** the missing login, not a missing check. The only gate available on this branch is `local_operator` (host-only / loopback), and applying it would break the real cross-browser flow the product relies on: drawings live in the browser's `localStorage` with a best-effort disk mirror, and another browser or PC opens a drawing that exists only on disk via `GET .../:id` — a 403 there surfaces as "unavailable". Same exposure class as the rest of the unauthenticated `/api` surface (F2 / F12 / F3 / F4 / F6 / F10, §11.2); a user login is the real fix.

**Tests:** `api/tests/hvac_drawing_authorization.rs` stays unused — not taken onto `review/security-bot-branches`. The tests are behaviour-agnostic (any refusal counts, no status code or error string required), so they are a fine acceptance gate to reuse if a login ever lands.

Review record: `docs/t3000/security/security-branch-review.md` §3.4 and §6.
```

### #123 `ping-client-ssrf-tests-b990`

Comment posted on the PR, then closed without merging:

```markdown
Tests and fix are both already on `review/security-bot-branches`. Closing without merging because the tests landed together with the fix branch (`restrict-client-ping-to-registered-clients-1713`, PR #133) rather than on their own.

**Finding:** `GET /api/database/server/ping-client` made the process dial a host and port taken straight from the query, unauthenticated, and returned whether the TCP connect succeeded plus the OS error text — a TCP port scanner for anyone on the LAN or any visited web page (CORS is `Any`).

**Applied on `review/security-bot-branches` (§11.15, `restrict-client-ping-to-registered-clients-1713`):**
- `api/src/server_db/registry_service.rs` — `registered_client_addr(state, q)` refuses unless `server_db_enabled`, refuses any port other than `CLIENT_WEBVIEW_PORT = 9103`, parses `q.ip` as an IP address, requires that IP to exist in `SERVER_CLIENT_REGISTRY` (MSSQL `mssql_find_ips` or the SeaORM query), and builds the `SocketAddr` from the **stored** IP + 9103 — no DNS lookup, nothing caller-supplied is dialled.
- `ping_client` now returns `(StatusCode, Json<PingClientResponse>)`: not registered → **403** "Target is not a registered client"; failed connect → generic "Not reachable" instead of the OS error text.
- `receive_heartbeat` takes `Option<ConnectInfo<SocketAddr>>` and requires the claimed `ip_address` to equal the peer address, otherwise **403** — so a caller cannot plant a target in the registry for the ping route.

**Tests from this PR — taken** into `review/security-bot-branches`: `api/tests/ping_client_ssrf.rs` (explicit port, the route's default port, a hostname resolving to the probe, a refused connection, open vs closed port — with the registry row deliberately a different address from the one requested, so authorizing the row does not authorize the dial).

**UI:** the Ping button on Network Topology (`NetworkTopologyWidget.tsx:728-742`) calls `pingClient(entry.ip_address)` — a registry entry, port 9103 — so it keeps working; a non-2xx answer is caught and shown as a failed ping.

Review record: `docs/t3000/security/security-branch-review.md` §11.15 and §6.
```

### #127 `dashboard-table-xss-tests-8da5`

Comment posted on the PR, then closed without merging:

```markdown
Tests and fix are both already on `review/security-bot-branches`. Closing without merging because the tests landed together with the fix branch (`dashboard-table-xss-fix-bb29`, PR #132) rather than on their own.

**Finding:** Tabulator writes cell data, column titles, group headers, `footerElement`, placeholder, langs and print header/footer with `innerHTML` (`html` / `lookup` / `money` / `tickCross` formatters), so a crafted dashboard project — a cell value like `<img src=x onerror=…>`, a column formatter set to `html`, free-form table configuration, a configuration footer, print header/footer markup, or tick/cross HTML — ran script in whoever opened the dashboard.

**Applied on `review/security-bot-branches` (§11.26, `dashboard-table-xss-fix-bb29`):**
- New `src/lib/eez-studio/eez-studio-shared/sanitize-tabulator.ts` — `sanitizeTabulatorHtml(value)` runs DOMPurify (own instance) but only when the string starts with markup (`/<[a-zA-Z!/?]/`), so plain values are untouched; `sanitizeTabulatorOptions(options)` walks data, column definitions and configuration recursively, sanitizes strings and object keys, keeps non-plain objects and functions (persistence callbacks) as they are, and swaps the `"link"` formatter for `safeLinkFormatter`, which strips an `href` whose scheme is not http/https/mailto/tel.
- `project-editor/flow/components/widgets/dashboard/tabulator.tsx` — `options` and the `persistenceReaderFunc` result go through `sanitizeTabulatorOptions`.
- `instrument/window/history/items/tabulator.tsx` — the stored options parsed from the history item (and its `persistenceReaderFunc` result) do too.

**Tests from this PR — taken** into `review/security-bot-branches`: `test/vitest/__tests__/dashboard-table-html-xss.test.tsx` plus its harness (`chrome-html-handlers.mjs`, `dashboard-table-xss-entry.ts`), and the `test/vitest/setup-file.js` + `vitest.config.mjs` eez-studio aliases/stubs it needs. Harness tweaks for Windows: honour `CHROME_PATH` instead of a hard-coded `google-chrome`, run `npx.cmd` through a shell. `npx vitest run test/vitest/__tests__/dashboard-table-html-xss.test.tsx` → 6/6 pass — every case listed in the description (html column formatter, advanced JSON selecting `html`, free-form configuration with cells, configuration footer, print header/footer, tick/cross HTML) is covered.

**Related:** the print header/footer insertion path is separately hardened in §11.27 (`tabulator-print-header-xss-fix-018a`, PR #130) — print markup is inserted as `textContent` and the print window document is sanitized (`src/lib/eez-studio/home/print.html`).

Review record: `docs/t3000/security/security-branch-review.md` §11.26 and §6.
```

### #126 `tabulator-print-header-xss-tests-2118`

Comment posted on the PR, then closed without merging:

```markdown
Tests and fix are both already on `review/security-bot-branches`. Closing without merging because the tests landed together with the fix branch (`tabulator-print-header-xss-fix-018a`, PR #130) rather than on their own.

**Finding:** a project `json` literal can set `printHeader` and `printFooter`. On print, that markup was assigned as HTML in the dashboard (`innerHTML`) and assigned again by the print document (`document.body.innerHTML = …`), and the print window has Node integration — so an image error handler in the header ran and could reach `POST /api/eez-studio/exec`, the local bridge that starts a process.

**Applied on `review/security-bot-branches` (§11.27, `tabulator-print-header-xss-fix-018a`):**
- `src/lib/eez-studio/project-editor/flow/components/widgets/dashboard/tabulator.tsx` — `printHeader` / `printFooter` are assigned with `textContent` (`headerEl.textContent` / `footerEl.textContent`), so the project markup is never parsed as HTML.
- `src/lib/eez-studio/home/print.html` — before the received markup is attached, it is parsed in an inert `DOMParser` document: blocked elements are removed (`script`, `iframe`, `frame`, `frameset`, `object`, `embed`, `applet`, `link`, `meta`, `base`, `form`, `noscript`, `template`, SVG animation elements), `on*` attributes, `srcdoc` and URL attributes with a scheme other than `http(s)` / `data:image/` are stripped, then the nodes are imported and attached with `replaceChildren(...)` instead of `document.body.innerHTML = …`. This also covers callers that still hand the print window markup directly.

**Tests from this PR — taken** into `review/security-bot-branches`: `test/vitest/__tests__/tabulator-print-header-xss.test.ts` plus its runner and browser entry (`print-xss-run.mjs`, `print-xss-browser-entry.ts`). The runner now honours `CHROME_PATH` and tolerates Chrome holding its temp profile on Windows during cleanup. `npx vitest run test/vitest/__tests__/tabulator-print-header-xss.test.ts` → 2/2 pass — the runner reports `markupRan: false` and `execCalls: []` for both header and footer, in the dashboard and in the print document.

**Related:** the same `tabulator.tsx`/`tabulator-print` surface is covered for cells and table configuration in §11.26 (`dashboard-table-xss-fix-bb29`, PR #132). Running all five XSS test files together: 30 tests pass.

Review record: `docs/t3000/security/security-branch-review.md` §11.27 and §6.
```

### #125 `font-bitmap-oob-tests-fca1`

Comment posted on the PR, then closed without merging:

```markdown
Tests and fix are both already on `review/security-bot-branches`. Closing without merging because the tests landed together with the fix branch (`font-glyph-bitmap-oob-fix-f82c`, PR #129) rather than on their own.

**Finding:** `POST /api/eez-studio/extract-font` takes the uploaded font, bpp and code points and hands them to `process_font`, which copied a glyph bitmap as `width * height` bytes — ignoring FreeType's row `pitch` and pixel format. A blank monochrome glyph is stored in fewer bytes than that, so the copy ran past the glyph bitmap into heap memory and returned it as "pixels" (at bpp 8 a blank monochrome glyph returned 999 nonzero pixels, at the route-default bpp 4 about 4300).

**Applied on `review/security-bot-branches` (§11.30, `font-glyph-bitmap-oob-fix-f82c`):**
- `api/src/eez_studio/font_extract.rs` — the bitmap is no longer read as a flat `width * height` slice. New `unsafe fn gray_bitmap_rows(bitmap)` accepts only `FT_PIXEL_MODE_GRAY` (8-bit), rejects a null buffer or `|pitch| < width`, uses `stride = |pitch|` and `len = stride * rows` (checked), copies `width` bytes per row and reverses row order for a negative pitch. A glyph that cannot be copied is logged to stderr and pushed as an empty glyph (advance 0, no pixels) instead of reading arbitrary memory — the same shape as the existing load-failure path.
- Outline fonts render as 8-bit gray, so their pixels are unchanged (rows are now sliced by pitch rather than assumed packed); only monochrome / embedded-bitmap glyphs change, and their old output was heap bytes.

**Tests from this PR — taken** into `review/security-bot-branches`: `api/tests/font_bitmap_oob/` (`Cargo.toml`, `Cargo.lock`, `src/lib.rs`) — the standalone crate that compiles the real `font_extract.rs`, which is what makes the suite runnable without the Windows-only handlers. `cargo test --manifest-path api/tests/font_bitmap_oob/Cargo.toml` → 2/2 pass: a blank monochrome glyph returns no bytes past its bitmap, and an 8-bit gray glyph returns exactly its bitmap bytes.

**Note:** the route stays unauthenticated — that part is the accepted-risk family (F2 / F12 / F3 / F4 / F6 / F10, §11.2). This fix removes the memory disclosure, not the access.

Review record: `docs/t3000/security/security-branch-review.md` §11.30 and §6.
```

### #133 `restrict-client-ping-to-registered-clients-1713`

Comment posted on the PR, then closed without merging:

```markdown
Fix already applied on `review/security-bot-branches` (§11.15) together with its tests (from #123). Closing without merging.

**Finding:** `GET /api/database/server/ping-client` dialled whatever `ip` and `port` the query named — hostnames resolved too — and returned the connect result plus the OS error text. The route is unauthenticated and the webview binds `0.0.0.0`, so the building PC could be used as a TCP port scanner for every network it can reach, including ones the attacker cannot reach directly.

**Applied on `review/security-bot-branches` (§11.15, `restrict-client-ping-to-registered-clients-1713`):**
- `api/src/server_db/registry_service.rs` — `registered_client_addr(state, q)`: requires `server_db_enabled`, refuses any port other than `CLIENT_WEBVIEW_PORT = 9103`, parses `q.ip` as an IP literal (no DNS lookup), requires a stored `SERVER_CLIENT_REGISTRY` row for that address (MSSQL `mssql_find_ips` or the SeaORM query), and builds the `SocketAddr` from the **stored** IP on 9103 — nothing caller-supplied is dialled.
- `ping_client` returns `(StatusCode, Json<PingClientResponse>)`: not registered / wrong port / not an IP literal / standalone → **403** "Target is not a registered client" with no connect attempt; connect failure → "Not reachable"; 5 s timeout → "Timed out" — the raw OS error text is gone.
- `receive_heartbeat` takes `Option<ConnectInfo<SocketAddr>>` and requires the claimed `ip_address` to equal the peer (`to_canonical()`, so an IPv4-mapped IPv6 peer matches), otherwise **403**; `server_start` now serves with `into_make_service_with_connect_info::<SocketAddr>()` (`api/src/server.rs:557`), so the heartbeat can no longer plant a target in the registry for the ping route.
- UI: the Network Topology Ping button (`NetworkTopologyWidget.tsx:728-742`) calls `pingClient(entry.ip_address)` — a registry entry, port 9103 — so it keeps working; a non-2xx answer is caught and shown as a failed ping.

**Tests:** `api/tests/ping_client_ssrf.rs` from #123 is on the branch and passes with the fix — 5 cases (explicit port, the route's default port, a hostname resolving to the probe, a refused connection, open vs closed port), each with the registry row deliberately on a different address than the one requested, so authorizing the row does not authorize the dial.

**"Not fixed here" — status on the branch:**
- `POST /api/database/backend/test` — still unauthenticated and still dials a host/port taken from the request body (`api/src/server_db/db_backend_routes.rs:143`, connect in `test_mssql_connection` at `:282`; the router is merged without a guard at `api/src/server.rs:315`). Same SSRF class, not part of this finding, open on the branch.
- The EEZ Studio device proxy — **covered** on this branch: `/api/eez-studio/proxy-fetch` and `proxy-fetch-binary` validate every URL with `proxy_url_allowed` + `proxy_check_resolved` (the function at `api/src/eez_studio/mod.rs:763`) and re-check each redirect hop (F24, §11.19).
- The ping route itself stays unauthenticated, like the rest of `/api` — accepted-risk family F2 / F12 / F3 / F4 / F6 / F10 (§11.2).

Review record: `docs/t3000/security/security-branch-review.md` §11.15 and §6.
```

### #132 `dashboard-table-xss-fix-bb29`

Comment posted on the PR, then closed without merging:

```markdown
Fix already applied on `review/security-bot-branches` (§11.26) together with its tests (from #127). Closing without merging.

**Finding:** the dashboard table widget handed project-controlled cell data, column settings and the free-form “Advanced options” JSON straight to Tabulator, which writes much of it with `innerHTML` (`html` / `lookup` / `money` / `tickCross` formatters, column titles, group headers, `footerElement`, `placeholder`, `langs`, print header/footer). A crafted dashboard project opened in the page editor ran script in the webview, and that script can reach the local device API on 9103.

**Applied on `review/security-bot-branches` (§11.26, `dashboard-table-xss-fix-bb29`):**
- New `src/lib/eez-studio/eez-studio-shared/sanitize-tabulator.ts`:
  - `sanitizeTabulatorHtml(value)` — its own DOMPurify instance (`DOMPurify(window)`, so hooks registered elsewhere on the default instance cannot widen it) and only when the string can start markup (`/<[a-zA-Z!/?]/`), so plain text such as `a < b & c` is left unchanged and the `plaintext` formatter still escapes it correctly.
  - `sanitizeTabulatorOptions(options)` — walks data, keys, column definitions, configuration and persisted state recursively; functions and non-plain objects (persistence callbacks) are kept as they are; object keys are sanitized too.
  - `"link"` formatters are swapped for `safeLinkFormatter`, which drops an `href` whose scheme is not http / https / mailto / tel (`isSafeTabulatorHref`, control characters stripped first).
- `project-editor/flow/components/widgets/dashboard/tabulator.tsx` — options (:312) and the `persistenceReaderFunc` result (:316) go through `sanitizeTabulatorOptions`.
- `instrument/window/history/items/tabulator.tsx` — the stored history options (:108) and its persistence reader (:124) do too. Those are the only two `new Tabulator(...)` call sites in the repo (`tabulator.tsx:139` and `:397`).
- Print header / footer: on this branch they are written with `textContent` (`headerEl.textContent` :346, `footerEl.textContent` :361 — §11.27) rather than the sanitize-on-write the description mentions; same effect, and the project markup is never parsed as HTML. The print window document is sanitized in `src/lib/eez-studio/home/print.html` (§11.27).

**Tests:** `test/vitest/__tests__/dashboard-table-html-xss.test.tsx` from #127 is on the branch with its harness (`chrome-html-handlers.mjs`, `dashboard-table-xss-entry.ts`, `test/vitest/setup-file.js` and the `vitest.config.mjs` aliases); 6/6 pass — html column formatter, advanced JSON selecting `html`, free-form configuration with cells, configuration footer, print header/footer, tick/cross HTML.

Review record: `docs/t3000/security/security-branch-review.md` §11.26 and §6.
```

### #131 `flow-payload-path-containment-5ddf`

Comment posted on the PR, then closed without merging:

```markdown
Fix already applied on `review/security-bot-branches` (§11.13). Closing without merging.

**Finding:** `GET /api/flows/{flow_id}/payload/{seq}` read whatever path sat in `T3_FLOW_STEP.payload_ref` and returned it, and `POST /api/flows/clear-all` / `POST /api/flows/purge` deleted every path in `payload_ref` and `T3_FLOW_PAYLOAD.file_path` — unauthenticated, on a service bound to `0.0.0.0:9103`. With a row planted through the generic device-table route that is any text file the service account can open, or any file it can delete.

**Applied on `review/security-bot-branches` (§11.13, `flow-payload-path-containment-5ddf`, taken as-is, `api/src/logging/flow_api.rs`):**
- `resolve_payload_path(stored)` (:352) — canonicalises `get_t3000_log_path()` and the stored path (so `..` and symlinks are resolved), requires the result to be strictly inside the log root and a regular file.
- `same_file` (:366 unix `dev`+`ino`; :372 Windows length+created+modified).
- `read_payload_file(stored)` (:378) — opens the resolved path, compares the opened handle's metadata with the checked metadata (a swap between check and open is rejected), and reads from that handle; `get_payload` maps `Rejected` to **404** "no offloaded payload for this step" (:320-322).
- `remove_payload_file(stored)` (:393) — re-checks type and identity before `remove_file`; `purge_flows` and `clear_all_flows` use it for both `T3_FLOW_PAYLOAD.file_path` and `T3_FLOW_STEP.payload_ref` (:508, :523, :575, :586).

**"Not fixed here" — status on the branch:**
- `POST/PUT/DELETE /api/t3_device/{table}` — the "any table and column name" half is **closed** here by F16 (§11.4): every generic table route maps the name through `allowlisted_table()` (:116; called at :2137, :2204, :2237, :2284, :2336) against `get_valid_table_names()`, and values are bound. `T3_FLOW_STEP` / `T3_FLOW_PAYLOAD` are **not** in the allow-list, so the planting step the description relies on no longer works through this route. Authentication there — accepted-risk family (§11.2).
- Flow routes: `/api/flows/purge` and `/api/flows/clear-all` are behind `require_local_operator` (§11.14, F9); the read routes, `client-step`, `frontend-start` / `frontend-done` are still unauthenticated, like the rest of `/api` (§11.2).

**Behaviour:** a payload row pointing outside the log root (or a missing file) answers **404** instead of `500 could not read payload file`, and `clear-all` / `purge` skip those rows (not counted in `deleted_payloads`). The only in-repo writer, `write_detail_file` (`api/src/logging/flow.rs:193`), writes under the log root, so real payloads still read and delete.

**Tests:** the paired tests from #118 (`api/tests/flow_payload_path_security.rs`) were **not taken** onto this branch — the file is not there; the containment is verified from the code path above (§6).

Review record: `docs/t3000/security/security-branch-review.md` §11.13 and §6.
```

### #124 `dashboard-archive-limits-3b58`

Comment posted on the PR, then closed without merging:

```markdown
Fix already applied on `review/security-bot-branches` (§11.28) together with its tests (from #121). Closing without merging.

**Finding:** the browser zip unpacker behind `require("decompress")` in `src/t3-eez-bridge/bridge/browser-polyfill.ts` inflated every entry fully into memory with no limit on uncompressed size, entry count or ratio, and `_loadProject` could take the project path from an http(s) URL on any origin (`?open=`, master path, import path). A few-kilobyte `.eez-dashboard` could expand until the designer tab ran out of memory (an 8 MiB body from a zip under 1% of that size).

**Applied on `review/security-bot-branches` (§11.28, `dashboard-archive-limits-3b58`):**
- `src/t3-eez-bridge/bridge/browser-polyfill.ts` — the `decompress` shim is bounded on what it actually inflates: `MAX_ARCHIVE_BYTES = 64 MiB` (:372), `MAX_ENTRIES = 1000` (:373), `MAX_TOTAL_UNCOMPRESSED_BYTES = 128 MiB` (:374), `MAX_COMPRESSION_RATIO = 100` (:375) past `RATIO_CHECK_THRESHOLD_BYTES = 1 MiB` (:376). Declared sizes from the central directory are summed and rejected early (:415); per entry the limit is `min(declared size, remaining total, max(1 MiB, compressedLen × 100))`, and the `DecompressionStream` reader is cancelled and the entry refused ("Archive entry expands beyond the allowed size") the moment it is crossed (:471). Stored (uncompressed) entries are counted too. Central-directory bounds are clamped (`cdEnd = min(cdOffset + cdSize, data.length)`) and a local-header offset past the end is skipped.
- `src/lib/eez-studio/project-editor/store/open-projects-manager.ts` — `_loadProject`'s URL branch only fetches http(s) from the page's own origin: `isSameOriginUrl` (:457, used at :299) requires `location.origin` to be non-empty and not `"null"`, and equal to `new URL(url).origin`.

**Both callers covered:** `require("decompress")` appears in exactly two places — `open-projects-manager.ts:327` (project load) and `debug-info-runtime.ts:33` (`loadDebugInfo`) — and both go through the same bounded shim.

**Tests:** `test/vitest/__tests__/dashboard-archive-expansion.test.ts` from #121 is on the branch with its aliases (`main/settings`, `sha256`) and the `webview-dashboard-decompress` plugin in `vitest.config.mjs`; 5/5 pass — the 8 MiB bomb is refused via remote URL, local file, master path and import path, and a small local archive still unpacks.

Review record: `docs/t3000/security/security-branch-review.md` §11.28 and §6.
```

### #130 `tabulator-print-header-xss-fix-018a`

Comment posted on the PR, then closed without merging:

```markdown
Fix already applied on `review/security-bot-branches` (§11.27) together with its tests (from #126). Closing without merging.

**Finding:** the dashboard table widget put a project's `printHeader` / `printFooter` strings into the page with `innerHTML`, and `home/print.html` then assigned the resulting markup to `innerHTML` again — in a window created with Node integration on and context isolation off. A crafted project whose flow prints that table could run script in both windows, i.e. start programs as the operator and read local projects and stored controller credentials.

**Applied on `review/security-bot-branches` (§11.27, `tabulator-print-header-xss-fix-018a`):**
- `src/lib/eez-studio/project-editor/flow/components/widgets/dashboard/tabulator.tsx` — `printHtml` (:339) inserts the header and footer with `textContent` (`headerEl.textContent` :346, `footerEl.textContent` :361), so tags in those strings print as literal text.
- `src/lib/eez-studio/home/print.html` — second layer: the incoming markup is parsed in an inert `DOMParser` document and `sanitizePrintContent` removes script-capable elements (`script, iframe, frame, frameset, object, embed, applet, link, meta, base, form, noscript, template, portal`, SVG animation elements), strips `on*` attributes, `srcdoc` and URL attributes whose scheme is not `http` / `https` / `data:image/`; the nodes are imported and attached with `document.body.replaceChildren(...)` (:76) instead of `innerHTML`. Styles and images survive; the content only arrives from the `printPDF` IPC handler.

**Tests:** `test/vitest/__tests__/tabulator-print-header-xss.test.ts` from #126 is on the branch with its runner (`print-xss-run.mjs`, `print-xss-browser-entry.ts`); 2/2 pass — `markupRan: false`, `execCalls: []` for header and footer, in the dashboard and in the print document.

**"Not fixed here" — status on the branch:**
- Node integration / context isolation in the studio windows: **unchanged** — `main/window.ts:70-75` (and `eez-studio-shared/service.ts:160-165`, `instrument/connection/file-type.ts:74-79`) still set `nodeIntegration: true`, `contextIsolation: false`; that needs the preload API redesign.
- Table cells with Tabulator's `html` formatter: **closed on this branch** by §11.26 (`dashboard-table-xss-fix-bb29`) — every string in the Tabulator options (cells, columns, configuration, persisted state) goes through `sanitizeTabulatorHtml` before Tabulator sees it, so handlers and scripts are stripped in the dashboard too, not only in the print window.

Review record: `docs/t3000/security/security-branch-review.md` §11.27 and §6.
```

### #129 `font-glyph-bitmap-oob-fix-f82c`

Comment posted on the PR, then closed without merging:

```markdown
Fix already applied on `review/security-bot-branches` (§11.30) together with its tests (from #125). Closing without merging.

**Finding:** `process_font` in `api/src/eez_studio/font_extract.rs` copied every FreeType glyph bitmap as `width * height` tightly packed bytes — ignoring row `pitch` and pixel mode. Embedded bitmap glyphs (monochrome BDF, 2/4-bit gray, BGRA) hold far fewer bytes than that, so the copy ran past the bitmap into adjacent heap memory and returned it as glyph `pixels` on `POST /api/eez-studio/extract-font` (unauthenticated, `0.0.0.0:9103`). A blank 180×47 monochrome glyph returned over 1000 nonzero bytes.

**Applied on `review/security-bot-branches` (§11.30, `font-glyph-bitmap-oob-fix-f82c`):**
- `api/src/eez_studio/font_extract.rs` — new `unsafe fn gray_bitmap_rows(bitmap)` (:385) accepts only `FT_PIXEL_MODE_GRAY` (8-bit), a non-null buffer and `|pitch| >= width`; it builds the slice from `stride = |pitch|` times `rows` (`checked_mul`), copies `width` bytes per row and walks rows backwards when `pitch` is negative. Anything else returns `None`.
- A glyph the helper rejects is logged to stderr (:149-152) and pushed as an empty glyph (advance 0, no pixels) — the same shape as the existing FreeType load-failure path; the function no longer reads out-of-bounds memory.
- Outline fonts render as 8-bit gray, so their pixels are unchanged (rows are now sliced by pitch rather than assumed packed); monochrome and other embedded-bitmap glyphs change, and their old output was heap bytes.

**Callers:** `process_font` is called from exactly one place — `extract_font` (`api/src/eez_studio/mod.rs:1297`).

**Tests:** `api/tests/font_bitmap_oob/` from #125 (`Cargo.toml`, `Cargo.lock`, `src/lib.rs` — standalone crate compiling the real `font_extract.rs`) is on the branch; `cargo test --manifest-path api/tests/font_bitmap_oob/Cargo.toml` → 2/2 pass (a blank monochrome glyph returns no bytes past its bitmap; an 8-bit gray glyph returns exactly its bitmap bytes).

**Residual:** the route itself stays unauthenticated — accepted-risk family F2 / F12 / F3 / F4 / F6 / F10 (§11.2). This fix removes the memory disclosure, not the access.

Review record: `docs/t3000/security/security-branch-review.md` §11.30 and §6.
```

### #128 `bound-font-extract-codepoints-0601`

Comment posted on the PR, then closed without merging:

```markdown
Fix already applied on `review/security-bot-branches` (§11.29, extended in §11.35) together with its tests (from #119). Closing without merging.

**Finding:** `POST /api/eez-studio/extract-font` expanded every caller-supplied `[from, to]` range and every character of `symbols` into a `Vec<u32>` with no limit, then rasterized each entry — unauthenticated, on `0.0.0.0:9103`, inside the 32-bit T3000 host process. A small JSON body could ask for tens of millions of code points.

**Applied on `review/security-bot-branches` (§11.29, `bound-font-extract-codepoints-0601`):**
- `api/src/eez_studio/mod.rs` — `MAX_EXTRACT_CODEPOINTS = 32_768` (:1154), `MAX_UNICODE_CODEPOINT = 0x10FFFF` (:1167); `range_bound()` (:1177) rejects any bound that is not an integer in `0..=U+10FFFF` with **400**; `collect_requested_codepoints()` (:1188) charges every range span and every `symbols` char against one budget **before** pushing, summed over all ranges, symbols and font entries, and answers **413 Payload Too Large** when exceeded (and 400 for an inverted range).
- Extended on the branch beyond the description (§11.35): `MAX_FONT_SIZE_PX = 512` refuses a larger pixel size with 400, and `extract_budget(size)` (:1170) shrinks the code-point budget with the font size — `MAX_EXTRACT_PIXELS = 32768 × 32²`, i.e. 8192 code points at 64 px, 512 at 256 px, 128 at 512 px (`size <= 32` px keeps 32 768). This closes the "`size` is still unbounded" item the description lists as not fixed.

**Caller:** `font-extract/lvgl.ts` only, whose ranges come from `getEncodings` in `font.tsx` (already rejects negative and inverted ranges); normal requests below the caps are unchanged.

**Tests:** `api/tests/font_extract_bounds.rs` from #119 is on the branch and was extended in §11.35 — 7/7 pass: a 26-point ASCII span still extracts 26 glyphs; a 20 M code-point span, a later chunk, a `2^32` truncated end and a 20 M `symbols` string are refused without expanding; a 100 000 px size, 0 px and bpp 3 answer 400; and 500 code points at 512 px answer 413 without rasterizing.

**Residual:** the route stays unauthenticated — accepted-risk family F2 / F12 / F3 / F4 / F6 / F10 (§11.2).

Review record: `docs/t3000/security/security-branch-review.md` §11.29, §11.35 and §6.
```
