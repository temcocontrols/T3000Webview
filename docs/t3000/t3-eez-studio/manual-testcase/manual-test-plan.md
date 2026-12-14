# Dynamic ui test cases

**Device** — `T3-TSTAT11-ESP`, serial 1028, `192.168.1.66`, panel 1025, 480×320, LVGL 9.1.0, RGB565
**Project** — `T3-TSTAT11-ESP_SN1028`, 15 screens, 17 bitmaps, 10 fonts (15 pages)
**App** — `http://localhost:3003/index.html#/t3000/design`
**Storage** — `max_file` 262,144 B · total 1,920,401 B · used 837,587 B · free 1,082,814 B · slot_free 1,644,464 B · reserved 65,536 B (read at rev 1; `used` counts both slots plus whatever the seed-tier fallback left on the partition)
**Capabilities** — fonts `montserrat_10/16/18/30/36/40`, `Arial80` · 512 KB body limit · `ui-mode` auto | json | compiled · `deploy/begin` accepts `schema` 1 only (`422 schema_unsupported`, `supported:[1]`) · `device/info.images` is a **compiled** list (23), never the deployed assets
**Last run** — 2026-12-14 20:52, revision 1 / slot B, `build_ok=true`, `mode=json`, `current_screen=home_screen` — the two flash rows (TC-060 / TC-061) ran over USB: the corrupt screen was repaired from the seed at rev 29, deleting `/commit.json` dropped the panel to rev 0 / seed tier, and the deployed 32-file set was then put back as rev 1. Before that: the content-edge probe (TC-136 / 138 / 142 / 143) at rev 29, the rollback (TC-066) at rev 26 → 27, the 20-deploy soak (TC-054), TC-051, and two full redeploys after TC-169 (N16) and the stale-transaction probe (N17)

**How to re-run a row.** Paste the script from the row itself (the `hit` helper is at the top of §1); §11 is offline and
names its suites. The capture under a row is the console transcript of that run — click it for full size. Rows with no
capture are destructive (deploy, reset, reboot) or need eyes on the panel, so they name the observable instead.

