# T3 Mobile — layout design

Review artifact for the phone layout of T3 Web (the `< 768 px` shell).
Open **`index.html`** in a browser: it shows every screen in a phone frame, and each
frame is the real page, so tabs, rows and buttons navigate for real.

Nothing here is product code — it is the reference the implementation in
`src/t3-mobile/` is built against.

## Screens

| File | Route it stands for | Notes |
|---|---|---|
| `index.html` | — | Gallery of all screens, with a dark/light switch that applies to every frame |
| `home.html` | `/t3000` | Device chip, gradient hero metric, status tiles, shortcuts, inline trend |
| `inputs.html` | `/t3000/inputs` | Search + filter chips, point rows, Auto/Manual switch |
| `outputs.html` | `/t3000/outputs` | Same row contract as Inputs |
| `variables.html` | `/t3000/variables` | Custom 1…5 units shown in the subtitle |
| `point.html` | — | Point detail as a bottom sheet over the list |
| `alarms.html` | `/t3000/alarms` | Severity cards with Ack, history below |
| `trendlogs.html` | `/t3000/trendlogs` | Log list with recording state |
| `trend-chart.html` | `/t3000/trends/chart` | Gradient area chart, range chips |
| `programs.html` | `/t3000/programs` | Status-first, editing stays on the desktop |
| `schedules.html` | `/t3000/schedules` | Weekly timeline bars |
| `devices.html` | `/t3000/discover` | Device switcher, scan and add |
| `network.html` | `/t3000/network` | Firmware, RAM/PSRAM space meters, network and time |
| `settings.html` | `/t3000/settings` | Units, theme, refresh |
| `more.html` | — | The long tail: alarms, trendlogs, programs, schedules, device, settings |

Every other route in `src/t3-react/app/router/routes.ts` has a screen here as well —
`dashboard`, `holidays`, `pidloops`, `fdd`, `haystack-tags`, `auto-tagging`,
`tables`, `custom-units`, `netpoints`, `buildings`, `users`, `eez` (design hub),
`simulator`, `hvac`, `graphics`, `ai-assistant`, plus `desktop-only.html` for the
routes that must stay on a wide screen. **`COVERAGE.md`** holds the route-by-route
verdict (native / adapted / read-only / desktop) and the navigation graph; all
internal links are verified to resolve.

## Shared files

- `mock.css` — Fluent UI v9 tokens (`webLightTheme` / `webDarkTheme`) plus the
  gradient and glass surfaces used by every page.
- `mock.js` — builds the app bar and the bottom tab bar on each page (so the shell
  is defined once), keeps the theme across pages, and wires switches, chips and
  the bottom sheet.

## Conventions the implementation must keep

- **Five bottom tabs** in a floating dock: Home · Inputs · Outputs · Variables ·
  More. The device switcher lives in the app bar, not in a drawer.
- **Sheets, not pages**, for transient choices (range, device picker, point detail).
- **Auto/Manual**: on = manual (`1`), grey = auto (`0`) — same polarity as the
  device (`BAC_AUTO=0`, `BAC_MANUAL=1`).

## Visual language

Fluent UI v9 tokens copied verbatim from `webLightTheme` / `webDarkTheme`, with
the type ramp scaled up one step for readability on a phone:

| | Rule |
|---|---|
| Colour source | Fluent v9 token values (`colorNeutralBackground1/2/3`, `colorNeutralForeground1..4`, `colorNeutralStroke1/2`, `colorBrandBackground`) — nothing invented |
| Accent | Fluent v9 `colorBrandBackground` `#0f6cbd` (`#479ef5` in dark) on every action; one gradient on the hero only (`#0f6cbd → #2b88d8`) |
| Surfaces | canvas is **near white** `#f7f9fc` (dark `#161a21`); cards pure white, no stroke, `0 1px 2px + 0 2px 8px rgba(20,42,82,.05)` — separation comes from the shadow, not the canvas colour |
| Shape | pills `999px` for search, chips, buttons and the dock · cards `16px` · hero `20px` · icon tiles `12px` |
| Icons | **one outline family, single colour** — brand for the shortcut row, neutral `#414a5a` everywhere else. No tinted squares, no coloured letter badges, no multicolour glyphs |
| Type | Fluent weights only — 500 for emphasis, 600 for headings, never 700+: title 20/26 600 · section 15/20 600 · row title 15/20 500 · body 14/20 · caption 12.5/17 · reading 17/21 600 tabular · hero 36/40 600 |
| Lists | one white card per row, 8 px apart, **no dividers, no strokes** |
| More | small-card grid (2 columns), not a list |
| Dock | 5 tabs, 1 px stroke, active tab = brand tint + brand label |
| Sheets | 14 px top radius, drag handle, flat Azure primary button |

## Status

Mock only. The plan is to rebuild the shell with `@fluentui/react-components`
(`TabList`, `Card`, `Switch`, `Drawer`/`Dialog`) and reuse the existing
`PointListRow`, folding the three per-feature `MobileRangeDrawer`s into one
shared sheet.
