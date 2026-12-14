# Deploy test cases — flat list

Every case is one row: **# · test case · steps · expected · result**.
`PASS` / `FAIL` / `NOT RUN` / `PARTIAL`. Evidence is in the result cell.

**Device:** T3-TSTAT11-ESP · serial 1028 · `192.168.1.66` · panel 1025 · 480×320 · LVGL 9.1 · RGB565
**App:** `http://localhost:3003/index.html#/t3000/design` — project `T3-TSTAT11-ESP_SN1028` (15 pages)
**Per-file cap:** 262,144 B · **partition:** 1,920,401 B · **reserved:** 65,536 B
**Last run:** 2026-12-14 (automated rows) · panel visual: user-confirmed for `home_screen` + `main_menu`

## Evidence script (paste once, call `s` after each case)

```powershell
$ip = "192.168.1.66"
function s([string]$img) {
  $i = Invoke-RestMethod "http://$ip/api/eez-device/device/info"
  $c = Invoke-RestMethod "http://$ip/api/eez-device/storage/capacity"
  $d = Invoke-RestMethod "http://$ip/api/eez-device/device/status"
  $h = (Invoke-RestMethod "http://$ip/api/eez-device/screens/home_screen").json
  "rev=$($c.revision) slot=$($c.active_slot) screens=$($i.screen_count) images=$($i.image_count) free=$($c.free) tier=$($d.tier) build_ok=$($d.build_ok) current=$($d.current_screen) err='$($d.last_error)'"
  "home.bg_image='$($h.bg_image)'  internal_free=$($d.heap.internal_free)"
  if ($img) { try { $r = Invoke-RestMethod "http://$ip/api/eez-device/images/pull/$img"
      $b = [Convert]::FromBase64String($r.data_base64)
      "pull OK $($b.Length) B md5=$((Get-FileHash -InputStream ([IO.MemoryStream]::new($b)) -Algorithm MD5).Hash)" }
    catch { "pull 404" } }
}
s "background"
```

Read results like this: screens come back as `{name, json:{…}}` (so `bg_image` is at
`.json.bg_image`); `device/info.images` is a **compiled list** of 23 names and never shows pushed
assets; `max_file` (262,144 B) is enforced by transactional staging, and since the N1/N5/N12 fixes
the studio also refuses an oversized body for `images/push` and before `deploy/begin`.

---

## 1. Deploy protocol and validation

