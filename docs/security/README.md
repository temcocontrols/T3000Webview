# Security review of the Vulnerability Remediation pull requests

Reviewed against `main` at `60f73af1` (webview 26.1215.01) on 15 December 2026.

This folder is a review for the team leader. It does not apply the fixes. Product code is unchanged.

Scope: the 56 open pull requests in `temcocontrols/T3000Webview` whose bodies contain "Vulnerability Remediation" (pull requests 61–116). Thirty are draft test pull requests. Twenty-six are the proposed fixes. Two related fix branches exist on the remote and have no pull request. Those branches are included because they are the only proposed fixes for three of the test pull requests.

Nothing here was merged, closed, or commented on. Draft test pull requests are written to fail on current `main`. Do not merge a draft test pull request by itself.

## How to read this

Each finding says what is wrong, which pull request holds the failing tests, which pull request (or branch) holds the fix, whether that fix holds up against the diff and the current code, and one recommendation: merge, revise, or reject.

| Recommendation | Meaning |
| --- | --- |
| Merge | The fix closes the reported issue. Land the fix and its draft tests together. |
| Revise | The direction is right, but the diff as it stands does not close the issue, conflicts with another pull request, or can be bypassed. |
| Reject | Do not merge. Another pull request is the one to keep. |

## Findings

Thirty findings. Detail is in the linked notes.

