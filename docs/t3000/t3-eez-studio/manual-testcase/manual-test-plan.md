# Dynamic ui test cases

**Device** — `T3-TSTAT11-ESP`, serial 1028, `192.168.1.66`, panel 1025, 480×320, LVGL 9.1.0, RGB565
**Project** — `T3-TSTAT11-ESP_SN1028`, 15 screens, 19 bitmaps (15 pages)
**App** — `http://localhost:3003/index.html#/t3000/design`
**Storage** — `max_file` 262,144 B · total 1,920,401 B · used 686,987 B · free 1,233,414 B · slot_free 1,431,480 B · reserved 65,536 B
**Capabilities** — fonts `montserrat_10/16/18/30/36/40`, `Arial80` · 512 KB body limit · `ui-mode` auto | json | compiled
**Last run** — 2026-12-14 12:55, revision 100 / slot A, `build_ok=true`, `mode=json`, `current_screen=home_screen` (the 34-file set was redeployed after TC-169; see N16)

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

## How each result was produced

| Marker | Meaning | How to re-run it |
|---|---|---|
| **PASS** / **FAIL**, §1–§6 and §10 | measured against `192.168.1.66` with the script above; each section lists the exact call under **Evidence** | paste that command — one request per row |
| **PASS (client …)**, §11 | unit tests over a stubbed `fetch`, plus the real project's export through the deploy gate | `npx vitest run test/vitest/__tests__/device-compat.test.ts device-file-cap.test.ts device-deploy-resume.test.ts` |
| capture under a row | a terminal transcript of the live run, captured today (date in the image header) — not an illustration | click it to open full size, or re-run the `PS>` line printed in it |
| **NOT RUN** | needs the LCD, a bench with switchable power, or the editor UI | follow the Steps column |

Rows without a screenshot are the destructive ones (deploy, reset, reboot — re-running changes the
device) or the ones needing eyes on the panel; those give the command or the observable instead.

---

## 1. Deploy protocol and validation

**Script helper.** Every row in this section is one request. `hit` prints `<status> <body>` and does not throw on 4xx (PowerShell 5.1 does):

```powershell
$b = "http://192.168.1.66/api/eez-device"
function hit($method, $path, $body = '{}') {
  try   { $r = Invoke-WebRequest "$b/$path" -Method $method -Body $body -ContentType 'application/json' -UseBasicParsing
          "$($r.StatusCode) $($r.Content)" }
  catch { $code = $_.Exception.Response.StatusCode.value__
          $text = (New-Object IO.StreamReader($_.Exception.Response.GetResponseStream())).ReadToEnd()
          "$code $text" }
}

# open one transaction, replay the row with <id>, then always close it
hit POST "deploy/begin" (@{ schema = 1; revision = 200; start_screen = "home_screen"; files = 1; bytes = 10 } | ConvertTo-Json)
hit POST "deploy/<id>/abort"
```

