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
| `dashboard.html` | `/t3000/dashboard` | Site summary card, zone readings with deviation, device fleet strip |
| `inputs.html` | `/t3000/inputs` | Search + filter chips, point rows, Auto/Manual switch |
| `outputs.html` | `/t3000/outputs` | Same row contract as Inputs |
| `variables.html` | `/t3000/variables` | Custom 1…5 units shown in the subtitle |
| `point.html` | — | Point detail as a full page; **Change** opens the shared range page |
| `alarms.html` | `/t3000/alarms` | Severity cards with Ack, history below |
| `trendlogs.html` | `/t3000/trendlogs` | Log list with recording state |
| `trend-chart.html` | `/t3000/trends/chart` | Gradient area chart, range chips |
| `programs.html` | `/t3000/programs` | Status-first, editing stays on the desktop |
| `schedules.html` | `/t3000/schedules` | Weekly timeline bars |
| `devices.html` | `/t3000/discover` | Device switcher, scan and add |
| `network.html` | `/t3000/network` | Firmware, RAM/PSRAM space meters, network and time |
| `settings.html` | `/t3000/settings` | Units, theme, refresh |
| `more.html` | — | Six grouped sections (Monitoring · Control · Points & data · Design · Tooling · System) as a 2-column card grid |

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
  the range picker. A row can carry its values into the page it opens through the
  link fragment (`unit.html#name=kW|code=36` → `[data-fill-field="name"]`), so one
  editor page serves every row.

## Editor pages (the edit half of each screen)

Every edit is a **route**, not a sheet: the app bar gets a back arrow (`data-back`),
the list row links to it, and the form ends in a sticky `Cancel · Save` bar.

| Page | Opened from | Writes |
|---|---|---|
| `point.html` | any point row | short label, full label, filter, Auto/Manual |
| `range.html` | point page → **Change** | range/unit code (`10K Type2 · °C · 33`) |
| `unit.html` | custom units row / **Add unit** | name, symbol, min/max |
| `user.html` | users row (`T3000`) | name, access level, password, active — always read-only |
| `holiday.html` | holidays row / **Add holiday** | day, month, year, repeat, setback override |
| `network-edit.html` | Device & network → **Edit** | IP, mask, gateway, DNS |
| `time-edit.html` | Device & network → **Edit** / **Sync clock** | NTP server, time zone, DST, phone sync |
| `reboot.html` | Device & network → **Reboot** | confirms, then restarts the panel |
| `rule.html` | FDD rule row | enabled, severity, threshold, confirm time |
| `trendlog.html` | trendlogs row | interval, ring size, recording |
| `tags.html` | haystack-tags row | tag set, apply-to-matching |
| `alarm.html` | alarm card | acknowledge, shelve, notify |
| `ack-all.html` | alarms → **Ack all** | bulk acknowledge |
| `export.html` | alarms → **Export** | range, format, contents |

`range.html` mirrors `RangeSelectionDrawer.tsx`: the full `DIGITAL_RANGES` (35 rows) and
`INPUT_ANALOG_RANGES` (31 rows) tables, split into **Digital / Analog** tabs with sticky
group headers and the PC's numbering (analog code + 30). The summary card shows the
selected range with its mode, unit (`°C` / `°F` / `Volts` …), stored code and shown number;
the number field has − / + steppers that walk the catalog, cross tab boundaries and disable
at the ends, and the Apply button always carries the chosen number. A number outside the
tables says so instead of silently doing nothing.

## Conventions the implementation must keep

- **Five bottom tabs** in a floating dock: Home · Inputs · Outputs · Variables ·
  More. The device switcher lives in the app bar, not in a drawer.
- **Pages, not sheets**, for anything that edits data. A row links to the editor
  route, the app bar's back arrow returns to the list, and the form ends in the
  sticky `Cancel · Save` bar. Nothing that changes a value pops up over the list;
  `point.html` → `range.html` is the reference pair.
- **Auto/Manual**: on = manual (`1`), grey = auto (`0`) — same polarity as the
  device (`BAC_AUTO=0`, `BAC_MANUAL=1`).
- **Design hub is the entry point** for the preview surfaces: `eez.html` opens
  HVAC schematic, Graphics and the Tstat10 simulator, and the four stay together
  as one "Design" group on More. Nothing else in the mock links into that group,
  so the hub is always one hop back.