**Rows that need the panel’s flash.** TC-060 and TC-061 damage a file on the device itself, which no HTTP route can do
(§5). Measured on SN 1028 the UI lives in **SPIFFS** on `screen_data` at `0x780000` (2 MB), with two slots inside it
(`/A/…`, `/B/…`) and `/commit.json` at the root. `bench/esp-fs-surgery.py` reads and edits such an image offline
(`list`, `corrupt`, `delete`); `bench/esp-fs-session.py` does the USB side in one download-mode session — read the
partition, apply the edit, write it back, reset — and keeps `fs-backup.bin` for `restore`. Both were checked offline by
rebuilding the two images that were actually flashed, byte-identical. The board has no reset wiring, so entering download
mode means holding J6 (IO0) while the panel powers up, and after a write the panel has to be power-cycled by hand.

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
$id = (hit POST "deploy/begin" (@{ schema = 1; revision = 200; start_screen = "home_screen"; files = 1; bytes = 10 } | ConvertTo-Json)) -replace '.*"deploy_id":"([^"]+)".*', '$1'
hit POST "deploy/$id/abort"
```

**Keep that `$id`.** `abort` with an id the device never opened answers `200 {"ok":true}` and clears nothing, so a `begin` whose id is lost leaves the device refusing every later deploy with `409 deploy_in_progress` — across a reboot, until `reset-defaults` (N17, TC-170).

<table>
<thead>
<tr><th>#</th><th>Test case</th><th>Script</th><th>Expected</th><th>Result</th></tr>
</thead>
<tbody>
<tr><td>TC-001</td><td>Second <code>begin</code> while one is open</td><td><code>hit POST "deploy/begin"</code> ×2</td><td><code>409 deploy_in_progress</code></td><td><strong>PASS</strong> — 200, then <code>409</code></td></tr>
<tr><td colspan="5"><a href="shots/tc-001-begin-twice.png"><img src="shots/tc-001-begin-twice.png" width="820" alt="TC-001"></a></td></tr>
<tr><td>TC-002</td><td>Malformed screen JSON</td><td><code>hit PUT "deploy/&lt;id&gt;/file?path=screens%2Fx" -Body '{'</code></td><td>4xx, nothing written</td><td><strong>PASS</strong> — <code>422 {"error":"invalid_json","path":"screens/x"}</code></td></tr>
<tr><td colspan="5"><a href="shots/tc-002-malformed-json.png"><img src="shots/tc-002-malformed-json.png" width="820" alt="TC-002"></a></td></tr>
<tr><td>TC-003</td><td>Wrong area</td><td><code>hit PUT "deploy/&lt;id&gt;/file?path=foo%2Fbar"</code></td><td>400</td><td><strong>PASS</strong> — <code>400 bad_area</code></td></tr>
<tr><td colspan="5"><a href="shots/tc-003-wrong-area.png"><img src="shots/tc-003-wrong-area.png" width="820" alt="TC-003"></a></td></tr>
<tr><td>TC-004</td><td>Path traversal</td><td><code>hit PUT "deploy/&lt;id&gt;/file?path=images%2F..%2F..%2Fevil"</code></td><td>400</td><td><strong>PASS</strong> — <code>400 bad_name</code></td></tr>
<tr><td colspan="5"><a href="shots/tc-004-traversal.png"><img src="shots/tc-004-traversal.png" width="820" alt="TC-004"></a></td></tr>
<tr><td>TC-005</td><td>Illegal characters in a name</td><td><code>hit PUT "deploy/&lt;id&gt;/file?path=screens%2Fbad%20name%231"</code></td><td>400</td><td><strong>PASS</strong> — <code>400 bad_name</code></td></tr>
<tr><td colspan="5"><a href="shots/tc-005-illegal-chars.png"><img src="shots/tc-005-illegal-chars.png" width="820" alt="TC-005"></a></td></tr>
<tr><td>TC-006</td><td>61-character screen name</td><td><code>hit PUT "deploy/&lt;id&gt;/file?path=screens%2F&lt;61×a&gt;"</code></td><td>400</td><td><strong>PASS</strong> — <code>400 bad_name</code></td></tr>
<tr><td colspan="5"><a href="shots/tc-006-name-61.png"><img src="shots/tc-006-name-61.png" width="820" alt="TC-006"></a></td></tr>
<tr><td>TC-007</td><td>Image body that is not base64</td><td><code>hit PUT "deploy/&lt;id&gt;/file?path=images%2Fprobe" -Body '{"name":"probe","data_base64":"!!!!"}'</code></td><td>4xx</td><td><strong>FAIL (device) / blocked (client)</strong> — stored with <code>200</code>; <code>image-corrupt</code> stops the deploy before <code>begin</code>, and the transport itself now refuses the body (N13)</td></tr>
<tr><td colspan="5"><a href="shots/tc-007-not-base64.png"><img src="shots/tc-007-not-base64.png" width="820" alt="TC-007"></a></td></tr>
<tr><td>TC-008</td><td>Closure check at commit</td><td>stage <code>home_screen</code> alone, then <code>hit POST "deploy/&lt;id&gt;/commit"</code></td><td>422 listing every referenced bitmap the transaction did not stage</td><td><strong>PASS</strong> — <code>422 validation_failed</code> with 10 entries in <code>problems[]</code> (<code>images/rightarrow: missing</code> …), nothing activated. But a name that exists <em>nowhere</em> is not reported: with <code>no_such_bitmap</code> in <code>bitmaps[]</code> and painted by a widget the same commit lists the same 10 and ignores it (N18)</td></tr>
<tr><td colspan="5"><a href="shots/tc-008-closure.png"><img src="shots/tc-008-closure.png" width="820" alt="TC-008"></a></td></tr>
<tr><td>TC-009</td><td>Double commit</td><td><code>hit POST "deploy/&lt;id&gt;/commit"</code> ×2</td><td>2nd rejected, revision unchanged</td><td><strong>PASS</strong> — 2nd <code>422</code>, rev unchanged</td></tr>
<tr><td>TC-010</td><td>Abort after commit</td><td><code>hit POST "deploy/&lt;id&gt;/abort"</code> on a committed txn</td><td>no effect</td><td><strong>PASS</strong> — <code>200 {ok:true}</code>, rev unchanged</td></tr>
<tr><td>TC-011</td><td>Stage after abort</td><td><code>abort</code>, then <code>hit PUT "deploy/&lt;id&gt;/file?path=screens%2Fx"</code></td><td>4xx</td><td><strong>PASS</strong> — <code>409 no_open_transaction</code></td></tr>
<tr><td colspan="5"><a href="shots/tc-011-stage-after-abort.png"><img src="shots/tc-011-stage-after-abort.png" width="820" alt="TC-011"></a></td></tr>
<tr><td>TC-012</td><td>Empty image name</td><td><code>hit POST "images/push" '{"name":"","data_base64":"AAAA"}'</code></td><td>400</td><td><strong>PASS</strong> — <code>400 Image name missing</code></td></tr>
<tr><td colspan="5"><a href="shots/tc-012-empty-name.png"><img src="shots/tc-012-empty-name.png" width="820" alt="TC-012"></a></td></tr>
<tr><td>TC-013</td><td>Body over the 512 KB read cap</td><td><code>images/push</code> with a 614,400-char base64 body</td><td>4xx</td><td><strong>PASS</strong> — <code>400 Failed to read body</code></td></tr>
<tr><td colspan="5"><a href="shots/tc-013-body-600kb.png"><img src="shots/tc-013-body-600kb.png" width="820" alt="TC-013"></a></td></tr>
<tr><td>TC-014</td><td>61-character image name</td><td><code>hit POST "images/push"</code> with a 61-char name</td><td>4xx name error</td><td><strong>FAIL (device) / blocked (client)</strong> — <code>500 Failed to store image in flash</code>: the name is never validated, so the write is attempted and the filesystem refuses it; <code>assertStorableName()</code> stops it first (N6)</td></tr>
<tr><td colspan="5"><a href="shots/tc-014-image-name-61.png"><img src="shots/tc-014-image-name-61.png" width="820" alt="TC-014"></a></td></tr>
<tr><td>TC-015</td><td>Unknown deploy id</td><td><code>hit GET "deploy/does-not-exist"</code></td><td>404</td><td><strong>FAIL</strong> — <code>200 {"deploy_id":"does-not-exist","active_slot":"A","revision":1}</code>: the id is echoed back with the <em>active</em> slot and revision, so any client asking “is my transaction still open?” is always told yes (N7)</td></tr>
<tr><td colspan="5"><a href="shots/tc-015-unknown-deploy.png"><img src="shots/tc-015-unknown-deploy.png" width="820" alt="TC-015"></a></td></tr>
<tr><td>TC-016</td><td>Commit an empty transaction</td><td><code>begin</code>, then <code>hit POST "deploy/&lt;id&gt;/commit"</code></td><td>422, revision unchanged</td><td><strong>PASS</strong> — <code>422 validation_failed</code></td></tr>
<tr><td colspan="5"><a href="shots/tc-016-commit-empty.png"><img src="shots/tc-016-commit-empty.png" width="820" alt="TC-016"></a></td></tr>
<tr><td>TC-017</td><td>Abort restores the slot</td><td><code>GET storage/capacity</code> → <code>begin</code> → <code>abort</code> → <code>GET storage/capacity</code></td><td>rev + free unchanged</td><td><strong>PASS</strong> — <code>free</code> 1,546,913 → 1,546,913, <code>used</code> 373,488 → 373,488, rev 1 → 1</td></tr>
<tr><td colspan="5"><a href="shots/tc-017-abort-slot.png"><img src="shots/tc-017-abort-slot.png" width="820" alt="TC-017"></a></td></tr>
<tr><td>TC-018</td><td><code>begin</code> with <code>bytes</code> &gt; free slot</td><td><code>hit POST "deploy/begin"</code> with <code>bytes = 2097152</code></td><td>507</td><td><strong>FAIL</strong> — <code>200</code> (N14)</td></tr>
<tr><td colspan="5"><a href="shots/tc-018-begin-too-big.png"><img src="shots/tc-018-begin-too-big.png" width="820" alt="TC-018"></a></td></tr>
<tr><td>TC-019</td><td>Resume after a dropped client</td><td>stage 2 files, then <code>hit GET "deploy/&lt;id&gt;"</code></td><td>lists the 2 staged files</td><td><strong>PARTIAL</strong> — the answer is <code>{"deploy_id":"…","active_slot":"A","revision":1}</code>: no file list (N9) and the <em>active</em> slot, not the <code>B</code> it is staging into (N7); the client keeps its own record (TC-168)</td></tr>
<tr><td colspan="5"><a href="shots/tc-019-resume-view.png"><img src="shots/tc-019-resume-view.png" width="820" alt="TC-019"></a></td></tr>
<tr><td>TC-020</td><td>Two deploys at once (two tabs)</td><td><code>hit POST "deploy/begin"</code> from a second client</td><td>409 in the second</td><td><strong>PASS</strong> — same guard</td></tr>
<tr><td colspan="5"><a href="shots/tc-020-two-tabs.png"><img src="shots/tc-020-two-tabs.png" width="820" alt="TC-020"></a></td></tr>
<tr><td>TC-021</td><td>Duplicate deploy (no changes)</td><td>deploy the same project twice from the drawer</td><td>2nd is a no-op</td><td><strong>PARTIAL</strong> — the protocol has no “nothing changed” notion: a second identical set would be accepted and commit a new revision. The skip is the studio’s manifest/signature comparison, which <strong>TC-029 confirms end to end</strong> (banner <em>No changes to deploy</em>, <code>0 screen(s), 0 image(s) changed</code>)</td></tr>
<tr><td>TC-169</td><td>Commit a partial but self-consistent set</td><td>stage <strong>one</strong> screen with no image references, then <code>commit</code></td><td>refused: a deploy must replace the whole set</td><td><strong>FAIL</strong> — accepted: the device activated a 1-screen set (<code>build_ok=false</code>, every asset gone). Recovered by redeploying the 34-file set. See N16</td></tr>
<tr><td>TC-170</td><td>Abort with an id that was never opened</td><td><code>begin</code>, lose the id, <code>hit POST "deploy/never-existed/abort"</code>, then <code>begin</code> again</td><td>404, and the open transaction either cleared or reported</td><td><strong>FAIL (device)</strong> — the abort answers <code>200 {"ok":true}</code> and clears nothing, so every later <code>begin</code> is <code>409 deploy_in_progress</code>. It survives <code>POST reboot</code>; only <code>reset-defaults</code> clears it, which wipes the UI to factory and needs a full redeploy (N17)</td></tr>
</tbody>
</table>

## 2. Happy path and revision state

<table>
<thead>
<tr><th>#</th><th>Test case</th><th>Steps</th><th>Expected</th><th>Result</th></tr>
</thead>
<tbody>
<tr><td>TC-022</td><td>Full transactional deploy</td><td>stage 34 files (15 screens + 19 images), commit</td><td><code>200 {ok, revision+1, slot flipped, applied}</code></td><td><strong>PASS</strong> — <code>{"ok":true,"revision":2,"slot":"B","active_slot":"B","applied":true,"screens":15,"images":19}</code> for 34 files / 353,643 B (measured 2026-12-14 14:52)</td></tr>
<tr><td colspan="5"><a href="shots/tc-022-device-status.png"><img src="shots/tc-022-device-status.png" width="820" alt="TC-022"></a></td></tr>
<tr><td>TC-023</td><td>Revision/slot after deploy</td><td><code>GET device/status</code></td><td>rev +1, slot flips, <code>build_ok=true</code></td><td><strong>PASS</strong> — rev 1→2, slot A→B, tier 1, <code>build_ok=true</code>, <code>last_error=""</code>, <code>current_screen=home_screen</code>. <em>Caveat:</em> the same run also showed a commit reporting <code>slot:"A", active_slot:"A"</code> with <code>revision</code> unchanged at 1 — after the app’s per-screen deploy, the next transaction staged into the <strong>active</strong> slot and applied in place (N19)</td></tr>
<tr><td colspan="5"><a href="shots/tc-023-device-info.png"><img src="shots/tc-023-device-info.png" width="820" alt="TC-023"></a></td></tr>
<tr><td>TC-024</td><td>Deploy duration (251 KB set)</td><td>time a 38-file deploy of the factory set</td><td>record</td><td><strong>PASS</strong> — 88 s staging + 6 s commit = 94 s (drawer step log)</td></tr>
<tr><td>TC-025</td><td>Deploy duration (real project)</td><td>time the 34-file real set</td><td>record</td><td><strong>PASS</strong> — <strong>2.9 s begin + 115.9 s staging (3,408 ms/file) + 9.2 s commit = 128.0 s</strong> for 34 files / 353,643 B</td></tr>
<tr><td>TC-026</td><td>Manifest agrees with the device</td><td>compare <code>deploy-manifest.json</code> with the device</td><td>same revision, screen count, asset list</td><td><strong>PASS</strong> — after the app's deploy (TC-028) the manifest reads <code>revision 1</code>, <code>screenCount 15</code>, <code>imageCount 17</code>, <code>exportedAt 07:08Z</code>, matching the device (rev 1, 15 screens) and the 15 screen JSONs + 17 PNGs on disk. It was stale before that — <code>revision 0</code>, 17 images vs 19 PNGs — which <code>image-missing</code> refused (N15)</td></tr>
<tr><td colspan="5"><a href="shots/tc-026-manifest-vs-device.png"><img src="shots/tc-026-manifest-vs-device.png" width="820" alt="TC-026"></a></td></tr>
<tr><td>TC-027</td><td>Open project in Design Hub</td><td>card → editor</td><td>15 pages, no error</td><td><strong>PASS</strong> — the editor opens on <code>home_screen</code> (480 × 320): page list, widget tree and canvas all populated, status bar <em>Saved</em>, no error toast; the deploy drawer reports the project as <em>15 pages</em> (TC-028)</td></tr>
<tr><td colspan="5"><a href="shots/tc-027.png"><img src="shots/tc-027.png" width="820" alt="TC-027"></a></td></tr>
<tr><td>TC-028</td><td>Deploy from the app UI</td><td>toolbar → Deploy to Device → device → Start deployment</td><td>all steps green, same result as TC-022</td><td><strong>PASS</strong> — 15 steps, every one <code>✔</code>: save → load (15 pages, 10 fonts, 17 bitmaps) → reuse (14 screens unchanged since import) → export (15 screens) → images (17) → compatibility (0 errors, 4 warnings) → backup → baseline compare (1 screen, 0 images changed) → bind → …. Banner: <em>Deployed 1 changed screen + 0 changed images</em> — the incremental path, because only <code>home_screen</code> differed from the import baseline. Panel UI mode <code>json</code></td></tr>
<tr><td colspan="5"><a href="shots/tc-028.png"><img src="shots/tc-028.png" width="820" alt="TC-028"></a></td></tr>
<tr><td>TC-029</td><td>"No changes to push"</td><td>deploy an unchanged project</td><td><code>push</code> step <code>—</code>, revision unchanged</td><td><strong>PASS</strong> — second run of the same project: banner <em>No changes to deploy — device is already up to date</em>, 12 steps instead of 15, baseline compare reads <code>0 screen(s), 0 image(s) changed vs manifest</code> and nothing is pushed</td></tr>
<tr><td colspan="5"><a href="shots/tc-029.png"><img src="shots/tc-029.png" width="820" alt="TC-029"></a></td></tr>
</tbody>
</table>

## 3. Images and backgrounds

<table>
<thead>
<tr><th>#</th><th>Test case</th><th>Steps</th><th>Expected</th><th>Result</th></tr>
</thead>
<tbody>
<tr><td>TC-030</td><td>Push / pull / delete one asset</td><td><code>images/push</code> → <code>pull</code> → <code>DELETE</code></td><td>round-trip identical, then 404</td><td><strong>PASS</strong> — push <code>200</code>, pull byte-identical (70 B probe, md5 <code>2cd8bde4…</code>), delete <code>200</code>, next pull <code>404 Image not found</code></td></tr>
<tr><td colspan="5"><a href="shots/tc-030-round-trip.png"><img src="shots/tc-030-round-trip.png" width="820" alt="TC-030"></a></td></tr>
<tr><td>TC-031</td><td>41-char asset name</td><td>push <code>ScreenShot_2026-12-10_183808_765</code></td><td>accepted</td><td><strong>PASS</strong> — push 200, pull byte-identical: the name is <strong>not</strong> the problem. (Careful when done on a live asset: <code>DELETE</code> removes the shared wallpaper even though <code>home_screen</code> still paints it — TC-047)</td></tr>
<tr><td colspan="5"><a href="shots/tc-031-name-41.png"><img src="shots/tc-031-name-41.png" width="820" alt="TC-031"></a></td></tr>
<tr><td>TC-032</td><td>Replace an existing background</td><td>swap <code>background</code> bytes, deploy</td><td>new image on the panel, other screens untouched</td><td><strong>PASS</strong> — 14 screens share it, one deploy</td></tr>
<tr><td>TC-033</td><td>Add a new image and use it as a background</td><td><code>ScreenShot_2026-12-13_135509_959</code> as <code>main_menu</code> bg</td><td>renders</td><td><strong>PASS</strong> — deployed, <code>main_menu.bg_image</code> correct, <strong>user confirmed on panel</strong></td></tr>
<tr><td colspan="5"><a href="shots/tc-034-wallpapers.png"><img src="shots/tc-034-wallpapers.png" width="820" alt="TC-033"></a></td></tr>
<tr><td>TC-034</td><td>One image used by two screens</td><td>change <code>background</code> once</td><td>both screens update</td><td><strong>PASS</strong></td></tr>
<tr><td colspan="5"><a href="shots/tc-034-wallpapers.png"><img src="shots/tc-034-wallpapers.png" width="820" alt="TC-034"></a></td></tr>
<tr><td>TC-035</td><td>Image bigger than <code>max_file</code> (transactional)</td><td>stage the 480 KB <code>background</code></td><td>413</td><td><strong>FAIL (device) / blocked (client) — no device fix required.</strong> A 480 KB PNG uploads as a 655 KB body, so the <strong>512 KB read cap</strong> answers first: <code>400 missing_body</code> instead of <code>413 file_too_large</code> — refused, for the wrong reason (N12, P3). The studio never sends it: compat reports <code>image-too-large</code> before the deploy (TC-156/TC-164), and the transport refuses any body over the cap before <code>begin</code>, using the device’s <code>max_file</code> or the measured 256 KB when it has not been read. Changing the device’s check order would only improve the status code for a client that is not this app</td></tr>
<tr><td>TC-036</td><td>Image bigger than <code>max_file</code> (legacy push)</td><td><code>images/push</code> 348 KB</td><td>should also refuse</td><td><strong>FAIL (device) / blocked (client) — no device fix required.</strong> Accepted and stored: <code>200 {"name":"bigprobe","status":"ok"}</code>, and <code>images/pull</code> hands the 348 KB payload straight back — an asset the panel can never draw (N12, P3). The studio never sends it: compat reports <code>image-too-large</code> (TC-156/TC-164) and <code>restPushImage()</code> refuses any body over <code>max_file</code> — or the measured 256 KB when the device has not reported one — before the POST. Only a non-studio client can reach it</td></tr>
<tr><td>TC-037</td><td>Boundary of the per-file cap</td><td>stage 262,144 B then 263,168 B</td><td>1st ok, 2nd 413</td><td><strong>PASS</strong> — body of 262,136 B → <code>200 staged</code>; 263,168 B → <code>413 file_too_large</code>. Everything from 262,145 B up to 524,288 B answers 413, above that <code>400 missing_body</code> (TC-035)</td></tr>
<tr><td colspan="5"><a href="shots/tc-037-cap-boundary.png"><img src="shots/tc-037-cap-boundary.png" width="820" alt="TC-037"></a></td></tr>
<tr><td>TC-038</td><td>Re-encoded background under the cap</td><td>palette-256 PNG, same dimensions</td><td>deploys and renders</td><td><strong>PASS</strong> — 122,239 B / 81,121 B deployed; <strong>user confirmed</strong></td></tr>
<tr><td colspan="5"><a href="shots/tc-056-pull-twice.png"><img src="shots/tc-056-pull-twice.png" width="820" alt="TC-038"></a></td></tr>
<tr><td>TC-039</td><td>Change a background, then add a new bitmap to another page</td><td>deploy the bg change; push a new 64×64 PNG; add it to <code>parameters</code> and push that screen</td><td>the new image shows on the other page; the new background still shows on the first</td><td><strong>PASS (device side)</strong> — push 200, <code>parameters.bitmaps</code> contains it, widget present, <code>build_ok=true</code>, <code>home.bg_image</code> unchanged</td></tr>
<tr><td colspan="5"><a href="shots/tc-034-wallpapers.png"><img src="shots/tc-034-wallpapers.png" width="820" alt="TC-039"></a></td></tr>
<tr><td>TC-040</td><td>New bitmap on a page that already had one</td><td>same as TC-039 on <code>parameters</code> (already used <code>backsmallarrow</code>)</td><td>both images resolve</td><td><strong>PASS</strong> — <code>bitmaps=backsmallarrow,t3m_new_icon</code></td></tr>
<tr><td colspan="5"><a href="shots/tc-034-wallpapers.png"><img src="shots/tc-034-wallpapers.png" width="820" alt="TC-040"></a></td></tr>
<tr><td>TC-041</td><td>New bitmap pushed in the same deploy as its screen</td><td>stage screen + image together, commit</td><td>both land, no closure error</td><td><strong>PASS</strong> — one 34-file transaction (240,682 B, 85 s) carried <strong>two new bitmaps</strong>: <code>t3m_probe_64</code> (208 B) painted by a new Image widget on <code>parameters</code>, and <code>t3m_1x1</code> as that screen’s sibling background. Commit <code>200 {ok:true, applied:true, screens:15, images:19}</code> with no <code>problems[]</code>, <code>images/pull</code> serves both, <code>parameters.bitmaps</code> lists the new name, <code>build_ok=true</code></td></tr>
<tr><td colspan="5"><a href="shots/tc-041-probe-deploy.png"><img src="shots/tc-041-probe-deploy.png" width="820" alt="TC-041"></a></td></tr>
<tr><td>TC-042</td><td>Screen references a new bitmap that is not pushed</td><td>stage the screen only, commit</td><td>422 closure, nothing activated</td><td><strong>PASS</strong> — same behaviour as TC-008</td></tr>
<tr><td colspan="5"><a href="shots/tc-042-closure-screen-only.png"><img src="shots/tc-042-closure-screen-only.png" width="820" alt="TC-042"></a></td></tr>
<tr><td>TC-043</td><td>Non-PNG renamed to <code>.png</code></td><td>import a text file as an image</td><td>rejected</td><td><strong>PASS (client)</strong> — the editor decodes the file to build its preview, so a text file renamed <code>.png</code> leaves its <code>Image</code> element null, but it keeps the data URL in the project; the gate was missing. <code>image-not-image</code> now rejects it at the compatibility step — valid base64 is not an image, so the payload must start with a PNG/JPEG/GIF/BMP signature (TC-166 covers the not-base64 half)</td></tr>
<tr><td>TC-044</td><td>1×1 transparent PNG as background</td><td>deploy</td><td>no crash</td><td><strong>PASS</strong> — a 1×1 transparent PNG (68 B) as <code>start_up_screen.bg_image</code>: commit accepted, <code>build_ok=true</code>, <code>last_error=""</code>, <code>current_screen=home_screen</code> and revision stable after 6 s — no reset, no boot loop (capture under TC-041)</td></tr>
<tr><td>TC-045</td><td>4000×3000 PNG</td><td>deploy</td><td>rejected by a size rule</td><td><strong>PASS (client rule)</strong> — blocked as <code>image-too-large</code> before <code>begin</code> (N1/N5)</td></tr>
<tr><td colspan="5"><a href="shots/tc-client-rules.png"><img src="shots/tc-client-rules.png" width="820" alt="TC-045"></a></td></tr>
<tr><td>TC-046</td><td>Rename an asset + fix references</td><td>rename + deploy</td><td>old file GC'd, new renders</td><td><strong>PARTIAL</strong> — device half measured: dropping the two probe names with the next full deploy made <code>images/pull/t3m_probe_64</code> and <code>/t3m_1x1</code> answer <code>404</code>, so a transactional deploy does GC what the set no longer contains (rev 1→2, <code>build_ok=true</code>). The <strong>incremental</strong> path never deletes — the client issues no <code>DELETE images/…</code> at all — so a rename that only pushes the touched screen leaves the old file on the panel. The “new renders” half needs eyes (like TC-048)</td></tr>
<tr><td>TC-047</td><td>Delete an asset a screen still uses</td><td>deploy</td><td>blocked by closure</td><td><strong>FAIL (device)</strong> — no reference check on delete: removing <code>ScreenShot_2026-12-10_183808_765</code> was accepted while <code>home_screen.bg_image</code> still named it, and the panel lost its wallpaper until the file was pushed again. Client compat only refuses the resulting “data absent” state on the next deploy (N15)</td></tr>
<tr><td>TC-048</td><td>Image at a different size than the widget</td><td>deploy</td><td>scaled/cropped as configured</td><td><strong>PASS — cropped, never scaled.</strong> <code>wifisym_Disable</code> (34 × 29) in a <strong>16 × 16</strong> box: the panel draws a <em>fragment</em> — two arcs, with the dot and red slash outside the box. The same PNG in a <strong>68 × 58</strong> box: drawn at its <strong>natural 34 × 29</strong>, same size as the untouched widget, with empty space around it. Both commits <code>build_ok=true</code>, no crash. This is the documented contract — an <code>image</code> widget carries <code>src</code>, <code>rotation</code>, <code>pivot_x/y</code> and <strong>no scale field</strong>, so the object box clips; real scaling would need a new payload field</td></tr>
<tr><td colspan="5"><a href="shots/tc-048-panel.png"><img src="shots/tc-048-panel.png" width="820" alt="TC-048"></a></td></tr>
</tbody>
</table>

## 4. Limits and capacity

<table>
<thead>
<tr><th>#</th><th>Test case</th><th>Steps</th><th>Expected</th><th>Result</th></tr>
</thead>
<tbody>
<tr><td>TC-049</td><td>Client preflight fits-check</td><td>compare set size to <code>min(slot_free, free) − reserved</code></td><td>allow when it fits</td><td><strong>PASS</strong> — 353,643 B ≤ 1,496,915 − 65,536 = <strong>1,431,379 B</strong>; the same sum is what the client checks before <code>begin</code>. Since TC-051 it takes the <strong>smaller</strong> of <code>slot_free</code> and <code>free</code>, because the slot estimate was 244,660 B more generous than the partition (N20)</td></tr>
<tr><td colspan="5"><a href="shots/tc-049-capacity.png"><img src="shots/tc-049-capacity.png" width="820" alt="TC-049"></a></td></tr>
<tr><td>TC-050</td><td>Screen over the 512 KB request cap</td><td>stage a 532 KB screen</td><td>4xx</td><td><strong>PASS</strong> — <code>400 missing_body</code> (message is misleading)</td></tr>
<tr><td colspan="5"><a href="shots/tc-050-screen-532kb.png"><img src="shots/tc-050-screen-532kb.png" width="820" alt="TC-050"></a></td></tr>
<tr><td>TC-051</td><td>Fill the slot mid-staging</td><td>stage until the slot fills</td><td>fails cleanly, <code>abort</code> frees</td><td><strong>PARTIAL</strong> — the slot really can be filled mid-staging and it fails without damage, but the refusal is a generic <code>500</code>. <code>begin</code> opened slot <code>B</code> for <code>bytes: 2096256</code> though <code>slot_free</code> was 1,649,256 (N14); five 262,039 B stages were accepted (<code>200</code> + <code>sha256</code>, <code>free</code> falling exactly 262,039 each); the sixth answered <strong><code>500 {"error":"storage_io","path":"images/t3m_fill_05"}</code></strong> with 339,603 B still free — more than the body, so a stage also needs room for a temporary copy (≈ 2× the body) and the wall arrives below <code>slot_free</code> (N20). Nothing else moved: slot <code>A</code>, revision 5, <code>build_ok=true</code>, <code>current_screen=home_screen</code>, <code>screens/home_screen</code> still 21,543 B. <code>abort</code> → <code>200 {"ok":true,"revision":5}</code> freed it (<code>free</code> 339,603 → 1,662,624 B), <code>images/pull/t3m_fill_00</code> → <code>404</code>, and a fresh <code>begin</code> → <code>200</code> → <code>abort</code> → <code>200</code> proved no stranded transaction (N17). All 15 screens and 17 bitmaps were then read back: <code>GET screens/&lt;name&gt;</code> answers <code>{name, json}</code> and that inner object is deep-equal to the stored file (the wrapper is not a bare screen), every bitmap byte-identical. The panel never stopped painting — wall, gauge, <code>88.8 °C</code>, wifi glyph and arrows are all in the photo taken after the abort
<tr><td colspan="5"><a href="shots/tc-051-slot-full.png"><img src="shots/tc-051-slot-full.png" width="820" alt="TC-051"></a></td></tr>
<tr><td colspan="5"><a href="shots/tc-051-panel.png"><img src="shots/tc-051-panel.png" width="604" alt="TC-051 (panel)"></a></td></tr>
<tr><td>TC-052</td><td><code>free</code> returns after aborts</td><td>5× begin/stage/abort</td><td>same <code>free</code></td><td><strong>PASS</strong> — <code>free</code> 1,656,349 → 1,656,349 and <code>slot_free</code> unchanged after all 5 cycles</td></tr>
<tr><td colspan="5"><a href="shots/tc-052-free-after-aborts.png"><img src="shots/tc-052-free-after-aborts.png" width="820" alt="TC-052"></a></td></tr>
<tr><td>TC-053</td><td>Font missing on the device</td><td>screen uses <code>lv_font_montserrat_20</code></td><td>reported before deploy</td><td><strong>FAIL (device) — not decidable, rule withdrawn.</strong> <code>device/info.fonts</code> lists 7 faces and omits <code>montserrat_12/14/20</code>, yet the panel draws those screens correctly; and the renderer never validates a name — 22 labels set to <code>lv_font_montserrat_99</code> still report <code>build_ok=true, last_error=""</code>. A list cannot separate “missing” from “unreported”, so the warning only cried wolf (4 on every deploy); it was removed and the panel is the witness (N3, TC-123)</td></tr>
<tr><td colspan="5"><a href="shots/tc-053-fonts.png"><img src="shots/tc-053-fonts.png" width="820" alt="TC-053"></a></td></tr>
<tr><td>TC-054</td><td>20 deploys, <code>free</code> stable</td><td>soak: the same 32-file set, 20×</td><td>no leak</td><td><strong>PASS</strong> — 20 consecutive transactional deploys (32 files / 240,043 B each, revision 5 → 25, slot alternating A/B, 114–120 s per deploy) left the accounting <em>identical</em> from #2 to #20: <code>free</code> 1,405,349 B, <code>used</code> 515,052 B, <code>slot_free</code> 1,649,578 B, <code>build_ok=true</code> and <code>current_screen=home_screen</code> after every commit. Only #1 moved (free 1,662,624 → 1,405,349), because an empty slot pair went from one stored copy to two — that is the steady state, not a leak. All 15 screens and 17 bitmaps were pulled after #20 and compared: <strong>0 differences</strong>. Side observation, not this row’s criterion: <code>heap.free</code> drifted 15.63 → 15.52 MB across the run (<code>internal_free</code> 22.8 → 11.1 KB), so a longer soak should watch RAM as well as storage. The panel itself was still painting after #20: the photo shows live readings — <code>16.0 °C</code>, <code>Target 20 °C</code>, <code>HUMIDITY 43%</code>, <code>12:16 PM</code> — not a frozen frame from before the run</td></tr>
<tr><td colspan="5"><a href="shots/tc-054-soak.png"><img src="shots/tc-054-soak.png" width="820" alt="TC-054"></a></td></tr>
<tr><td colspan="5"><a href="shots/tc-054-panel.png"><img src="shots/tc-054-panel.png" width="820" alt="TC-054 (panel)"></a></td></tr>
</tbody>
</table>

## 5. Lifecycle, reset, versioning

<table>
<thead>
<tr><th>#</th><th>Test case</th><th>Steps</th><th>Expected</th><th>Result</th></tr>
</thead>
<tbody>
<tr><td>TC-055</td><td>Reboot keeps the deploy</td><td>reboot, <code>GET device/status</code></td><td>same revision/slot, images intact</td><td><strong>PASS</strong> — <code>POST reboot</code>, wait 30 s, then rev 2 / slot B unchanged, <code>build_ok=true</code>, <code>current_screen=home_screen</code></td></tr>
<tr><td colspan="5"><a href="shots/tc-056-pull-twice.png"><img src="shots/tc-056-pull-twice.png" width="820" alt="TC-055"></a></td></tr>
<tr><td>TC-056</td><td>Reboot keeps the content bytes</td><td>pull <code>background</code> after reboot</td><td>identical to the deployed file</td><td><strong>PASS</strong> — after the reboot <code>background</code> is 46,368 B md5 <code>686f7736…</code> and the wallpaper 81,121 B md5 <code>1b4f2444…</code>, both identical to what was deployed. (The two <code>ScreenShot_2026-…</code> wallpapers have since been dropped from the set — both screens now paint <code>background</code>, see TC-028)</td></tr>
<tr><td colspan="5"><a href="shots/tc-056-pull-twice.png"><img src="shots/tc-056-pull-twice.png" width="820" alt="TC-056"></a></td></tr>
<tr><td>TC-057</td><td>Factory reset</td><td><code>POST reset-defaults</code></td><td>rev 0, slot A, 15 screens, custom images 404</td><td><strong>PASS</strong> — <code>200 {"status":"ok","screens_restored":15}</code>, rev 0, 15 factory screens; measured twice today (2026-12-14)</td></tr>
<tr><td>TC-058</td><td>Reset with an open transaction</td><td><code>begin</code> + stage, then reset</td><td>transaction gone, rev 0</td><td><strong>PASS</strong> — the reset dropped it (the only thing that does: N17); the POST itself exceeds a 60 s client timeout (N11)</td></tr>
<tr><td>TC-059</td><td>First deploy after a reset</td><td>deploy</td><td>rev 1, clean</td><td><strong>PASS</strong> — the 34-file set committed at rev 1, <code>build_ok=true</code>, every screen and bitmap byte-identical afterwards</td></tr>
<tr><td>TC-060</td><td>Corrupt a screen file, reboot</td><td>truncate <code>home_screen.json</code> on the bench</td><td>repaired from the seed</td><td><strong>PASS — it heals itself.</strong> The UI partition is SPIFFS on <code>screen_data</code> (0x780000, 2 MB) holding two slots (<code>/A/…</code>, <code>/B/…</code>); the live <code>/A/screens/home_screen.json</code> (21,514 B, 86 data pages) had the payload of its first data page zeroed over USB (esptool <em>Hash of data verified</em>), then the panel was power-cycled. It came up and served the file again: <code>revision 29</code>, slot A, <code>build_ok=true</code>, <code>last_error=""</code>, <code>current_screen=home_screen</code>, 15 screens, and all 15 screens + bitmaps byte-identical to the pre-test copy. <code>used</code> rose 516,809 → 582,069 B during that boot while a control <code>POST reboot</code> afterwards left it at 582,069 B — the rewrite was the repair, not normal boot behaviour</td></tr>
<tr><td colspan="5"><a href="shots/tc-060-flash.png"><img src="shots/tc-060-flash.png" width="820" alt="TC-060"></a></td></tr>
<tr><td>TC-061</td><td>Delete <code>commit.json</code>, reboot</td><td>bench</td><td>boots the seed tier</td><td><strong>PASS — it boots the seed tier.</strong> The commit record is real and is what this row is about: <code>/commit.json</code>, 76 B, <code>{"record":1,"slot":"A","revision":29,"start":"home_screen","crc":2398095984}</code>. Marking it deleted the way SPIFFS marks deleted objects (index header 0xf8 → 0x38, data page 0xfc → 0x7c) and power-cycling gave <strong><code>revision 0</code></strong> with slot A, <code>build_ok=true</code>, <code>current_screen=home_screen</code> and the 15 factory screens re-extracted into the partition (<code>used</code> 582,069 → 839,344 B). The deployed set was then put back with one normal 32-file transaction (rev 0 → 1, slot B, <code>build_ok=true</code>)</td></tr>
<tr><td colspan="5"><a href="shots/tc-060-flash.png"><img src="shots/tc-060-flash.png" width="820" alt="TC-061"></a></td></tr>
<tr><td>TC-062</td><td>Firmware downgrade</td><td>flash an older renderer</td><td>refuses incompatible sets</td><td><strong>PARTIAL — the version gate is real; the flash half needs an older <code>.bin</code>.</strong> The only version marker in the protocol is <code>schema</code> on <code>deploy/begin</code>, and it is enforced: <code>schema</code> 0, 2 and 99 each answer <strong><code>422 {"error":"schema_unsupported","supported":[1]}</code></strong> <em>before</em> a slot opens, while <code>schema:1</code> opens normally (<code>200</code>, aborted straight away) — so an older firmware would refuse a newer set, which is what this row asks. What the gate does <em>not</em> cover: it only compares <code>schema</code>, so a same-schema set using a widget or field the older renderer does not know is accepted and renders wrong silently (no scale field in TC-048, any font name in TC-053)</td></tr>
<tr><td colspan="5"><a href="shots/tc-062-schema.png"><img src="shots/tc-062-schema.png" width="820" alt="TC-062"></a></td></tr>
<tr><td>TC-063</td><td>UI mode switch</td><td><code>POST ui-mode compiled</code>, then <code>json</code></td><td>mode changes</td><td><strong>FAIL</strong> — <code>200 {"ok":true,"ui_mode":"json","mode":"compiled"}</code> but <code>device/status</code> still reports <code>mode:"json"</code>, <code>forced_compiled=false</code>, also after a reboot (N10)</td></tr>
<tr><td colspan="5"><a href="shots/tc-063-ui-mode.png"><img src="shots/tc-063-ui-mode.png" width="820" alt="TC-063"></a></td></tr>
<tr><td>TC-064</td><td><code>ui-screen</code> navigation</td><td><code>POST ui-screen {main_menu}</code></td><td>panel switches</td><td><strong>PASS</strong> — <code>200 {"ok":true,"navigating":"main_menu"}</code>, then <code>current_screen=main_menu</code></td></tr>
<tr><td colspan="5"><a href="shots/tc-064-ui-screen.png"><img src="shots/tc-064-ui-screen.png" width="820" alt="TC-064"></a></td></tr>
<tr><td>TC-065</td><td>LVGL version mismatch</td><td>project 9.5 vs device 9.1.0</td><td>renders or refuses</td><td><strong>PARTIAL</strong> — renders; no gate (record only)</td></tr>
<tr><td>TC-066</td><td>Roll back to an older export</td><td>deploy a previous <code>device-export</code></td><td>revision still increments</td><td><strong>PASS</strong> — a rollback is just another set. Snapshot of what the panel ran at revision 25, then a newer variant (<code>parameters.bg_image</code> → <code>calendar_40</code>) deployed as <code>{"ok":true,"revision":26,"slot":"B","active_slot":"B","screens":15,"images":17}</code> in 104 s; then the revision-25 snapshot deployed again and committed as <strong><code>revision 27</code></strong> in 101 s, with <code>screens/parameters</code> back to <code>bg_image="background"</code> and deep-equal to the previous export. <code>build_ok=true</code> after both, <code>current_screen=home_screen</code>. So the revision increments even when the content goes backwards — no content-hash dedupe, no “already deployed” refusal</td></tr>
<tr><td colspan="5"><a href="shots/tc-066-rollback.png"><img src="shots/tc-066-rollback.png" width="820" alt="TC-066"></a></td></tr>
<tr><td>TC-067</td><td>Import from device → deploy back</td><td>round trip</td><td>identical UI</td><td><strong>FAIL → guarded</strong> — the import used to drop bitmaps silently; it now reports them (<code>missingImages</code>) and the deploy refuses the dangling references (<code>image-missing</code>, N15)</td></tr>
</tbody>
</table>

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

**No capture yet.** Every row here ends in something visible on the panel, so the capture to add is a photo saved as
`shots/tc-0NN-panel.jpg` — *before*, *after deploy*, *after reboot*. The deploy-log half (edit → deploy → what the drawer
reported) comes from the app's step log.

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

**No capture yet.** One photo per screen (`home_screen` … `ir_slot_detail_screen`), saved as `shots/tc-12N-<screen>.jpg`.
The widget counts in *Expected* are checkable without eyes — `GET screens/<name>` returns the tree the panel renders.

<table>
<thead>
<tr><th>#</th><th>Test case</th><th>Steps</th><th>Expected</th><th>Result</th></tr>
</thead>
<tbody>
<tr><td>TC-121</td><td><code>start_up_screen</code></td><td>boot</td><td>2 labels, then <code>screen_change</code></td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-122</td><td><code>home_screen</code></td><td>open</td><td><strong>background photo</strong>, 2 arcs, roller, 9 buttons, <code>WifiSymb</code></td><td><strong>PARTIAL</strong> — background <strong>confirmed by user</strong>; widgets not checked</td></tr>
<tr><td>TC-123</td><td><code>main_menu</code></td><td>open</td><td><strong>background photo</strong>, 8 buttons / 13 links, 5 image buttons</td><td><strong>PARTIAL</strong> — background <strong>confirmed by user</strong>; the panel draws this screen with its <code>montserrat_20</code> text as designed, so the “missing font” warning was a false alarm (N3). A clone of the wifi image widget kept the stored “disabled” glyph while the original showed the live signal symbol — the firmware substitutes by <strong>widget name</strong>, not by image name (TC-048). Widgets and text clipping not yet checked</td></tr>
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
<tr><td>TC-136</td><td>Screen with 0 widgets</td><td>deploy</td><td>blank screen, no silent seed fallback</td><td><strong>PASS</strong> — a 16th screen carrying no widgets at all commits with the rest of the set (<code>screens:17</code>, <code>build_ok=true</code>) and reads back exactly as sent: <code>GET screens/t3m_empty_screen</code> → <code>widgets=0</code>, <code>bg_color=#000000</code>, no factory screen substituted. What the panel shows for it is the empty model plus its background, i.e. nothing</td></tr>
<tr><td colspan="5"><a href="shots/tc-136-content.png"><img src="shots/tc-136-content.png" width="820" alt="TC-136"></a></td></tr>
<tr><td>TC-137</td><td>Screen with only a background</td><td>deploy</td><td>background draws</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-138</td><td>Duplicate widget keys</td><td>import</td><td>rejected or last-wins</td><td><strong>PASS — last-wins, deterministically.</strong> A screen written as raw JSON with <code>"Dup"</code> defined twice (the editor cannot produce one) comes back with the <em>second</em> definition: <code>width=22</code>, <code>text="second"</code>. No rejection, no build error — the later key simply overwrites the earlier one</td></tr>
<tr><td>TC-139</td><td><code>screen_change</code> to itself</td><td>tap</td><td>no loop</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-140</td><td>Two screens pointing at each other</td><td>navigate</td><td>works both ways</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-141</td><td>Variable never written</td><td>open</td><td>placeholder, never <code>undefined</code></td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-142</td><td>60-char screen name</td><td>deploy</td><td>accepted</td><td><strong>FAIL (device) — and the real limit is much lower.</strong> The constraint is the stored <em>path</em>, which the device caps at 56 bytes: <code>screens/&lt;name&gt;.json</code> accepts 43 characters and answers <code>500 {"error":"storage_io"}</code> at 44; <code>images/&lt;name&gt;.json</code> accepts 44 and fails at 45. The 500 says nothing about the name, so it reads like a flash fault (N21). The client used to allow 60, so a 44-char screen name passed the guard and died on the wire mid-transaction — <code>assertStorableName()</code> now enforces 43 / 44 before <code>begin</code></td></tr>
<tr><td>TC-143</td><td>Emoji / CJK text</td><td>deploy</td><td>font coverage decides; record</td><td><strong>PARTIAL</strong> — the payload is safe: a label with <code>温度 °C 湿度 / 温度 🌡</code> is stored byte-for-byte (the GET returns the same string) and the build stays <code>ok</code>. Whether the glyphs render is font coverage, and only the panel can answer — that screen is not part of the shipped set, so this half needs a photo. Note the <code>montserrat</code> faces carry no CJK or emoji, so a blank area is the likely outcome</td></tr>
</tbody>
</table>

## 10. Multi-device, binding, journeys

<table>
<thead>
<tr><th>#</th><th>Test case</th><th>Steps</th><th>Expected</th><th>Result</th></tr>
</thead>
<tbody>
<tr><td>TC-144</td><td>Deploy to the offline unit</td><td><code>begin</code> to <code>192.168.0.172</code></td><td>connect timeout, no side effects</td><td><strong>PASS</strong> — nothing answers at 192.168.0.172 and the request dies at the client timeout (8 s here); no request reaches <code>deploy/begin</code></td></tr>
<tr><td>TC-145</td><td>Two devices, different projects</td><td>deploy to both</td><td>independent revisions</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-146</td><td>Re-bind a project to another device</td><td>deploy</td><td>only the new device changes</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-147</td><td>Fresh journey: template → edit → deploy → reboot</td><td>end to end</td><td>panel shows the edit</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-148</td><td>Import from device → edit → deploy</td><td>round trip</td><td>identical except the edit</td><td><strong>FAIL → guarded</strong> — a bitmap the import could not pull is reported and blocks the deploy instead of painting a blank screen (N15)</td></tr>
<tr><td>TC-149</td><td>Duplicate a project, deploy the copy</td><td>—</td><td>independent</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-150</td><td>Delete a bound project</td><td>—</td><td>device keeps its UI</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-151</td><td>Deploy from card vs toolbar</td><td>both</td><td>same result</td><td><strong>NOT RUN</strong></td></tr>
</tbody>
</table>

## 11. Front-end behaviour (no device writes)

<table>
<thead>
<tr><th>#</th><th>Test case</th><th>Steps</th><th>Expected</th><th>Result</th></tr>
</thead>
<tbody>
<tr><td>TC-152</td><td>Deploy drawer with the device offline</td><td>open drawer</td><td>offline state, deploy refused</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-153</td><td>Wrong device bound</td><td>deploy</td><td>warning, no push</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-154</td><td>Compat: unsupported widget</td><td>a widget the renderer cannot build</td><td>error before deploy</td><td><strong>PASS (client, unit-tested)</strong> — <code>unknown-widget</code> and <code>unsupported-widget</code> are errors, raised before anything is staged: <em>errors on a bar, a slider and a user widget</em> and <em>errors on an unknown sub_type</em>, so the deploy stops with “N item(s) cannot be rendered by the device” instead of painting a gap</td></tr>
<tr><td colspan="5"><a href="shots/tc-154-compat.png"><img src="shots/tc-154-compat.png" width="820" alt="TC-154"></a></td></tr>
<tr><td>TC-155</td><td>Compat: undeclared image</td><td>screen references a bitmap name the project does not have</td><td>error before deploy</td><td><strong>PASS (client, unit-tested)</strong> — <code>image-missing</code></td></tr>
<tr><td colspan="5"><a href="shots/tc-client-rules.png"><img src="shots/tc-client-rules.png" width="820" alt="TC-155"></a></td></tr>
<tr><td>TC-156</td><td>Compat: asset over <code>max_file</code></td><td>480 KB background</td><td>blocked before upload</td><td><strong>PASS (client, unit-tested)</strong> — <code>image-too-large</code> before <code>begin</code> (N5)</td></tr>
<tr><td colspan="5"><a href="shots/tc-client-rules.png"><img src="shots/tc-client-rules.png" width="820" alt="TC-156"></a></td></tr>
<tr><td>TC-157</td><td>Deploy log history</td><td>run 2 deploys</td><td>time, device, <code>✔/✖</code>, steps</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-158</td><td>Project card state after deploy</td><td>—</td><td>"deployed", device, revision</td><td><strong>NOT RUN</strong></td></tr>
<tr><td>TC-159</td><td>Corrupt <code>deploy-manifest.json</code></td><td>break the JSON, deploy</td><td>full re-push, no false skip</td><td><strong>PASS (client)</strong> — <code>readPreviousManifest()</code> wraps the read <em>and</em> the <code>JSON.parse</code> in a try/catch and returns <code>null</code> for anything that is not a JSON object, so a corrupt manifest cannot become a baseline and produce a false “no changes”; <code>baselineSource</code> stays <code>null</code>, the diff step reports “no baseline → full deploy”, and <code>chooseDeployStrategy({baselineSource: null})</code> answers <code>"full"</code> (case <em>uses the full deploy when nothing can be diffed against</em>). A manifest from an older hash scheme is refused the same way (<code>hashVersion !== MANIFEST_HASH_VERSION</code>)</td></tr>
<tr><td colspan="5"><a href="shots/tc-154-compat.png"><img src="shots/tc-154-compat.png" width="820" alt="TC-159"></a></td></tr>
<tr><td>TC-160</td><td><code>device-export</code> read-only / missing</td><td>deploy</td><td>recreate or warn</td><td><strong>NOT RUN — code path read, needs a real read-only folder</strong>. The export is written <em>before</em> the device is touched (step 2 of the log: <code>makeFolder</code> then <code>writeTextFile</code> per screen/image), so a missing folder is recreated and a read-only one should abort with the OS error before any push. Confirm the message the drawer shows</td></tr>
<tr><td>TC-161</td><td>Project folder with a space (<code>LVGL 9.5</code>)</td><td>deploy</td><td>works (URL-encoded)</td><td><strong>NOT RUN — every path is already encoded, needs one real folder with a space</strong>. <code>read-text-file</code>, <code>read-file</code>, <code>list-files</code> and <code>write-file</code> all take <code>encodeURIComponent(path)</code>, including <code>device-export</code> and <code>device-import</code> sub-paths, so a space should survive; run it once on a renamed project folder</td></tr>
<tr><td>TC-162</td><td>Project deleted while the editor is open</td><td>deploy</td><td>clear error</td><td><strong>NOT RUN — code path read, and the expected “clear error” only half holds.</strong> <code>loadProjectFromDisk</code> throws, the <code>catch</code> falls back to the in-memory <code>opts.project</code>, so with the editor open the deploy continues from memory instead of erroring; without a model it throws <code>Cannot load project for deploy: &lt;path&gt;</code>. Confirm which one the drawer shows when the file is deleted mid-session</td></tr>
<tr><td>TC-163</td><td>Per-file preflight in the transaction</td><td>delete the <code>image</code> data of a bitmap a screen paints (an import where the panel lacked the file), deploy</td><td>refused before <code>begin</code>, naming the bitmap and the screen</td><td><strong>PASS (client, real project)</strong> — 15 <code>image-missing</code> findings on <code>T3-TSTAT11-ESP_SN1028</code>; the same project as-is passes with 0 findings (N5/N15)</td></tr>
<tr><td colspan="5"><a href="shots/tc-client-rules.png"><img src="shots/tc-client-rules.png" width="820" alt="TC-163"></a></td></tr>
<tr><td>TC-164</td><td>Oversized bitmap is stopped before upload</td><td>restore the un-re-encoded 360 KB <code>ScreenShot</code> PNG (481 KB base64), deploy</td><td>refused with the size, the limit and the fix</td><td><strong>PASS (client, real project)</strong> — <code>image-too-large</code>: *"upload as 470 KB, over the device's 256 KB per-file limit"* (N1/N5)</td></tr>
<tr><td colspan="5"><a href="shots/tc-client-rules.png"><img src="shots/tc-client-rules.png" width="820" alt="TC-164"></a></td></tr>
<tr><td>TC-165</td><td>Font the panel does not ship</td><td>screen asks for <code>lv_font_montserrat_20</code>; pass <code>device/info.fonts</code> to compat</td><td>warning naming the screen and the available fonts, deploy still allowed</td><td><strong>FAIL (device) — withdrawn</strong>: the rule and its test now assert that nothing is reported, because neither side can answer the question (TC-053). <code>build_ok</code> ignores fonts and the reported list is incomplete, so the check is impossible until the firmware reports every compiled face</td></tr>
<tr><td>TC-166</td><td>Image payload that is not base64</td><td><code>data_base64</code> with illegal characters or a length not divisible by 4</td><td>refused before staging</td><td><strong>PASS (client, unit-tested)</strong> — <code>image-corrupt</code> with the reason, and <code>findInvalidImageBodies()</code> refuses the same payload on both write paths (N13)</td></tr>
<tr><td colspan="5"><a href="shots/tc-client-rules.png"><img src="shots/tc-client-rules.png" width="820" alt="TC-166"></a></td></tr>
<tr><td>TC-167</td><td>Name the device cannot store</td><td>a name too long for <code>&lt;area&gt;/&lt;name&gt;.json</code> (56 bytes), incremental and single-file paths</td><td>refused before the request</td><td><strong>PASS (client, unit-tested)</strong> — <code>assertStorableName()</code> on <code>images/push</code>, <code>screens/&lt;name&gt;</code>, <code>deployTransactional</code>, with the measured budget: 43 characters for a screen, 44 for an image (N6, N21)</td></tr>
<tr><td colspan="5"><a href="shots/tc-client-rules.png"><img src="shots/tc-client-rules.png" width="820" alt="TC-167"></a></td></tr>
<tr><td>TC-168</td><td>Resume an interrupted deploy</td><td>drop the connection after 2 of 4 files, deploy again</td><td>only the missing files are staged, same <code>deploy_id</code>, one revision</td><td><strong>PASS (client, unit-tested)</strong> — no second <code>begin</code>, 2 files transferred, transaction cleared after commit. An edited set discards the stale transaction instead (N9)</td></tr>
<tr><td colspan="5"><a href="shots/tc-client-rules.png"><img src="shots/tc-client-rules.png" width="820" alt="TC-168"></a></td></tr>
</tbody>
</table>

Every row here runs offline; the capture under it is this run — 55 tests, one line each.

```powershell
npx vitest run test/vitest/__tests__/device-compat.test.ts `
                 test/vitest/__tests__/device-file-cap.test.ts `
                 test/vitest/__tests__/device-image-body.test.ts `
                 test/vitest/__tests__/device-deploy-resume.test.ts --reporter=verbose
```