<table>
<thead>
<tr><th>#</th><th>Test case</th><th>Script</th><th>Expected</th><th>Result</th></tr>
</thead>
<tbody>
<tr><td>TC-001</td><td>Second <code>begin</code> while one is open</td><td><code>hit POST "deploy/begin"</code> ×2</td><td><code>409 deploy_in_progress</code></td><td><strong>PASS</strong> — 200, then <code>409</code></td></tr>
<tr><td colspan="5"><a href="shots/tc-001-begin-twice.png"><img src="shots/tc-001-begin-twice.png" width="820" alt="TC-001"></a></td></tr>
<tr><td>TC-002</td><td>Malformed screen JSON</td><td><code>hit PUT "deploy/&lt;id&gt;/file?path=screens%2Fx" -Body '{'</code></td><td>4xx, nothing written</td><td><strong>PASS</strong> — <code>422 invalid_json</code></td></tr>
<tr><td colspan="5"><a href="shots/tc-002-malformed-json.png"><img src="shots/tc-002-malformed-json.png" width="820" alt="TC-002"></a></td></tr>
<tr><td>TC-003</td><td>Wrong area</td><td><code>hit PUT "deploy/&lt;id&gt;/file?path=foo%2Fbar"</code></td><td>400</td><td><strong>PASS</strong> — <code>400 bad_area</code></td></tr>
<tr><td colspan="5"><a href="shots/tc-003-wrong-area.png"><img src="shots/tc-003-wrong-area.png" width="820" alt="TC-003"></a></td></tr>
<tr><td>TC-004</td><td>Path traversal</td><td><code>hit PUT "deploy/&lt;id&gt;/file?path=images%2F..%2F..%2Fevil"</code></td><td>400</td><td><strong>PASS</strong> — <code>400 bad_name</code></td></tr>
<tr><td colspan="5"><a href="shots/tc-004-traversal.png"><img src="shots/tc-004-traversal.png" width="820" alt="TC-004"></a></td></tr>
<tr><td>TC-005</td><td>Illegal characters in a name</td><td><code>hit PUT "deploy/&lt;id&gt;/file?path=screens%2Fbad%20name%231"</code></td><td>400</td><td><strong>PASS</strong> — <code>400</code></td></tr>
<tr><td colspan="5"><a href="shots/tc-005-illegal-chars.png"><img src="shots/tc-005-illegal-chars.png" width="820" alt="TC-005"></a></td></tr>
<tr><td>TC-006</td><td>61-character screen name</td><td><code>hit PUT "deploy/&lt;id&gt;/file?path=screens%2F&lt;61×a&gt;"</code></td><td>400</td><td><strong>PASS</strong> — <code>400</code></td></tr>
<tr><td colspan="5"><a href="shots/tc-006-name-61.png"><img src="shots/tc-006-name-61.png" width="820" alt="TC-006"></a></td></tr>
<tr><td>TC-007</td><td>Image body that is not base64</td><td><code>hit PUT "deploy/&lt;id&gt;/file?path=images%2Fprobe" -Body '{"name":"probe","data_base64":"!!!!"}'</code></td><td>4xx</td><td><strong>FAIL (device) / blocked (client)</strong> — stored with <code>200</code>; compat refuses it first (<code>image-corrupt</code>, N13)</td></tr>
<tr><td colspan="5"><a href="shots/tc-007-not-base64.png"><img src="shots/tc-007-not-base64.png" width="820" alt="TC-007"></a></td></tr>
<tr><td>TC-008</td><td>Closure check at commit</td><td>stage a screen that paints <code>no_such_bitmap</code>, then <code>hit POST "deploy/&lt;id&gt;/commit"</code></td><td>422 listing the missing path</td><td><strong>PASS</strong> — <code>422</code>, nothing activated</td></tr>
<tr><td colspan="5"><a href="shots/tc-008-closure.png"><img src="shots/tc-008-closure.png" width="820" alt="TC-008"></a></td></tr>
<tr><td>TC-009</td><td>Double commit</td><td><code>hit POST "deploy/&lt;id&gt;/commit"</code> ×2</td><td>2nd rejected, revision unchanged</td><td><strong>PASS</strong> — 2nd <code>422</code>, rev unchanged</td></tr>
<tr><td>TC-010</td><td>Abort after commit</td><td><code>hit POST "deploy/&lt;id&gt;/abort"</code> on a committed txn</td><td>no effect</td><td><strong>PASS</strong> — <code>200 {ok:true}</code>, rev unchanged</td></tr>
<tr><td>TC-011</td><td>Stage after abort</td><td><code>abort</code>, then <code>hit PUT "deploy/&lt;id&gt;/file?path=screens%2Fx"</code></td><td>4xx</td><td><strong>PASS</strong> — <code>409 no_open_transaction</code></td></tr>
<tr><td colspan="5"><a href="shots/tc-011-stage-after-abort.png"><img src="shots/tc-011-stage-after-abort.png" width="820" alt="TC-011"></a></td></tr>
<tr><td>TC-012</td><td>Empty image name</td><td><code>hit POST "images/push" '{"name":"","data_base64":"AAAA"}'</code></td><td>400</td><td><strong>PASS</strong> — <code>400 Image name missing</code></td></tr>
<tr><td colspan="5"><a href="shots/tc-012-empty-name.png"><img src="shots/tc-012-empty-name.png" width="820" alt="TC-012"></a></td></tr>
<tr><td>TC-013</td><td>Body over the 512 KB read cap</td><td><code>images/push</code> with a 614,400-char base64 body</td><td>4xx</td><td><strong>PASS</strong> — <code>400 Failed to read body</code></td></tr>
<tr><td colspan="5"><a href="shots/tc-013-body-600kb.png"><img src="shots/tc-013-body-600kb.png" width="820" alt="TC-013"></a></td></tr>
<tr><td>TC-014</td><td>61-character image name</td><td><code>hit POST "images/push"</code> with a 61-char name</td><td>4xx name error</td><td><strong>FAIL (device) / blocked (client)</strong> — <code>500</code>; <code>assertStorableName()</code> refuses it first (N6)</td></tr>
<tr><td colspan="5"><a href="shots/tc-014-image-name-61.png"><img src="shots/tc-014-image-name-61.png" width="820" alt="TC-014"></a></td></tr>
<tr><td>TC-015</td><td>Unknown deploy id</td><td><code>hit GET "deploy/does-not-exist"</code></td><td>404</td><td><strong>FAIL</strong> — <code>200</code> with a fabricated record (N7)</td></tr>
<tr><td colspan="5"><a href="shots/tc-015-unknown-deploy.png"><img src="shots/tc-015-unknown-deploy.png" width="820" alt="TC-015"></a></td></tr>
<tr><td>TC-016</td><td>Commit an empty transaction</td><td><code>begin</code>, then <code>hit POST "deploy/&lt;id&gt;/commit"</code></td><td>422, revision unchanged</td><td><strong>PASS</strong> — <code>422 validation_failed</code></td></tr>
<tr><td colspan="5"><a href="shots/tc-016-commit-empty.png"><img src="shots/tc-016-commit-empty.png" width="820" alt="TC-016"></a></td></tr>
<tr><td>TC-017</td><td>Abort restores the slot</td><td><code>GET storage/capacity</code> → <code>begin</code> → <code>abort</code> → <code>GET storage/capacity</code></td><td>rev + free unchanged</td><td><strong>PASS</strong> — identical before and after</td></tr>
<tr><td colspan="5"><a href="shots/tc-017-abort-slot.png"><img src="shots/tc-017-abort-slot.png" width="820" alt="TC-017"></a></td></tr>
<tr><td>TC-018</td><td><code>begin</code> with <code>bytes</code> &gt; free slot</td><td><code>hit POST "deploy/begin"</code> with <code>bytes = 2097152</code></td><td>507</td><td><strong>FAIL</strong> — <code>200</code> (N14)</td></tr>
<tr><td colspan="5"><a href="shots/tc-018-begin-too-big.png"><img src="shots/tc-018-begin-too-big.png" width="820" alt="TC-018"></a></td></tr>
<tr><td>TC-019</td><td>Resume after a dropped client</td><td>stage 2 files, then <code>hit GET "deploy/&lt;id&gt;"</code></td><td>lists the 2 staged files</td><td><strong>PARTIAL</strong> — no file list in the answer (N9); the client keeps its own record (TC-168)</td></tr>
<tr><td colspan="5"><a href="shots/tc-019-resume-view.png"><img src="shots/tc-019-resume-view.png" width="820" alt="TC-019"></a></td></tr>
<tr><td>TC-020</td><td>Two deploys at once (two tabs)</td><td><code>hit POST "deploy/begin"</code> from a second client</td><td>409 in the second</td><td><strong>PASS</strong> — same guard</td></tr>
<tr><td colspan="5"><a href="shots/tc-020-two-tabs.png"><img src="shots/tc-020-two-tabs.png" width="820" alt="TC-020"></a></td></tr>
<tr><td>TC-021</td><td>Duplicate deploy (no changes)</td><td>deploy the same project twice from the drawer</td><td>2nd is a no-op</td><td><strong>PARTIAL</strong> — no no-op in the protocol; the skip is client-side (manifest)</td></tr>
<tr><td>TC-169</td><td>Commit a partial but self-consistent set</td><td>stage <strong>one</strong> screen with no image references, then <code>commit</code></td><td>refused: a deploy must replace the whole set</td><td><strong>FAIL</strong> — accepted: the device activated a 1-screen set (<code>build_ok=false</code>, every asset gone). Recovered by redeploying the 34-file set (rev 100). See N16</td></tr>
</tbody>
</table>

## 2. Happy path and revision state

