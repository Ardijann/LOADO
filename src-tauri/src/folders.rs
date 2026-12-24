//! Folders AIs may save into.
//!
//! By default an AI's downloads land in the user's download folder. An AI
//! that works in a project may name another folder; LOADO then asks the user
//! once per folder. The answer "yes" is remembered in the settings (and can
//! be taken back there), "no" until LOADO is closed.

use std::collections::HashMap;
use std::path::{Component, Path, PathBuf, Prefix};
use std::sync::Mutex;
use std::time::Duration;

use tauri::{AppHandle, Manager};
use tokio::sync::watch;

use crate::downloads;
use crate::error::AppError;
use crate::settings::SettingsStore;

/// How long a request waits for the user's answer. The question stays open
/// afterwards; the AI is told to try again.
const ANSWER_WAIT: Duration = Duration::from_secs(40);

/// Answers by folder; `None` while the question is on screen.
#[derive(Default)]
pub struct FolderQuestions(Mutex<HashMap<PathBuf, watch::Receiver<Option<bool>>>>);

/// Checks a folder an AI asked for, and asks the user if it is new.
pub async fn allow(app: &AppHandle, requested: &str, client: &str) -> Result<PathBuf, AppError> {
    let folder = resolve(requested)?;
    let mut allowed: Vec<PathBuf> = app.state::<SettingsStore>().get().ai_folders.iter().map(PathBuf::from).collect();
    allowed.push(downloads::target_dir(app)?);
    if allowed.iter().any(|a| is_inside(&folder, a)) {
        return Ok(folder);
    }

    let mut answer = {
        let questions = app.state::<FolderQuestions>();
        let mut open = questions.0.lock().unwrap();
        // "No" for a folder also covers what is inside it.
        let known = open.iter().find(|(f, a)| **f == folder || (*a.borrow() == Some(false) && is_inside(&folder, f))).map(|(_, a)| a.clone());
        known.unwrap_or_else(|| {
            let (tx, rx) = watch::channel(None);
            open.insert(folder.clone(), rx.clone());
            let (app, folder, client) = (app.clone(), folder.clone(), client.to_string());
            std::thread::spawn(move || {
                let yes = ask(&folder, &client);
                if yes {
                    let saved = app.state::<SettingsStore>().update(|s| s.ai_folders.push(folder.to_string_lossy().into_owned()));
                    if let Err(e) = saved {
                        eprintln!("[loado] saving the allowed folder failed: {e}");
                    }
                    app.state::<FolderQuestions>().0.lock().unwrap().remove(&folder);
                }
                let _ = tx.send(Some(yes));
            });
            rx
        })
    };
    let given = tokio::time::timeout(ANSWER_WAIT, answer.wait_for(Option::is_some)).await;
    match given {
        Ok(Ok(yes)) if *yes == Some(true) => Ok(folder),
        Ok(_) => Err(AppError::FolderDenied(folder.display().to_string())),
        Err(_) => Err(AppError::FolderPending(folder.display().to_string())),
    }
}