- `device-compat` → TC-155, TC-156, TC-164, TC-166, plus the guard that fonts are *not* reported (TC-053 / TC-165 withdrawn). TC-163 is the same rule measured on the real project.
- `device-file-cap` → TC-164; `device-image-body` → TC-166; `device-deploy-resume` → TC-167, TC-168.
- The *Expected* column names the rule or guard id a line asserts.

---

## Defect registry

| ID | Defect | Cases | Severity |
|---|---|---|---|
| N1 | Backgrounds exceed the 262,144 B per-file budget; no front-end check | TC-035, TC-045, TC-156 | **fixed** — compat now errors `image-too-large` before the deploy starts |
| N2 | `device/info.images` is a compiled list (23) — never shows pushed assets | TC-030…TC-033 | API/doc |
| N3 | The font inventory is not trustworthy: `device/info.fonts` reports 7 faces and omits `montserrat_12/14/20`, which the panel draws correctly; the renderer accepts any name (`lv_font_montserrat_99` on 22 labels → `build_ok=true`, `last_error=""`), so neither the list nor the build status can say whether a face exists | TC-053, TC-123, TC-165 | **withdrawn client-side** — the `font-missing` rule produced 4 false warnings on every deploy and was removed (the panel is the only witness, TC-123). Device fix if you want a programmatic check: report **every** compiled face in `device/info.fonts` and fail the build on an unknown name |
| N4 | Revision had reverted to 0 — proven to be a reset, not a reboot | TC-055, TC-057 | closed |
| N5 | No per-file size rule in compat (only the 512 KB per-screen rule) | TC-156, TC-163 | **fixed** — `checkDeviceCompatibility(screens, { stagedImages, maxFile })` (`device-compat.ts`) |
| N6 | 61-char image name → **500 `Failed to store image in flash`** instead of 4xx: `images/push` never validates the name, so it attempts a write the filesystem refuses. `screens/<name>` already answers `400 bad_name` for the same name (TC-006). The underlying rule is the **stored path**, not the name: 56 bytes is the limit, which is 43 characters for a screen and 44 for an image (N21) | TC-014, TC-167 | **fixed client-side** — `assertStorableName()` refuses the name before the request, at the measured 43/44 budget. Device side is **P3**: reuse the screens name check in `images/push`, and report the path limit instead of `storage_io` |
| N7 | `GET deploy/<unknown>` → **200**: the id is echoed back with the active slot/revision, so the route cannot be used to verify that a transaction still exists (the studio keeps its own record instead, N9) | TC-015 | **P3** — no client-side dependency: the studio only calls `deploy/<id>/file`, `/commit` and `/abort`. Device fix: 404 `no_such_deploy` for an unknown/expired id, best done together with N9 |
| N8 | ~2.4–4 s per file (162 s for the real set) | TC-025 | P1 |
| N9 | `GET deploy/<id>` has no staged-file list → resume impossible | TC-019, TC-168 | **fixed client-side** — the client records what it staged, keeps the transaction open on a transport failure, and continues it (honours `resume_from` when the firmware fills it) |
| N10 | `ui-mode` accepts `compiled` but never applies it | TC-063 | P2 |
| N11 | `reset-defaults` exceeds a 60 s client timeout | TC-058 | P2 |
| N12 | Transactional staging enforces `max_file`, `images/push` does not → "deployed but not renderable"; and stashing checks size *after* buffering the body, so anything over 512 KB answers `400 missing_body` rather than `413 file_too_large` | TC-035, TC-036, TC-038 | **closed client-side, no device action required** — `findOversizedFiles()` refuses the body before `images/push`, `deployTransactional` checks every staged body against `capacity.max_file`, and the single-file paths fall back to the measured 256 KB so the guard cannot be skipped. Device-side leftovers are **P3 and optional**: nothing in this app reaches them (only a non-studio client would see the wrong code) |
| N13 | The device accepts any image body and only fails when it paints: non-base64 (TC-007/TC-166) and, separately, valid base64 that is not an image at all — a text file renamed `.png` (TC-043) | TC-007, TC-043, TC-166 | **fixed client-side** — `image-corrupt` (charset/length) and `image-not-image` (PNG/JPEG/GIF/BMP signature) in compat, plus `findInvalidImageBodies()` in the transport so a caller that skips compat is covered for the base64 half |
| N14 | `begin` accepts `bytes` > free slot and opens the transaction anyway, so a client that does not check would upload until the slot fills | TC-018, TC-051 | **P3** — no client-side dependency: the studio fits-checks `totalBytes` before `begin` (TC-049). Measured in TC-051: `bytes: 2096256` against `slot_free` 1,649,256 was accepted and staging ran until the partition filled |
| N15 | Import-from-device drops bitmaps but keeps `bg_image` → dangling refs; the manifest then disagreed with the disk (revision 0, 17 images vs 19 PNGs until the next deploy rewrote it) | TC-026, TC-148, TC-164 | **fixed client-side** — the import reports the names it could not pull (`missingImages`) and leaves them declared, so `image-missing` blocks the deploy instead of shipping a blank screen |
| N16 | A partial but **self-consistent** set commits and replaces the whole UI: one screen, no images → `build_ok=false`, every asset gone. `commit` checks only that the staged files reference each other, never that the set still covers the project, and it then **activates a build that failed** | TC-169 | **P1 — must fix device-side.** Two rules: (1) `commit` must verify the staged screen set replaces the active revision — either every screen of the current revision is present (or explicitly deleted) or the declared `files` at `begin` equals the staged count *and* the screen list; (2) a commit whose build fails (`build_ok=false`) must be refused (`422`) and the previous slot kept. The studio always stages the full set, so only a hand-written request reaches it — but the failure mode is a blank panel with no way back except a full redeploy |

