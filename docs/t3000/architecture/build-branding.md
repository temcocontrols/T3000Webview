# Build Branding — from `AppConfig.props` to the Web UI

One source of truth for "what is this build called": `AppConfig.props` in the C++ shell. Nothing
in Rust or in the web UI hard-codes `T3000` for display purposes any more.

## The chain

```
AppConfig.props  ──►  MY_* macros (compiled into the exe)
                         │
                         ▼
        control message 23  APP_CONFIG  ──►  APP_CONFIG_RES (JSON)
                         │                     BacnetWebView.cpp
                         ▼
        Rust: api/src/app_config.rs   (cached once per process, retried at startup)
                         │
                         ▼
        GET /api/app-config           ──►  { source: "ffi" | "fallback", config: { … } }
        POST /api/app-config/refresh
                         │
                         ▼
        Web UI: appConfigService.ts → appConfigStore (React) / boot/appConfig (Vue)
```

## Property → macro → key → where the UI uses it

| `AppConfig.props` property | Macro | `APP_CONFIG_RES` key | UI use |
|---|---|---|---|
| `AppOutputName` | `MY_NAME` | `AppOutputName` / `AppOutputString` | product name in About / Report |
| `AppExeOutputName` | `MY_EXE_NAME` | `AppExeOutputName` | "back to `<exe>`" hints, support bundles |
| `AppControlDllName` | `MY_CONTROL_DLL_NAME` | `AppControlDllNameString` | diagnostics |
| `AppLogName` | `MY_LOG_NAME` | `AppLogNameString` | exported log file names |
| `AppTitle` | `MY_APP_TITLE` | `AppTitleString` | `document.title`, About dialog |
| `AppConfigName` | `MY_CONFIG` | `AppConfigName` / `AppConfigNameString` | settings/ini pickers |
| `AppUpdate` | `MY_UPDATE` | `AppUpdateString` | update link |
| — | running exe | `Version` | About dialog, Report an Issue |
| — | `GetUserDefaultUILanguage()` | `Locale` | default i18n language |

## Behaviour rules

1. **Empty means "keep the default".** A property without a macro (or an exe that does not answer
   action 23) sends an empty string; the UI keeps its own value. No hard dependency on the host.
2. **`source` tells you where the answer came from** — `ffi` (the host replied), `fallback` (it did
   not: unit tests, `cargo run`, an older exe). The fallback fills only the exe name, taken from
   the running process (`host::app_name()`), everything else stays empty.
3. **Resolved once per process.** The values cannot change while the exe runs, so Rust caches the
   first successful answer; `POST /api/app-config/refresh` forces a re-read.
4. **The UI never calls action 23 directly.** Going through `/api/app-config` avoids a serialised
   FFI round-trip on every page load and hides the FFI warm-up window right after launch.

## Adding a new property

1. Add the property to `AppConfig.props` (C++) and emit it in `case WEBVIEW_MESSAGE_TYPE::APP_CONFIG`.
2. Rust: nothing to do — the object is forwarded as-is (`config` keeps whatever keys the host sent).
3. Front-end: read it through `appConfigString(config, 'NewKey')`, with a default for the empty case.
4. This table + `docs/t3000/building-platform/control-messages/message-23-app-config.md`.

## Files

| file | role |
|---|---|
| `api/src/app_config.rs` | FFI read (action 23), cache, `GET /api/app-config`, `POST /api/app-config/refresh`, start-up prefetch |
| `api/src/lib.rs` | spawns `app_config::prefetch()` at start-up |
| `api/src/server.rs` | merges `app_config_routes()` into the T3 router |
| `src/t3-react/services/appConfigService.ts` | fetch + `sessionStorage` cache + helpers |
| `src/t3-react/store/appConfigStore.ts` | zustand store, sets `document.title` |
| `src/t3-vue/boot/appConfig.ts` | classic Vue boot file (title) |
| `quasar.config.js` | registers the boot file |
