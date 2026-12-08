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

