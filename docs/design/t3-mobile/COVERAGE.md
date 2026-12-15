# Route coverage — PC app vs. mobile mock

Every route in `src/t3-react/app/router/routes.ts` (35 entries) mapped to the mock.
Verdicts:

- **native** — fits a phone as-is; the mock is the screen to build.
- **adapted** — same data, phone layout (fewer columns, an editor route instead of a drawer).
- **read-only** — the phone can show and act on it, but authoring stays on the desktop.
- **desktop** — layout is inherently wide (canvas, spreadsheet, file tree); the phone
  links to `desktop-only.html` instead of pretending.

| # | Route | PC page | Verdict | Mock file | Note |
|---|---|---|---|---|---|
| 1 | `/t3000` | HomePage | native | `home.html` | device chip, hero metric, stat strip, shortcuts |
| 2 | `/t3000/dashboard` | DashboardPage | adapted | `dashboard.html` | site summary, zone readings, fleet strip instead of widgets |
| 3 | `/t3000/inputs` | InputsPageResponsive | native | `inputs.html` | already responsive; row → `point.html` → `range.html` |
| 4 | `/t3000/outputs` | OutputsPageResponsive | native | `outputs.html` | same row contract, same range page |
| 5 | `/t3000/variables` | VariablesPageResponsive | native | `variables.html` | custom units in the subtitle; same range page |
| 6 | `/t3000/programs` | ProgramsPage | read-only | `programs.html` | status + start/stop; code editing stays on PC |
| 7 | `/t3000/schedules` | SchedulesPage | read-only | `schedules.html` | timeline bars; weekly grid editing on PC |
| 8 | `/t3000/holidays` | HolidaysPage | native | `holidays.html` | list + toggle + `holiday.html` (date, repeat, setback) |
| 9 | `/t3000/pidloops` | PIDLoopsPage | read-only | `pidloops.html` | P/I/D read; tuning on PC (desktop callout) |
| 10 | `/t3000/graphics` | GraphicsPage | read-only | `graphics.html` | floor plan preview, bound points |
| 11 | `/t3000/haystack-tags` | HaystackTagsPage | adapted | `haystack-tags.html` | search, chips, tag rows + `tags.html` (add/remove) |
| 12 | `/t3000/auto-tagging` | AutoTaggingMcpPage | adapted | `auto-tagging.html` | preview run, progress |
| 13 | `/t3000/fdd` | FddPage | adapted | `fdd.html` | open faults + ack + `rule.html` (enable, severity, threshold) |
| 14 | `/t3000/ai-assistant/mcp` | McpServerPage | adapted | `ai-assistant.html` | **chat screen**: bubbles, tool-call rows, suggestions, composer; MCP status/tools on `mcp.html` |
| 15 | `/t3000/trendlogs` | TrendLogsPage | native | `trendlogs.html` | log list + `trendlog.html` (interval, ring, recording) |
| 16 | `/t3000/trend-policy` | TrendPolicyRouteAdapterPage | desktop | `desktop-only.html` | policy matrix needs width |
| 17 | `/t3000/trends/chart` | TrendChartPage | adapted | `trend-chart.html` | gradient chart, range chips |
| 18 | `/t3000/alarms` | AlarmsPageResponsive | native | `alarms.html` | already responsive; `alarm.html`, `ack-all.html`, `export.html` |
| 19 | `/t3000/settings` | SettingsPageResponsive | native | `settings.html` | reference-style account layout |
| 20 | `/t3000/network` | NetworkPage | adapted | `netpoints.html` | remote points, not the device info page; device IP/time live in `network.html` |
| 21 | `/t3000/array` | ArrayPage | desktop | `desktop-only.html` | spreadsheet |
| 22 | `/t3000/tables` | TablesPage | read-only | `tables.html` | shape + usage, editing on PC |
| 23 | `/t3000/users` | UsersPage | read-only | `users.html` | one built-in `T3000` account (no add/delete) + session, `user.html` frozen |
| 24 | `/t3000/custom-units` | CustomUnitsPage | native | `custom-units.html` | codes 34–38 / shown 64–68 + `unit.html` |
| 25 | `/t3000/discover` | DiscoverPage | adapted | `devices.html` | scan list — the mock doubles as the picker |
| 26 | `/t3000/buildings` | BuildingsPage | adapted | `buildings.html` | building cards + zone bars |
| 27 | `/t3000/tstat10-simulator` | LegacyDesignerRedirect | adapted | `simulator.html` | LCD preview of the panel |
| 28 | `/t3000/database/config` | DatabaseConfigPage | desktop | `desktop-only.html` | connection/partition editor |
| 29 | `/t3000/developer/sync` | SyncConfigurationPage | desktop | `desktop-only.html` | developer tooling |
| 30 | `/t3000/hvac-designer` | LegacyDesignerRedirect | read-only | `hvac.html` | schematic preview, editing on PC |
| 31 | `/t3000/documentation` | DocumentationPage | desktop | `desktop-only.html` | doc browser |
| 32 | `/t3000/report` | ReportPage | adapted | *(not mocked)* | a form; low value to mock |
| 33 | `/t3000/develop/files` | FileBrowserPage | desktop | `desktop-only.html` | file tree |
| 34 | `/t3000/develop/database` | DatabaseViewerPage | desktop | `desktop-only.html` | grid |
| 35 | `/t3000/develop/transport` | TransportTesterPage | desktop | `desktop-only.html` | log stream |
| 36 | `/t3000/develop/logs` | LogsPage | desktop | `desktop-only.html` | log stream |

