# Secrets and key management

These four findings are why the authentication gates in [authentication](authentication.md) do not hold on `main`. No secret values are recorded here. Names below are environment variables, file names, and code locations.

## 12. Webview API credential is compiled into the binary

**Severity:** high. Scanner location: `api/src/auth.rs`.

**What it is.** `require_auth` compares `Authorization` with `option_env!("API_SECRET_KEY")`, and if the binary was not built with that variable it uses a fallback compiled into `api/src/auth.rs`. The same value is baked into the web client (`LOCAL_API_SECRET_KEY` in `src/lib/shared/utils/api.js`, `src/lib/vue/api.js`, and the Modbus upload headers). Anyone with the webview binary or the JavaScript bundle can call every route that uses `require_auth`. The GitHub workflows pass `LOCAL_API_SECRET_KEY` into the client build.

**Pull requests.** Tests: [#83](https://github.com/temcocontrols/T3000Webview/pull/83). Fix: [#92](https://github.com/temcocontrols/T3000Webview/pull/92).

**Does the fix look sound.** Yes, for the published binary and the bundle. The compiled credential and the workflow environment entries are removed. On first use the process writes 32 random bytes, hex-encoded, to `webview_api_secret.key` beside the webview SQLite database, mode `0600` on Unix, and refuses every authenticated request if that file cannot be created. Comparison is constant time. The bundled UI fetches the value from `GET /auth/local-token`. That handler returns it only when the TCP peer is loopback, the `Host` header is a loopback name, and `Origin` is either absent or a loopback origin. The listener records peer addresses, so a remote TCP connection is not loopback. A DNS-rebinding page fails the `Host` check. A cross-site page on the same machine fails the `Origin` check.

Behavior the team should expect: a browser on another computer that opens `http://<this-pc>:9103` will not receive the credential, and calls that require it will fail. That is the security property. The embedded UI on the host is the caller this endpoint is built for. Windows does not apply the Unix mode bits, so a local Windows account that can read the database directory can read the key file. Two processes creating the file at once is handled by `create_new` and then reading the winner.

The same pull request refuses `open::that` in the user login route unless the URL is the configured remote user service, http or https, with no username or password in the URL. That is a sound extra restriction and is not part of the scanner finding.

[#71](https://github.com/temcocontrols/T3000Webview/pull/71) edits the same files with a different design. Do not merge both.

**Recommendation: Merge** with [#83](https://github.com/temcocontrols/T3000Webview/pull/83). Rebase findings 3, 4, 5, and 6 onto this credential. Re-run [#67](https://github.com/temcocontrols/T3000Webview/pull/67) here. If operators must use a browser from another PC, give that browser a credential out of band. Do not put it back in the bundle.

## 13. The same API credential is shipped in the web client

**Severity:** medium. Scanner location: `api/src/auth.rs` (the client half of the same control).

**What it is.** The JavaScript that the server hands to any browser sets `Authorization` from `LOCAL_API_SECRET_KEY` or the compiled fallback. Loading the UI discloses the credential that `require_auth` accepts. File upload and user and Modbus routes are the ones the finding names; every other `require_auth` route is in the same position.

**Pull requests.** Tests: [#67](https://github.com/temcocontrols/T3000Webview/pull/67). Fix: [#71](https://github.com/temcocontrols/T3000Webview/pull/71).

**Does the fix look sound.** It does remove the credential from the bundle, and the server reads `API_SECRET_KEY` from the environment at runtime and fails closed when that variable is empty. Comparison is constant time. There is no default.

It is still the wrong pull request to land. The client stores the key in `localStorage` under `localApiKey` and sends it, but the diff adds no screen where an operator can enter a key. On a fresh install every authenticated call fails until someone writes that storage key by hand. A script in the page can read `localStorage`, so any later cross-site scripting bug (findings 26–29) recovers the credential. [#92](https://github.com/temcocontrols/T3000Webview/pull/92) removes the shipped value and gives the host UI a credential without putting it in the bundle or in `localStorage`. The two diffs both replace `api/src/auth.rs` and both API clients. They do not combine.

**Recommendation: Reject.** Close is the team leader's decision; this review is not closing it. Do not merge [#71](https://github.com/temcocontrols/T3000Webview/pull/71). Keep [#67](https://github.com/temcocontrols/T3000Webview/pull/67) as the regression for [#92](https://github.com/temcocontrols/T3000Webview/pull/92): a value that was compiled into the client must not be accepted.

## 14. Shared-database password key is derived from the computer name

**Severity:** medium. Scanner location: `api/src/server_db/db_backend_config.rs`.

**What it is.** The AES-256-GCM key that encrypts the stored database password is the hostname repeated to 32 bytes. Anyone who knows the computer name and can read the ciphertext can decrypt it. The ciphertext is in the local database, which finding 7 and the file browser can reach.

**Pull requests.** Tests: [#81](https://github.com/temcocontrols/T3000Webview/pull/81). Fix: [#91](https://github.com/temcocontrols/T3000Webview/pull/91).

**Does the fix look sound.** Yes. A random 32-byte key is created once per user and stored outside the runtime folder: DPAPI-wrapped as `db_credential_key.dpapi` under the local application data directory on Windows, or mode `0600` as `db_credential_key.bin` under the user config directory elsewhere. Encryption uses only that key. Decryption tries it first and falls back to the hostname key only to re-encrypt legacy rows. `migrate_legacy_encrypted_secrets` runs from the config load paths and rewrites password and connection URL fields that still use the old key. A lost race on file creation reads the other process's key instead of keeping two. The hostname key is no longer used to encrypt.

On non-Windows the key file is not wrapped, so any account that can read that file can decrypt. That is a smaller problem than "anyone who knows the hostname." DPAPI binds the Windows blob to the user and machine, which matches where this product runs.

This does not authenticate the configuration API. Finding 10 is still open.

**Recommendation: Merge** with [#81](https://github.com/temcocontrols/T3000Webview/pull/81). Confirm on a Windows install that an existing saved password still loads and that the stored ciphertext changes after the first load.

## 15. AI settings return the operator's model key and tool-server tokens

**Severity:** high. Scanner location: `api/src/ai/routes.rs`.

**What it is.** `GET /api/ai/settings` returns the stored provider settings, including the model API key, with no authentication. The MCP server list returns each server's API key the same way.

**Pull requests.** Tests: [#109](https://github.com/temcocontrols/T3000Webview/pull/109). Fix: [#115](https://github.com/temcocontrols/T3000Webview/pull/115).

**Does the fix look sound.** Yes for the HTTP response. `GET /api/ai/settings` removes `api_key` and returns `api_key_set` instead. The MCP list returns `has_api_key` and not the key. `PUT /api/ai/settings` keeps the stored key only when the request omits a new key and the provider and endpoint are unchanged, so a caller cannot retarget a saved key at another endpoint by saving a partial body. The log line no longer prints the settings object. The chat panel keeps a key it already saved in this browser for the same provider and endpoint; it does not learn the key from the server.

The routes are still unauthenticated. They no longer disclose the key. The settings file on disk remains readable through the developer file browser if it lives under the runtime tree. That bypass is not introduced by this pull request, and it is not fixed here. Two other scanner findings in `api/src/ai/routes.rs` (the connection test, and caller-supplied assistant URLs) are server-side request forgery and have no pull request. This diff does not restrict those URLs.

**Recommendation: Merge** with [#109](https://github.com/temcocontrols/T3000Webview/pull/109). Treat the file-browser read and the assistant URL fetches as separate work, listed in the index.