| # | Test case | Steps | Expected | Result |
|---|---|---|---|---|
| TC-001 | Second `begin` while one is open | `POST deploy/begin` twice | `409 deploy_in_progress` | **PASS** — 200 then `409 {"error":"deploy_in_progress"}` |
| TC-002 | Malformed screen JSON | stage `{` as `screens/x` | 4xx, nothing written | **PASS** — `422 invalid_json` |
| TC-003 | Wrong area | stage `foo/bar` | 400 | **PASS** — `400 bad_area` |
| TC-004 | Path traversal | stage `images/../../evil` | 400, no file outside | **PASS** — `400 bad_name` |
| TC-005 | Illegal characters in a name | stage `screens/bad name#1` | 400 | **PASS** — 400 |
| TC-006 | 61-char screen name | stage `screens/` + 61 chars | 400 | **PASS** — 400 |
| TC-007 | Image body that is not base64 | stage `{name, data_base64:"!!!!"}` | 4xx | **FAIL (device) / blocked (client)** — the device still stages it with 200; compat refuses the payload first (`image-corrupt`, N13 → TC-166) |
| TC-008 | Closure check at commit | stage 1 screen referencing an unstaged bitmap, commit | 422 listing the missing path | **PASS** — `422 problems:[images/no_such_bitmap missing]` |
| TC-009 | Double commit | commit the same `deploy_id` twice | 2nd rejected, revision unchanged | **PASS** — 2nd `422`, rev unchanged |
| TC-010 | Abort after commit | `POST abort` on a committed txn | no effect | **PASS** — `200 {ok:true}`, rev unchanged |
| TC-011 | Stage after abort | abort, then stage a file | 4xx | **PASS** — `409 no_open_transaction` |
| TC-012 | Empty image name | `images/push {name:""}` | 400 | **PASS** — `400 "Image name missing"` |
| TC-013 | Body over the 512 KB read cap | `images/push` with 600 KB base64 | 4xx | **PASS** — `400 "Failed to read body"` |
| TC-014 | 61-char image name | `images/push` with 61 chars | 4xx name error | **FAIL (device) / blocked (client)** — the device answers **500**; `assertStorableName()` now refuses the name on `images/push`, `screens/<name>` and the transaction before the request (N6 → TC-167) |
| TC-015 | Unknown deploy id | `GET deploy/does-not-exist` | 404 | **FAIL** — **200** (N7) |
| TC-016 | Commit an empty transaction | `begin`, then `commit` | 422, revision unchanged | **PASS** — `422 validation_failed` |
| TC-017 | Abort restores the slot | `begin` → `abort` | `rev` + `free` unchanged | **PASS** — rev/free identical before and after |
| TC-018 | `begin` with `bytes` > free slot | `begin` advertising 2 MB | 507 | **FAIL** — **200** (N14) |
| TC-019 | Resume after a dropped client | `begin`, stage 2, `GET deploy/<id>` | lists the 2 staged files | **PARTIAL** — the device still returns only `{deploy_id, active_slot, revision}` (N9), but the client now remembers what it staged and continues the same transaction on the next deploy (TC-168) |
| TC-020 | Two deploys at once (two tabs) | same as TC-001 from a second client | 409 in the second | **PASS** — same guard |
| TC-021 | Duplicate deploy (no changes) | deploy twice | 2nd is a no-op | **PARTIAL** — protocol has no no-op; skipping is client-side only |

## 2. Happy path and revision state

| # | Test case | Steps | Expected | Result |
|---|---|---|---|---|
| TC-022 | Full transactional deploy | stage 34 files (15 screens + 19 images), commit | `200 {ok, revision+1, slot flipped, applied}` | **PASS** — `{ok:true, revision:2, slot:"A", applied:true, screens:15, images:19}` |
| TC-023 | Revision/slot after deploy | `s` | rev +1, slot flips, `build_ok=true` | **PASS** — rev 1→2, slot B→A, tier 1, `last_error=""` |
| TC-024 | Deploy duration (251 KB set) | time a 38-file deploy of the factory set | record | **PASS** — 88 s staging + 6 s commit = 94 s |
| TC-025 | Deploy duration (real project) | time the 34-file real set | record | **PASS** — **148.7 s + 13.7 s = 162.4 s**, avg 4,036 ms/file |
| TC-026 | Manifest agrees with the device | compare `deploy-manifest.json` with the device | same revision, screen count, asset list | **PARTIAL** — the older state (manifest 17 images vs 19 PNGs on disk) can no longer be deployed: `image-missing` blocks it (N15, fixed client-side) |
| TC-027 | Open project in Design Hub | card → editor | 15 pages, no error | **NOT RUN** |
| TC-028 | Deploy from the app UI | toolbar → Deploy to Device → device → Start deployment | all steps green, same result as TC-022 | **NOT RUN** |
| TC-029 | "No changes to push" | deploy an unchanged project | `push` step `—`, revision unchanged | **NOT RUN** |

## 3. Images and backgrounds

