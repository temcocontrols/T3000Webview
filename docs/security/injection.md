# Injection

Four findings. Three are SQL concatenation in request fields. One is a store endpoint that runs the caller's SQL. The developer SQL console is finding 7 in [authentication](authentication.md), because the fix removes the endpoint rather than parameterizing it.

## 16. Device-table queries concatenate identifiers and values

**Severity:** high. Scanner location: `api/src/t3_device/routes.rs`. The same pull request also covers the medium finding "SQL injection through unsanitized serial in device capacity lookup" in that file. There is no separate pull request for the serial finding.

**What it is.** Table names, search strings, and serial numbers are interpolated into `SELECT`, `INSERT`, `UPDATE`, and `DELETE`. A crafted value changes the query. The capacity lookup interpolates the serial into `DEVICES`, `INPUTS`, `OUTPUTS`, and `VARIABLES` the same way. The routes are also unauthenticated; that is finding 3, and this pull request does not fix it.

**Pull requests.** Tests: [#64](https://github.com/temcocontrols/T3000Webview/pull/64). Fix: [#82](https://github.com/temcocontrols/T3000Webview/pull/82).

**Does the fix look sound.** Yes for the SQL. Table names used in the generic CRUD path must match `get_valid_table_names()` exactly, and only that constant is concatenated. Search text and serials are bound parameters. Insert and update column names must match a column the database reports for that table, and the name must be alphanumeric or underscore. Values are bound. The MSSQL helpers in `api/src/server_db/mssql_generic_crud.rs` already reject a table that is not on their own allowlist; this pull request does not weaken that. `count_records` still concatenates the table name and binds the serial. Its callers pass fixed names (`PROGRAMS`, `SCHEDULES`, `INPUTS`, and the other capacity tables), not the request path.

`PRAGMA table_info` and `SELECT * FROM {table}` still concatenate, after the allowlist. That is the usual pattern when the server cannot bind an identifier. `LIMIT` and `OFFSET` are numbers the server computed from the page parameters.

**Recommendation: Merge** with [#64](https://github.com/temcocontrols/T3000Webview/pull/64). Do not treat the table API as authenticated afterward. The pull request title says unauthenticated clients can no longer read or rewrite the database. The diff does not add an auth check.

## 17. Point-tag lookup concatenates the point type

**Severity:** high. Scanner location: `api/src/haystack/tags_service.rs`.

**What it is.** `get_point_tags` and `search_points` put the point type, tag names, and serial numbers into the SQL text in quotes. A point type that breaks out of those quotes can read other rows, including controller password columns. The pull request title describes that outcome.

**Pull requests.** Tests: [#96](https://github.com/temcocontrols/T3000Webview/pull/96). Fix: [#105](https://github.com/temcocontrols/T3000Webview/pull/105).

**Does the fix look sound.** Yes for those two queries. Serials, point types, and tag names are bound with `?` placeholders. The `IN` lists are placeholders, not quoted literals.

`reseed_standard_tags` in the same file still builds `INSERT` statements by doubling single quotes around `def` and `doc` from a defs document. That is not the lookup the finding describes, and quote doubling is a weaker control than parameters. It is leftover, not a bypass of the lookup fix.

**Recommendation: Merge** with [#96](https://github.com/temcocontrols/T3000Webview/pull/96). Parameterize `reseed_standard_tags` in a follow-up if that document can come from outside the repo.

## 18. Fault-detection rules concatenate fields into SQL

**Severity:** high. Scanner location: `api/src/fdd/rules.rs`.

**What it is.** Rule create, update, delete, import, and finding queries interpolate rule ids and text fields into SQL, with single quotes doubled on some paths and not on others. The routes are unauthenticated (finding 6).

**Pull requests.** Tests: [#98](https://github.com/temcocontrols/T3000Webview/pull/98). Fix: [#111](https://github.com/temcocontrols/T3000Webview/pull/111).

**Does the fix look sound.** Yes. Inserts, updates, deletes, list filters, and finding persistence use bound parameters. `UPDATE` column clauses are fixed strings chosen in code; only the values are caller data. `SELECT` column lists are the constant `SELECT_COLS`. `get_rules` builds an `IN` list of `?` markers. The same diff parameterizes the trend-history query in `api/src/fdd/series.rs`. [#112](https://github.com/temcocontrols/T3000Webview/pull/112) edits that function too and still concatenates it. Take this version of the SQL and put finding 30's row cap on top.

The diff does not require a credential. Finding 6 is still required.

**Recommendation: Merge** with [#98](https://github.com/temcocontrols/T3000Webview/pull/98), then rebase [#112](https://github.com/temcocontrols/T3000Webview/pull/112) onto it.

## 19. Studio store executes caller SQL and can attach other databases

**Severity:** medium. Scanner location: `api/src/eez_studio/mod.rs`.

**What it is.** The studio store endpoint runs SQL from the request against `storage.db`. There is no authentication. A statement that `ATTACH`es another file can read or write any SQLite database the process can open. The current code tries to block that by searching the script text for `ATTACH` and `DETACH`, which a comment or a split keyword bypasses.

**Pull requests.** Tests: [#69](https://github.com/temcocontrols/T3000Webview/pull/69). Fix: [#80](https://github.com/temcocontrols/T3000Webview/pull/80).

**Does the fix look sound.** Yes for the two things the finding names: network callers, and other database files. The handler requires a loopback peer and, when `Origin` is present, a loopback origin. No recorded peer is a refusal. `sqlite3_limit` sets `SQLITE_LIMIT_ATTACHED` to 0 on the store connection, so attach fails in SQLite instead of in a text filter. The tests cover mapped IPv4 loopback, a cross-site origin, and attach statements that would have slipped past a keyword search. The listener records peer addresses.

What a loopback caller can still do is run SQL inside `storage.db`. That is the studio's own database, and the endpoint exists to do that for the local UI. A page loaded from another loopback port has a loopback origin, so it can call the store too. `T3000_MCP_TOKEN`-style separation is not applied here. This pull request conflicts with the other edits to `eez_studio/mod.rs`. Rebase it onto [#95](https://github.com/temcocontrols/T3000Webview/pull/95).

**Recommendation: Merge** with [#69](https://github.com/temcocontrols/T3000Webview/pull/69) after that rebase.