| N18 | Closure validates the bitmaps the device already knows: a screen that names an image existing **nowhere** (`bitmaps[]` entry + a widget painting it) commits and activates, and the panel draws nothing. The same defect as N13 from the other side — the device accepts what it cannot render | TC-008 | **P3** — no client-side dependency: compat reports `image-missing` for a widget image the project does not declare, so the deploy stops first. Device fix: resolve every `bitmaps[]` entry and widget `src` against staged + existing files, not only against the known set |
| N17 | A transaction whose id is lost blocks every later deploy: `abort` with an unopened id answers `200 {"ok":true}` and clears nothing, `GET deploy/<id>` cannot report the open id (N7), and the marker survives `POST reboot`. Only `reset-defaults` clears it — which restores the factory UI, so recovery is reset + a full 34-file redeploy | TC-170 | **P2** — device fix: `404 no_such_deploy` for an unknown id, and expose the open transaction in `device/status` (or accept `abort` without an id). Client mitigation available: the studio keeps `openDeploy` in memory only, so a page reload mid-deploy loses the id — persisting it per device would restore the escape route |

| N19 | A transaction can stage into the **active** slot. After the app’s incremental deploy (TC-028, `PUT screens/<name>` and `images/push` write straight into the live slot), the next full transaction was given `slot:"A"` while `active_slot` was already `A`, and committed with `revision` unchanged (1 → 1) instead of flipping to B. No rollback target is left, and a client that watches `revision` sees “nothing deployed” | TC-023, TC-041, TC-054 | **P2 — needs one dedicated test** (deploy twice from the drawer, watch `slot`/`revision` in each commit). TC-054 showed the transactional path is healthy on its own: 20 deploys alternated A/B and bumped the revision by exactly one each time (5 → 25), so the anomaly needs the incremental-write precondition. Device fix: `begin` must always target the slot that is *not* active, and the commit must bump the revision |