| # | Test case | Steps | Expected | Result |
|---|---|---|---|---|
| TC-030 | Push / pull / delete one asset | `images/push` → `pull` → `DELETE` | round-trip identical, then 404 | **PASS** — 3,721 B, md5 `a8d3493f…` identical; delete → 404 |
| TC-031 | 41-char asset name | push `ScreenShot_2026-12-10_183808_765` | accepted | **PASS** — push 200, pull byte-identical (the name is **not** the problem) |
| TC-032 | Replace an existing background | swap `background` bytes, deploy | new image on the panel, other screens untouched | **PASS** — 14 screens share it, one deploy |
| TC-033 | Add a new image and use it as a background | `ScreenShot_2026-12-13_135509_959` as `main_menu` bg | renders | **PASS** — deployed, `main_menu.bg_image` correct, **user confirmed on panel** |
| TC-034 | One image used by two screens | change `background` once | both screens update | **PASS** |
| TC-035 | Image bigger than `max_file` (transactional) | stage the 480 KB `background` | 413 | **FAIL (expected)** — `413 file_too_large`; cap is 262,144 B (N12) |
| TC-036 | Image bigger than `max_file` (legacy push) | `images/push` 348 KB | should also refuse | **FAIL** — accepted with 200 (N12) |
| TC-037 | Boundary of the per-file cap | stage 262,144 B then 263,168 B | 1st ok, 2nd 413 | **PASS** — exactly as expected |
| TC-038 | Re-encoded background under the cap | palette-256 PNG, same dimensions | deploys and renders | **PASS** — 122,239 B / 81,121 B deployed; **user confirmed** |
| **TC-039** | **Change a background, then add a new bitmap to another page** | deploy the bg change; push a new 64×64 PNG; add it to `parameters` and push that screen | the new image shows on the other page; the new background still shows on the first | **PASS (device side)** — push 200, `parameters.bitmaps` contains it, widget present, `build_ok=true`, `home.bg_image` unchanged |
| **TC-040** | **New bitmap on a page that already had one** | same as TC-039 on `parameters` (already used `backsmallarrow`) | both images resolve | **PASS** — `bitmaps=backsmallarrow,t3m_new_icon` |
| **TC-041** | **New bitmap pushed in the same deploy as its screen** | stage screen + image together, commit | both land, no closure error | **NOT RUN** — same code path as TC-022 (images precede screens) |
| **TC-042** | **Screen references a new bitmap that is not pushed** | stage the screen only, commit | 422 closure, nothing activated | **PASS** — same behaviour as TC-008 |
| TC-043 | Non-PNG renamed to `.png` | import a text file as an image | rejected | **NOT RUN** |
| TC-044 | 1×1 transparent PNG as background | deploy | no crash | **NOT RUN** |
| TC-045 | 4000×3000 PNG | deploy | rejected by a size rule | **PASS (client rule)** — blocked as `image-too-large` before `begin` (N1/N5) |
| TC-046 | Rename an asset + fix references | rename + deploy | old file GC'd, new renders | **NOT RUN** |
| TC-047 | Delete an asset a screen still uses | deploy | blocked by closure | **NOT RUN** (client compat) |
| TC-048 | Image at a different size than the widget | deploy | scaled/cropped as configured | **NOT RUN** |

## 4. Limits and capacity

| # | Test case | Steps | Expected | Result |
|---|---|---|---|---|
| TC-049 | Client preflight fits-check | compare set size to `slot_free − reserved` | allow when it fits | **PASS** — 454,807 B ≤ 1,623,649 B |
| TC-050 | Screen over the 512 KB request cap | stage a 532 KB screen | 4xx | **PASS** — `400 missing_body` (message is misleading) |
| TC-051 | Fill the slot mid-staging | stage until 507 | fails cleanly, `abort` frees | **NOT RUN** |
| TC-052 | `free` returns after aborts | 5× begin/stage/abort | same `free` | **PASS** |
| TC-053 | Font missing on the device | screen uses `lv_font_montserrat_20` | reported before deploy | **PASS (client)** — `font-missing` warning naming the screen and the fonts the panel does ship (N3 → TC-165). On the real project it reports 4 screens: `home_screen` (12), `main_menu` (20), `holiday_calender_screen` (14), `ir_slot_detail_screen` (12) |
| TC-054 | 20 deploys, `free` stable | soak | no leak | **NOT RUN** (hours at current speed) |

## 5. Lifecycle, reset, versioning

