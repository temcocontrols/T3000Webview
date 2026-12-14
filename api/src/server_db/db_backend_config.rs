//! Database Backend Configuration Service
//!
//! Provides:
//! - `BackendType` enum for supported database backends
//! - Load/save backend configuration from local SQLite
//! - AES-256-GCM password encryption/decryption
//! - Connection string builders for each backend
//! - Configuration validation

use aes_gcm::{
    aead::{Aead, KeyInit, OsRng},
    Aes256Gcm, Nonce,
};
use base64::{engine::general_purpose::STANDARD as BASE64, Engine};
use sea_orm::*;
use sea_orm::prelude::Expr;
use serde::{Deserialize, Serialize};
use std::fmt;

use crate::entity::db_backend_config;

// ============================================================================
// BackendType Enum
// ============================================================================

/// Supported database backend types
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BackendType {
    Sqlite,
    Mssql,
    Postgres,
    Mysql,
}

impl BackendType {
    pub fn as_str(&self) -> &'static str {
        match self {
            BackendType::Sqlite => "sqlite",
            BackendType::Mssql => "mssql",
            BackendType::Postgres => "postgres",
            BackendType::Mysql => "mysql",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        match s.to_lowercase().as_str() {
            "sqlite" => Some(BackendType::Sqlite),
            "mssql" => Some(BackendType::Mssql),
            "postgres" => Some(BackendType::Postgres),
            "mysql" => Some(BackendType::Mysql),
            _ => None,
        }
    }

    pub fn default_port(&self) -> Option<i32> {
        match self {
            BackendType::Sqlite => None,
            BackendType::Mssql => Some(1433),
            BackendType::Postgres => Some(5432),
            BackendType::Mysql => Some(3306),
        }
    }
}

impl fmt::Display for BackendType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

// ============================================================================
// Configuration DTOs
// ============================================================================

/// Full backend configuration (for internal use, includes decrypted password)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackendConfig {
    pub backend_type: BackendType,
    pub is_active: bool,
    pub host: Option<String>,
    pub port: Option<i32>,
    pub instance: Option<String>,
    pub database_name: Option<String>,
    pub username: Option<String>,
    #[serde(skip_serializing)]
    pub password: Option<String>,
    pub connection_url: Option<String>,
    pub extra_options: Option<serde_json::Value>,
    /// PC role: "server" (writes FFI data to server DB) or "client" (reads only)
    pub role: Option<String>,
}

/// Backend configuration for API responses (password masked)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackendConfigResponse {
    pub backend_type: String,
    pub is_active: bool,
    pub host: Option<String>,
    pub port: Option<i32>,
    pub instance: Option<String>,
    pub database_name: Option<String>,
    pub username: Option<String>,
    pub password_set: bool,
    pub connection_url: Option<String>,
    pub extra_options: Option<serde_json::Value>,
    pub role: Option<String>,
}

/// Request body for saving backend config
#[derive(Debug, Clone, Deserialize)]
pub struct SaveBackendConfigRequest {
    pub backend_type: String,
    pub host: Option<String>,
    pub port: Option<i32>,
    pub instance: Option<String>,
    pub database_name: Option<String>,
    pub username: Option<String>,
    pub password: Option<String>,
    pub connection_url: Option<String>,
    pub extra_options: Option<serde_json::Value>,
    pub role: Option<String>,
}

// ============================================================================
// Password Encryption (AES-256-GCM)
// ============================================================================

const CREDENTIAL_KEY_DIR_NAME: &str = "T3000";

#[cfg(windows)]
const CREDENTIAL_KEY_FILE_NAME: &str = "db_credential_key.dpapi";
#[cfg(not(windows))]
const CREDENTIAL_KEY_FILE_NAME: &str = "db_credential_key.bin";