| N20 | Running out of room mid-staging answers `500 {"error":"storage_io"}` — indistinguishable from a flash write fault, no `507` and no shortfall — and it arrived with 339,603 B of the partition still free, so a stage also needs room for a temporary copy (≈ 2× the body). `slot_free` over-reports on top of that: 1,649,256 B in the slot against 1,404,596 B actually writable, so a fits-check built on it can pass and then fail on the wire | TC-051 | **P3 at the current 353 KB set, P2 for a set near the bound** — the client fits-check was tightened to `min(slot_free, free) − reserved` so it no longer trusts the slot estimate, and a rejected stage aborts the slot cleanly (TC-051); a set that still reaches the copy wall fails with the file name and no damage. Device fix: answer `507` with the shortfall, report `slot_free` from the partition rather than the slot bookkeeping, and check `bytes` at `begin` (N14) |

| N21 | A stored path over **56 bytes** is refused with `500 {"error":"storage_io"}` — the same answer a flash fault gives, so nothing says “that name is too long”. Measured on SN 1028: `screens/<name>.json` accepts 56 B (43-char name) and refuses 57 B (44); `images/<name>.json` accepts 56 B (44) and refuses 57 B (45) | TC-142, TC-167 | **P3 — closed client-side, no device action required** — `assertStorableName()` now enforces 43 characters for a screen and 44 for an image (what is left of 56 after the folder and `.json`), in the transactional path and on both single-file routes, so no deploy reaches the wire with a name that cannot be stored. Device fix (optional): answer `400 name_too_long` and report the limit |