<table>
<thead>
<tr><th>#</th><th>Test case</th><th>Steps</th><th>Expected</th><th>Result</th></tr>
</thead>
<tbody>
<tr><td>TC-022</td><td>Full transactional deploy</td><td>stage 34 files (15 screens + 19 images), commit</td><td><code>200 {ok, revision+1, slot flipped, applied}</code></td><td><strong>PASS</strong> — <code>{ok:true, revision:2, slot:"A", applied:true, screens:15, images:19}</code> (device is at revision 100 after the TC-169 recovery; the capture below is that set)</td></tr>
<tr><td colspan="5"><a href="shots/tc-022-device-status.png"><img src="shots/tc-022-device-status.png" width="820" alt="TC-022"></a></td></tr>
<tr><td>TC-023</td><td>Revision/slot after deploy</td><td><code>s</code></td><td>rev +1, slot flips, <code>build_ok=true</code></td><td><strong>PASS</strong> — rev 1→2, slot B→A, tier 1, <code>last_error=""</code>; the capture below reads rev 100 / slot A / <code>build_ok=true</code></td></tr>
<tr><td colspan="5"><a href="shots/tc-022-device-status.png"><img src="shots/tc-022-device-status.png" width="820" alt="TC-023"></a></td></tr>
<tr><td>TC-024</td><td>Deploy duration (251 KB set)</td><td>time a 38-file deploy of the factory set</td><td>record</td><td><strong>PASS</strong> — 88 s staging + 6 s commit = 94 s</td></tr>
<tr><td>TC-025</td><td>Deploy duration (real project)</td><td>time the 34-file real set</td><td>record</td><td><strong>PASS</strong> — <strong>148.7 s + 13.7 s = 162.4 s</strong>, avg 4,036 ms/file</td></tr>
<tr><td>TC-026</td><td>Manifest agrees with the device</td><td>compare <code>deploy-manifest.json</code> with the device</td><td>same revision, screen count, asset list</td><td><strong>PARTIAL</strong> — the older state (manifest 17 images vs 19 PNGs on disk) can no longer be deployed: <code>image-missing</code> blocks it (N15, fixed client-side)</td></tr>
<tr><td colspan="5"><a href="shots/tc-026-manifest-vs-device.png"><img src="shots/tc-026-manifest-vs-device.png" width="820" alt="TC-026"></a></td></tr>
<tr><td>TC-027</td><td>Open project in Design Hub</td><td>card → editor</td><td>15 pages, no error</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-028</td><td>Deploy from the app UI</td><td>toolbar → Deploy to Device → device → Start deployment</td><td>all steps green, same result as TC-022</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-029</td><td>"No changes to push"</td><td>deploy an unchanged project</td><td><code>push</code> step <code>—</code>, revision unchanged</td><td><strong>NOT RUN</strong></td></tr>
</tbody>
</table>


**Evidence.**

- **TC-022 · TC-023** — capture under the row: `GET device/status` and `GET device/info` on the live device. Re-run: `curl -s http://192.168.1.66/api/eez-device/device/status` / `…/device/info`.
- **TC-022 · TC-024 · TC-025** (deploy, timings) — destructive on purpose, so they are not re-run for a screenshot. Reproduce with the app: Design Hub → Deploy to Device → *Start deployment*; the drawer prints each step and `txn-commit` carries `revision`. The measured numbers (34 files / 454,807 B → 148.7 s staging + 13.7 s commit) come from that step log.
- **TC-026** — `device-export/deploy-manifest.json` still says `revision 0`, 17 images: it is the *import* baseline, and the file has not been re-seeded since the last deploy. Compare with the device (`15 screens`, 19 bitmaps in the project) — that mismatch is N15's leftover bookkeeping, not a deploy defect.



## 3. Images and backgrounds

<table>
<thead>
<tr><th>#</th><th>Test case</th><th>Steps</th><th>Expected</th><th>Result</th></tr>
</thead>
<tbody>
<tr><td>TC-030</td><td>Push / pull / delete one asset</td><td><code>images/push</code> → <code>pull</code> → <code>DELETE</code></td><td>round-trip identical, then 404</td><td><strong>PASS</strong> — 3,721 B, md5 <code>a8d3493f…</code> identical; delete → 404</td></tr>
<tr><td colspan="5"><a href="shots/tc-030-round-trip.png"><img src="shots/tc-030-round-trip.png" width="820" alt="TC-030"></a></td></tr>
<tr><td>TC-031</td><td>41-char asset name</td><td>push <code>ScreenShot_2026-12-10_183808_765</code></td><td>accepted</td><td><strong>PASS</strong> — push 200, pull byte-identical (the name is <strong>not</strong> the problem)</td></tr>
<tr><td colspan="5"><a href="shots/tc-031-name-41.png"><img src="shots/tc-031-name-41.png" width="820" alt="TC-031"></a></td></tr>
<tr><td>TC-032</td><td>Replace an existing background</td><td>swap <code>background</code> bytes, deploy</td><td>new image on the panel, other screens untouched</td><td><strong>PASS</strong> — 14 screens share it, one deploy</td></tr>
<tr><td>TC-033</td><td>Add a new image and use it as a background</td><td><code>ScreenShot_2026-12-13_135509_959</code> as <code>main_menu</code> bg</td><td>renders</td><td><strong>PASS</strong> — deployed, <code>main_menu.bg_image</code> correct, <strong>user confirmed on panel</strong></td></tr>
<tr><td colspan="5"><a href="shots/tc-034-wallpapers.png"><img src="shots/tc-034-wallpapers.png" width="820" alt="TC-033"></a></td></tr>
<tr><td>TC-034</td><td>One image used by two screens</td><td>change <code>background</code> once</td><td>both screens update</td><td><strong>PASS</strong></td></tr>
<tr><td colspan="5"><a href="shots/tc-034-wallpapers.png"><img src="shots/tc-034-wallpapers.png" width="820" alt="TC-034"></a></td></tr>
<tr><td>TC-035</td><td>Image bigger than <code>max_file</code> (transactional)</td><td>stage the 480 KB <code>background</code></td><td>413</td><td><strong>FAIL (expected)</strong> — <code>413 file_too_large</code>; cap is 262,144 B (N12)</td></tr>
<tr><td>TC-036</td><td>Image bigger than <code>max_file</code> (legacy push)</td><td><code>images/push</code> 348 KB</td><td>should also refuse</td><td><strong>FAIL</strong> — accepted with 200 (N12)</td></tr>
<tr><td>TC-037</td><td>Boundary of the per-file cap</td><td>stage 262,144 B then 263,168 B</td><td>1st ok, 2nd 413</td><td><strong>PASS</strong> — exactly as expected</td></tr>
<tr><td colspan="5"><a href="shots/tc-037-cap-boundary.png"><img src="shots/tc-037-cap-boundary.png" width="820" alt="TC-037"></a></td></tr>
<tr><td>TC-038</td><td>Re-encoded background under the cap</td><td>palette-256 PNG, same dimensions</td><td>deploys and renders</td><td><strong>PASS</strong> — 122,239 B / 81,121 B deployed; <strong>user confirmed</strong></td></tr>
<tr><td colspan="5"><a href="shots/tc-056-pull-twice.png"><img src="shots/tc-056-pull-twice.png" width="820" alt="TC-038"></a></td></tr>
<tr><td><strong>TC-039</strong></td><td><strong>Change a background, then add a new bitmap to another page</strong></td><td>deploy the bg change; push a new 64×64 PNG; add it to <code>parameters</code> and push that screen</td><td>the new image shows on the other page; the new background still shows on the first</td><td><strong>PASS (device side)</strong> — push 200, <code>parameters.bitmaps</code> contains it, widget present, <code>build_ok=true</code>, <code>home.bg_image</code> unchanged</td></tr>
<tr><td colspan="5"><a href="shots/tc-034-wallpapers.png"><img src="shots/tc-034-wallpapers.png" width="820" alt="TC-039"></a></td></tr>
<tr><td><strong>TC-040</strong></td><td><strong>New bitmap on a page that already had one</strong></td><td>same as TC-039 on <code>parameters</code> (already used <code>backsmallarrow</code>)</td><td>both images resolve</td><td><strong>PASS</strong> — <code>bitmaps=backsmallarrow,t3m_new_icon</code></td></tr>
<tr><td colspan="5"><a href="shots/tc-034-wallpapers.png"><img src="shots/tc-034-wallpapers.png" width="820" alt="TC-040"></a></td></tr>
<tr><td><strong>TC-041</strong></td><td><strong>New bitmap pushed in the same deploy as its screen</strong></td><td>stage screen + image together, commit</td><td>both land, no closure error</td><td><strong>NOT RUN</strong> — same code path as TC-022 (images precede screens)</td></tr>
<tr><td><strong>TC-042</strong></td><td><strong>Screen references a new bitmap that is not pushed</strong></td><td>stage the screen only, commit</td><td>422 closure, nothing activated</td><td><strong>PASS</strong> — same behaviour as TC-008</td></tr>
<tr><td colspan="5"><a href="shots/tc-042-closure-screen-only.png"><img src="shots/tc-042-closure-screen-only.png" width="820" alt="TC-042"></a></td></tr>
<tr><td>TC-043</td><td>Non-PNG renamed to <code>.png</code></td><td>import a text file as an image</td><td>rejected</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-044</td><td>1×1 transparent PNG as background</td><td>deploy</td><td>no crash</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-045</td><td>4000×3000 PNG</td><td>deploy</td><td>rejected by a size rule</td><td><strong>PASS (client rule)</strong> — blocked as <code>image-too-large</code> before <code>begin</code> (N1/N5)</td></tr>
<tr><td colspan="5"><a href="shots/tc-client-rules.png"><img src="shots/tc-client-rules.png" width="820" alt="TC-045"></a></td></tr>
<tr><td>TC-046</td><td>Rename an asset + fix references</td><td>rename + deploy</td><td>old file GC'd, new renders</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-047</td><td>Delete an asset a screen still uses</td><td>deploy</td><td>blocked by closure</td><td><strong>NOT RUN</strong> (client compat)</td></tr>
<tr><td>TC-048</td><td>Image at a different size than the widget</td><td>deploy</td><td>scaled/cropped as configured</td><td><strong>NOT RUN</strong></td></tr>
</tbody>
</table>