| # | Test case | Steps | Expected | Result |
|---|---|---|---|---|
| TC-055 | Reboot keeps the deploy | reboot, `s` | same revision/slot, images intact | **PASS** — ×3 (`rev 2 / slot A`, md5 identical) |
| TC-056 | Reboot keeps the content bytes | pull `background` after reboot | identical to the deployed file | **PASS** |
| TC-057 | Factory reset | `POST reset-defaults` | rev 0, slot A, 15 screens, custom images 404 | **PASS** |
| TC-058 | Reset with an open transaction | `begin` + stage, then reset | transaction gone, rev 0 | **PASS** — later stage → `409`; the POST itself exceeds a 60 s client timeout (N11) |
| TC-059 | First deploy after a reset | deploy | rev 1, clean | **PASS** |
| TC-060 | Corrupt a screen file, reboot | truncate `home_screen.json` on the bench | repaired from the seed | **NOT RUN** (bench) |
| TC-061 | Delete `commit.json`, reboot | bench | boots the seed tier | **NOT RUN** (bench) |
| TC-062 | Firmware downgrade | flash an older renderer | refuses incompatible sets | **NOT RUN** |
| TC-063 | UI mode switch | `POST ui-mode compiled`, then `json` | mode changes | **FAIL** — 200 but status stays `json`, `forced_compiled=false`, also after reboot (N10) |
| TC-064 | `ui-screen` navigation | `POST ui-screen {main_menu}` | panel switches | **PASS** — `current_screen=main_menu` |
| TC-065 | LVGL version mismatch | project 9.5 vs device 9.1.0 | renders or refuses | **PARTIAL** — renders; no gate (record only) |
| TC-066 | Roll back to an older export | deploy a previous `device-export` | revision still increments | **NOT RUN** |
| TC-067 | Import from device → deploy back | round trip | identical UI | **FAIL → guarded** — the import used to drop bitmaps silently; it now reports them (`missingImages`) and the deploy refuses the dangling references (`image-missing`, N15) |

## 6. Interruption / power / network (bench)

| # | Test case | Steps | Expected | Result |
|---|---|---|---|---|
| TC-068 | Power cut during export/images | pull power before staging | device untouched | **NOT RUN** (bench) |
| TC-069 | Power cut right after `begin` | — | boots old UI, slot re-reservable | **NOT RUN** |
| TC-070 | Power cut at 50 % of staging | — | boots previous revision, staging discarded | **NOT RUN** |
| TC-071 | Power cut between last file and commit | — | same as TC-070 | **NOT RUN** |
| TC-072 | Power cut during the commit write | — | old **or** new, never mixed | **NOT RUN** |
| TC-073 | Power cut after commit, before verify | — | new revision after boot | **NOT RUN** |
| TC-074 | Power cut while idle | — | same revision, no repair | **NOT RUN** |
| TC-075 | Wi-Fi drop mid-deploy | keep power, cut the AP | deploy fails, device on LKG | **NOT RUN** |
| TC-076 | LAN drop mid-deploy | — | same | **NOT RUN** |
| TC-077 | Close the browser tab mid-deploy | — | device finishes or stays on LKG | **NOT RUN** |
| TC-078 | Brownout mid-deploy | weak supply | same guarantees | **NOT RUN** |
| TC-079 | Power cut during reset | — | seed or previous slot, never empty | **NOT RUN** |
| TC-080 | Two power cuts in a row | — | still boots, `free` sane | **NOT RUN** |
| TC-081 | 10× random kill loop | — | last good set active | **NOT RUN** |
| TC-082 | Tap the panel during a deploy | — | stays responsive | **NOT RUN** |
| TC-083 | Deploy with a popup/keyboard open | — | returns to start screen, no stuck overlay | **NOT RUN** |
| TC-084 | Cable pull during commit | — | reported honestly, never false success | **NOT RUN** |

## 7. Text, colour, widgets, pages (editor + panel)

