//! Delete guard for EEZ Studio project folders.

use axum::http::StatusCode;
use std::path::PathBuf;
use t3_webview_api::eez_studio::guard_project_delete;


    /// Scratch tree under the OS temp dir, removed on drop.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("t3-guard-test-{}-{}", name, std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).expect("scratch dir");
            Scratch(dir)
        }

        fn dir(&self) -> &std::path::Path {
            &self.0
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn allows_deleting_an_ordinary_folder() {
        let scratch = Scratch::new("plain");
        let folder = scratch.dir().join("just-files");
        std::fs::create_dir_all(folder.join("nested")).unwrap();
        std::fs::write(folder.join("nested/readme.txt"), "hi").unwrap();

        assert!(guard_project_delete(&folder, false).is_ok());
    }

    #[test]
    fn refuses_a_folder_that_holds_a_project() {
        let scratch = Scratch::new("project");
        let project = scratch.dir().join("project/LVGL 9.5");
        std::fs::create_dir_all(&project).unwrap();
        std::fs::write(project.join("LVGL 9.5.eez-project"), "{}").unwrap();

        let refused = guard_project_delete(&scratch.dir().join("project"), false);
        let err = refused.expect_err("a folder containing a project must not be deleted silently");
        assert_eq!(err.0, StatusCode::CONFLICT);
        assert!(err.1.contains("allowProject=true"), "message should say how to opt in: {}", err.1);
        // ...and the project is still there.
        assert!(project.join("LVGL 9.5.eez-project").exists());
    }

    #[test]
    fn refuses_a_project_file_but_not_other_files() {
        let scratch = Scratch::new("file");
        let project_file = scratch.dir().join("Demo.eez-project");
        let other_file = scratch.dir().join("notes.txt");
        std::fs::write(&project_file, "{}").unwrap();
        std::fs::write(&other_file, "hi").unwrap();

        assert_eq!(
            guard_project_delete(&project_file, false)
                .expect_err("a project file is project data")
                .0,
            StatusCode::CONFLICT
        );
        assert!(guard_project_delete(&other_file, false).is_ok());
    }

    #[test]
    fn finds_a_project_nested_a_few_levels_down() {
        let scratch = Scratch::new("nested");
        let deep = scratch.dir().join("a/b/c");
        std::fs::create_dir_all(&deep).unwrap();
        std::fs::write(deep.join("deep.eez-project"), "{}").unwrap();

        assert!(guard_project_delete(scratch.dir(), false).is_err());
    }

    /// The descent bound itself: one level deeper than the documented layout still has to be seen.
    #[test]
    fn finds_a_project_at_the_descent_bound() {
        let scratch = Scratch::new("bound");
        let deepest = scratch.dir().join("a/b/c/d");
        std::fs::create_dir_all(&deepest).unwrap();
        std::fs::write(deepest.join("bound.eez-project"), "{}").unwrap();

        assert!(
            guard_project_delete(scratch.dir(), false).is_err(),
            "a project four levels down must still be found"
        );
    }

    #[test]
    fn the_opt_in_lets_a_deliberate_delete_through() {
        let scratch = Scratch::new("optin");
        let project = scratch.dir().join("project/Demo");
        std::fs::create_dir_all(&project).unwrap();
        std::fs::write(project.join("Demo.eez-project"), "{}").unwrap();

        // This is what "hub → Delete project" and the create retry send.
        assert!(guard_project_delete(&scratch.dir().join("project"), true).is_ok());
    }

    #[test]
    fn a_missing_path_is_left_to_the_caller() {
        let scratch = Scratch::new("missing");
        assert!(guard_project_delete(&scratch.dir().join("does-not-exist"), false).is_ok());
    }