| | Finding | Severity | Tests | Fix | Recommendation |
| --- | --- | --- | --- | --- | --- |
| 1 | Studio bridge runs a caller-supplied program | Critical | [#86](https://github.com/temcocontrols/T3000Webview/pull/86) | [#95](https://github.com/temcocontrols/T3000Webview/pull/95) | Merge |
| 2 | MCP device tools accept anonymous callers | Critical | [#63](https://github.com/temcocontrols/T3000Webview/pull/63) | [#74](https://github.com/temcocontrols/T3000Webview/pull/74) | Revise |
| 3 | Device control routes have no authentication | High | [#72](https://github.com/temcocontrols/T3000Webview/pull/72) | branch only, no pull request | Revise |
| 4 | Variable point updates have no authorization | High | [#65](https://github.com/temcocontrols/T3000Webview/pull/65) | same branch as 3 | Revise |
| 5 | Panel passwords, SMTP passwords, reboot, and factory reset are open | High | [#73](https://github.com/temcocontrols/T3000Webview/pull/73) | [#94](https://github.com/temcocontrols/T3000Webview/pull/94) | Revise |
| 6 | Fault-diagnostics routes have no authentication | Medium | [#103](https://github.com/temcocontrols/T3000Webview/pull/103) | branch only, no pull request | Revise |
| 7 | Developer SQL console runs arbitrary queries | High | [#66](https://github.com/temcocontrols/T3000Webview/pull/66) | [#78](https://github.com/temcocontrols/T3000Webview/pull/78) | Merge |
| 8 | Developer log deletion is unauthenticated | Medium | [#62](https://github.com/temcocontrols/T3000Webview/pull/62) | [#85](https://github.com/temcocontrols/T3000Webview/pull/85) | Revise |
| 9 | Activity-log wipe is unauthenticated | Medium | [#97](https://github.com/temcocontrols/T3000Webview/pull/97) | [#108](https://github.com/temcocontrols/T3000Webview/pull/108) | Revise |
| 10 | Shared-database configuration can be changed anonymously | High | [#61](https://github.com/temcocontrols/T3000Webview/pull/61) | none | Revise |
| 11 | Anyone on the network can spend the operator's GitHub token | Medium | [#99](https://github.com/temcocontrols/T3000Webview/pull/99) | [#116](https://github.com/temcocontrols/T3000Webview/pull/116) | Merge |
| 12 | Webview API credential is compiled into the binary | High | [#83](https://github.com/temcocontrols/T3000Webview/pull/83) | [#92](https://github.com/temcocontrols/T3000Webview/pull/92) | Merge |
| 13 | The same API credential is shipped in the web client | Medium | [#67](https://github.com/temcocontrols/T3000Webview/pull/67) | [#71](https://github.com/temcocontrols/T3000Webview/pull/71) | Reject |
| 14 | Shared-database password key is derived from the computer name | Medium | [#81](https://github.com/temcocontrols/T3000Webview/pull/81) | [#91](https://github.com/temcocontrols/T3000Webview/pull/91) | Merge |
| 15 | AI settings return the operator's model key and tool-server tokens | High | [#109](https://github.com/temcocontrols/T3000Webview/pull/109) | [#115](https://github.com/temcocontrols/T3000Webview/pull/115) | Merge |
| 16 | Device-table queries concatenate identifiers and values | High | [#64](https://github.com/temcocontrols/T3000Webview/pull/64) | [#82](https://github.com/temcocontrols/T3000Webview/pull/82) | Merge |
| 17 | Point-tag lookup concatenates the point type | High | [#96](https://github.com/temcocontrols/T3000Webview/pull/96) | [#105](https://github.com/temcocontrols/T3000Webview/pull/105) | Merge |
| 18 | Fault-detection rules concatenate fields into SQL | High | [#98](https://github.com/temcocontrols/T3000Webview/pull/98) | [#111](https://github.com/temcocontrols/T3000Webview/pull/111) | Merge |
| 19 | Studio store executes caller SQL and can attach other databases | Medium | [#69](https://github.com/temcocontrols/T3000Webview/pull/69) | [#80](https://github.com/temcocontrols/T3000Webview/pull/80) | Merge |
| 20 | Developer log viewer reads paths outside the log tree | High | [#75](https://github.com/temcocontrols/T3000Webview/pull/75) | [#79](https://github.com/temcocontrols/T3000Webview/pull/79) | Merge |
| 21 | Studio file bridge accepts absolute paths | High | [#77](https://github.com/temcocontrols/T3000Webview/pull/77) | [#89](https://github.com/temcocontrols/T3000Webview/pull/89) | Revise |
| 22 | Documentation reader joins a caller-supplied page id | Medium | [#100](https://github.com/temcocontrols/T3000Webview/pull/100) | [#113](https://github.com/temcocontrols/T3000Webview/pull/113) | Merge |
| 23 | Uploads create directories before the path is checked | Medium | [#107](https://github.com/temcocontrols/T3000Webview/pull/107) | [#114](https://github.com/temcocontrols/T3000Webview/pull/114) | Merge |
| 24 | Catalog proxy follows host names into internal addresses | Medium | [#76](https://github.com/temcocontrols/T3000Webview/pull/76) | [#90](https://github.com/temcocontrols/T3000Webview/pull/90) | Merge |
| 25 | Device REST proxy relays to any host and port | High | [#87](https://github.com/temcocontrols/T3000Webview/pull/87) | [#93](https://github.com/temcocontrols/T3000Webview/pull/93) | Revise |
| 26 | Design Hub drawing background color is written into SVG | Medium | [#68](https://github.com/temcocontrols/T3000Webview/pull/68) | [#70](https://github.com/temcocontrols/T3000Webview/pull/70) | Merge |
| 27 | Project markdown is rendered as HTML | High | [#84](https://github.com/temcocontrols/T3000Webview/pull/84) | [#88](https://github.com/temcocontrols/T3000Webview/pull/88) | Merge |
| 28 | HVAC symbol colors are spliced into SVG markup | High | [#102](https://github.com/temcocontrols/T3000Webview/pull/102) | [#106](https://github.com/temcocontrols/T3000Webview/pull/106) | Merge |
| 29 | Pasted clipboard HTML is parsed by jQuery in the live document | Medium | [#104](https://github.com/temcocontrols/T3000Webview/pull/104) | [#110](https://github.com/temcocontrols/T3000Webview/pull/110) | Merge |
| 30 | Fault analysis loads an unbounded trend history | Medium | [#101](https://github.com/temcocontrols/T3000Webview/pull/101) | [#112](https://github.com/temcocontrols/T3000Webview/pull/112) | Revise |

Notes:

- [Authentication and remote command execution](authentication.md) — findings 1–11
- [Secrets and key management](secrets.md) — findings 12–15
- [Injection](injection.md) — findings 16–19
- [Path traversal](path-traversal.md) — findings 20–23
- [Server-side request forgery](ssrf.md) — findings 24–25
- [Cross-site scripting](xss.md) — findings 26–29
- [Denial of service](denial-of-service.md) — finding 30

## Do not merge these as independent pulls

These edit the same files in incompatible ways. Rebase, do not rely on a textual merge.

- `api/src/auth.rs`, `src/lib/shared/utils/api.js`, and `src/lib/vue/api.js`: [#71](https://github.com/temcocontrols/T3000Webview/pull/71) and [#92](https://github.com/temcocontrols/T3000Webview/pull/92). Keep [#92](https://github.com/temcocontrols/T3000Webview/pull/92). [#94](https://github.com/temcocontrols/T3000Webview/pull/94) and `cursor/require-auth-device-writes-5833` also edit `auth.rs` and still trust the compiled credential.
- `api/src/eez_studio/mod.rs`: [#80](https://github.com/temcocontrols/T3000Webview/pull/80), [#89](https://github.com/temcocontrols/T3000Webview/pull/89), [#90](https://github.com/temcocontrols/T3000Webview/pull/90), [#93](https://github.com/temcocontrols/T3000Webview/pull/93), and [#95](https://github.com/temcocontrols/T3000Webview/pull/95). Land [#95](https://github.com/temcocontrols/T3000Webview/pull/95) first. [#89](https://github.com/temcocontrols/T3000Webview/pull/89) was branched while the command endpoint still existed and will resurrect it if the conflict is resolved the wrong way.
- `api/src/local_operator.rs`: [#85](https://github.com/temcocontrols/T3000Webview/pull/85) and [#108](https://github.com/temcocontrols/T3000Webview/pull/108) each add a different module with the same name. Keep the Host-and-Origin check from [#108](https://github.com/temcocontrols/T3000Webview/pull/108) and apply it to both call sites.
- `api/src/fdd/series.rs`: [#111](https://github.com/temcocontrols/T3000Webview/pull/111) parameterizes the trend query. [#112](https://github.com/temcocontrols/T3000Webview/pull/112) adds a row cap but leaves the query concatenated. Take both behaviors.
- `api/src/server.rs` listener setup: [#80](https://github.com/temcocontrols/T3000Webview/pull/80), [#85](https://github.com/temcocontrols/T3000Webview/pull/85), [#92](https://github.com/temcocontrols/T3000Webview/pull/92), and [#108](https://github.com/temcocontrols/T3000Webview/pull/108) all enable peer addresses on the listener. The one-line change matches. The surrounding route edits do not.

## Recommended order

1. Merge [#95](https://github.com/temcocontrols/T3000Webview/pull/95) with [#86](https://github.com/temcocontrols/T3000Webview/pull/86). This removes the unauthenticated program-execution route. Rebase the other studio-bridge pull requests onto it before merging them.
2. Merge [#92](https://github.com/temcocontrols/T3000Webview/pull/92) with [#83](https://github.com/temcocontrols/T3000Webview/pull/83). Reject [#71](https://github.com/temcocontrols/T3000Webview/pull/71). Until this lands, every later check that compares `Authorization` to the compiled credential is satisfied by a value that ships with the product. [#67](https://github.com/temcocontrols/T3000Webview/pull/67) should be re-run against [#92](https://github.com/temcocontrols/T3000Webview/pull/92), not against [#71](https://github.com/temcocontrols/T3000Webview/pull/71).
3. Revise, then merge, the route gates that still call the old credential check: [#94](https://github.com/temcocontrols/T3000Webview/pull/94), and the two branches that have no pull request (`cursor/require-auth-device-writes-5833` for [#65](https://github.com/temcocontrols/T3000Webview/pull/65) and [#72](https://github.com/temcocontrols/T3000Webview/pull/72), and `cursor/fdd-routes-require-auth-34cf` for [#103](https://github.com/temcocontrols/T3000Webview/pull/103)). Rebase them onto [#92](https://github.com/temcocontrols/T3000Webview/pull/92) and stop the client from sending a build-time credential.
4. Revise [#74](https://github.com/temcocontrols/T3000Webview/pull/74) so `/api/mcp/current-device` requires the same token, and so the token file is not stored where `api/src/t3_develop/file_browser/routes.rs` can read it. Then merge it with [#63](https://github.com/temcocontrols/T3000Webview/pull/63).
5. Merge the injection fixes that are already sound: [#78](https://github.com/temcocontrols/T3000Webview/pull/78), [#82](https://github.com/temcocontrols/T3000Webview/pull/82), [#105](https://github.com/temcocontrols/T3000Webview/pull/105), [#111](https://github.com/temcocontrols/T3000Webview/pull/111), and [#80](https://github.com/temcocontrols/T3000Webview/pull/80), each with its draft tests. [#82](https://github.com/temcocontrols/T3000Webview/pull/82) does not authenticate the table API. That is finding 3.
6. Rebase [#112](https://github.com/temcocontrols/T3000Webview/pull/112) onto [#111](https://github.com/temcocontrols/T3000Webview/pull/111) so the trend query is both parameterized and capped, then merge it with [#101](https://github.com/temcocontrols/T3000Webview/pull/101).
7. Merge the path fixes that are already sound: [#114](https://github.com/temcocontrols/T3000Webview/pull/114), [#113](https://github.com/temcocontrols/T3000Webview/pull/113), and [#79](https://github.com/temcocontrols/T3000Webview/pull/79), with their tests. Revise [#89](https://github.com/temcocontrols/T3000Webview/pull/89) before merging it: a folder chosen in the native picker becomes readable and writable by any network caller.
8. Merge [#90](https://github.com/temcocontrols/T3000Webview/pull/90) with [#76](https://github.com/temcocontrols/T3000Webview/pull/76). Hold [#93](https://github.com/temcocontrols/T3000Webview/pull/93) until finding 3 is fixed, because an anonymous caller can insert a row into `DEVICES` and the proxy will then relay to that address.
9. Replace the two `local_operator` modules with the one from [#108](https://github.com/temcocontrols/T3000Webview/pull/108), and use it for both developer-log deletion ([#85](https://github.com/temcocontrols/T3000Webview/pull/85)) and activity-log wipe ([#108](https://github.com/temcocontrols/T3000Webview/pull/108)).
10. Merge [#91](https://github.com/temcocontrols/T3000Webview/pull/91) with [#81](https://github.com/temcocontrols/T3000Webview/pull/81). This does not close finding 10. That configuration API still has no authentication and no fix pull request.
11. Merge the cross-site scripting fixes: [#70](https://github.com/temcocontrols/T3000Webview/pull/70), [#88](https://github.com/temcocontrols/T3000Webview/pull/88), [#106](https://github.com/temcocontrols/T3000Webview/pull/106), and [#110](https://github.com/temcocontrols/T3000Webview/pull/110), each with its tests.
12. Merge [#115](https://github.com/temcocontrols/T3000Webview/pull/115) with [#109](https://github.com/temcocontrols/T3000Webview/pull/109), and [#116](https://github.com/temcocontrols/T3000Webview/pull/116) with [#99](https://github.com/temcocontrols/T3000Webview/pull/99).

After that, three scanner findings on this repository still have no pull request, and one gap showed up while reading the fixes:

- Arbitrary file read through screenshot paths in `api/src/support/routes.rs`. [#116](https://github.com/temcocontrols/T3000Webview/pull/116) does not change that path.
- Server-side request forgery in the AI assistant connection test and in caller-supplied assistant URLs, both in `api/src/ai/routes.rs`. [#115](https://github.com/temcocontrols/T3000Webview/pull/115) only stops the settings response from returning stored keys.
- The developer file browser (`/api/develop/files/list` and `/api/develop/files/read`) is unauthenticated and can read files under the T3000 runtime directory, including the AI assistant data directory. That undercuts a token or settings file stored there. No remediation pull request covers it.

## Counts

- 56 open Vulnerability Remediation pull requests reviewed (30 draft test, 26 fix).
- 30 findings grouped above.
- 18 merge, 11 revise, 1 reject.
- Findings 3, 4, 6, and 10 have no fix pull request. Findings 3, 4, and 6 have a fix branch only.