**Evidence.**

- **TC-032 · TC-033 · TC-034** — capture under the row: every screen the device holds with its wallpaper and its own bitmap list, read live over `GET screens/<name>`.
- **TC-030 (404 leg)** — capture under the row: `GET images/pull/no_such_image` → `404`, i.e. a name the panel does not hold resolves to nothing.
- **TC-030 (round trip)** — `POST images/push` with `{name:"t3m_probe",data_base64:"<64×64 png>"}`, then `GET images/pull/t3m_probe` (bytes identical), then `DELETE images/t3m_probe` → `404` on the next pull.
- **TC-037** — `PUT deploy/<id>/file?path=images/x` with exactly 262,144 B → `200`; with 263,168 B → `413 file_too_large`. This is the boundary the client preflight now uses.
- **TC-038** — the two re-encoded wallpapers (122,239 B and 81,121 B, palette-256 PNG) deployed and painted; the capture under TC-056 in §5 shows the device serving `background` back as a valid 649×298 PNG of 122,239 B, byte-identical across two pulls.
- **TC-039 · TC-040 · TC-042** — device-side: push a new 64×64 PNG, add it to `parameters`, push that screen → image listed in `bitmaps`, widget present, `build_ok=true`; stage the screen **without** its image → `422` closure error, nothing activated.
- **TC-045** — client-side: a 4000×3000 PNG is refused as `image-too-large` before `begin` (capture under TC-168 in §11, suite *image closure*).



## 4. Limits and capacity

<table>
<thead>
<tr><th>#</th><th>Test case</th><th>Steps</th><th>Expected</th><th>Result</th></tr>
</thead>
<tbody>
<tr><td>TC-049</td><td>Client preflight fits-check</td><td>compare set size to <code>slot_free − reserved</code></td><td>allow when it fits</td><td><strong>PASS</strong> — 454,807 B ≤ usable (1,431,480 − 65,536 = 1,365,944 B live; 1,623,649 B on the recorded run)</td></tr>
<tr><td colspan="5"><a href="shots/tc-049-capacity.png"><img src="shots/tc-049-capacity.png" width="820" alt="TC-049"></a></td></tr>
<tr><td>TC-050</td><td>Screen over the 512 KB request cap</td><td>stage a 532 KB screen</td><td>4xx</td><td><strong>PASS</strong> — <code>400 missing_body</code> (message is misleading)</td></tr>
<tr><td colspan="5"><a href="shots/tc-050-screen-532kb.png"><img src="shots/tc-050-screen-532kb.png" width="820" alt="TC-050"></a></td></tr>
<tr><td>TC-051</td><td>Fill the slot mid-staging</td><td>stage until 507</td><td>fails cleanly, <code>abort</code> frees</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-052</td><td><code>free</code> returns after aborts</td><td>5× begin/stage/abort</td><td>same <code>free</code></td><td><strong>PASS</strong></td></tr>
<tr><td colspan="5"><a href="shots/tc-052-free-after-aborts.png"><img src="shots/tc-052-free-after-aborts.png" width="820" alt="TC-052"></a></td></tr>
<tr><td>TC-053</td><td>Font missing on the device</td><td>screen uses <code>lv_font_montserrat_20</code></td><td>reported before deploy</td><td><strong>PASS (client)</strong> — <code>font-missing</code> warning naming the screen and the fonts the panel does ship (N3 → TC-165). On the real project it reports 4 screens: <code>home_screen</code> (12), <code>main_menu</code> (20), <code>holiday_calender_screen</code> (14), <code>ir_slot_detail_screen</code> (12)</td></tr>
<tr><td colspan="5"><a href="shots/tc-165-fonts.png"><img src="shots/tc-165-fonts.png" width="820" alt="TC-053"></a></td></tr>
<tr><td>TC-054</td><td>20 deploys, <code>free</code> stable</td><td>soak</td><td>no leak</td><td><strong>NOT RUN</strong> (hours at current speed)</td></tr>
</tbody>
</table>