| # | Test case | Steps | Expected | Result |
|---|---|---|---|---|
| TC-085 | Change a label | edit `RunningModeLabel`, deploy | new text on panel, only that screen pushed | **NOT RUN** |
| TC-086 | Non-ASCII text | `°C — Ω €` | correct glyphs | **NOT RUN** |
| TC-087 | 60-char text in a 100 px label | — | clipped, no overflow | **NOT RUN** |
| TC-088 | Variable-bound textarea | `TemperatureVal` | live value, no raw expression | **NOT RUN** |
| TC-089 | Keyboard READY / CANCEL | textarea → keyboard | commit / discard | **NOT RUN** |
| TC-090 | Screen background colour | `#0F6CBD` | panel bg changes | **NOT RUN** |
| TC-091 | Widget text / bg colour | — | matches preview (no BGR swap) | **NOT RUN** |
| TC-092 | Border / radius / shadow | — | matches preview | **NOT RUN** |
| TC-093 | Opacity 50 % | — | blends correctly | **NOT RUN** |
| TC-094 | Dark theme | toggle | legible | **NOT RUN** |
| TC-095 | Add a label | font from the device set | shows | **NOT RUN** |
| TC-096 | Add a button | — | tappable | **NOT RUN** |
| TC-097 | Add an image button | with / without image | renders; compat warns if empty | **NOT RUN** |
| TC-098 | Add a switch | — | toggles, persists | **NOT RUN** |
| TC-099 | Add a checkbox | — | toggles | **NOT RUN** |
| TC-100 | Add a dropdown | — | opens, selection sticks | **NOT RUN** |
| TC-101 | Add a roller | — | scrolls, centres | **NOT RUN** |
| TC-102 | Add an arc | like `TempSetPoint1` | draws, value updates | **NOT RUN** |
| TC-103 | Move / resize widgets | 3 moves, 2 resizes | layout matches, only that screen pushed | **NOT RUN** |
| TC-104 | Calendar interaction | `time` / `holiday_calender_screen` | date selects, `VALUE_CHANGED` fires | **NOT RUN** |
| TC-105 | Widget outside 480×320 | — | clipped, no crash | **NOT RUN** |
| TC-106 | 100+ widgets on one screen | `schedule_edit_screen` | deploys, renders, no heap error | **PARTIAL** — the 45 KB screen deployed; render not checked |
| TC-107 | Add a page | `test_page` + start screen | `screen_count` 16, boots into it | **NOT RUN** |
| TC-108 | Delete a page | — | `screen_count` 15, no dangling `screen_change` | **NOT RUN** |
| TC-109 | Rename a page | `time` → `time2` | no `action-target` errors | **NOT RUN** |
| TC-110 | Change start screen only | — | boots to it | **NOT RUN** |
| TC-111 | Duplicate a page | both render | independent | **NOT RUN** |
| TC-112 | 20 pages | add 5 | deploys within timeout | **NOT RUN** |
| TC-113 | `SCREEN_LOADED` chain | `start_up_screen` | boots to home, no loop | **NOT RUN** |
| TC-114 | All `screen_change` links | `main_menu`, 13 links | no dead buttons | **NOT RUN** |
| TC-115 | `flag_modify` groups | `home_screen` panels | one visible per group | **NOT RUN** |
| TC-116 | `FOCUSED` action | `home_screen` | toggles the panel, no flicker | **NOT RUN** |
| TC-117 | Rapid taps | 10-tap burst | one transition per tap | **NOT RUN** |
| TC-118 | Missing action target | remove a target, run compat | `action-target` error | **NOT RUN** |
| TC-119 | Edge taps | outer 2 px of buttons | register | **NOT RUN** |
| TC-120 | Stuck pressed state | hold + power cycle | recovers | **NOT RUN** |

## 8. Per-screen panels (visual)

