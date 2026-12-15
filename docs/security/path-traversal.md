# Path traversal

Four findings. Each one lets a caller escape a directory the route is supposed to stay inside. The developer file browser is a separate gap, noted at the bottom. It is not one of these pull requests.

## 20. Developer log viewer reads paths outside the log tree

**Severity:** high. Scanner location: `api/src/t3_develop/system_logs/routes.rs`.

**What it is.** Log content and file listing join the caller's `date` and `file` parameters onto the log directory. `..`, an absolute path, or a link can make `get_content` read a file that is not a log.

**Pull requests.** Tests: [#75](https://github.com/temcocontrols/T3000Webview/pull/75). Fix: [#79](https://github.com/temcocontrols/T3000Webview/pull/79).

**Does the fix look sound.** Yes. The date must be `YYYY-MM/MMDD` with digits only. The file must be a single `*.txt` name with no separators, drive prefix, or dot segment. The day directory is resolved only if each component is a real directory, not a link, and the canonical path stays under the canonical log root. The file is opened only if `symlink_metadata` says it is a regular file, and the opened handle's identity is compared with the checked metadata so a swap between the check and the open is refused. `clear_logs` uses `file_type()`, which does not follow links, so a linked directory is not walked. This pull request does not authenticate the reader. Deletion is finding 8.

On Windows the identity compare is length plus timestamps, not a file id. Two different files can share those fields. The name and date allowlist is what stops traversal; the identity check is extra. The allowlist does not depend on that compare.

**Recommendation: Merge** with [#75](https://github.com/temcocontrols/T3000Webview/pull/75).

## 21. Studio file bridge accepts absolute paths

**Severity:** high. Scanner location: `api/src/eez_studio/mod.rs`.

**What it is.** `resolve_path` treats a drive path or other absolute path as the final path. Read, write, delete, list, and vacuum then operate on that path. The bridge has no authentication. A network caller can read or overwrite files outside the design folder.

**Pull requests.** Tests: [#77](https://github.com/temcocontrols/T3000Webview/pull/77). Fix: [#89](https://github.com/temcocontrols/T3000Webview/pull/89).

**Does the fix look sound.** The relative-path half is sound. `resolve_path` returns `None` unless the result stays under the design root. `..` is popped and cannot climb above that root. A component that is itself a drive or UNC path is rejected. The tests cover `D:\...`, `C:file`, and `\\server\share`. Call sites that used to ignore a bad path now return 403.

The absolute-path half is not sound yet. A native picker (`pick_open_file`, `pick_save_file`, `pick_directory`) records the chosen directory in a process-wide `PICKED_ROOTS` list. Later calls accept any absolute path under that directory, with no check that the caller is the local operator. The bridge is still reachable from the network. After the operator picks a folder, any host that can reach the port and can name a path under that folder can read, write, and delete there. `Path::starts_with` is component-wise, so `C:\temp` does not allow `C:\temp2`. It does allow everything under the picked folder. The diff also still edits `exec_command`. Merging it on top of current `main`, or resolving it against [#95](https://github.com/temcocontrols/T3000Webview/pull/95) by keeping this side, puts the program-execution route back.

**Recommendation: Revise.** Keep the refusal of unpicked absolute paths. Honor a picked root only for a loopback caller (the same peer check as finding 9 or finding 19), or do not accept absolute paths on this listener at all and have the picker read the file itself. Rebase onto [#95](https://github.com/temcocontrols/T3000Webview/pull/95) so `exec_command` stays deleted. Then merge with [#77](https://github.com/temcocontrols/T3000Webview/pull/77).

## 22. Documentation reader joins a caller-supplied page id

**Severity:** medium. Scanner location: `api/src/support/docs_index.rs`.

**What it is.** The docs page handler, and the MCP docs tool in `api/src/mcp/dispatch.rs`, turn the caller's page id into a path under the docs tree by string replace. Replacing `..` is not enough: an absolute path, a drive letter, or a symlink still leaves the tree. The old MCP path deleted `..` from the string and then joined what remained.

**Pull requests.** Tests: [#100](https://github.com/temcocontrols/T3000Webview/pull/100). Fix: [#113](https://github.com/temcocontrols/T3000Webview/pull/113).

**Does the fix look sound.** Yes. `relative_page_id` allows only non-empty segments with no slash, backslash, colon, control character, leading absolute marker, or trailing dot or space. `..` fails because the segment ends with `.`. `resolve_inside` canonicalizes the docs root and the candidate and returns the file only when the canonical path is a file inside that root, so a symlink that points out is refused. Both the HTTP reader and the MCP tool use those functions. A page that is not in the index yet is read as `{id}.md` under the same check.

**Recommendation: Merge** with [#100](https://github.com/temcocontrols/T3000Webview/pull/100).

## 23. Uploads create directories before the path is checked

**Severity:** medium. Scanner location: `api/src/file/routes.rs`.

**What it is.** The upload handler joins the `path` query onto `<SPA_DIR>/uploads` and calls `create_dir_all` before it checks that the canonical path is still under `uploads`. A rejected `..` path has already created directories outside that root. The route uses `require_auth`, so this is reachable by anyone who holds the credential in findings 12 and 13.

**Pull requests.** Tests: [#107](https://github.com/temcocontrols/T3000Webview/pull/107). Fix: [#114](https://github.com/temcocontrols/T3000Webview/pull/114).

**Does the fix look sound.** Yes. `safe_sub_dir` accepts only normal path components and drops `.`. A parent, root, or Windows prefix returns an error before any directory is created. `create_sub_dirs` creates one level at a time and reuses an existing entry only when `symlink_metadata` says it is a real directory, so a junction is not followed. The file is opened with `create_new`, which will not replace an existing file or follow a name that is already present. The upload route still uses `require_auth`. After finding 12, that check is a real credential. Before finding 12, it is not. The path bug itself is fixed either way.

**Recommendation: Merge** with [#107](https://github.com/temcocontrols/T3000Webview/pull/107).

## Not in these pull requests

`GET /api/develop/files/list` and `GET /api/develop/files/read` in `api/src/t3_develop/file_browser/routes.rs` have no remediation pull request. They are unauthenticated. They canonicalize and require the target to stay under the T3000 runtime directory, so this is not the same bug as finding 20. It does mean any file under that runtime directory is readable, including an AI settings file and a token file placed in the AI assistant data directory (findings 2 and 15). Close that before relying on a secret stored there.