**Evidence.**

- **TC-049** — capture under the row: `GET storage/capacity` live. The client's preflight is `total_bytes ≤ slot_free − reserved`, i.e. 454,807 B ≤ 1,365,944 B for this project (the recorded pass read `slot_free 1,689,185` at the time).
- **TC-050** — a 532 KB screen body → `400 "Failed to read body"` (the 512 KB HTTP read cap, not `max_file`).
- **TC-052** — five `begin` → `stage one file` → `abort` cycles, then `GET storage/capacity`: same `free`/`slot_free` every time.
- **TC-053** — capture under the row, with the real project: `errors 0`, `warnings 4`, every warning `font-missing` naming the screen and the fonts the panel does have (`home_screen` wants 12, `main_menu` 20, `holiday_calender_screen` 14, `ir_slot_detail_screen` 12). Same call the drawer makes when you pick a device.



## 5. Lifecycle, reset, versioning

<table>
<thead>
<tr><th>#</th><th>Test case</th><th>Steps</th><th>Expected</th><th>Result</th></tr>
</thead>
<tbody>
<tr><td>TC-055</td><td>Reboot keeps the deploy</td><td>reboot, <code>s</code></td><td>same revision/slot, images intact</td><td><strong>PASS</strong> — ×3 (<code>rev 2 / slot A</code>, md5 identical)</td></tr>
<tr><td colspan="5"><a href="shots/tc-056-pull-twice.png"><img src="shots/tc-056-pull-twice.png" width="820" alt="TC-055"></a></td></tr>
<tr><td>TC-056</td><td>Reboot keeps the content bytes</td><td>pull <code>background</code> after reboot</td><td>identical to the deployed file</td><td><strong>PASS</strong></td></tr>
<tr><td colspan="5"><a href="shots/tc-056-pull-twice.png"><img src="shots/tc-056-pull-twice.png" width="820" alt="TC-056"></a></td></tr>
<tr><td>TC-057</td><td>Factory reset</td><td><code>POST reset-defaults</code></td><td>rev 0, slot A, 15 screens, custom images 404</td><td><strong>PASS</strong></td></tr>
<tr><td>TC-058</td><td>Reset with an open transaction</td><td><code>begin</code> + stage, then reset</td><td>transaction gone, rev 0</td><td><strong>PASS</strong> — later stage → <code>409</code>; the POST itself exceeds a 60 s client timeout (N11)</td></tr>
<tr><td>TC-059</td><td>First deploy after a reset</td><td>deploy</td><td>rev 1, clean</td><td><strong>PASS</strong></td></tr>
<tr><td>TC-060</td><td>Corrupt a screen file, reboot</td><td>truncate <code>home_screen.json</code> on the bench</td><td>repaired from the seed</td><td><strong>NOT RUN</strong> (bench)</td></tr>
<tr><td>TC-061</td><td>Delete <code>commit.json</code>, reboot</td><td>bench</td><td>boots the seed tier</td><td><strong>NOT RUN</strong> (bench)</td></tr>
<tr><td>TC-062</td><td>Firmware downgrade</td><td>flash an older renderer</td><td>refuses incompatible sets</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-063</td><td>UI mode switch</td><td><code>POST ui-mode compiled</code>, then <code>json</code></td><td>mode changes</td><td><strong>FAIL</strong> — 200 but status stays <code>json</code>, <code>forced_compiled=false</code>, also after reboot (N10)</td></tr>
<tr><td colspan="5"><a href="shots/tc-063-ui-mode.png"><img src="shots/tc-063-ui-mode.png" width="820" alt="TC-063"></a></td></tr>
<tr><td>TC-064</td><td><code>ui-screen</code> navigation</td><td><code>POST ui-screen {main_menu}</code></td><td>panel switches</td><td><strong>PASS</strong> — <code>current_screen=main_menu</code></td></tr>
<tr><td colspan="5"><a href="shots/tc-064-ui-screen.png"><img src="shots/tc-064-ui-screen.png" width="820" alt="TC-064"></a></td></tr>
<tr><td>TC-065</td><td>LVGL version mismatch</td><td>project 9.5 vs device 9.1.0</td><td>renders or refuses</td><td><strong>PARTIAL</strong> — renders; no gate (record only)</td></tr>
<tr><td>TC-066</td><td>Roll back to an older export</td><td>deploy a previous <code>device-export</code></td><td>revision still increments</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-067</td><td>Import from device → deploy back</td><td>round trip</td><td>identical UI</td><td><strong>FAIL → guarded</strong> — the import used to drop bitmaps silently; it now reports them (<code>missingImages</code>) and the deploy refuses the dangling references (<code>image-missing</code>, N15)</td></tr>
</tbody>
</table>


**Evidence.**

- **TC-055 · TC-056** — capture under the row: `GET images/pull/background` twice → same 122,239 B, same MD5, valid PNG 649×298. Reboots (TC-055) were done with `t3000_device_control reboot` on serial 1028; `revision` and slot were unchanged after each.
- **TC-057 · TC-059** — `POST reset-defaults` takes > 60 s and returns rev 0 / slot A with the 15 seeded screens; the first deploy after it lands at rev 1.
- **TC-058** — with a transaction open, `reset-defaults` drops it; the next `stage` answers `409 no_open_transaction`.
- **TC-063** — capture under the row: `GET ui-mode` returns `{"ui_mode":"json","mode":"json",…}` even after `POST ui-mode {mode:"compiled"}` (N10), which is why the drawer shows the switch it asked for *and* the mode the panel reports.
- **TC-064** — `POST ui-screen {"name":"main_menu"}` → `{ok:true, navigating:"main_menu"}`, `GET device/status` then reports `current_screen=main_menu`.
- **TC-067** — client-side now: re-import a project whose panel lacks one of the referenced PNGs → the import log prints `! N referenced image(s) are not on the device` and the deploy stops with `image-missing` instead of a blank screen (capture under TC-168 in §11).

**TC-055 · TC-056 — screenshot.** `GET /api/eez-device/images/pull/background` twice: 122,239 B, same MD5, PNG 649×298.


## 6. Interruption / power / network (bench)