/// The real path of a folder that may not exist yet. Only folders on local
/// drives, and none that belong to Windows or to installed programs.
fn resolve(requested: &str) -> Result<PathBuf, AppError> {
    let invalid = |why: &str| AppError::FolderInvalid(format!("{requested} ({why})"));
    let path = Path::new(requested.trim());
    if !path.is_absolute() {
        return Err(invalid("bitte den vollständigen Pfad angeben"));
    }
    let on_drive = |p: &Path| matches!(p.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)));
    if cfg!(windows) && !on_drive(path) {
        return Err(invalid("nur Ordner auf diesem Computer"));
    }
    if path.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err(invalid("„..“ ist nicht erlaubt"));
    }
    // Links are followed for the part that exists; the rest will be created.
    let existing = path.ancestors().find(|p| p.exists()).ok_or_else(|| invalid("das Laufwerk gibt es nicht"))?;
    if !existing.is_dir() {
        return Err(invalid("das ist kein Ordner"));
    }
    let rest = path.strip_prefix(existing).unwrap_or(Path::new(""));
    if rest.components().any(|c| c.as_os_str().to_string_lossy().contains([':', '*', '?', '"', '<', '>', '|'])) {
        return Err(invalid("ungültiger Name"));
    }
    let real = existing.canonicalize()?;
    if cfg!(windows) && !on_drive(&real) {
        return Err(invalid("nur Ordner auf diesem Computer"));
    }
    let text = real.to_string_lossy();
    let real = PathBuf::from(text.strip_prefix(r"\\?\").unwrap_or(&text));
    let folder = if rest.as_os_str().is_empty() { real } else { real.join(rest) };
    if folder.parent().is_none() {
        return Err(invalid("nicht direkt auf das Laufwerk"));
    }
    let system = ["SystemRoot", "ProgramFiles", "ProgramFiles(x86)", "ProgramData"].iter().filter_map(|v| std::env::var_os(v).map(PathBuf::from));
    let start_menu = std::env::var_os("APPDATA").map(|a| Path::new(&a).join("Microsoft"));
    if system.chain(start_menu).any(|s| is_inside(&folder, &s)) {
        return Err(invalid("Systemordner"));
    }
    Ok(folder)
}

/// Compares whole folder names, ignoring case like Windows does.
fn is_inside(path: &Path, parent: &Path) -> bool {
    let parts = |p: &Path| p.components().filter(|c| !matches!(c, Component::RootDir)).map(|c| c.as_os_str().to_string_lossy().to_lowercase()).collect::<Vec<_>>();
    let (path, parent) = (parts(path), parts(parent));
    !parent.is_empty() && path.starts_with(&parent)
}

/// Asks in a small Windows dialog that comes to the front even while LOADO
/// runs in the background. Blocks until it is answered.
fn ask(folder: &Path, client: &str) -> bool {
    if cfg!(debug_assertions)
        && let Ok(answer) = std::env::var("LOADO_TEST_ALLOW_FOLDER")
    {
        return answer == "yes";
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{IDYES, MB_ICONQUESTION, MB_SETFOREGROUND, MB_TOPMOST, MB_YESNO, MessageBoxW};
        let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
        let text = wide(&format!(
            "{client} möchte Downloads in diesem Ordner speichern:\n\n{}\n\nErlauben? Das gilt dann auch für spätere Downloads. In den Einstellungen kannst du es zurücknehmen.",
            folder.display()
        ));
        let title = wide("LOADO");
        // SAFETY: both strings are null-terminated and outlive the call.
        unsafe { MessageBoxW(std::ptr::null_mut(), text.as_ptr(), title.as_ptr(), MB_YESNO | MB_ICONQUESTION | MB_TOPMOST | MB_SETFOREGROUND) == IDYES }
    }
    #[cfg(not(windows))]
    {
        let _ = (folder, client);
        false
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn compares_folders_by_whole_names() {
        assert!(is_inside(Path::new(r"C:\Projekt\videos"), Path::new(r"c:\projekt")));
        assert!(is_inside(Path::new(r"C:\Projekt"), Path::new(r"C:\Projekt\")));
        assert!(!is_inside(Path::new(r"C:\Projekt2"), Path::new(r"C:\Projekt")));
        assert!(!is_inside(Path::new(r"C:\"), Path::new(r"C:\Projekt")));
        assert!(!is_inside(Path::new(r"C:\Projekt"), Path::new("")));
    }

    #[test]
    fn accepts_new_folders_and_refuses_risky_ones() {
        let base = std::env::temp_dir().join(format!("loado-folders-{}", std::process::id()));
        std::fs::create_dir_all(&base).unwrap();
        let new = resolve(&base.join("neu").join("tief").to_string_lossy()).unwrap();
        assert!(new.ends_with(r"neu\tief") && !new.to_string_lossy().starts_with(r"\\?\"), "{new:?}");
        std::fs::write(base.join("datei"), b"x").unwrap();
        let windir = std::env::var("SystemRoot").unwrap();
        for bad in [
            "videos",
            r"\\server\share\x",
            r"C:\",
            &format!(r"{windir}\System32"),
            &format!(r"{}\Microsoft\Windows\Start Menu\Programs\Startup", std::env::var("APPDATA").unwrap()),
            &base.join("..").join("x").to_string_lossy(),
            &base.join("datei").to_string_lossy(),
            &format!(r"{}\a:b", base.display()),
        ] {
            assert!(matches!(resolve(bad), Err(AppError::FolderInvalid(_))), "{bad}");
        }
        std::fs::remove_dir_all(&base).unwrap();
    }
}