## Summary

- **PASS:** 63 — all protocol/validation, deploy, image round-trip, reboot, reset, capacity preflight, the 20-deploy soak (TC-054), the rollback (TC-066), the content edge cases (TC-136 / TC-138), the two flash rows (TC-060 / TC-061), the new-bitmap scenario (TC-039 / TC-040), the three app-path rows run from the drawer today (TC-027 / TC-028 / TC-029), and the client rules added for N1/N3/N5/N6/N9/N12/N13/N15 (TC-045, TC-154, TC-155, TC-156, TC-159, TC-163…TC-168).
- **FAIL:** 15 — TC-007, TC-014, TC-015, TC-018, TC-035, TC-036, TC-047, TC-053, TC-063, TC-067, TC-142, TC-148, TC-165, TC-169, TC-170 — of which TC-007/TC-014/TC-067/TC-142/TC-148 are now *guarded* on the client (refused or reported before the device sees them); the rest are device-side. Two of them matter: **TC-169** (a partial set can wipe the UI) and **TC-170** (a lost id makes the device undeployable until a factory reset). TC-047 is the milder version of N16: deleting an asset a screen still paints is accepted. TC-053/TC-165 are the font inventory (N3), withdrawn rather than left crying wolf.
- **PARTIAL:** 10 — TC-019, TC-021, TC-046, TC-051, TC-062, TC-065, TC-106, TC-122, TC-123, TC-143.
- **NOT RUN:** 82 — they need eyes on the LCD, a bench with switchable power/network, or editor content we have not authored yet.

