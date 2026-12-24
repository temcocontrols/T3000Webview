//! Identity of the host executable that loaded this DLL.
//!
//! The exe name is NOT fixed: a customer build sets `AppOutputName` in AppConfig.props
//! (T3000.exe, T1111.exe, …). Anything that needs the host must ask the running process —
//! `GetModuleHandleW(NULL)` / `current_exe()` — never open a file by a hard-coded
//! "T3000.exe" name: `LoadLibraryA("T3000.exe")` in a T1111.exe process loads a *second*
//! copy of the app as a module, with its own globals and its own MFC/CRT state, and the
//! first FFI call crashes inside it.

use std::ffi::CString;

/// Module handle of the running executable (`GetModuleHandleW(NULL)`).
#[cfg(windows)]
pub fn host_module() -> winapi::shared::minwindef::HMODULE {
    unsafe { winapi::um::libloaderapi::GetModuleHandleW(std::ptr::null()) }
}

/// Address of an export on the running executable, or `None` when this process is not
/// the host (standalone server / test runner) or the export does not exist.
/// This is the only "am I inside the app?" test — it does not look at the exe name.
#[cfg(windows)]
pub fn host_export(name: &str) -> Option<usize> {
    let module = host_module();
    if module.is_null() {
        return None;
    }
    let sym = CString::new(name).ok()?;
    let ptr = unsafe { winapi::um::libloaderapi::GetProcAddress(module, sym.as_ptr()) };
    if ptr.is_null() {
        None
    } else {
        Some(ptr as usize)
    }
}

#[cfg(not(windows))]
pub fn host_export(_name: &str) -> Option<usize> {
    None
}

/// True when this code runs inside the host application (the release deployment loads
/// the API as a DLL inside it). Used to skip COM probing etc.
pub fn inside_host() -> bool {
    host_export("BacnetWebView_HandleWebViewMsg").is_some()
}

/// `AppOutputName` of this build, taken from the running exe's file name
/// ("T3000.exe" -> "T3000", "T1111.exe" -> "T1111"). For messages only.
pub fn app_name() -> String {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.file_stem().map(|s| s.to_string_lossy().into_owned()))
        .unwrap_or_default()
}

/// Standalone (not hosted) fallback: load a sibling exe that exports `name`.
/// Scans the exe's own folder, the current folder and the parent for `*.exe` — no file
/// name is assumed, so a branded build (T1111.exe, …) is found as well.
/// Returns the module handle and the export address.
#[cfg(windows)]
pub fn load_host_export_from_sibling(name: &str) -> Option<(*mut std::ffi::c_void, usize)> {
    let sym = CString::new(name).ok()?;
    let mut dirs: Vec<std::path::PathBuf> = Vec::new();
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
    {
        dirs.push(dir);
    }
    dirs.push(std::path::PathBuf::from("."));
    dirs.push(std::path::PathBuf::from(".."));

    for dir in dirs {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for entry in rd.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            if !path
                .extension()
                .map(|e| e.eq_ignore_ascii_case("exe"))
                .unwrap_or(false)
            {
                continue;
            }
            let Some(p) = path.to_str() else { continue };
            let Ok(c) = CString::new(p) else { continue };
            let module = unsafe { winapi::um::libloaderapi::LoadLibraryA(c.as_ptr()) };
            if module.is_null() {
                continue;
            }
            let ptr = unsafe { winapi::um::libloaderapi::GetProcAddress(module, sym.as_ptr()) };
            if !ptr.is_null() {
                return Some((module as *mut std::ffi::c_void, ptr as usize));
            }
        }
    }
    None
}

#[cfg(not(windows))]
pub fn load_host_export_from_sibling(_name: &str) -> Option<(*mut std::ffi::c_void, usize)> {
    None
}