- **Panel-owned records are shown, never edited.** A page states the record it
  cannot change with `data-lock-field="builtin"` on `<main>` and the row seeds
  `…|builtin=1` (`user.html#user=T3000|builtin=1`); `mock.js` then adds
  `.is-locked`, disables every control, and the page shows its `.lock-note`
  instead of the editing hint. With `data-lock-default` an unseeded open is
  locked too. The panel ships one account, `T3000`, so `users.html` lists it and
  nothing else — no Add user, no delete — and `user.html` ends in **Back**. The
  fixed range codes and the device's own network identity follow the same rule.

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
| More | grouped 2-column card grid — one section per domain, count/status pill on the card head; the desktop-only note is a footer row, not a card |
| Dock | 5 tabs, 1 px stroke, active tab = brand tint + brand label |
| Sheets | 14 px top radius, drag handle, flat Azure primary button |

## Status

**Shell and point flow are implemented** in `src/t3-mobile/`, and the phone
stylesheet is **generated from this mock** — `node scripts/gen-mobile-css.cjs`
reads `mock.css`, scopes every rule under `.t3m`, converts the theme blocks to
`data-theme` on that root, and writes `src/t3-mobile/styles/mobile.css`. Change
the mock, re-run the generator, and the phone cannot drift from the design.

The components use the mock's own class names (`.appbar`, `.content`, `.card`,
`.row`, `.chip`, `.kv`, `.form`, `.point-head`, `.tabstrip`, `.opt`, `.rp-*`,
`.tabbar`) and the mock's markup, screen by screen:

| Mock | Real code |
|---|---|
| app bar + device chip + dock | `layout/MobileShell.tsx`, `MobileAppBar.tsx`, `MobileDeviceChip.tsx`, `MobileDock.tsx` — the chip replaces the titles on Home, exactly like the mock's `data-chip` page |
| `home.html` | `pages/HomePageMobile.tsx` — `/t3000` and `/t3000/dashboard` render the desktop dashboard on a wide screen and this page below the mobile breakpoint |
| `inputs.html` (`outputs`, `variables`) | `features/points/components/PointList.tsx` + `PointRow.tsx` — search pill, All/Analog/Digital/Manual chips, rows with reading + unit + switch, muted note |
| `point.html` | `features/points/pages/PointPageMobile.tsx` — `/t3000/inputs/3`: point-head, Units card of kv rows (Range with **Change**, Type, Filter, Auto/Manual), Labels card, hint, sticky Cancel/Save. The reading is not editable, as the mock states |
| `range.html` | `features/points/pages/RangePageMobile.tsx` — `/t3000/inputs/3/range`: gradient summary (name, category, stored code, shown number, stepper), sticky tabs, search, grouped option list showing panel numbers (`33 · 34` for a °C/°F pair), sticky `Cancel` / `Apply · 33` |
| `more.html` | `pages/MorePageMobile.tsx` — `/t3000/more` |
| `alarms.html` | `features/alarms/pages/AlarmsPageMobile.tsx` — scope chips, **Active** section of `.alarm` cards (severity tile, title + severity badge, condition line, state pill), **History** section of plain `.row`s. No Ack button: the app has no acknowledge endpoint yet, so the card shows the state instead of a dead control |
| `devices.html` | `pages/DevicesPageMobile.tsx` — `/t3000/devices`, the phone's device picker: search, All/Online/Offline chips, `.device-card` rows with status dot, ip + state and a Selected/Online/Offline pill, and **Scan network**. The app bar's device chip is a link to this page (as in the mock), not an overlay drawer; tapping a card makes it current and returns to the page it was opened from |
| `settings.html` | not ported — see below |

Phone-only pages are wrapped in `MobileOnlyRoute`: a screen wider than the mobile
breakpoint is sent back to the list it came from instead of being shown a phone
layout inside the desktop chrome.

## Still on the old presentation

- `SettingsPageMobile` (1,700+ lines, Fluent `makeStyles`) is the **device**
  settings editor — seven tabs of network / COM / time / DynDNS / email / users /
  expansion, with a Identify / Clear / Reboot / Done footer. `settings.html` in
  this mock is a different screen (a phone preferences hub: units, appearance,
  reading toggles, device summary). Porting one to the other therefore needs the
  hub to be *added* rather than the editor rewritten, so the editor keeps its
  Fluent chrome until that screen is designed.
- Every other mock page (`network.html`, `trendlogs.html`, `programs.html`,
  `schedules.html`, `tables.html`, `graphics.html`, …) has no React counterpart
  yet: those `/t3000/*` routes still render the desktop page.