**Verified end-to-end (2026-12-14):** the real project (15 screens, 19 images) deploys transactionally — 34 files,
353,643 B, 128 s — and every screen and bitmap reads back byte-identical afterwards (0 differences over 15 screens +
19 images). The set survives a reboot, a second `commit` is refused, `abort` after a commit changes nothing, and
`reset-defaults` restores the factory UI in place.

**Not verified:** everything that needs eyes on the panel (TC-085…TC-135), power/network interruption
(TC-068…TC-084), and the editor-UI compat/log rules (TC-152…TC-162; the image rules among them,
TC-155/TC-156, are covered by unit tests plus the real project).

**Fixes landed after this run** (client side; the device is unchanged):

| Defect | Where | What changed |
|---|---|---|
| N1 / N5 / N12 | `device-compat.ts`, `device-rest-client.ts`, `deployService.ts` | every staged body is checked against `storage/capacity.max_file` before `deploy/begin`; `images/push` and `screens/<name>` refuse an oversized body instead of storing it and leaving the panel blank |
| N20 | `device-rest-client.ts` | the preflight fits-check takes `min(slot_free, free) − reserved` instead of trusting `slot_free`, which TC-051 measured 244,660 B above what the partition could take |
| N21 | `device-rest-client.ts` | `assertStorableName()` enforces what the device really stores — 43 characters for a screen, 44 for an image — instead of 60, which died on the wire with a misleading `500 storage_io` in the middle of a transaction (TC-142) |
| N3 | `device-compat.ts`, `deployService.ts`, `DeployDeviceDrawer.tsx` | the `font-missing` rule and its `device/info.fonts` plumbing were **removed**: measured on SN 1028 the list omits faces the panel draws and the build accepts any name, so the rule produced 4 false warnings per deploy |
| N6 | `device-rest-client.ts` | `assertStorableName()` refuses a name the device cannot store on all three write paths, instead of relying on the device's 500. Since TC-142 it enforces the measured budget — 43 characters for a screen, 44 for an image (N21) |
| N9 | `device-rest-client.ts`, `deployService.ts` | a transport failure keeps the transaction and its staged list; the next deploy continues it (same `deploy_id`, only the missing files), and an edited set discards the stale transaction |
| N13 | `device-compat.ts` | `image-corrupt` refuses a payload that is not valid base64 before it is staged |
| N15 | `device-import.ts`, `device-compat.ts` | the import reports the images it could not pull (`missingImages`) and keeps them declared; a screen that paints a bitmap with no data is an `image-missing` **error**, so the deploy stops instead of shipping a blank screen |

**Background, then a new bitmap elsewhere:** works on the device — TC-039 / TC-040 push the image, reference it from
another page, keep `build_ok=true` and leave the earlier background intact. When a new bitmap does not reach the panel the
cause is client-side, and the deploy now stops with the bitmap's name instead of shipping a blank screen (N15 / TC-163).

