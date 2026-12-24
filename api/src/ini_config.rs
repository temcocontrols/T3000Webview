// ============================================================================
// INI Configuration Reader for Server/Client Database
// ============================================================================
//
// Reads the [ServerDatabase] section (and the `debug_log` flag) from the runtime
// settings file next to the executable.
//
// Two file names exist:
//   * `<AppOutputName>_config.ini` — the per-build file the host names in AppConfig.props
//     (`AppConfigName`): T3000_config.ini, T1111_config.ini, ...
//   * `setting.ini`                — the single name older releases wrote.
//
// The per-build file wins when it exists and carries a [ServerDatabase] section;
// otherwise the first existing file is used, so an install whose settings still live
// in setting.ini keeps working. A fresh setup creates the per-build name.
//
// INI format expected:
//   [ServerDatabase]
//   enabled=1
//   role=server

use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// File name older releases used for the same settings (still honoured).
pub const LEGACY_INI_NAME: &str = "setting.ini";

/// Configuration read from [ServerDatabase] in the settings ini
#[derive(Debug, Clone)]
pub struct ServerDbIniConfig {
    /// Whether the server database feature is enabled (enabled=1)
    pub enabled: bool,
    /// PC role: "server" or "client"
    pub role: String,
}

impl Default for ServerDbIniConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            role: "client".to_string(),
        }
    }
}

/// `<AppOutputName>_config.ini` — the config file this build uses.
///
/// The exact name comes from the host (`AppConfigName` in the APP_CONFIG answer, which is
/// `$(AppOutputName)_config.ini` from AppConfig.props). Before the host answers — or when it
/// never does — the name is built from `AppOutputName`, else the running exe's stem, so a
/// T1111.exe looks for `T1111_config.ini` on its own.
fn build_config_ini_name() -> Option<String> {
    let cfg = crate::app_config::snapshot();
    if let Some(name) = cfg.str_field("AppConfigName") {
        let trimmed = name.trim().trim_matches('"').trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_string());
        }
    }
    let mut app = cfg
        .str_field("AppOutputName")
        .unwrap_or("")
        .trim()
        .trim_matches('"')
        .trim()
        .to_string();
    if app.is_empty() {
        app = crate::host::app_name();
    }
    if app.is_empty() {
        None
    } else {
        Some(format!("{}_config.ini", app))
    }
}

/// File names to look for, most specific first: the per-build config, then `setting.ini`.
pub fn candidate_ini_names() -> Vec<String> {
    let mut names = Vec::new();
    if let Some(name) = build_config_ini_name() {
        names.push(name);
    }
    if !names.iter().any(|n| n.eq_ignore_ascii_case(LEGACY_INI_NAME)) {
        names.push(LEGACY_INI_NAME.to_string());
    }
    names
}

/// Folders searched: the executable's folder first, then the working directory.
fn ini_search_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
    {
        dirs.push(dir);
    }
    if let Ok(cwd) = std::env::current_dir() {
        if !dirs.iter().any(|d| d == &cwd) {
            dirs.push(cwd);
        }
    }
    dirs
}

/// Candidate files in priority order (folder first, then file name).
pub fn candidate_ini_paths() -> Vec<PathBuf> {
    let names = candidate_ini_names();
    let mut paths: Vec<PathBuf> = Vec::new();
    for dir in ini_search_dirs() {
        for name in &names {
            let path = dir.join(name);
            if !paths.iter().any(|p| p == &path) {
                paths.push(path);
            }
        }
    }
    if paths.is_empty() {
        paths.push(PathBuf::from(LEGACY_INI_NAME));
    }
    paths
}

fn has_server_db_section(path: &Path) -> bool {
    std::fs::read_to_string(path)
        .map(|content| {
            content
                .lines()
                .any(|line| line.trim().eq_ignore_ascii_case("[serverdatabase]"))
        })
        .unwrap_or(false)
}

/// Pick the settings file out of `candidates` (already in priority order):
///
///   1. the first existing file that carries a `[ServerDatabase]` section — so a shared-DB
///      setting written to `setting.ini` before an upgrade is not lost when a per-build
///      `<name>_config.ini` appears beside it;
///   2. else the first existing file;
///   3. else the first candidate, so a fresh setup creates the per-build config.
pub fn pick_ini_path(candidates: &[PathBuf]) -> PathBuf {
    if let Some(hit) = candidates
        .iter()
        .find(|path| path.is_file() && has_server_db_section(path))
    {
        return hit.clone();
    }
    if let Some(hit) = candidates.iter().find(|path| path.is_file()) {
        return hit.clone();
    }
    candidates
        .first()
        .cloned()
        .unwrap_or_else(|| PathBuf::from(LEGACY_INI_NAME))
}

/// Locate the settings file: the per-build config next to the running executable when it is in
/// use, else the legacy `setting.ini`, else the per-build name in the executable's folder.
pub fn find_setting_ini_path() -> PathBuf {
    pick_ini_path(&candidate_ini_paths())
}