static CREDENTIAL_KEY: std::sync::OnceLock<[u8; 32]> = std::sync::OnceLock::new();
static CREDENTIAL_KEY_INIT: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Random 32-byte key used to encrypt stored database credentials.
///
/// The key is generated once per user account and kept outside the T3000
/// runtime folder (which the file browser and database viewer routes expose).
/// On Windows it is wrapped with DPAPI, so the stored blob is only usable by
/// the same user on the same machine. Elsewhere it is an owner-only file.
fn credential_key() -> Result<[u8; 32], String> {
    if let Some(key) = CREDENTIAL_KEY.get() {
        return Ok(*key);
    }
    let _guard = CREDENTIAL_KEY_INIT
        .lock()
        .map_err(|_| "Credential key lock poisoned".to_string())?;
    if let Some(key) = CREDENTIAL_KEY.get() {
        return Ok(*key);
    }
    let key = load_or_create_credential_key()?;
    let _ = CREDENTIAL_KEY.set(key);
    Ok(key)
}

fn credential_key_path() -> Result<std::path::PathBuf, String> {
    #[cfg(windows)]
    let base = std::env::var_os("LOCALAPPDATA")
        .or_else(|| std::env::var_os("APPDATA"))
        .map(std::path::PathBuf::from);
    #[cfg(not(windows))]
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".config")));

    let base = base.ok_or_else(|| "No per-user directory available for the credential key".to_string())?;
    Ok(base.join(CREDENTIAL_KEY_DIR_NAME).join(CREDENTIAL_KEY_FILE_NAME))
}

fn load_or_create_credential_key() -> Result<[u8; 32], String> {
    use std::io::Write;

    let path = credential_key_path()?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)
            .map_err(|e| format!("Failed to create credential key directory: {}", e))?;
    }

    match std::fs::read(&path) {
        Ok(stored) => return unwrap_credential_key(&stored),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(format!("Failed to read credential key: {}", e)),
    }

    let mut key = [0u8; 32];
    {
        use aes_gcm::aead::rand_core::RngCore;
        OsRng.fill_bytes(&mut key);
    }
    let wrapped = wrap_credential_key(&key)?;

    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    match options.open(&path) {
        Ok(mut file) => {
            file.write_all(&wrapped)
                .and_then(|_| file.sync_all())
                .map_err(|e| format!("Failed to write credential key: {}", e))?;
            Ok(key)
        }
        // Another process created the key first; use that one.
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            let stored = std::fs::read(&path)
                .map_err(|e| format!("Failed to read credential key: {}", e))?;
            unwrap_credential_key(&stored)
        }
        Err(e) => Err(format!("Failed to create credential key: {}", e)),
    }
}

#[cfg(not(windows))]
fn wrap_credential_key(key: &[u8; 32]) -> Result<Vec<u8>, String> {
    Ok(key.to_vec())
}

#[cfg(not(windows))]
fn unwrap_credential_key(stored: &[u8]) -> Result<[u8; 32], String> {
    stored
        .try_into()
        .map_err(|_| "Stored credential key has an invalid length".to_string())
}

#[cfg(windows)]
fn wrap_credential_key(key: &[u8; 32]) -> Result<Vec<u8>, String> {
    dpapi::protect(key)
}

#[cfg(windows)]
fn unwrap_credential_key(stored: &[u8]) -> Result<[u8; 32], String> {
    let plain = dpapi::unprotect(stored)?;
    plain
        .as_slice()
        .try_into()
        .map_err(|_| "Stored credential key has an invalid length".to_string())
}

#[cfg(windows)]
mod dpapi {
    use std::ptr;
    use winapi::um::dpapi::{CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN};
    use winapi::um::winbase::LocalFree;
    use winapi::um::wincrypt::DATA_BLOB;

    fn take_blob(blob: DATA_BLOB) -> Vec<u8> {
        let out = unsafe { std::slice::from_raw_parts(blob.pbData, blob.cbData as usize) }.to_vec();
        unsafe { LocalFree(blob.pbData as _) };
        out
    }

