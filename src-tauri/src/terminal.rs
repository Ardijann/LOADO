//! The `loado` terminal command: a small console program (src-tauri/cli)
//! that ships with the app. Switching it on adds its folder to the user's
//! PATH, so terminals — and AIs that only have a terminal — find it.

use std::path::{Path, PathBuf};

use crate::error::AppError;

/// Folder of the console program, next to the app.
fn command_dir() -> Result<PathBuf, AppError> {
    let exe = std::env::current_exe()?;
    let dir = exe.parent().unwrap_or(Path::new("")).join("binaries").join("cli");
    if dir.join("loado.exe").is_file() { Ok(dir) } else { Err(AppError::ToolMissing(format!("Terminal-Befehl nicht gefunden: {}", dir.display()))) }
}

/// PATH with `dir` added at the end or removed; `None` if nothing changes.
fn edit_path(path: &str, dir: &str, on: bool) -> Option<String> {
    let same = |p: &str| p.trim().trim_matches('"').trim_end_matches('\\').eq_ignore_ascii_case(dir.trim_end_matches('\\'));
    let present = path.split(';').any(same);
    match (on, present) {
        (true, false) if path.is_empty() => Some(dir.to_string()),
        (true, false) => Some(format!("{};{dir}", path.trim_end_matches(';'))),
        (false, true) => Some(path.split(';').filter(|p| !same(p)).collect::<Vec<_>>().join(";")),
        _ => None,
    }
}

#[cfg(windows)]
pub fn set(on: bool) -> Result<(), AppError> {
    use winreg::RegKey;
    use winreg::enums::{HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, RegType};
    use winreg::types::FromRegValue;

    let dir = match command_dir() {
        Ok(d) => d,
        // Nothing to switch off if the program isn't there.
        Err(_) if !on => return Ok(()),
        Err(e) => return Err(e),
    };
    let key = RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags("Environment", KEY_READ | KEY_WRITE)?;
    // The value's type is kept: entries like %USERPROFILE%\bin only work
    // in an expandable one.
    let (current, kind) = match key.get_raw_value("Path") {
        Ok(v) => (String::from_reg_value(&v)?, v.vtype),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (String::new(), RegType::REG_EXPAND_SZ),
        Err(e) => return Err(e.into()),
    };
    if let Some(next) = edit_path(&current, &dir.to_string_lossy(), on) {
        let bytes: Vec<u8> = next.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
        key.set_raw_value("Path", &winreg::RegValue { bytes: bytes.into(), vtype: kind })?;
        announce();
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn set(_on: bool) -> Result<(), AppError> {
    let _ = (command_dir, edit_path);
    Err(AppError::Internal("Nur unter Windows".into()))
}

/// Tells running programs (Explorer above all) that PATH changed, so new
/// terminals see it without signing in again.
#[cfg(windows)]
fn announce() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{HWND_BROADCAST, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_SETTINGCHANGE};
    let what: Vec<u16> = "Environment\0".encode_utf16().collect();
    // SAFETY: the string is null-terminated and outlives the call.
    unsafe {
        SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, 0, what.as_ptr() as isize, SMTO_ABORTIFHUNG, 2000, std::ptr::null_mut());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds_and_removes_only_its_own_folder() {
        let dir = r"C:\LOADO\binaries\cli";
        assert_eq!(edit_path("", dir, true).as_deref(), Some(dir));
        assert_eq!(edit_path(r"%USERPROFILE%\bin;C:\x;", dir, true).as_deref(), Some(r"%USERPROFILE%\bin;C:\x;C:\LOADO\binaries\cli"));
        assert_eq!(edit_path(r"C:\x;c:\loado\BINARIES\cli\", dir, true), None, "already there");
        assert_eq!(edit_path(r"C:\x;c:\loado\BINARIES\cli\;C:\y", dir, false).as_deref(), Some(r"C:\x;C:\y"));
        assert_eq!(edit_path(r"C:\x", dir, false), None);
    }
}
