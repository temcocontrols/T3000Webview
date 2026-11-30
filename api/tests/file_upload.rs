//! Name-sanitising tests for the file upload endpoint.
//!
//! Multipart file names are client-controlled, so they must never carry a
//! directory part into the uploads directory.

use t3_webview_api::file::routes::safe_file_name;

#[test]
fn keeps_a_plain_name() {
    assert_eq!(safe_file_name("report.pdf").as_deref(), Some("report.pdf"));
}

#[test]
fn strips_directories_from_client_supplied_names() {
    // These all used to reach the filesystem path untouched and escape the
    // uploads directory.
    assert_eq!(safe_file_name("../../evil.txt").as_deref(), Some("evil.txt"));
    assert_eq!(safe_file_name("a/b/c.txt").as_deref(), Some("c.txt"));
    assert_eq!(
        safe_file_name(r"C:\Windows\System32\evil.dll").as_deref(),
        Some("evil.dll")
    );
}

#[test]
fn rejects_names_with_nothing_usable_left() {
    assert_eq!(safe_file_name(".."), None);
    assert_eq!(safe_file_name("."), None);
    assert_eq!(safe_file_name(""), None);
    assert_eq!(safe_file_name("a/.."), None);
}
