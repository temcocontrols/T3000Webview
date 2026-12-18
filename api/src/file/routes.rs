use axum::{
    extract::{DefaultBodyLimit, Multipart, Query, State},
    middleware,
    routing::{get, post},
    Json, Router,
};

use sea_orm::{entity::prelude::*, Set, TryIntoModel};
use serde::{Deserialize, Serialize};

use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::{Component, Path, PathBuf};

use crate::{auth::require_auth, entity::prelude::*};
use crate::{entity::files, utils::SPA_DIR};

use crate::{
    app_state::AppState,
    error::{Error, Result},
};

/// Struct to hold query parameters for file routes
#[derive(Deserialize, Serialize, Debug)]
pub struct QueryParams {
    pub path: Option<String>,
}

/// Function to define file routes
pub fn file_routes() -> Router<AppState> {
    Router::new()
        .route("/files", get(get_files))
        .route("/files/:id", get(get_file_by_id).delete(delete_file))
        .route(
            "/file",
            post(upload_file).layer(DefaultBodyLimit::max(1024 * 1000 * 300) /* 300 MB */),
        )
        .route_layer(middleware::from_fn(require_auth))
}

/// Reduce a browser-supplied file name to its final path component.
///
/// `Multipart` file names are client-controlled and may carry a directory part
/// (`../../x.txt`, `C:\Windows\x.txt`). Returns `None` when nothing usable is
/// left, so the caller can reject the upload instead of writing somewhere else.
///
/// Public so the name-sanitising tests in `tests/file_upload.rs` can call it.
pub fn safe_file_name(raw: &str) -> Option<String> {
    let name = Path::new(raw).file_name()?.to_str()?;
    if name.is_empty() || name == "." || name == ".." {
        return None;
    }
    Some(name.to_string())
}

/// Split the `path` query of an upload into plain folder names.
///
/// Returns `None` for anything that could leave the uploads root before a
/// single directory is touched: absolute paths, drive or UNC prefixes, and
/// `..` segments. `.` segments are dropped.
pub fn safe_sub_dir(raw: &str) -> Option<Vec<String>> {
    let mut parts = Vec::new();
    for component in Path::new(raw).components() {
        match component {
            Component::Normal(part) => parts.push(part.to_str()?.to_string()),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    Some(parts)
}

/// Create `parts` one level at a time under `root`, never following a symlink
/// or junction. An existing entry is reused only when it is a real directory.
fn create_sub_dirs(root: &Path, parts: &[String]) -> Result<PathBuf> {
    let mut dir = root.to_path_buf();
    for part in parts {
        dir.push(part);
        match fs::symlink_metadata(&dir) {
            Ok(meta) if meta.file_type().is_dir() => continue,
            Ok(_) => return Err(Error::BadRequest("Invalid upload path".to_string())),
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(Error::ServerError(error.to_string())),
        }
        if let Err(error) = fs::create_dir(&dir) {
            let reused = error.kind() == ErrorKind::AlreadyExists
                && fs::symlink_metadata(&dir)
                    .map(|meta| meta.file_type().is_dir())
                    .unwrap_or(false);
            if !reused {
                return Err(Error::ServerError(error.to_string()));
            }
        }
    }
    Ok(dir)
}

/// Async function to handle file uploads
async fn upload_file(
    State(state): State<AppState>,
    Query(query_params): Query<QueryParams>,
    mut multipart: Multipart,
) -> Result<Json<files::Model>> {
    let conn = state.conn.lock().await;
    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|error| Error::ServerError(error.to_string()))?
    {
        let Some(raw_name) = field.file_name() else {
            continue;
        };
        // A browser may send a full path or "..", so keep the final component only.
        let filename = safe_file_name(raw_name)
            .ok_or_else(|| Error::BadRequest("Invalid file name".to_string()))?;

        let mime_type = mime_guess::from_path(&filename).first_or_octet_stream();

        let data = field
            .bytes()
            .await
            .map_err(|error| Error::ServerError(error.to_string()))?;

        // Everything is written under <SPA_DIR>/uploads. The optional `path`
        // query parameter selects a subfolder; it is validated before any
        // directory is created, because a rejected request must leave nothing
        // behind outside the root.
        let sub_dirs = match query_params.path.as_deref() {
            Some(sub_dir) => safe_sub_dir(sub_dir)
                .ok_or_else(|| Error::BadRequest("Invalid upload path".to_string()))?,
            None => Vec::new(),
        };

        let uploads_root = Path::new(SPA_DIR.as_str()).join("uploads");
        fs::create_dir_all(&uploads_root)
            .map_err(|error| Error::ServerError(error.to_string()))?;
        let uploads_root = uploads_root
            .canonicalize()
            .map_err(|error| Error::ServerError(error.to_string()))?;

        let fs_path = create_sub_dirs(&uploads_root, &sub_dirs)?;
        let mut file_path = "/uploads/".to_string();
        for part in &sub_dirs {
            file_path.push_str(part);
            file_path.push('/');
        }

        let mut new_filename = filename.clone();
        let mut i = 1;
        // Check if the file already exists and add a number to the end of the filename if it does
        while fs::symlink_metadata(fs_path.join(&new_filename)).is_ok() {
            let extension = match new_filename.rsplit('.').next() {
                Some(ext) => format!(".{}", ext),
                None => "".to_string(),
            };
            new_filename = format!(
                "{}-{}{}",
                filename.trim_end_matches(extension.as_str()),
                i,
                extension
            );
            i += 1;
        }
        let fs_path = fs_path.join(&new_filename);
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&fs_path)
            .map_err(|error| Error::ServerError(error.to_string()))?;
        file.write_all(&data)
            .map_err(|error| Error::ServerError(error.to_string()))?;

        file_path.push_str(&new_filename);

        let model = Files::insert(files::ActiveModel {
            id: Default::default(),
            name: Set(filename.clone()),
            path: Set(file_path.clone()),
            mime_type: Set(mime_type.to_string()),
            ..Default::default()
        });

        let results = model
            .exec_with_returning(&*conn)
            .await
            .map_err(|error| Error::DbError(error.to_string()))?;

        let model = results
            .try_into_model()
            .map_err(|error| Error::DbError(error.to_string()))?;
        return Ok(Json(model));
    }
    Err(Error::BadRequest("No file field found".to_string()))
}