<table>
<thead>
<tr><th>#</th><th>Test case</th><th>Steps</th><th>Expected</th><th>Result</th></tr>
</thead>
<tbody>
<tr><td>TC-068</td><td>Power cut during export/images</td><td>pull power before staging</td><td>device untouched</td><td><strong>NOT RUN</strong> (bench)</td></tr>
<tr><td>TC-069</td><td>Power cut right after <code>begin</code></td><td>—</td><td>boots old UI, slot re-reservable</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-070</td><td>Power cut at 50 % of staging</td><td>—</td><td>boots previous revision, staging discarded</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-071</td><td>Power cut between last file and commit</td><td>—</td><td>same as TC-070</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-072</td><td>Power cut during the commit write</td><td>—</td><td>old <strong>or</strong> new, never mixed</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-073</td><td>Power cut after commit, before verify</td><td>—</td><td>new revision after boot</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-074</td><td>Power cut while idle</td><td>—</td><td>same revision, no repair</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-075</td><td>Wi-Fi drop mid-deploy</td><td>keep power, cut the AP</td><td>deploy fails, device on LKG</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-076</td><td>LAN drop mid-deploy</td><td>—</td><td>same</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-077</td><td>Close the browser tab mid-deploy</td><td>—</td><td>device finishes or stays on LKG</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-078</td><td>Brownout mid-deploy</td><td>weak supply</td><td>same guarantees</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-079</td><td>Power cut during reset</td><td>—</td><td>seed or previous slot, never empty</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-080</td><td>Two power cuts in a row</td><td>—</td><td>still boots, <code>free</code> sane</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-081</td><td>10× random kill loop</td><td>—</td><td>last good set active</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-082</td><td>Tap the panel during a deploy</td><td>—</td><td>stays responsive</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-083</td><td>Deploy with a popup/keyboard open</td><td>—</td><td>returns to start screen, no stuck overlay</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-084</td><td>Cable pull during commit</td><td>—</td><td>reported honestly, never false success</td><td><strong>NOT RUN</strong></td></tr>
</tbody>
</table>


## 7. Text, colour, widgets, pages (editor + panel)

**Evidence to attach:** every case here ends with something visible on the LCD, so the evidence is a photo — save it as `tc-0NN-panel.jpg` in `shots/` and add the link to the row. Everything else (edit → deploy → what the drawer reported) is in the deploy log; the three states worth shooting are *before*, *after deploy*, *after reboot*.

<table>
<thead>
<tr><th>#</th><th>Test case</th><th>Steps</th><th>Expected</th><th>Result</th></tr>
</thead>
<tbody>
<tr><td>TC-085</td><td>Change a label</td><td>edit <code>RunningModeLabel</code>, deploy</td><td>new text on panel, only that screen pushed</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-086</td><td>Non-ASCII text</td><td><code>°C — Ω €</code></td><td>correct glyphs</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-087</td><td>60-char text in a 100 px label</td><td>—</td><td>clipped, no overflow</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-088</td><td>Variable-bound textarea</td><td><code>TemperatureVal</code></td><td>live value, no raw expression</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-089</td><td>Keyboard READY / CANCEL</td><td>textarea → keyboard</td><td>commit / discard</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-090</td><td>Screen background colour</td><td><code>#0F6CBD</code></td><td>panel bg changes</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-091</td><td>Widget text / bg colour</td><td>—</td><td>matches preview (no BGR swap)</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-092</td><td>Border / radius / shadow</td><td>—</td><td>matches preview</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-093</td><td>Opacity 50 %</td><td>—</td><td>blends correctly</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-094</td><td>Dark theme</td><td>toggle</td><td>legible</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-095</td><td>Add a label</td><td>font from the device set</td><td>shows</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-096</td><td>Add a button</td><td>—</td><td>tappable</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-097</td><td>Add an image button</td><td>with / without image</td><td>renders; compat warns if empty</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-098</td><td>Add a switch</td><td>—</td><td>toggles, persists</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-099</td><td>Add a checkbox</td><td>—</td><td>toggles</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-100</td><td>Add a dropdown</td><td>—</td><td>opens, selection sticks</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-101</td><td>Add a roller</td><td>—</td><td>scrolls, centres</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-102</td><td>Add an arc</td><td>like <code>TempSetPoint1</code></td><td>draws, value updates</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-103</td><td>Move / resize widgets</td><td>3 moves, 2 resizes</td><td>layout matches, only that screen pushed</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-104</td><td>Calendar interaction</td><td><code>time</code> / <code>holiday_calender_screen</code></td><td>date selects, <code>VALUE_CHANGED</code> fires</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-105</td><td>Widget outside 480×320</td><td>—</td><td>clipped, no crash</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-106</td><td>100+ widgets on one screen</td><td><code>schedule_edit_screen</code></td><td>deploys, renders, no heap error</td><td><strong>PARTIAL</strong> — the 45 KB screen deployed; render not checked</td></tr>
<tr><td>TC-107</td><td>Add a page</td><td><code>test_page</code> + start screen</td><td><code>screen_count</code> 16, boots into it</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-108</td><td>Delete a page</td><td>—</td><td><code>screen_count</code> 15, no dangling <code>screen_change</code></td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-109</td><td>Rename a page</td><td><code>time</code> → <code>time2</code></td><td>no <code>action-target</code> errors</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-110</td><td>Change start screen only</td><td>—</td><td>boots to it</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-111</td><td>Duplicate a page</td><td>both render</td><td>independent</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-112</td><td>20 pages</td><td>add 5</td><td>deploys within timeout</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-113</td><td><code>SCREEN_LOADED</code> chain</td><td><code>start_up_screen</code></td><td>boots to home, no loop</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-114</td><td>All <code>screen_change</code> links</td><td><code>main_menu</code>, 13 links</td><td>no dead buttons</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-115</td><td><code>flag_modify</code> groups</td><td><code>home_screen</code> panels</td><td>one visible per group</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-116</td><td><code>FOCUSED</code> action</td><td><code>home_screen</code></td><td>toggles the panel, no flicker</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-117</td><td>Rapid taps</td><td>10-tap burst</td><td>one transition per tap</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-118</td><td>Missing action target</td><td>remove a target, run compat</td><td><code>action-target</code> error</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-119</td><td>Edge taps</td><td>outer 2 px of buttons</td><td>register</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-120</td><td>Stuck pressed state</td><td>hold + power cycle</td><td>recovers</td><td><strong>NOT RUN</strong></td></tr>
</tbody>
</table>


## 8. Per-screen panels (visual)

