//! Guards around the EEZ Studio bridge: drawing ids, the destructive-target
//! rules, atomic saves and the runtime data root.

use std::path::PathBuf;
use t3_webview_api::eez_studio::{
    guard_destructive_target, hvac_drawing_dir, resolve_path, sanitize_id, write_atomic,
};

#[test]
fn sanitize_id_accepts_normal_drawing_names() {
    assert_eq!(sanitize_id("living-room").as_deref(), Some("living-room"));
    assert_eq!(sanitize_id("Zone 1_v2.0").as_deref(), Some("Zone 1_v2.0"));
}

#[test]
fn sanitize_id_rejects_the_folder_itself() {
    // `hvac_root().join("..")` is the folder that holds every EEZ project, so
    // these must never come back as a usable name.
    assert_eq!(sanitize_id(".."), None);
    assert_eq!(sanitize_id("."), None);
    assert_eq!(sanitize_id(""), None);
    assert_eq!(sanitize_id("   "), None);
    // Cleaning happens before the check, so separators cannot rebuild a path.
    assert_eq!(sanitize_id("../.."), Some(".._..".to_string()));
    assert_eq!(sanitize_id("a/b"), Some("a_b".to_string()));
}

#[test]
fn hvac_drawing_dir_stays_directly_under_the_drawings_root() {
    let dir = hvac_drawing_dir("floor-1").expect("a normal id resolves");
    assert_eq!(dir.file_name().unwrap(), "floor-1");
    assert!(hvac_drawing_dir("..").is_none());
}

#[test]
fn destructive_guard_refuses_the_webview_data_roots() {
    let data_root = t3_webview_api::eez_studio::data_root();
    let hvac_root = t3_webview_api::eez_studio::hvac_root();

    assert!(guard_destructive_target(&data_root).is_err(), "data root must be protected");
    assert!(guard_destructive_target(&hvac_root).is_err(), "hvac root must be protected");
    // The parents (t3web, ResourceFile, …) would take the app down with them.
    if let Some(parent) = data_root.parent() {
        assert!(guard_destructive_target(parent).is_err(), "parent of data root must be protected");
    }
}

#[test]
fn destructive_guard_allows_a_project_folder() {
    let project = t3_webview_api::eez_studio::data_root().join("project").join("Demo");
    assert!(guard_destructive_target(&project).is_ok());
}

#[test]
fn destructive_guard_refuses_a_drive_root() {
    let root = PathBuf::from("C:\\");
    assert!(guard_destructive_target(&root).is_err());
}

#[tokio::test]
async fn write_atomic_replaces_the_file_and_leaves_no_temp() {
    let dir = std::env::temp_dir().join(format!("t3-write-atomic-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let file = dir.join("Demo.eez-project");

    write_atomic(&file, b"{\"v\":1}").await.expect("first save");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "{\"v\":1}");

    write_atomic(&file, b"{\"v\":2}").await.expect("overwrite");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "{\"v\":2}");

    // Only the target remains — the temp sibling was renamed away.
    let names: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().to_string())
        .collect();
    assert_eq!(names, vec!["Demo.eez-project".to_string()]);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn resolve_path_caps_relative_traversal_at_the_root() {
    let base = "C:\\T3000\\ResourceFile\\webview\\t3web\\t3-eez";
    // Any number of `..` lands back on the root, never above it.
    assert_eq!(
        resolve_path(base, "../../evil.txt"),
        Some(PathBuf::from(base).join("evil.txt"))
    );
    assert_eq!(
        resolve_path(base, "../../../../../Windows/win.ini"),
        Some(PathBuf::from(base).join("Windows").join("win.ini"))
    );
    // A rooted-but-driveless path is also kept inside the root.
    assert_eq!(
        resolve_path(base, "/Windows/win.ini"),
        Some(PathBuf::from(base).join("Windows").join("win.ini"))
    );
}

#[test]
fn resolve_path_never_leaves_the_root_for_an_unpicked_drive_path() {
    let base = "C:\\T3000\\t3web\\t3-eez";
    for attack in [
        "D:\\Projects\\Demo\\Demo.eez-project",
        "/D:/Projects/Demo/Demo.eez-project",
        "\\D:\\Projects\\Demo\\Demo.eez-project",
        "D:Demo.eez-project",
        "project/D:/Projects/Demo.eez-project",
        "project/D:Demo.eez-project",
        "\\\\server\\share\\setting.ini",
        "//?/D:/Projects/Demo.eez-project",
    ] {
        if let Some(resolved) = resolve_path(base, attack) {
            assert!(
                resolved.starts_with(base),
                "{attack} resolved outside the root: {}",
                resolved.display()
            );
        }
    }
}

#[cfg(windows)]
#[test]
fn resolve_path_accepts_drive_paths_under_a_picked_folder() {
    let picked = std::env::temp_dir().join("t3-picked-root-test");
    t3_webview_api::eez_studio::remember_picked_root(&picked);
    let inside = picked.join("Demo").join("Demo.eez-project");
    assert_eq!(
        resolve_path("C:\\T3000\\t3web\\t3-eez", &inside.to_string_lossy()),
        Some(inside.clone())
    );
    let escape = format!("{}\\..\\..\\setting.ini", picked.display());
    assert_eq!(resolve_path("C:\\T3000\\t3web\\t3-eez", &escape), None);
}

#[test]
fn data_root_comes_from_the_t3000_runtime_path() {
    // The bridge must not follow the process working directory: T3000 may be
    // started from any folder. Every candidate root keeps the same tail.
    let root = t3_webview_api::eez_studio::data_root();
    assert!(root.ends_with("t3-eez"), "got {}", root.display());
    assert!(
        root.to_string_lossy().replace('\\', "/").contains("ResourceFile/webview/t3web/t3-eez")
            || root.to_string_lossy().replace('\\', "/").ends_with("t3web/t3-eez"),
        "got {}",
        root.display()
    );
}
