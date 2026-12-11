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

## Shared files

- `mock.css` — Fluent UI v9 tokens (`webLightTheme` / `webDarkTheme`) plus the
  gradient and glass surfaces used by every page.
- `mock.js` — builds the app bar and the bottom tab bar on each page (so the shell
  is defined once), keeps the theme across pages, and wires switches, chips and
  the bottom sheet.

## Conventions the implementation must keep

- **Five bottom tabs**: Home · Inputs · Outputs · Variables · More. The device
  switcher lives in the app bar, not in a drawer.
- **Sheets, not pages**, for transient choices (range, device picker, point detail).
- **Auto/Manual**: on = manual (`1`), grey = auto (`0`) — same polarity as the
  device (`BAC_AUTO=0`, `BAC_MANUAL=1`).
- **Spacing**: 8 px layout grid, 12/14/16/20/34 px type, two weights, one card
  radius, one shadow. Minimum touch target 44 px; point rows 64 px.

## Status

Mock only. The plan is to rebuild the shell with `@fluentui/react-components`
(`TabList`, `Card`, `Switch`, `Drawer`/`Dialog`) and reuse the existing
`PointListRow`, folding the three per-feature `MobileRangeDrawer`s into one
shared sheet.