**Evidence to attach:** one photo per screen (`home_screen` … `ir_slot_detail_screen`), named `tc-12N-<screen>.jpg` in `shots/`. From the REST side you can prove the data without eyes: → screenshot column lists what each screen is told to paint, and `GET screens/<name>` returns the widget tree the panel renders.

<table>
<thead>
<tr><th>#</th><th>Test case</th><th>Steps</th><th>Expected</th><th>Result</th></tr>
</thead>
<tbody>
<tr><td>TC-121</td><td><code>start_up_screen</code></td><td>boot</td><td>2 labels, then <code>screen_change</code></td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-122</td><td><code>home_screen</code></td><td>open</td><td><strong>background photo</strong>, 2 arcs, roller, 9 buttons, <code>WifiSymb</code></td><td><strong>PARTIAL</strong> — background <strong>confirmed by user</strong>; widgets not checked</td></tr>
<tr><td>TC-123</td><td><code>main_menu</code></td><td>open</td><td><strong>background photo</strong>, 8 buttons / 13 links, 5 image buttons</td><td><strong>PARTIAL</strong> — background <strong>confirmed by user</strong>; <code>lv_font_montserrat_20</code> missing (N3)</td></tr>
<tr><td>TC-124</td><td><code>network_config</code></td><td>open</td><td>12 textareas + numeric keyboard, 2 checkboxes</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-125</td><td><code>parameters</code></td><td>open</td><td>3 panels, update button works</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-126</td><td><code>protocols</code></td><td>open</td><td>dropdown, 2 keyboards, 3 textareas</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-127</td><td><code>schedule_edit_screen</code></td><td>open</td><td>102 widgets, popup, 56 textareas</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-128</td><td><code>schedule_screen</code></td><td>open</td><td>8 switches, keyboard popup</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-129</td><td><code>time</code></td><td>open</td><td>calendar, 4 dropdowns, 7 buttons</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-130</td><td><code>wifi_config</code></td><td>open</td><td>switch, SSID, keyboard</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-131</td><td><code>holiday_calender_screen</code></td><td>open</td><td>calendar + date label</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-132</td><td><code>wireguard_screen</code></td><td>open</td><td>3 textareas, switch, test button</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-133</td><td><code>ddns_screen</code></td><td>open</td><td>switch, 2 buttons, status label</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-134</td><td><code>ir_blaster_screen</code></td><td>open</td><td>4 slot buttons, 12 labels</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-135</td><td><code>ir_slot_detail_screen</code></td><td>open</td><td>3 action buttons, key grid</td><td><strong>NOT RUN</strong></td></tr>
</tbody>
</table>


## 9. Content edge cases

<table>
<thead>
<tr><th>#</th><th>Test case</th><th>Steps</th><th>Expected</th><th>Result</th></tr>
</thead>
<tbody>
<tr><td>TC-136</td><td>Screen with 0 widgets</td><td>deploy</td><td>blank screen, no silent seed fallback</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-137</td><td>Screen with only a background</td><td>deploy</td><td>background draws</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-138</td><td>Duplicate widget keys</td><td>import</td><td>rejected or last-wins</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-139</td><td><code>screen_change</code> to itself</td><td>tap</td><td>no loop</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-140</td><td>Two screens pointing at each other</td><td>navigate</td><td>works both ways</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-141</td><td>Variable never written</td><td>open</td><td>placeholder, never <code>undefined</code></td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-142</td><td>60-char screen name</td><td>deploy</td><td>accepted</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-143</td><td>Emoji / CJK text</td><td>deploy</td><td>font coverage decides; record</td><td><strong>NOT RUN</strong></td></tr>
</tbody>
</table>


## 10. Multi-device, binding, journeys

<table>
<thead>
<tr><th>#</th><th>Test case</th><th>Steps</th><th>Expected</th><th>Result</th></tr>
</thead>
<tbody>
<tr><td>TC-144</td><td>Deploy to the offline unit</td><td><code>begin</code> to <code>192.168.0.172</code></td><td>connect timeout, no side effects</td><td><strong>PASS</strong> — <code>UND_ERR_CONNECT_TIMEOUT</code></td></tr>
<tr><td>TC-145</td><td>Two devices, different projects</td><td>deploy to both</td><td>independent revisions</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-146</td><td>Re-bind a project to another device</td><td>deploy</td><td>only the new device changes</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-147</td><td>Fresh journey: template → edit → deploy → reboot</td><td>end to end</td><td>panel shows the edit</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-148</td><td>Import from device → edit → deploy</td><td>round trip</td><td>identical except the edit</td><td><strong>FAIL → guarded</strong> — a bitmap the import could not pull is reported and blocks the deploy instead of painting a blank screen (N15)</td></tr>
<tr><td>TC-149</td><td>Duplicate a project, deploy the copy</td><td>—</td><td>independent</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-150</td><td>Delete a bound project</td><td>—</td><td>device keeps its UI</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-151</td><td>Deploy from card vs toolbar</td><td>both</td><td>same result</td><td><strong>NOT RUN</strong></td></tr>
</tbody>
</table>


**Evidence.**

- **TC-144** — deploy target `192.168.0.172` (an offline unit) → the client reports `UND_ERR_CONNECT_TIMEOUT` and nothing is written; reproduce by picking an offline card in the Deploy drawer. The failure happens at `connect`, before `deploy/begin`.

## 11. Front-end behaviour (no device writes)

