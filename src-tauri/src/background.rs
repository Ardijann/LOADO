//! LOADO in the background: the icon next to the clock, starting without a
//! window, starting with Windows, and the message when downloads are done.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, WebviewWindow, WebviewWindowBuilder};
use tauri_plugin_notification::NotificationExt;

use crate::downloads::{DownloadItem, Downloads, Source, Status};
use crate::settings::SettingsStore;

/// Starts LOADO without opening its window.
pub const BACKGROUND_ARG: &str = "--background";

/// Opens the main window, or brings it to the front. Creating a window blocks
/// until the event loop answers, so this never runs on the caller's thread.
pub fn show_main(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        static CREATING: Mutex<()> = Mutex::new(());
        let _guard = CREATING.lock().unwrap();
        let window = match app.get_webview_window("main") {
            Some(w) => w,
            None => {
                let Some(config) = app.config().app.windows.first() else { return };
                match WebviewWindowBuilder::from_config(&app, config).and_then(|b| b.build()) {
                    Ok(w) => {
                        recover_from_crashes(&w);
                        w
                    }
                    Err(e) => return eprintln!("[loado] window: {e}"),
                }
            }
        };
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    });
}

/// Reloads the page if its process crashes; otherwise the window would stay
/// empty. Downloads don't notice, they belong to LOADO's own process.
fn recover_from_crashes(window: &WebviewWindow) {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED, COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED,
    };
    let this = window.clone();
    let result = window.with_webview(move |webview| {
        let last: Mutex<Option<Instant>> = Mutex::new(None);
        let handler = webview2_com::ProcessFailedEventHandler::create(Box::new(move |view, args| {
            let mut kind = Default::default();
            if let Some(args) = args {
                unsafe { args.ProcessFailedKind(&mut kind)? };
            }
            eprintln!("[loado] web view process failed: {kind:?}");
            // Also right after the page crashed: nothing is left to reload.
            if kind == COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED {
                replace_window(this.clone());
                return Ok(());
            }
            // Crashing again right away: reloading wouldn't help.
            if last.lock().unwrap().replace(Instant::now()).is_some_and(|t| t.elapsed() < Duration::from_secs(3)) {
                return Ok(());
            }
            if kind == COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED
                && let Some(view) = view
            {
                unsafe { view.Reload()? };
            }
            Ok(())
        }));
        let mut token = Default::default();
        let added = unsafe { webview.controller().CoreWebView2().and_then(|w| w.add_ProcessFailed(&handler, &mut token)) };
        if let Err(e) = added {
            eprintln!("[loado] web view: {e}");
        }
    });
    if let Err(e) = result {
        eprintln!("[loado] web view: {e}");
    }
}

/// True while the window is being replaced, so LOADO must not quit because
/// its last window is gone.
pub static REPLACING_WINDOW: AtomicBool = AtomicBool::new(false);