/// File name of the settings file in use (for messages: "T1111_config.ini" / "setting.ini").
pub fn ini_file_name() -> String {
    find_setting_ini_path()
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| LEGACY_INI_NAME.to_string())
}

/// Read and parse the [ServerDatabase] section from the given INI file.
/// Returns the default config if the file doesn't exist or the section is missing.
pub fn read_server_db_config(ini_path: &std::path::Path) -> ServerDbIniConfig {
    let content = match std::fs::read_to_string(ini_path) {
        Ok(c) => c,
        Err(_) => {
            // File not found or unreadable → classic mode (feature disabled)
            return ServerDbIniConfig::default();
        }
    };

    parse_server_db_section(&content)
}

/// Read the [ServerDatabase] config from the auto-detected setting.ini location.
pub fn read_server_db_config_auto() -> ServerDbIniConfig {
    let path = find_setting_ini_path();
    read_server_db_config(&path)
}

/// Parse INI content and extract the [ServerDatabase] section.
pub fn parse_server_db_section(content: &str) -> ServerDbIniConfig {
    let mut in_section = false;
    let mut values: HashMap<String, String> = HashMap::new();

    for line in content.lines() {
        let trimmed = line.trim();

        // Skip empty lines and comments
        if trimmed.is_empty() || trimmed.starts_with(';') || trimmed.starts_with('#') {
            continue;
        }

        // Section header
        if trimmed.starts_with('[') {
            if trimmed.eq_ignore_ascii_case("[serverdatabase]") {
                in_section = true;
            } else {
                // Leaving our section
                if in_section {
                    break;
                }
            }
            continue;
        }

        // Key=value within our section
        if in_section {
            if let Some((key, value)) = trimmed.split_once('=') {
                values.insert(
                    key.trim().to_lowercase(),
                    value.trim().to_string(),
                );
            }
        }
    }

    // If the section wasn't found at all, return defaults
    if values.is_empty() {
        return ServerDbIniConfig::default();
    }

    let enabled = values
        .get("enabled")
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false);

    let role = values
        .get("role")
        .map(|v| {
            let lower = v.to_lowercase();
            if lower == "server" {
                "server".to_string()
            } else {
                "client".to_string()
            }
        })
        .unwrap_or_else(|| "client".to_string());

    ServerDbIniConfig {
        enabled,
        role,
    }
}

/// Quick check: is `debug_log=1` set in the settings file(s)? No section parsing needed.
///
/// Every candidate that exists is checked, so a `debug_log=1` left in the legacy `setting.ini`
/// still turns debugging on after the per-build `<name>_config.ini` appears beside it.
pub fn read_debug_log_flag() -> bool {
    candidate_ini_paths().iter().any(|path| debug_log_set(path))
}

fn debug_log_set(path: &Path) -> bool {
    let Ok(content) = std::fs::read_to_string(path) else {
        return false;
    };
    // Match any line like "debug_log=1" or "debug_log = 1" in any section
    content.lines().any(|line| {
        let trimmed = line.trim().to_lowercase();
        trimmed == "debug_log=1" || trimmed == "debug_log = 1" || trimmed == "debug_log=true"
    })
}

/// Write the [ServerDatabase] section to setting.ini.
/// Preserves all other sections and content in the file.
pub fn write_server_db_config(
    ini_path: &std::path::Path,
    config: &ServerDbIniConfig,
) -> Result<(), std::io::Error> {
    // Ensure parent directory exists (first-time setup)
    if let Some(parent) = ini_path.parent() {
        if !parent.as_os_str().is_empty() && !parent.exists() {
            std::fs::create_dir_all(parent)?;
        }
    }
    let existing_content = std::fs::read_to_string(ini_path).unwrap_or_default();
    let new_content = update_server_db_section(&existing_content, config);
    std::fs::write(ini_path, new_content)
}

/// Update or insert the [ServerDatabase] section in INI content.
pub fn update_server_db_section(content: &str, config: &ServerDbIniConfig) -> String {
    let section_text = format!(
        "[ServerDatabase]\nenabled={}\nrole={}\n",
        if config.enabled { "1" } else { "0" },
        config.role,
    );

    // Find and replace existing section
    let mut result = String::new();
    let mut in_section = false;
    let mut section_replaced = false;

    for line in content.lines() {
        let trimmed = line.trim();

        if trimmed.eq_ignore_ascii_case("[serverdatabase]") {
            in_section = true;
            section_replaced = true;
            result.push_str(&section_text);
            continue;
        }

        if in_section {
            // Skip old section content until next section or EOF
            if trimmed.starts_with('[') {
                in_section = false;
                result.push_str(line);
                result.push('\n');
            }
            // else: skip old key=value lines
            continue;
        }

        result.push_str(line);
        result.push('\n');
    }

    // If section didn't exist, append it
    if !section_replaced {
        if !result.is_empty() && !result.ends_with('\n') {
            result.push('\n');
        }
        result.push('\n');
        result.push_str(&section_text);
    }

    result
}