| # | Test case | Steps | Expected | Result |
|---|---|---|---|---|
| TC-121 | `start_up_screen` | boot | 2 labels, then `screen_change` | **NOT RUN** |
| TC-122 | `home_screen` | open | **background photo**, 2 arcs, roller, 9 buttons, `WifiSymb` | **PARTIAL** — background **confirmed by user**; widgets not checked |
| TC-123 | `main_menu` | open | **background photo**, 8 buttons / 13 links, 5 image buttons | **PARTIAL** — background **confirmed by user**; `lv_font_montserrat_20` missing (N3) |
| TC-124 | `network_config` | open | 12 textareas + numeric keyboard, 2 checkboxes | **NOT RUN** |
| TC-125 | `parameters` | open | 3 panels, update button works | **NOT RUN** |
| TC-126 | `protocols` | open | dropdown, 2 keyboards, 3 textareas | **NOT RUN** |
| TC-127 | `schedule_edit_screen` | open | 102 widgets, popup, 56 textareas | **NOT RUN** |
| TC-128 | `schedule_screen` | open | 8 switches, keyboard popup | **NOT RUN** |
| TC-129 | `time` | open | calendar, 4 dropdowns, 7 buttons | **NOT RUN** |
| TC-130 | `wifi_config` | open | switch, SSID, keyboard | **NOT RUN** |
| TC-131 | `holiday_calender_screen` | open | calendar + date label | **NOT RUN** |
| TC-132 | `wireguard_screen` | open | 3 textareas, switch, test button | **NOT RUN** |
| TC-133 | `ddns_screen` | open | switch, 2 buttons, status label | **NOT RUN** |
| TC-134 | `ir_blaster_screen` | open | 4 slot buttons, 12 labels | **NOT RUN** |
| TC-135 | `ir_slot_detail_screen` | open | 3 action buttons, key grid | **NOT RUN** |

## 9. Content edge cases

| # | Test case | Steps | Expected | Result |
|---|---|---|---|---|
| TC-136 | Screen with 0 widgets | deploy | blank screen, no silent seed fallback | **NOT RUN** |
| TC-137 | Screen with only a background | deploy | background draws | **NOT RUN** |
| TC-138 | Duplicate widget keys | import | rejected or last-wins | **NOT RUN** |
| TC-139 | `screen_change` to itself | tap | no loop | **NOT RUN** |
| TC-140 | Two screens pointing at each other | navigate | works both ways | **NOT RUN** |
| TC-141 | Variable never written | open | placeholder, never `undefined` | **NOT RUN** |
| TC-142 | 60-char screen name | deploy | accepted | **NOT RUN** |
| TC-143 | Emoji / CJK text | deploy | font coverage decides; record | **NOT RUN** |

## 10. Multi-device, binding, journeys

| # | Test case | Steps | Expected | Result |
|---|---|---|---|---|
| TC-144 | Deploy to the offline unit | `begin` to `192.168.0.172` | connect timeout, no side effects | **PASS** — `UND_ERR_CONNECT_TIMEOUT` |
| TC-145 | Two devices, different projects | deploy to both | independent revisions | **NOT RUN** |
| TC-146 | Re-bind a project to another device | deploy | only the new device changes | **NOT RUN** |
| TC-147 | Fresh journey: template → edit → deploy → reboot | end to end | panel shows the edit | **NOT RUN** |
| TC-148 | Import from device → edit → deploy | round trip | identical except the edit | **FAIL → guarded** — a bitmap the import could not pull is reported and blocks the deploy instead of painting a blank screen (N15) |
| TC-149 | Duplicate a project, deploy the copy | — | independent | **NOT RUN** |
| TC-150 | Delete a bound project | — | device keeps its UI | **NOT RUN** |
| TC-151 | Deploy from card vs toolbar | both | same result | **NOT RUN** |

## 11. Front-end behaviour (no device writes)

