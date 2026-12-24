# Message 23: APP_CONFIG

<!-- USER-GUIDE -->
`APP_CONFIG` tells the web interface who it is running inside: the product title, the exe name,
the control-DLL and log names, the version and the UI locale of **this build**.

**When to Use:**
- Showing the product name and version in the UI (title, About, Report an Issue)
- Any text or file name that must match the exe the user actually runs (a customer build can be
  named `T1111.exe` instead of `T3000.exe`)

The values are compiled into the exe from `AppConfig.props` — nothing to configure at runtime.

<!-- TECHNICAL -->

## Overview

**Action:** `APP_CONFIG` (23)
**Direction:** Web interface → host (`BacnetWebView_HandleWebViewMsg`)
**Location:** `T3000/BacnetWebView.cpp` (`case WEBVIEW_MESSAGE_TYPE::APP_CONFIG`)
**Purpose:** Return the build identity of the running exe (read-only, no payload)

## Request Format

```json
{ "action": 23 }
```

No parameters.

## Response Format

```json
{
  "action": "APP_CONFIG_RES",
  "AppOutputName": "T3000",
  "AppOutputString": "T3000",
  "AppExeOutputName": "T3000.exe",
  "AppControlDllNameString": "T3000Controls.dll",
  "AppLogNameString": "T3000.log",
  "AppTitleString": "T3000 Building Automation System",
  "AppConfigName": "T3000_config.ini",
  "AppUpdateString": "https://…",
  "Version": "2019.3.8.0",
  "Locale": 1033
}
```

| Key | Source | Meaning |
|---|---|---|
| `AppOutputName` / `AppOutputString` | `MY_NAME` | Product name (`AppOutputName` in `AppConfig.props`) |
| `AppExeOutputName` | `MY_EXE_NAME` | Exe file name, e.g. `T3000.exe` / `T1111.exe` |
| `AppControlDllNameString` | `MY_CONTROL_DLL_NAME` | .NET control DLL loaded by the shell |
| `AppLogNameString` | `MY_LOG_NAME` | Log file name |
| `AppTitleString` / `AppTitleRaw` | `MY_APP_TITLE` | Window / About title |
| `AppConfigName` / `AppConfigNameString` | `MY_CONFIG` | Per-build ini file name |
| `AppUpdateString` / `AppUpdateRaw` | `MY_UPDATE` | Update link |
| `Version` | running exe | File version (not from the props) |
| `Locale` | `GetUserDefaultUILanguage()` | Windows LCID (e.g. `1033` = en-US) |
| `IconDataUrl` | *reserved* | App icon as data URL — currently **not sent** (disabled in C++) |

The response also carries the remaining `AppConfig.props` slots (`AppUpdateDownloadLink`,
`AppControlOutputName`, `AppLogDetailRaw`, `AppScanRaw`, `AppHelpRaw`, `AppImportLowerRaw`,
`AppImportUpperRaw`, `AppBacnetRaw`, `AppLegalCopyright`). They are **empty** until the props
define a macro for them.

## Reading it from the web UI

Do **not** call the control message directly from the browser. Rust calls it once at start-up,
caches the result and serves it over HTTP (see
[`/api/app-config`](../../api-reference/system-utilities.md)):

```ts
const { source, config } = await fetch('/api/app-config').then(r => r.json());
document.title = config.AppTitleString || document.title;
```

`source` is `ffi` when the host answered and `fallback` when it did not (unit tests, `cargo run`,
an older exe). **Rule: an empty or missing field means "no value" — the UI keeps its own
default.** That way every build, branded or not, renders sensibly.

The front-end helper lives in `src/t3-react/services/appConfigService.ts` (React store:
`src/t3-react/store/appConfigStore.ts`, Vue boot file: `src/t3-vue/boot/appConfig.ts`).

## Related

- `api/src/app_config.rs` — Rust cache + `/api/app-config` endpoint
- [Build branding](../../architecture/build-branding.md) — the full `AppConfig.props` → UI chain
