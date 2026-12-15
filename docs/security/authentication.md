# Authentication and remote command execution

The API listens on every interface. Several routes that change controllers, files, or logs do not check a caller. Findings 12 and 13 in [secrets](secrets.md) decide whether an `Authorization` header means anything: on `main`, `api/src/auth.rs` compares that header with a credential compiled into the binary, and the web client sends the same value. A route gate that calls `require_auth` before finding 12 is merged does not keep a network caller out.

Draft test pull requests fail on `main`. Land each one only with its fix.

## 1. Studio bridge runs a caller-supplied program

**Severity:** critical. Scanner location: `api/src/eez_studio/mod.rs`.

**What it is.** `POST /api/eez-studio/exec` starts the program named in the JSON body, with the caller's arguments and working directory. There is no authentication and no allowlist. The browser stub in `src/t3-eez-bridge/stubs/child-process.ts` calls that route for `child_process`.

**Pull requests.** Tests: [#86](https://github.com/temcocontrols/T3000Webview/pull/86). Fix: [#95](https://github.com/temcocontrols/T3000Webview/pull/95).

**Does the fix look sound.** Yes. The diff deletes the handler and the route. The stub no longer contacts the backend; every command reports that it is unavailable. An allowlist of `docker`, `make`, `cmake`, `gcc`, or `emcc` would not have closed this, because those tools run code from their arguments. Removing the route is the right close.

**Recommendation: Merge.** Rebase the other `eez_studio/mod.rs` pull requests onto this one. [#89](https://github.com/temcocontrols/T3000Webview/pull/89) still contains the handler and will put it back if a conflict is resolved by keeping that side. Studio file and store routes stay unauthenticated; those are findings 19 and 21.

## 2. MCP device tools accept anonymous callers

**Severity:** critical for the open tool endpoint in `api/src/mcp/server.rs`. The companion finding on `api/src/mcp/dispatch.rs` is high. One fix covers both.

**What it is.** `POST /api/mcp` dispatches tools that reboot, factory-reset, and delete controllers, with no credential. `GET` and `DELETE` on the same path manage the session.

**Pull requests.** Tests: [#63](https://github.com/temcocontrols/T3000Webview/pull/63). Fix: [#74](https://github.com/temcocontrols/T3000Webview/pull/74).

**Does the fix look sound.** The token check on `/api/mcp` is sound, and it fails closed when the token cannot be stored. A bearer token is loaded from `T3000_MCP_TOKEN` or from `mcp_access_token` under the AI assistant data directory, compared in constant time, and required for `GET`, `POST`, and `DELETE` of `/api/mcp`. The length of the token is still observable because unequal lengths return before the compare. That is minor.

Two holes remain.

The middleware is `route_layer`, and `/api/mcp/current-device` is registered after it. In Axum that layer does not cover routes added later. `POST /api/mcp/current-device` still writes `ui_device` into the shared device-context file with no token. That file is what the tools treat as the selected controller.

The token file is created under the runtime tree that `api/src/t3_develop/file_browser/routes.rs` reads. Those list and read routes are unauthenticated. A caller who can read that tree can read `mcp_access_token` and then call the tools. On Windows the file is not given a restrictive ACL (`0o600` applies only on Unix).

**Recommendation: Revise.** Keep the bearer middleware. Apply it to `/api/mcp/current-device` as well. Store the token outside the runtime tree the file browser serves, or require a local operator on that file browser before this token is relied on. Then merge with [#63](https://github.com/temcocontrols/T3000Webview/pull/63).

## 3. Device control routes have no authentication

**Severity:** high. Scanner location: `api/src/t3_device/routes.rs`.

**What it is.** Device routes, including writes and the native `POST /api/t3000/ffi/call` bridge, do not require a credential.

**Pull requests.** Tests: [#72](https://github.com/temcocontrols/T3000Webview/pull/72) (`api/src/t3_device/device_control_auth_tests.rs` and a small change in `t3_ffi_sync_service.rs`). There is no fix pull request. The only proposed fix is the remote branch `cursor/require-auth-device-writes-5833` (commit `ff9c61a6`).

**Does the fix look sound.** No. The branch adds `require_auth_for_writes`, which lets `GET`, `HEAD`, and `OPTIONS` through and calls today's `require_auth` for other methods. `POST /api/t3000/ffi/call` requires `require_auth` for every call, which is the right split for native calls. The client half is `src/boot/api-auth.ts`, which patches `fetch` and `XMLHttpRequest` and sets `Authorization` from `LOCAL_API_SECRET_KEY` or the compiled fallback. That is the client-shipped credential in finding 13. Gating writes on a value the browser bundle already contains does not change who can call the route. `GET` remains open, so a read that returns a secret is not covered here (finding 5).

**Recommendation: Revise.** Do not open a pull request from that branch as it is. After finding 12 is merged, require the per-installation credential on device writes and on `/api/t3000/ffi/call`, and have the embedded UI obtain it the way [#92](https://github.com/temcocontrols/T3000Webview/pull/92) does. [#82](https://github.com/temcocontrols/T3000Webview/pull/82) stops SQL injection in the table API and does not add this authentication. Its title says otherwise.

## 4. Variable point updates have no authorization

**Severity:** high. Scanner location: `api/src/t3_device/variable_update_routes.rs`.

**What it is.** Variable point updates commit caller-supplied values with no authorization check.

**Pull requests.** Tests: [#65](https://github.com/temcocontrols/T3000Webview/pull/65). No fix pull request. The same unpublished branch as finding 3, `cursor/require-auth-device-writes-5833`, is the proposed cover: `require_auth_for_writes` is layered onto `t3_device_routes()`, which includes these updates.

**Does the fix look sound.** The placement would cover non-GET variable updates, and that part matches the finding. It is the same credential problem as finding 3. Reads stay anonymous.

**Recommendation: Revise**, together with finding 3. Do not merge the branch onto current `main`.

## 5. Panel passwords, SMTP passwords, reboot, and factory reset are open

**Severity:** high. Scanner location: `api/src/t3_device/users_update_routes.rs`.

**What it is.** Routes that read and write panel user records and SMTP settings, and routes that reboot or factory-reset a controller, do not require a credential. User and email responses include stored passwords.

**Pull requests.** Tests: [#73](https://github.com/temcocontrols/T3000Webview/pull/73). Fix: [#94](https://github.com/temcocontrols/T3000Webview/pull/94).

**Does the fix look sound.** The password handling is sound. `password` is omitted from the email-alarm serializer, user responses return an empty password plus `has_password`, a blank password on update means "leave the stored value", and the users-refresh payload drops `password` before it is returned. Generic table paths whose path or query mentions `users` or `email` are refused unless they are the dedicated routes. Reboot and reset require a second runtime value, `T3_DEVICE_ADMIN_KEY`, and that value is refused when it equals the API credential. Commands stay unavailable until an operator sets the variable.

The gate in front of those routes is not sound yet. `has_api_key` still accepts the compiled credential from `api/src/auth.rs`. Anyone who has the client bundle meets the check. `classify` is unit-tested with already-stripped paths such as `/users/42`. The router is mounted with `.nest("/api/t3_device", ...)`. There is no HTTP test through that nest, so it is not shown that a real request is classified the way the unit tests assume. Axum 0.7 strips a nest prefix for the nested router; if this process does not, the dedicated routes become a blanket refusal (safe, and it breaks the UI) rather than an open bypass. That still needs one test against the running router.

**Recommendation: Revise.** Keep the redaction and the separate admin key. Point `has_api_key` at the per-installation credential from [#92](https://github.com/temcocontrols/T3000Webview/pull/92), and add one test that sends `/api/t3_device/users/{serial}` and a reboot path through the nested router. Then merge with [#73](https://github.com/temcocontrols/T3000Webview/pull/73). This pull request conflicts with [#92](https://github.com/temcocontrols/T3000Webview/pull/92) and [#82](https://github.com/temcocontrols/T3000Webview/pull/82) in `auth.rs` and `routes.rs`.

## 6. Fault-diagnostics routes have no authentication

**Severity:** medium. Scanner location: `api/src/fdd/routes.rs`.

**What it is.** Rule edits, analysis, and finding deletion under `/api/fdd` do not require a credential. Combined with finding 18, an anonymous caller can also inject SQL through those fields.

**Pull requests.** Tests: [#103](https://github.com/temcocontrols/T3000Webview/pull/103). No fix pull request. Remote branch `cursor/fdd-routes-require-auth-34cf` (commit `4d631cd1`) adds `require_auth` as a `route_layer` on `create_fdd_routes`.

**Does the fix look sound.** The layer is on the routes that were already registered, which is the right shape. The client change in `src/t3-react/features/fdd/services/fddApi.ts` sets `Authorization` from `LOCAL_API_SECRET_KEY`. That is the shipped credential again. On current `main` the new check is satisfied by the same value the tests are trying to prove is not enough.

**Recommendation: Revise.** After [#92](https://github.com/temcocontrols/T3000Webview/pull/92), have this client use the per-installation credential, then open the fix pull request and merge it with [#103](https://github.com/temcocontrols/T3000Webview/pull/103). Land finding 18's parameterized queries as well. The SQL pull request does not add this authentication.

## 7. Developer SQL console runs arbitrary queries

**Severity:** high. Scanner location: `api/src/t3_develop/database_viewer/routes.rs`.

**What it is.** `POST /api/develop/database/query` opens a SQLite file and runs the caller's SQL. There is no authentication. The database name is joined onto the database directory.

**Pull requests.** Tests: [#66](https://github.com/temcocontrols/T3000Webview/pull/66). Fix: [#78](https://github.com/temcocontrols/T3000Webview/pull/78).

**Does the fix look sound.** Yes for arbitrary SQL. The query route and `execute_query` are removed. `list_tables` resolves only a single normal file name with a database extension, refuses symlinks, and opens the file read-only with `SQLITE_OPEN_NOFOLLOW`.

What remains is intentional to judge, not a bypass of the removed console. `GET /database/list` and `GET /database/tables` are still unauthenticated. The list response includes the absolute path of each database file, and table listing still returns names and row counts. That is schema disclosure, not row dumps and not caller SQL.

**Recommendation: Merge** with [#66](https://github.com/temcocontrols/T3000Webview/pull/66). Follow up by dropping absolute paths from the list response and limiting those two GETs to the local operator. Do not hold this pull request for that follow-up.

## 8. Developer log deletion is unauthenticated

**Severity:** medium. Scanner location: `api/src/t3_develop/system_logs/routes.rs`.

**What it is.** `POST /api/develop/logs/clear` deletes the webview diagnostic logs. Any network client can call it. Reading logs outside the tree is finding 20, which is a different pull request.

**Pull requests.** Tests: [#62](https://github.com/temcocontrols/T3000Webview/pull/62). Fix: [#85](https://github.com/temcocontrols/T3000Webview/pull/85).

**Does the fix look sound.** Partly. New `api/src/local_operator.rs` allows the request only when the TCP peer is loopback. A browser `Origin` must also be loopback, and a missing `Origin` is allowed, so a non-browser on the machine can still call it. That matches "the operator at the host." The listener is switched to `into_make_service_with_connect_info`, and a request with no peer is refused. Good.

The Host header is not checked. [#108](https://github.com/temcocontrols/T3000Webview/pull/108) adds a different `local_operator.rs` that also requires a loopback `Host`, which blocks a DNS-rebinding page that this version would have to reject on `Origin` alone. The two pull requests cannot both add that module. [#85](https://github.com/temcocontrols/T3000Webview/pull/85) also wraps `/api/flows/purge` and `/api/flows/clear-all`, which is finding 9's surface, so the two pull requests overlap on purpose and conflict in `flow_api.rs`.

**Recommendation: Revise.** Use one module, the Host-and-Origin version from [#108](https://github.com/temcocontrols/T3000Webview/pull/108), on `/api/develop/logs/clear` and on the activity-log wipe routes. Merge that combined change with [#62](https://github.com/temcocontrols/T3000Webview/pull/62) and [#97](https://github.com/temcocontrols/T3000Webview/pull/97).

## 9. Activity-log wipe is unauthenticated

**Severity:** medium. Scanner location: `api/src/logging/flow_api.rs`.

**What it is.** `POST /api/flows/clear-all` and `POST /api/flows/purge` erase activity-log rows for any caller who can reach the port.

**Pull requests.** Tests: [#97](https://github.com/temcocontrols/T3000Webview/pull/97). Fix: [#108](https://github.com/temcocontrols/T3000Webview/pull/108).

**Does the fix look sound.** The check itself is the better of the two local-operator implementations. Peer must be loopback, `Host` must be a loopback name, and `Origin`, when present, must be a loopback origin. Missing `ConnectInfo` fails closed. The wipe routes are on their own router with `route_layer`, so the layer cannot accidentally miss a route that was registered after it. Other flow routes stay open, which this finding does not ask to close.

The module name and the listener edit collide with [#85](https://github.com/temcocontrols/T3000Webview/pull/85). A page served from another loopback port still has a loopback `Origin` and can call the wipe. That is a local cross-site residual, not a network bypass. The pull request comment mentions raw SQL; this diff does not gate the SQL console. Finding 7 removes that console.

**Recommendation: Revise** only to merge the module with finding 8. Keep this version of `require_local_operator`. Do not merge [#85](https://github.com/temcocontrols/T3000Webview/pull/85) and [#108](https://github.com/temcocontrols/T3000Webview/pull/108) as two pulls.

## 10. Shared-database configuration can be changed anonymously

**Severity:** high. Scanner location: `api/src/server_db/db_backend_routes.rs`.

**What it is.** The routes that read and write the shared database backend configuration, including the stored password, do not require a credential.

**Pull requests.** Tests: [#61](https://github.com/temcocontrols/T3000Webview/pull/61). No fix pull request and no fix branch.

[#91](https://github.com/temcocontrols/T3000Webview/pull/91) changes how that password is encrypted (finding 14). It does not authenticate these routes. A caller who can hit the API can still ask the process to decrypt or replace the settings.

**Recommendation: Revise.** Do not merge [#61](https://github.com/temcocontrols/T3000Webview/pull/61) alone. After finding 12, require the per-installation credential, or the local-operator check from finding 9, on the configuration routes. Write that fix. The draft tests are the right regression once the fix exists.

## 11. Anyone on the network can spend the operator's GitHub token

**Severity:** medium. Scanner location: `api/src/support/routes.rs`.

**What it is.** When `T3000_REPORT_GITHUB_TOKEN` is set, `POST /api/report/send` files a GitHub issue with that token. The route is unauthenticated, and the listener allows cross-origin calls, so any page or host that can reach the port can file issues as the operator.

**Pull requests.** Tests: [#99](https://github.com/temcocontrols/T3000Webview/pull/99). Fix: [#116](https://github.com/temcocontrols/T3000Webview/pull/116).

**Does the fix look sound.** Yes. The token is used only when the caller also presents `T3000_REPORT_SEND_KEY` as a bearer token. If that variable is unset or empty, the handler does not call GitHub and returns a browser URL instead. The compare is constant time. The key is an environment variable, not a value compiled into the client. Server-side filing stays off until an operator sets the variable and sends it. The bearer prefix is matched case-sensitively; that is an interoperability detail, not a bypass.

This pull request does not confine screenshot paths in the same file. That is a separate scanner finding with no pull request. See the index.

**Recommendation: Merge** with [#99](https://github.com/temcocontrols/T3000Webview/pull/99). Wire the native host to send the key when the operator wants server-side filing. Do not put that key in the web bundle.