// Asynchronously fetches all files from the database and returns them as JSON.
pub async fn get_files(State(state): State<AppState>) -> Result<Json<Vec<files::Model>>> {
    let conn = state.conn.lock().await;
    // Perform a query to find all files in the database.
    let result = Files::find()
        .all(&*conn) // Use the database connection from the application state.
        .await
        .map_err(|error| Error::DbError(error.to_string()))?; // Handle any database errors.

    // Return the result as JSON.
    Ok(Json(result))
}

// Asynchronously fetches a specific file by its ID and returns it as JSON.
pub async fn get_file_by_id(
    State(state): State<AppState>,
    axum::extract::Path(id): axum::extract::Path<i32>,
) -> Result<Json<files::Model>> {
    let conn = state.conn.lock().await;
    // Perform a query to find the file by its ID.
    let the_file = Files::find_by_id(id)
        .one(&*conn) // Use the database connection from the application state.
        .await
        .map_err(|error| Error::DbError(error.to_string()))? // Handle any database errors.
        .ok_or(Error::NotFound)?; // Return a NotFound error if the file does not exist.

    // Return the found file as JSON.
    Ok(Json(the_file))
}

// Asynchronously deletes a file from the database and the filesystem.
pub async fn delete_file(State(state): State<AppState>) -> Result<Json<files::Model>> {
    let conn = state.conn.lock().await;
    // Perform a query to find the first file in the database.
    let the_file = Files::find()
        .one(&*conn) // Use the database connection from the application state.
        .await
        .map_err(|error| Error::DbError(error.to_string()))? // Handle any database errors.
        .ok_or(Error::NotFound)?; // Return a NotFound error if the file does not exist.

    // Construct the file path to delete from the filesystem.
    let path_str: String = SPA_DIR.clone(); // Get the directory path as a string.
    let path = Path::new(&path_str).join(&the_file.path); // Join the directory path with the file path.
    fs::remove_file(&path).map_err(|error| Error::ServerError(error.to_string()))?; // Delete the file and handle any filesystem errors.

    // Delete the file entry from the database by its ID.
    Files::delete_by_id(the_file.id)
        .exec(&*conn) // Use the database connection from the application state.
        .await
        .map_err(|error| Error::DbError(error.to_string()))?; // Handle any database errors.

    // Return the deleted file as JSON.
    Ok(Json(the_file))
}