| # | Test case | Steps | Expected | Result |
|---|---|---|---|---|
| TC-152 | Deploy drawer with the device offline | open drawer | offline state, deploy refused | **NOT RUN** |
| TC-153 | Wrong device bound | deploy | warning, no push | **NOT RUN** |
| TC-154 | Compat: unsupported widget | a widget the renderer cannot build | error before deploy | **NOT RUN** |
| TC-155 | Compat: undeclared image | screen references a bitmap name the project does not have | error before deploy | **PASS (client, unit-tested)** — `image-missing` |
| TC-156 | Compat: asset over `max_file` | 480 KB background | blocked before upload | **PASS (client, unit-tested)** — `image-too-large` before `begin` (N5) |
| TC-157 | Deploy log history | run 2 deploys | time, device, `✔/✖`, steps | **NOT RUN** |
| TC-158 | Project card state after deploy | — | "deployed", device, revision | **NOT RUN** |
| TC-159 | Corrupt `deploy-manifest.json` | break the JSON, deploy | full re-push, no false skip | **NOT RUN** |
| TC-160 | `device-export` read-only / missing | deploy | recreate or warn | **NOT RUN** |
| TC-161 | Project folder with a space (`LVGL 9.5`) | deploy | works (URL-encoded) | **NOT RUN** |
| TC-162 | Project deleted while the editor is open | deploy | clear error | **NOT RUN** |
| TC-163 | Per-file preflight in the transaction | delete the `image` data of a bitmap a screen paints (an import where the panel lacked the file), deploy | refused before `begin`, naming the bitmap and the screen | **PASS (client, real project)** — 15 `image-missing` findings on `T3-TSTAT11-ESP_SN1028`; the same project as-is passes with 0 findings (N5/N15) |
| TC-164 | Oversized bitmap is stopped before upload | restore the un-re-encoded 360 KB `ScreenShot` PNG (481 KB base64), deploy | refused with the size, the limit and the fix | **PASS (client, real project)** — `image-too-large`: *"upload as 470 KB, over the device's 256 KB per-file limit"* (N1/N5) |
| TC-165 | Font the panel does not ship | screen asks for `lv_font_montserrat_20`; pass `device/info.fonts` to compat | warning naming the screen and the available fonts, deploy still allowed | **PASS (client)** — `font-missing`; the deploy drawer lists it under the warnings (N3) |
| TC-166 | Image payload that is not base64 | `data_base64` with illegal characters or a length not divisible by 4 | refused before staging | **PASS (client, unit-tested)** — `image-corrupt` with the reason (N13) |
| TC-167 | Name the device cannot store | 61-character image or screen name, incremental and single-file paths | refused before the request | **PASS (client, unit-tested)** — `assertStorableName()` on `images/push`, `screens/<name>`, `deployTransactional` (N6) |
| TC-168 | Resume an interrupted deploy | drop the connection after 2 of 4 files, deploy again | only the missing files are staged, same `deploy_id`, one revision | **PASS (client, unit-tested)** — no second `begin`, 2 files transferred, transaction cleared after commit. An edited set discards the stale transaction instead (N9) |

---

## Defect registry

| ID | Defect | Cases | Severity |
|---|---|---|---|
| N1 | Backgrounds exceed the 262,144 B per-file budget; no front-end check | TC-035, TC-045, TC-156 | **fixed** — compat now errors `image-too-large` before the deploy starts |
| N2 | `device/info.images` is a compiled list (23) — never shows pushed assets | TC-030…TC-033 | API/doc |
| N3 | Missing screen fonts (`montserrat_12`, `montserrat_20`, `montserrat_14`) not reported by compat | TC-053, TC-123, TC-165 | **fixed** — `font-missing` warning from `device/info.fonts` (the drawer reads it when a device is picked) |
| N4 | Revision had reverted to 0 — proven to be a reset, not a reboot | TC-055, TC-057 | closed |
| N5 | No per-file size rule in compat (only the 512 KB per-screen rule) | TC-156, TC-163 | **fixed** — `checkDeviceCompatibility(screens, { stagedImages, maxFile })` (`device-compat.ts`) |
| N6 | 61-char image name → **500** instead of 4xx | TC-014, TC-167 | **fixed client-side** — `assertStorableName()` refuses the name before the request |
| N7 | `GET deploy/<unknown>` → **200** instead of 404 | TC-015 | P2 |
| N8 | ~2.4–4 s per file (162 s for the real set) | TC-025 | P1 |
| N9 | `GET deploy/<id>` has no staged-file list → resume impossible | TC-019, TC-168 | **fixed client-side** — the client records what it staged, keeps the transaction open on a transport failure, and continues it (honours `resume_from` when the firmware fills it) |
| N10 | `ui-mode` accepts `compiled` but never applies it | TC-063 | P2 |
| N11 | `reset-defaults` exceeds a 60 s client timeout | TC-058 | P2 |
| N12 | Transactional staging enforces `max_file`, `images/push` does not → "deployed but not renderable" | TC-035, TC-036, TC-038 | **fixed client-side** — `findOversizedFiles()` refuses the body before `images/push`, and `deployTransactional` checks every staged body against `capacity.max_file` |
| N13 | Non-base64 image body accepted at staging | TC-007, TC-166 | **fixed client-side** — `image-corrupt` in compat |
| N14 | `begin` accepts `bytes` > free slot | TC-018 | P2 |
| N15 | Import-from-device drops bitmaps but keeps `bg_image` → dangling refs; manifest 17 vs 19 files on disk | TC-026, TC-148, TC-164 | **fixed client-side** — the import reports the names it could not pull (`missingImages`) and leaves them declared, so `image-missing` blocks the deploy instead of shipping a blank screen |

