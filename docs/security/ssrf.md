# Server-side request forgery

Two findings. Both proxies run inside `api/src/eez_studio/mod.rs` and will conflict with findings 1, 19, and 21. Rebase them onto [#95](https://github.com/temcocontrols/T3000Webview/pull/95).

The AI assistant has two further scanner findings in `api/src/ai/routes.rs` (the connection test, and caller-supplied URLs) and no pull request. [#115](https://github.com/temcocontrols/T3000Webview/pull/115) does not restrict those URLs.

## 24. Catalog proxy follows host names into internal addresses

**Severity:** medium. Scanner location: `api/src/eez_studio/mod.rs`.

**What it is.** The catalog download proxy is meant to fetch extension catalogs and model archives. It blocks literal loopback and private IPs and then lets a host name through, to be resolved later by the system resolver. A name that resolves to an internal address, or a redirect onto one, is fetched by the server. A system HTTP proxy would resolve the name again and skip the check.

**Pull requests.** Tests: [#76](https://github.com/temcocontrols/T3000Webview/pull/76). Fix: [#90](https://github.com/temcocontrols/T3000Webview/pull/90).

**Does the fix look sound.** Yes. The client uses no system proxy and a custom resolver. The resolver looks the name up and refuses the connect if any returned address is blocked. Literal IPs are classified before they reach the resolver. Redirects are followed only when the next URL passes the same check, and only up to ten. Blocked ranges include loopback, private, link-local, unspecified, broadcast, multicast, documentation, `0.0.0.0/8`, carrier-grade NAT (`100.64.0.0/10`), and the benchmarking range, plus the IPv6 equivalents and IPv4 addresses embedded in IPv6 (mapped, compatible, and NAT64). The body size cap of 32 MiB is unchanged.

`T3_PROXY_ALLOW_PRIVATE`, if set in the environment, turns the private-address check off. That is an operator switch, not a default. The proxy can still fetch public URLs. The finding is internal access, and this closes that.

**Recommendation: Merge** with [#76](https://github.com/temcocontrols/T3000Webview/pull/76) after the studio-bridge rebase. Do not set `T3_PROXY_ALLOW_PRIVATE` on a site install.

## 25. Device REST proxy relays to any host and port

**Severity:** high. Scanner location: `api/src/eez_studio/mod.rs`.

**What it is.** `/api/device-rest/{host}/...` forwards the caller's method, headers, and body to `http://{host}:{port}/...`. The host can be a name or an address, the port can be embedded or sent in `x-device-port`, and nothing checks that the target is a controller this installation discovered. The route is unauthenticated, so it is an open relay into whatever the T3000 PC can reach, including loopback services on the PC.

**Pull requests.** Tests: [#87](https://github.com/temcocontrols/T3000Webview/pull/87). Fix: [#93](https://github.com/temcocontrols/T3000Webview/pull/93).

**Does the fix look sound.** The target check is the right idea and is incomplete. The path segment must be an IPv4 address. Loopback, link-local, unspecified, broadcast, and multicast addresses are refused, so the proxy will not hit the PC itself or a link-local metadata address. The port is fixed at 80. Host names, embedded ports, and `x-device-port` are gone. Redirects are disabled. The address must appear in the `DEVICES` table.

That last condition is bypassable on current `main`. Finding 3 and finding 16: the device table API is unauthenticated, and [#82](https://github.com/temcocontrols/T3000Webview/pull/82) stops SQL injection without requiring a credential. An anonymous caller can insert a `DEVICES` row whose address is any other IPv4 address (a gateway, a camera, another controller) and then relay through this proxy to port 80 on that address. Private ranges are allowed on purpose, because controllers use them. The allowlist only works if the caller cannot write the allowlist.

`Url::set_path` keeps the request on the address that was checked. The query string is forwarded, which the pull request says device deploys need.

**Recommendation: Revise.** Keep the IPv4, port 80, no-redirect, and discovered-device checks. Merge only after anonymous inserts into `DEVICES` are closed (findings 3 and 16's authentication gap). Alternatively, require the per-installation credential on this proxy in the same pull request. Then merge with [#87](https://github.com/temcocontrols/T3000Webview/pull/87).
