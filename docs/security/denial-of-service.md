# Denial of service

## 30. Fault analysis loads an unbounded trend history

**Severity:** medium. Scanner location: `api/src/fdd/series.rs`.

**What it is.** Fault analysis loads every trend sample for the mapped points of a device over the caller's `range_hours`, with no cap. One request can pull a device's entire history into memory. The API process is 32-bit, where a large allocation fails the process rather than only the request. The route is also unauthenticated (finding 6).

**Pull requests.** Tests: [#101](https://github.com/temcocontrols/T3000Webview/pull/101). Fix: [#112](https://github.com/temcocontrols/T3000Webview/pull/112).

**Does the fix look sound.** The cap is sound. The query is not, once finding 18 is in the tree. `effective_range_hours` clamps the window to 31 days (`24 * 31`). Each point reads at most 2,881 rows (one extra row to set `samples_truncated`) and the handler keeps 2,880, which is two days of one-minute samples. The response tells the client it was truncated and what the cap was. The MCP tool description matches. Memory for one analysis no longer grows with the size of `TRENDLOG_DATA_DETAIL`. Several mapped points still multiply that cap. That is bounded.

The SQL text is still built with `format!` for the parent id, the start timestamp, and the limit. The parent id comes from the previous query, and the start time is formatted on the server from the clamped hour count, so this is not the injection in finding 18. [#111](https://github.com/temcocontrols/T3000Webview/pull/111) edits the same function and replaces that concatenation with parameters, without the `LIMIT`. Whichever pull request merges second will drop the other's change if the conflict is resolved by taking one side.

**Recommendation: Revise.** Rebase onto [#111](https://github.com/temcocontrols/T3000Webview/pull/111). Keep the parameterized trend query, and keep this pull request's hour clamp, `LIMIT`, and `samples_truncated` flag. Then merge with [#101](https://github.com/temcocontrols/T3000Webview/pull/101). Do not merge [#112](https://github.com/temcocontrols/T3000Webview/pull/112) against current `main` and [#111](https://github.com/temcocontrols/T3000Webview/pull/111) as two untouched pulls.