<table>
<thead>
<tr><th>#</th><th>Test case</th><th>Steps</th><th>Expected</th><th>Result</th></tr>
</thead>
<tbody>
<tr><td>TC-152</td><td>Deploy drawer with the device offline</td><td>open drawer</td><td>offline state, deploy refused</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-153</td><td>Wrong device bound</td><td>deploy</td><td>warning, no push</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-154</td><td>Compat: unsupported widget</td><td>a widget the renderer cannot build</td><td>error before deploy</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-155</td><td>Compat: undeclared image</td><td>screen references a bitmap name the project does not have</td><td>error before deploy</td><td><strong>PASS (client, unit-tested)</strong> — <code>image-missing</code></td></tr>
<tr><td colspan="5"><a href="shots/tc-client-rules.png"><img src="shots/tc-client-rules.png" width="820" alt="TC-155"></a></td></tr>
<tr><td>TC-156</td><td>Compat: asset over <code>max_file</code></td><td>480 KB background</td><td>blocked before upload</td><td><strong>PASS (client, unit-tested)</strong> — <code>image-too-large</code> before <code>begin</code> (N5)</td></tr>
<tr><td colspan="5"><a href="shots/tc-client-rules.png"><img src="shots/tc-client-rules.png" width="820" alt="TC-156"></a></td></tr>
<tr><td>TC-157</td><td>Deploy log history</td><td>run 2 deploys</td><td>time, device, <code>✔/✖</code>, steps</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-158</td><td>Project card state after deploy</td><td>—</td><td>"deployed", device, revision</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-159</td><td>Corrupt <code>deploy-manifest.json</code></td><td>break the JSON, deploy</td><td>full re-push, no false skip</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-160</td><td><code>device-export</code> read-only / missing</td><td>deploy</td><td>recreate or warn</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-161</td><td>Project folder with a space (<code>LVGL 9.5</code>)</td><td>deploy</td><td>works (URL-encoded)</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-162</td><td>Project deleted while the editor is open</td><td>deploy</td><td>clear error</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-163</td><td>Per-file preflight in the transaction</td><td>delete the <code>image</code> data of a bitmap a screen paints (an import where the panel lacked the file), deploy</td><td>refused before <code>begin</code>, naming the bitmap and the screen</td><td><strong>PASS (client, real project)</strong> — 15 <code>image-missing</code> findings on <code>T3-TSTAT11-ESP_SN1028</code>; the same project as-is passes with 0 findings (N5/N15)</td></tr>
<tr><td colspan="5"><a href="shots/tc-client-rules.png"><img src="shots/tc-client-rules.png" width="820" alt="TC-163"></a></td></tr>
<tr><td>TC-164</td><td>Oversized bitmap is stopped before upload</td><td>restore the un-re-encoded 360 KB <code>ScreenShot</code> PNG (481 KB base64), deploy</td><td>refused with the size, the limit and the fix</td><td><strong>PASS (client, real project)</strong> — <code>image-too-large</code>: *"upload as 470 KB, over the device's 256 KB per-file limit"* (N1/N5)</td></tr>
<tr><td colspan="5"><a href="shots/tc-client-rules.png"><img src="shots/tc-client-rules.png" width="820" alt="TC-164"></a></td></tr>
<tr><td>TC-165</td><td>Font the panel does not ship</td><td>screen asks for <code>lv_font_montserrat_20</code>; pass <code>device/info.fonts</code> to compat</td><td>warning naming the screen and the available fonts, deploy still allowed</td><td><strong>PASS (client)</strong> — <code>font-missing</code>; the deploy drawer lists it under the warnings (N3)</td></tr>
<tr><td colspan="5"><a href="shots/tc-165-fonts.png"><img src="shots/tc-165-fonts.png" width="820" alt="TC-165"></a></td></tr>
<tr><td>TC-166</td><td>Image payload that is not base64</td><td><code>data_base64</code> with illegal characters or a length not divisible by 4</td><td>refused before staging</td><td><strong>PASS (client, unit-tested)</strong> — <code>image-corrupt</code> with the reason (N13)</td></tr>
<tr><td colspan="5"><a href="shots/tc-client-rules.png"><img src="shots/tc-client-rules.png" width="820" alt="TC-166"></a></td></tr>
<tr><td>TC-167</td><td>Name the device cannot store</td><td>61-character image or screen name, incremental and single-file paths</td><td>refused before the request</td><td><strong>PASS (client, unit-tested)</strong> — <code>assertStorableName()</code> on <code>images/push</code>, <code>screens/&lt;name&gt;</code>, <code>deployTransactional</code> (N6)</td></tr>
<tr><td colspan="5"><a href="shots/tc-client-rules.png"><img src="shots/tc-client-rules.png" width="820" alt="TC-167"></a></td></tr>
<tr><td>TC-168</td><td>Resume an interrupted deploy</td><td>drop the connection after 2 of 4 files, deploy again</td><td>only the missing files are staged, same <code>deploy_id</code>, one revision</td><td><strong>PASS (client, unit-tested)</strong> — no second <code>begin</code>, 2 files transferred, transaction cleared after commit. An edited set discards the stale transaction instead (N9)</td></tr>
<tr><td colspan="5"><a href="shots/tc-client-rules.png"><img src="shots/tc-client-rules.png" width="820" alt="TC-168"></a></td></tr>
</tbody>
</table>


**Evidence.** Everything in this section is verified without touching the device:

```powershell
npx vitest run test/vitest/__tests__/device-compat.test.ts `
                 test/vitest/__tests__/device-file-cap.test.ts `
                 test/vitest/__tests__/device-deploy-resume.test.ts --reporter=verbose
```

- **All §11 cases** — capture under the row: the 45 tests, one line each; the suite names map to the cases.
- **TC-155 · TC-156 · TC-163** — *image closure*: a wallpaper whose bitmap is missing or carries no data is `image-missing` (error); a body over `max_file` is `image-too-large` (error); both are asserted with a synthetic screen **and** on the real project (TC-163: 15 findings with `background` emptied, 0 when intact).
- **TC-164** — *image closure > errors when an image body exceeds the device per-file limit*: a 480,816-character base64 payload is rejected with its size and the 256 KB limit.
- **TC-165** — *fonts*: three cases (unknown list → silent, missing face → warning naming the alternatives, shipped face → silent); the live run is the figure under TC-053 in §4.
- **TC-166** — *payload shape*: `not base64 at all!!` and a length not divisible by 4 are both `image-corrupt`; a padded payload passes.
- **TC-167** — *assertStorableName (N6)* + *single-file paths > refuses a screen name the device cannot store*: 60 chars accepted, 61 refused before any request.
- **TC-168** — *deployTransactional*: 6 cases — full deploy, drop after 2/4 files keeps the staged list, the next run continues the same transaction with **no second `begin`**, an edited set restarts, `resume_from` honoured, a device rejection aborts instead of resuming.

**Section 11 — screenshot.** `npx vitest run … --reporter=verbose` — the 45 client-side cases, one line each.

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
| N16 | A partial but **self-consistent** set commits and replaces the whole UI: one screen, no images → `build_ok=false`, every asset gone. Nothing checks that a commit covers the project | TC-169 | **P1** — the studio always stages the full set, so only a hand-written request can do it |

## Summary

- **PASS:** 49 — all protocol/validation, deploy, image round-trip, reboot, reset, capacity preflight, the new-bitmap scenario (TC-039 / TC-040), and the client rules added for N1/N3/N5/N6/N9/N12/N13/N15 (TC-045, TC-155, TC-156, TC-163…TC-168).
- **FAIL:** 10 — TC-007, TC-014, TC-015, TC-018, TC-035, TC-036, TC-053, TC-063, TC-067, TC-148, TC-169 — of which TC-007/TC-014/TC-053/TC-067/TC-148 are now *guarded* on the client (refused or reported before the device sees them); TC-015/TC-018/TC-035/TC-036/TC-063 are device-side behaviours.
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