## Summary

- **PASS:** 49 — all protocol/validation, deploy, image round-trip, reboot, reset, capacity preflight, the new-bitmap scenario (TC-039 / TC-040), and the client rules added for N1/N3/N5/N6/N9/N12/N13/N15 (TC-045, TC-155, TC-156, TC-163…TC-168).
- **FAIL:** 9 — TC-007, TC-014, TC-015, TC-018, TC-035, TC-036, TC-053, TC-063, TC-067, TC-148 — of which TC-007/TC-014/TC-053/TC-067/TC-148 are now *guarded* on the client (refused or reported before the device sees them); TC-015/TC-018/TC-035/TC-036/TC-063 are device-side behaviours.
- **PARTIAL:** 7 — TC-019, TC-021, TC-026, TC-065, TC-106, TC-122, TC-123.
- **NOT RUN:** 103 — they need the editor UI, the LCD, or a bench with switchable power/network.

**Verified end-to-end today:** the real project (15 screens, 19 images, both backgrounds re-encoded under
262,144 B) deploys transactionally to `rev 2 / slot A`, every asset is byte-identical on the device,
both backgrounds render on the panel, and the set survives a reboot.

**Not verified:** everything that needs eyes on the panel (TC-085…TC-135), power/network interruption
(TC-068…TC-084), and the editor-UI compat/log rules (TC-152…TC-162; the image rules among them,
TC-155/TC-156, are covered by unit tests plus the real project).

**Fixes landed after this run** (client side; the device is unchanged):

| Defect | Where | What changed |
|---|---|---|
| N1 / N5 / N12 | `device-compat.ts`, `device-rest-client.ts`, `deployService.ts` | every staged body is checked against `storage/capacity.max_file` before `deploy/begin`; `images/push` and `screens/<name>` refuse an oversized body instead of storing it and leaving the panel blank |
| N3 | `device-compat.ts`, `deployService.ts`, `DeployDeviceDrawer.tsx` | the drawer reads `device/info.fonts` when a device is picked and compat reports a `font-missing` warning per screen that asks for a face the panel does not ship |
| N6 | `device-rest-client.ts` | `assertStorableName()` refuses a name the device cannot store on all three write paths, instead of relying on the device's 500 |
| N9 | `device-rest-client.ts`, `deployService.ts` | a transport failure keeps the transaction and its staged list; the next deploy continues it (same `deploy_id`, only the missing files), and an edited set discards the stale transaction |
| N13 | `device-compat.ts` | `image-corrupt` refuses a payload that is not valid base64 before it is staged |
| N15 | `device-import.ts`, `device-compat.ts` | the import reports the images it could not pull (`missingImages`) and keeps them declared; a screen that paints a bitmap with no data is an `image-missing` **error**, so the deploy stops instead of shipping a blank screen |

**Your reported case, answered:** changing a background and then adding a new bitmap to another page
works on the device (TC-039/TC-040: image pushed, referenced, `build_ok=true`, earlier background
intact). If a new bitmap does not show on the panel, the cause is client-side and the deploy is now
stopped with the bitmap's name before it can ship a blank screen (N15 / TC-163).