/// The whole web view is gone: only a new window helps.
fn replace_window(window: WebviewWindow) {
    REPLACING_WINDOW.store(true, Ordering::SeqCst);
    std::thread::spawn(move || {
        let app = window.app_handle().clone();
        let visible = window.is_visible().unwrap_or(false);
        let _ = window.destroy();
        drop(window);
        for _ in 0..50 {
            if app.get_webview_window("main").is_none() {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        if visible || !app.state::<SettingsStore>().get().keep_running {
            show_main(&app);
        }
        std::thread::sleep(Duration::from_secs(1));
        REPLACING_WINDOW.store(false, Ordering::SeqCst);
    });
}

pub fn create_tray(app: &AppHandle) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "LOADO öffnen", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Beenden", true, None::<&str>)?;
    let mut tray = TrayIconBuilder::with_id("main")
        .tooltip("LOADO")
        .menu(&Menu::with_items(app, &[&open, &quit])?)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "open" => show_main(app),
            "quit" => quit_or_ask(app),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                show_main(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(())
}

/// Quits right away, or lets the window ask first if downloads are running.
fn quit_or_ask(app: &AppHandle) {
    let active = app.state::<Downloads>().active_count();
    if active == 0 || app.get_webview_window("main").is_none() {
        // Without a window an AI's downloads may run; they continue later.
        return quit(app);
    }
    show_main(app);
    let _ = app.emit("app:confirm-close", active);
}

/// If LOADO isn't meant to stay in the background but an AI started it there,
/// it ends itself a while after the last download.
pub async fn quit_when_unused(app: AppHandle) {
    const IDLE_MINUTES: u32 = 10;
    let mut idle = 0;
    loop {
        tokio::time::sleep(std::time::Duration::from_secs(60)).await;
        let in_use = app.state::<SettingsStore>().get().keep_running || app.get_webview_window("main").is_some() || app.state::<Downloads>().active_count() > 0;
        idle = if in_use { 0 } else { idle + 1 };
        if idle >= IDLE_MINUTES {
            return quit(&app);
        }
    }
}

pub fn quit(app: &AppHandle) {
    app.state::<Downloads>().shut_down();
    app.exit(0);
}

/// The user's downloads that finished since the last message.
#[derive(Default)]
pub struct Finished(Mutex<Vec<(String, bool)>>);

/// Says once that everything is done — not once per video, not for an AI's
/// downloads (the AI tells the user), and not while LOADO is in front.
pub fn download_finished(app: &AppHandle, item: &DownloadItem) {
    if item.source != Source::App || item.status == Status::Canceled {
        return;
    }
    let finished = app.state::<Finished>();
    let mut list = finished.0.lock().unwrap();
    list.push((item.title.clone(), item.status == Status::Done));
    if app.state::<Downloads>().list().iter().any(|i| i.source == Source::App && i.status.is_active()) {
        return;
    }
    let batch = std::mem::take(&mut *list);
    drop(list);
    let in_front = app.get_webview_window("main").is_some_and(|w| w.is_focused().unwrap_or(false));
    if in_front || !app.state::<SettingsStore>().get().notifications {
        return;
    }
    let (title, body) = message(&batch);
    if let Err(e) = app.notification().builder().title(title).body(body).show() {
        eprintln!("[loado] notification: {e}");
    }
}

fn message(batch: &[(String, bool)]) -> (String, String) {
    let failed = batch.iter().filter(|(_, ok)| !ok).count();
    match batch {
        [(title, true)] => ("Download fertig".into(), title.clone()),
        [(title, false)] => ("Download fehlgeschlagen".into(), title.clone()),
        _ if failed == 0 => ("Alle Downloads fertig".into(), format!("{} Dateien gespeichert.", batch.len())),
        _ => ("Downloads beendet".into(), format!("{} fertig, {failed} fehlgeschlagen.", batch.len() - failed)),
    }
}

/// Starting with Windows: a value in the user's "Run" registry key.
#[cfg(windows)]
pub mod autostart {
    use winreg::RegKey;
    use winreg::enums::{HKEY_CURRENT_USER, KEY_SET_VALUE};

    const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    const NAME: &str = if cfg!(debug_assertions) { "LOADO (Test)" } else { "LOADO" };

    pub fn set(on: bool) -> std::io::Result<()> {
        let (key, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey_with_flags(RUN_KEY, KEY_SET_VALUE)?;
        if on {
            let exe = std::env::current_exe()?;
            key.set_value(NAME, &format!("\"{}\" {}", exe.display(), super::BACKGROUND_ARG))
        } else {
            match key.delete_value(NAME) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            }
        }
    }
}

#[cfg(not(windows))]
pub mod autostart {
    pub fn set(_on: bool) -> std::io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_message_for_a_batch() {
        let of = |list: &[(&str, bool)]| message(&list.iter().map(|(t, ok)| (t.to_string(), *ok)).collect::<Vec<_>>());
        assert_eq!(of(&[("Zoo", true)]), ("Download fertig".into(), "Zoo".into()));
        assert_eq!(of(&[("Zoo", false)]).0, "Download fehlgeschlagen");
        assert_eq!(of(&[("a", true), ("b", true)]).1, "2 Dateien gespeichert.");
        assert_eq!(of(&[("a", true), ("b", false), ("c", true)]).1, "2 fertig, 1 fehlgeschlagen.");
    }
}
