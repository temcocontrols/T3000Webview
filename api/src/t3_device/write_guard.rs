//! Guards for full-record writes (Action 16 `UPDATE_WEBVIEW_LIST`).
//!
//! A full-record save sends every field of the record, and an **empty string is
//! indistinguishable from "the user cleared it"**. A stale form model therefore
//! blanks a real value while the API still answers `success: true` — that is
//! exactly how VAR51 lost its `Label` and kept only its `Full Label`, which then
//! made the device refuse to compile a program that referenced it.
//!
//! Rule: an empty incoming string never overwrites a non-empty stored value. To
//! clear a field deliberately the caller must say so (`clearLabel` /
//! `clearFullLabel`), so "I did not touch this field" can never destroy data.

/// Read the Auto/Manual field, in either shape the mirror stores it.
///
/// Point tables hold the device code — `BAC_AUTO = 0`, `BAC_MANUAL = 1`
/// (`T3000\global_define.h:380-381`, rendered by `BacnetVariable.cpp:294-300`) —
/// while the program and schedule tables are written with the words by some
/// paths and with `"0"`/`"1"` by others. `Some(true)` = Auto (the device program
/// may write the point), `Some(false)` = Manual, `None` = not set.
pub fn is_auto_mode(value: Option<&str>) -> Option<bool> {
    match value?.trim().to_ascii_lowercase().as_str() {
        "0" | "auto" => Some(true),
        "1" | "manual" => Some(false),
        _ => None,
    }
}

/// Decide what to write for one text field.
///
/// Returns `(value_to_write, kept)`:
///
/// * `(Some(v), false)` — write `v`.
/// * `(None, true)` — the incoming value was empty and a stored value was
///   preserved. The caller must keep the stored value and report it as `kept`.
/// * `(None, false)` — the field was not part of the request.
pub fn resolve_text_field(
    incoming: Option<String>,
    existing: Option<String>,
    explicit_clear: bool,
) -> (Option<String>, bool) {
    match incoming {
        None => (None, false),
        Some(value) => {
            let has_existing = existing.as_deref().is_some_and(|v| !v.trim().is_empty());
            if value.trim().is_empty() && has_existing && !explicit_clear {
                (None, true)
            } else {
                (Some(value), false)
            }
        }
    }
}

/// The value a full-record write should store for one text field: the incoming
/// value, or the stored one when an empty string would have erased it.
///
/// `resolve_text_field` returns `(None, true)` for "keep what is stored", which
/// is not a value a caller can write; this returns the value itself so a batch
/// or single-record writer can assign it directly.
pub fn text_field_to_store(
    incoming: Option<String>,
    existing: Option<String>,
    explicit_clear: bool,
) -> Option<String> {
    let (value, kept) = resolve_text_field(incoming, existing.clone(), explicit_clear);
    if kept {
        existing
    } else {
        value
    }
}

/// The value a **replace-all** write (the batch routes, which delete a row and
/// insert it again) should store for one text field.
///
/// Unlike `text_field_to_store`, an **absent** field also keeps the stored text:
/// in a delete-then-insert there is no "leave it alone", so writing `NULL` for a
/// field the caller did not send would erase it. Only an explicit clear erases.
pub fn text_field_for_replace(
    incoming: Option<String>,
    existing: Option<String>,
    explicit_clear: bool,
) -> Option<String> {
    if explicit_clear {
        return Some(String::new());
    }
    match incoming {
        Some(value) if !value.trim().is_empty() => Some(value),
        _ => existing,
    }
}