Plus the EEZ side, which is not in `routes.ts` but lives behind the design hub:

| Screen | Verdict | Mock file |
|---|---|---|
| Design hub (projects, deploy state) | adapted | `eez.html` |
| EEZ drawing editor (widget tree, styles, bitmaps) | desktop | `desktop-only.html` |
| Deploy / pull / baseline | adapted | `eez.html` + `devices.html` |
| LCD preview | adapted | `simulator.html` |

## What this means for the implementation

- **7 screens are already responsive** on the PC side (`*PageResponsive`) — Inputs,
  Outputs, Variables, Alarms, Settings. They only need the shell (tab bar, app bar)
  and the shared row and editor-page components; their data layers do not change.
- **11 screens reuse the same three primitives**: a search field + chips + point
  rows (`inputs`, `outputs`, `variables`, `haystack-tags`, `netpoints`, `tables`,
  `users`, `programs`, `pidloops`, `fdd`, `holidays`). One `MobileList` + row
  component covers them.
- **7 screens are read-only on the phone** and need a "open on desktop" affordance
  rather than a full editor: programs, schedules, pidloops, graphics, tables,
  hvac, eez hub. That callout is the shared `.desk-note` (programs, schedules,
  pidloops, tables). The AI assistant is different — it is a **chat** on the phone
  (`ai-assistant.html`): the panel-side MCP tools are the same ones the desktop
  exposes, so the phone only needs the message list, the tool-call rows and a
  composer.
- **13 routes should not be ported**: they are wide by nature (array, tables
  editor, develop tools, database config, sync config, documentation, trend
  policy, EEZ editor). `desktop-only.html` is the honest landing page for them.
- Every mock page links onward with a real `href`, so the navigation graph —
  including back buttons — is the one the React app should end up with.

## Navigation graph

```
Home ─┬─ Dashboard ─┬─ Inputs ─ Point page ─ Range page
      │             ├─ Outputs
      │             └─ Devices ─ Discover
      ├─ Inputs / Outputs / Variables        (bottom tabs)
      ├─ Alarms ─ History
      └─ More ─┬─ Monitoring    Alarms · FDD · Trendlogs · Trend chart
               ├─ Control       Programs · Schedules · Holidays · PID loops
               ├─ Points/data   Tables · Units · Tags · Auto-tagging · Buildings · Netpoints
               ├─ Design        Design hub (entry) · HVAC schematic · Graphics · Simulator
               ├─ Tooling       AI assistant · MCP server
               ├─ System        Dashboard · Devices · Device & network · Settings · Users
               └─ footer        Desktop-only screens (a note row, not a section)

Design hub ─┬─ HVAC schematic
            ├─ Graphics
            ├─ Tstat10 simulator
            ├─ Projects (2) ─ Simulator
            └─ Deploy state · edit on desktop ─ Desktop-only list
```