    pub fn protect(data: &[u8]) -> Result<Vec<u8>, String> {
        let mut input = DATA_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
        let mut output = DATA_BLOB { cbData: 0, pbData: ptr::null_mut() };
        let ok = unsafe {
            CryptProtectData(
                &mut input,
                ptr::null(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        if ok == 0 {
            return Err(format!("CryptProtectData failed: {}", std::io::Error::last_os_error()));
        }
        Ok(take_blob(output))
    }

    pub fn unprotect(data: &[u8]) -> Result<Vec<u8>, String> {
        let mut input = DATA_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
        let mut output = DATA_BLOB { cbData: 0, pbData: ptr::null_mut() };
        let ok = unsafe {
            CryptUnprotectData(
                &mut input,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        if ok == 0 {
            return Err(format!("CryptUnprotectData failed: {}", std::io::Error::last_os_error()));
        }
        Ok(take_blob(output))
    }
}

/// Key used by earlier versions (hostname repeated to 32 bytes). Only used to
/// read values written before the random key existed, so they can be
/// re-encrypted; never used to encrypt.
fn legacy_hostname_key() -> [u8; 32] {
    let machine_id = hostname::get()
        .map(|h| h.to_string_lossy().to_string())
        .unwrap_or_else(|_| "T3000-default-host".to_string());

    let mut key = [0u8; 32];
    let bytes = machine_id.as_bytes();
    if bytes.is_empty() {
        return key;
    }
    for (i, byte) in key.iter_mut().enumerate() {
        *byte = bytes[i % bytes.len()];
    }
    key
}

/// Encrypt a plaintext password. Returns base64(nonce || ciphertext).
pub fn encrypt_password(plaintext: &str) -> Result<String, String> {
    let key = credential_key()?;
    let cipher = Aes256Gcm::new_from_slice(&key)
        .map_err(|e| format!("Failed to create cipher: {}", e))?;

    let nonce_bytes: [u8; 12] = {
        use aes_gcm::aead::rand_core::RngCore;
        let mut buf = [0u8; 12];
        OsRng.fill_bytes(&mut buf);
        buf
    };
    let nonce = Nonce::from_slice(&nonce_bytes);

    let ciphertext = cipher
        .encrypt(nonce, plaintext.as_bytes())
        .map_err(|e| format!("Encryption failed: {}", e))?;

    // Prepend nonce to ciphertext, then base64 encode
    let mut combined = Vec::with_capacity(12 + ciphertext.len());
    combined.extend_from_slice(&nonce_bytes);
    combined.extend_from_slice(&ciphertext);

    Ok(BASE64.encode(&combined))
}

/// Decrypt a base64(nonce || ciphertext) string back to plaintext.
pub fn decrypt_password(encrypted: &str) -> Result<String, String> {
    decrypt_with_legacy_flag(encrypted).map(|(plain, _)| plain)
}

/// Decrypt a stored value; the flag is true when it was still encrypted with
/// the legacy hostname-derived key and should be re-encrypted.
fn decrypt_with_legacy_flag(encrypted: &str) -> Result<(String, bool), String> {
    let key = credential_key()?;
    match decrypt_with_key(&key, encrypted) {
        Ok(plain) => Ok((plain, false)),
        Err(e) => match decrypt_with_key(&legacy_hostname_key(), encrypted) {
            Ok(plain) => Ok((plain, true)),
            Err(_) => Err(e),
        },
    }
}

fn decrypt_with_key(key: &[u8; 32], encrypted: &str) -> Result<String, String> {
    let cipher = Aes256Gcm::new_from_slice(key)
        .map_err(|e| format!("Failed to create cipher: {}", e))?;

    let combined = BASE64
        .decode(encrypted)
        .map_err(|e| format!("Base64 decode failed: {}", e))?;

    if combined.len() < 13 {
        return Err("Encrypted data too short".to_string());
    }

    let (nonce_bytes, ciphertext) = combined.split_at(12);
    let nonce = Nonce::from_slice(nonce_bytes);

    let plaintext = cipher
        .decrypt(nonce, ciphertext)
        .map_err(|e| format!("Decryption failed: {}", e))?;

    String::from_utf8(plaintext).map_err(|e| format!("UTF-8 decode failed: {}", e))
}

/// Re-encrypt any stored password or connection URL that is still encrypted
/// with the legacy hostname-derived key, so the local database no longer holds
/// ciphertext that can be decrypted from the machine hostname.
pub async fn migrate_legacy_encrypted_secrets(local_conn: &DatabaseConnection) -> Result<(), DbErr> {
    let rows = db_backend_config::Entity::find().all(local_conn).await?;
    for row in rows {
        let reencrypt = |value: &Option<String>| -> Result<Option<String>, DbErr> {
            match value.as_deref() {
                Some(stored) if !stored.is_empty() => match decrypt_with_legacy_flag(stored) {
                    Ok((plain, true)) => Ok(Some(encrypt_password(&plain).map_err(DbErr::Custom)?)),
                    _ => Ok(None),
                },
                _ => Ok(None),
            }
        };
        let new_password = reencrypt(&row.password)?;
        let new_url = reencrypt(&row.connection_url)?;
        if new_password.is_none() && new_url.is_none() {
            continue;
        }
        let backend_type = row.backend_type.clone();
        let mut active: db_backend_config::ActiveModel = row.into();
        if let Some(pw) = new_password {
            active.password = Set(Some(pw));
        }
        if let Some(url) = new_url {
            active.connection_url = Set(Some(url));
        }
        active.update(local_conn).await?;
        tracing::info!(
            "Re-encrypted stored credentials for backend '{}' with the per-user credential key",
            backend_type
        );
    }
    Ok(())
}

pub async fn migrate_legacy_secrets_logged(local_conn: &DatabaseConnection) {
    if let Err(e) = migrate_legacy_encrypted_secrets(local_conn).await {
        tracing::warn!("Failed to re-encrypt legacy stored credentials: {}", e);
    }
}

// ============================================================================
// Config Load / Save
// ============================================================================

/// Load the active backend configuration from local SQLite.
/// Returns the row where is_active = 1.
pub async fn load_active_config(
    local_conn: &DatabaseConnection,
) -> Result<BackendConfig, DbErr> {
    migrate_legacy_secrets_logged(local_conn).await;
    let row = db_backend_config::Entity::find()
        .filter(db_backend_config::Column::IsActive.eq(1))
        .one(local_conn)
        .await?
        .ok_or_else(|| DbErr::Custom("No active backend config found".to_string()))?;

    Ok(model_to_config(row))
}

/// Load all backend configurations (for the config page).
pub async fn load_all_configs(
    local_conn: &DatabaseConnection,
) -> Result<Vec<BackendConfigResponse>, DbErr> {
    migrate_legacy_secrets_logged(local_conn).await;
    let rows = db_backend_config::Entity::find()
        .all(local_conn)
        .await?;

    Ok(rows.into_iter().map(model_to_response).collect())
}

/// Save configuration for a specific backend type.
/// Encrypts password before storing.
pub async fn save_config(
    local_conn: &DatabaseConnection,
    req: SaveBackendConfigRequest,
) -> Result<(), DbErr> {
    let backend_type = BackendType::from_str(&req.backend_type)
        .ok_or_else(|| DbErr::Custom(format!("Unknown backend type: {}", req.backend_type)))?;

    let row = db_backend_config::Entity::find()
        .filter(db_backend_config::Column::BackendType.eq(backend_type.as_str()))
        .one(local_conn)
        .await?
        .ok_or_else(|| {
            DbErr::Custom(format!("Backend config not found: {}", req.backend_type))
        })?;

    let encrypted_password = if let Some(ref pw) = req.password {
        if pw.is_empty() {
            None
        } else {
            Some(encrypt_password(pw).map_err(DbErr::Custom)?)
        }
    } else {
        // Keep existing password if not provided in request
        row.password.clone()
    };

    // Encrypt connection_url if provided; preserve existing if omitted
    // Must be computed before `row.into()` which moves `row`.
    let encrypted_url = if let Some(ref url) = req.connection_url {
        if url.is_empty() { Some(String::new()) } else {
            Some(encrypt_password(url).map_err(DbErr::Custom)?)
        }
    } else {
        // Keep existing connection_url if not provided in request
        row.connection_url.clone()
    };

    let mut active: db_backend_config::ActiveModel = row.into();
    active.host = Set(req.host);
    active.port = Set(req.port);
    active.instance = Set(req.instance);
    active.database_name = Set(req.database_name);
    active.username = Set(req.username);
    active.password = Set(encrypted_password);
    active.connection_url = Set(encrypted_url);
    active.extra_options = Set(req.extra_options.map(|v| v.to_string()));
    if let Some(ref role) = req.role {
        active.role = Set(Some(role.clone()));
    }
    active.updated_at = Set(Some(chrono::Utc::now().format("%Y-%m-%d %H:%M:%S").to_string()));

    active.update(local_conn).await?;
    Ok(())
}

/// Switch active backend: activate target first, then deactivate others.
/// This order prevents leaving all backends deactivated if any step fails.
pub async fn switch_backend(
    local_conn: &DatabaseConnection,
    backend_type: &str,
) -> Result<(), DbErr> {
    let _bt = BackendType::from_str(backend_type)
        .ok_or_else(|| DbErr::Custom(format!("Unknown backend type: {}", backend_type)))?;

    // 1. Activate target first (safe: if this fails, the old active stays)
    let updated = db_backend_config::Entity::update_many()
        .col_expr(db_backend_config::Column::IsActive, Expr::value(1))
        .filter(db_backend_config::Column::BackendType.eq(backend_type))
        .exec(local_conn)
        .await?;

    if updated.rows_affected == 0 {
        return Err(DbErr::Custom(format!(
            "Backend type not found: {}",
            backend_type
        )));
    }

    // 2. Deactivate all others
    db_backend_config::Entity::update_many()
        .col_expr(db_backend_config::Column::IsActive, Expr::value(0))
        .filter(db_backend_config::Column::BackendType.ne(backend_type))
        .exec(local_conn)
        .await?;

    Ok(())
}

// ============================================================================
// Connection Builders
// ============================================================================

/// Build a SeaORM connection URL for PostgreSQL or MySQL backends.
/// If `connection_url` is set, it takes precedence over individual fields.
pub fn build_seaorm_url(config: &BackendConfig) -> Result<String, String> {
    // If user provided a connection URL, use it directly (overrides individual fields)
    if let Some(ref url) = config.connection_url {
        if !url.is_empty() {
            return Ok(url.clone());
        }
    }

    match config.backend_type {
        BackendType::Postgres => {
            let host = config.host.as_deref().ok_or("PostgreSQL host required")?;
            let port = config.port.unwrap_or(5432);
            let db = config
                .database_name
                .as_deref()
                .ok_or("PostgreSQL database name required")?;
            let username = url_encode(config.username.as_deref().unwrap_or("postgres"));
            let password = url_encode(config.password.as_deref().unwrap_or(""));
            Ok(format!(
                "postgres://{}:{}@{}:{}/{}",
                username, password, host, port, db
            ))
        }
        BackendType::Mysql => {
            let host = config.host.as_deref().ok_or("MySQL host required")?;
            let port = config.port.unwrap_or(3306);
            let db = config
                .database_name
                .as_deref()
                .ok_or("MySQL database name required")?;
            let username = url_encode(config.username.as_deref().unwrap_or("root"));
            let password = url_encode(config.password.as_deref().unwrap_or(""));
            Ok(format!(
                "mysql://{}:{}@{}:{}/{}",
                username, password, host, port, db
            ))
        }
        BackendType::Sqlite => {
            Ok(config
                .connection_url
                .clone()
                .unwrap_or_else(|| "sqlite://Database/webview_t3_device.db".to_string()))
        }
        BackendType::Mssql => {
            Err("MSSQL uses tiberius directly, not a SeaORM URL".to_string())
        }
    }
}

/// Build a tiberius Config for MSSQL backend.
/// If `connection_url` is set, it is parsed as an ADO.NET connection string.
pub fn build_mssql_config(
    config: &BackendConfig,
) -> Result<tiberius::Config, String> {
    // If the user supplied a raw connection URL / ADO.NET string, use it directly.
    if let Some(ref url) = config.connection_url {
        if !url.is_empty() {
            return tiberius::Config::from_ado_string(url)
                .map_err(|e| format!("Failed to parse MSSQL connection string: {e}"));
        }
    }

    let host = config.host.as_deref().ok_or("MSSQL host required")?;
    let port = config.port.unwrap_or(1433) as u16;

    let mut tib_config = tiberius::Config::new();
    tib_config.host(host);
    tib_config.port(port);

    if let Some(ref instance) = config.instance {
        if !instance.is_empty() {
            tib_config.instance_name(instance);
        }
    }

    if let Some(ref db) = config.database_name {
        tib_config.database(db);
    }

    // Authentication
    match (&config.username, &config.password) {
        (Some(user), Some(pass)) => {
            tib_config.authentication(tiberius::AuthMethod::sql_server(user, pass));
        }
        _ => {
            // Windows authentication (no user/pass)
            tib_config.authentication(tiberius::AuthMethod::Integrated);
        }
    }

    // Trust self-signed certificates by default — nearly all SQL Server
    // installations use a self-signed cert and will fail with
    // "invalid peer certificate: UnknownIssuer" without this.
    // Can be disabled via extra_options: {"trust_cert": false}
    let mut trust = true;
    if let Some(ref opts) = config.extra_options {
        let obj = if opts.is_string() {
            opts.as_str().and_then(|s| serde_json::from_str::<serde_json::Value>(s).ok())
        } else {
            Some(opts.clone())
        };
        if let Some(ref obj) = obj {
            if let Some(v) = obj.get("trust_cert").and_then(|v| v.as_bool()) {
                trust = v;
            }
        }
    }
    if trust {
        tib_config.trust_cert();
    }

    Ok(tib_config)
}

// ============================================================================
// Schema Initialisation for Server Backends
// ============================================================================

/// Embedded SQL schemas for each server backend dialect.
const SCHEMA_POSTGRES: &str = include_str!("../../migration/sql/webview_t3_device_postgres.sql");
const SCHEMA_MYSQL: &str    = include_str!("../../migration/sql/webview_t3_device_mysql.sql");
// MSSQL schema is loaded directly in mssql_queries::initialize_mssql_schema()

/// Split a SQL script into individual statements on semicolons.
/// Ignores empty statements and comment-only lines.
fn split_sql_statements(script: &str) -> Vec<String> {
    script
        .split(';')
        .map(|s| s.trim().to_string())
        .filter(|s| {
            if s.is_empty() {
                return false;
            }
            // Skip pure comment blocks
            let non_comment: String = s
                .lines()
                .filter(|l| {
                    let trimmed = l.trim();
                    !trimmed.is_empty() && !trimmed.starts_with("--")
                })
                .collect::<Vec<_>>()
                .join(" ");
            !non_comment.trim().is_empty()
        })
        .collect()
}



/// Initialise the server database schema for the given backend type.
///
/// Reads the embedded SQL dialect file, splits it into statements,
/// and executes each one against the provided SeaORM connection.
///
/// For MSSQL (Phase 5) this will need a tiberius connection instead.
///
/// Returns (statements_executed, errors) so the caller can report partial success.
pub async fn initialize_server_schema(
    conn: &DatabaseConnection,
    backend: BackendType,
) -> Result<InitSchemaResult, String> {
    let (script, db_backend) = match backend {
        BackendType::Postgres => (SCHEMA_POSTGRES, sea_orm::DatabaseBackend::Postgres),
        BackendType::Mysql    => (SCHEMA_MYSQL,    sea_orm::DatabaseBackend::MySql),
        BackendType::Mssql    => {
            // Phase 5: will execute via tiberius pool instead
            return Err("MSSQL schema init requires tiberius (Phase 5)".to_string());
        }
        BackendType::Sqlite   => {
            return Err("SQLite uses static schema, not server init".to_string());
        }
    };

    let statements = split_sql_statements(script);
    let total = statements.len();
    let mut executed = 0usize;
    let mut errors: Vec<String> = Vec::new();

    for stmt in &statements {
        let result = conn
            .execute(sea_orm::Statement::from_string(db_backend, stmt.clone()))
            .await;
        match result {
            Ok(_) => executed += 1,
            Err(e) => {
                let msg = format!("Statement failed: {} — {}", truncate_stmt(stmt, 120), e);
                eprintln!("[db_backend_config] WARN: {}", msg);
                errors.push(msg);
            }
        }
    }

    Ok(InitSchemaResult {
        total_statements: total,
        executed,
        errors,
    })
}

/// Result of a remote schema initialisation attempt.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InitSchemaResult {
    pub total_statements: usize,
    pub executed: usize,
    pub errors: Vec<String>,
}

impl InitSchemaResult {
    pub fn is_success(&self) -> bool {
        self.errors.is_empty()
    }
}

/// Truncate a SQL statement for logging.
fn truncate_stmt(s: &str, max: usize) -> String {
    let one_line: String = s.chars().take(max).collect();
    let one_line = one_line.replace('\n', " ").replace('\r', "");
    if s.len() > max {
        format!("{}…", one_line)
    } else {
        one_line
    }
}

/// Percent-encode a string for use in a database connection URL (userinfo component).
/// Encodes characters that are reserved or meaningful in URLs: @ : / ? # [ ] %
fn url_encode(s: &str) -> String {
    let mut encoded = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '%' => encoded.push_str("%25"),
            '@' => encoded.push_str("%40"),
            ':' => encoded.push_str("%3A"),
            '/' => encoded.push_str("%2F"),
            '?' => encoded.push_str("%3F"),
            '#' => encoded.push_str("%23"),
            '[' => encoded.push_str("%5B"),
            ']' => encoded.push_str("%5D"),
            ' ' => encoded.push_str("%20"),
            c if c.is_ascii() => encoded.push(c),
            c => {
                // Percent-encode each byte of the UTF-8 representation
                let mut buf = [0u8; 4];
                for b in c.encode_utf8(&mut buf).bytes() {
                    use std::fmt::Write;
                    let _ = write!(encoded, "%{:02X}", b);
                }
            }
        }
    }
    encoded
}

// ============================================================================
// Validation
// ============================================================================

/// Validate that a backend config has all required fields.
/// If `connection_url` is set, individual host/database fields are not required.
pub fn validate_config(config: &BackendConfig) -> Result<(), String> {
    // connection_url overrides individual fields — skip field checks if set
    let has_url = config.connection_url.as_ref().is_some_and(|u| !u.is_empty());
    if has_url {
        return Ok(());
    }

    match config.backend_type {
        BackendType::Sqlite => Ok(()),
        BackendType::Mssql => {
            if config.host.as_ref().is_none_or(|h| h.is_empty()) {
                return Err("MSSQL host is required. Please save the configuration first.".to_string());
            }
            if config.database_name.as_ref().is_none_or(|d| d.is_empty()) {
                return Err("MSSQL database name is required. Please save the configuration first.".to_string());
            }
            Ok(())
        }
        BackendType::Postgres => {
            if config.host.as_ref().is_none_or(|h| h.is_empty()) {
                return Err("PostgreSQL host is required. Please save the configuration first.".to_string());
            }
            if config.database_name.as_ref().is_none_or(|d| d.is_empty()) {
                return Err("PostgreSQL database name is required. Please save the configuration first.".to_string());
            }
            Ok(())
        }
        BackendType::Mysql => {
            if config.host.as_ref().is_none_or(|h| h.is_empty()) {
                return Err("MySQL host is required. Please save the configuration first.".to_string());
            }
            if config.database_name.as_ref().is_none_or(|d| d.is_empty()) {
                return Err("MySQL database name is required. Please save the configuration first.".to_string());
            }
            Ok(())
        }
    }
}

// ============================================================================
// Internal helpers
// ============================================================================

fn model_to_config(row: db_backend_config::Model) -> BackendConfig {
    let decrypted_pw = row.password.as_ref().and_then(|pw| {
        match decrypt_password(pw) {
            Ok(p) => Some(p),
            Err(e) => {
                tracing::warn!(
                    "Failed to decrypt password for backend '{}': {}. \
                     Password may need to be re-entered (credential key changed?).",
                    row.backend_type, e
                );
                None
            }
        }
    });

    // Decrypt connection_url (may be plaintext for backward compat)
    let decrypted_url = row.connection_url.as_ref().map(|url| {
        if url.is_empty() {
            return String::new();
        }
        // Try decryption first; fall back to raw value (pre-encryption data)
        match decrypt_password(url) {
            Ok(plain) => plain,
            Err(_) => url.clone(), // backward compat: stored before encryption was added
        }
    });

    BackendConfig {
        backend_type: BackendType::from_str(&row.backend_type).unwrap_or(BackendType::Sqlite),
        is_active: row.is_active != 0,
        host: row.host,
        port: row.port,
        instance: row.instance,
        database_name: row.database_name,
        username: row.username,
        password: decrypted_pw,
        connection_url: decrypted_url,
        extra_options: row
            .extra_options
            .as_ref()
            .and_then(|s| serde_json::from_str(s).ok()),
        role: row.role,
    }
}

fn model_to_response(row: db_backend_config::Model) -> BackendConfigResponse {
    // Decrypt connection_url for masking (may be plaintext for backward compat)
    let decrypted_url = row.connection_url.as_ref().map(|url| {
        if url.is_empty() {
            return String::new();
        }
        match decrypt_password(url) {
            Ok(plain) => plain,
            Err(_) => url.clone(), // backward compat
        }
    });

    BackendConfigResponse {
        backend_type: row.backend_type.clone(),
        is_active: row.is_active != 0,
        host: row.host.clone(),
        port: row.port,
        instance: row.instance.clone(),
        database_name: row.database_name.clone(),
        username: row.username.clone(),
        password_set: row.password.as_ref().is_some_and(|p| !p.is_empty()),
        connection_url: mask_url_password(decrypted_url.as_deref()),
        extra_options: row
            .extra_options
            .as_ref()
            .and_then(|s| serde_json::from_str(s).ok()),
        role: row.role.clone(),
    }
}

/// Strip password from a database connection URL for safe API responses.
/// Handles formats like `postgres://user:pass@host/db` and ADO.NET strings
/// like `Server=...;Password=secret;...`.
fn mask_url_password(url: Option<&str>) -> Option<String> {
    let url = url?;
    if url.is_empty() {
        return Some(url.to_string());
    }
    // Standard URL format: scheme://user:pass@host — use rfind to handle @ inside password
    if let Some(at_pos) = url.rfind('@') {
        if let Some(scheme_end) = url.find("://") {
            let userinfo_start = scheme_end + 3;
            if userinfo_start < at_pos {
                let userinfo = &url[userinfo_start..at_pos];
                if let Some(colon) = userinfo.find(':') {
                    let user = &userinfo[..colon];
                    return Some(format!("{}://{}:***@{}", &url[..scheme_end], user, &url[at_pos + 1..]));
                }
            }
        }
    }
    // ADO.NET format: mask Password=...; — iterate by char index for UTF-8 safety
    let lower = url.to_lowercase();
    if lower.contains("password=") {
        let mut result = String::with_capacity(url.len());
        let mut pos = 0;
        while pos < url.len() {
            if lower[pos..].starts_with("password=") {
                let key_end = pos + "password=".len();
                result.push_str(&url[pos..key_end]);
                result.push_str("***");
                // Skip until ';' or end
                if let Some(semi) = url[key_end..].find(';') {
                    pos = key_end + semi;
                } else {
                    pos = url.len();
                }
            } else {
                // Advance by one character (not one byte)
                let ch = url[pos..].chars().next().unwrap();
                result.push(ch);
                pos += ch.len_utf8();
            }
        }
        return Some(result);
    }
    Some(url.to_string())
}

// ============================================================================
// Tests
// ============================================================================
