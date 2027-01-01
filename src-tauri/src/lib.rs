mod answers;
mod background;
mod bridge;
mod cli;
mod captions;
mod clients;
mod clip;
mod commands;
mod downloads;
mod error;
mod folders;
mod infocache;
mod ipc;
mod mcp;
mod media;
mod new_version;
mod paths;
mod platform;
mod preset;
mod preview;
mod process;
mod progress;
mod search;
mod settings;
mod store;
mod terminal;
mod tools;
mod updater;
mod ytdlp;

use std::sync::atomic::Ordering;

use tauri::{AppHandle, Emitter, Manager, RunEvent, WindowEvent};
use tauri_plugin_notification::NotificationExt;

use crate::downloads::Downloads;
use crate::settings::SettingsStore;

/// Development builds only: `LOADO_TEST_INSTANCE=<name>` runs an isolated
/// test instance next to an installed LOADO — its own folders, its own name
/// for the AI connection and no single-instance lock. Ignored in release
/// builds.
pub(crate) fn test_instance() -> Option<String> {
    if !cfg!(debug_assertions) {
        return None;
    }
    std::env::var("LOADO_TEST_INSTANCE")
        .ok()
        .map(|v| v.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>())
        .filter(|v| !v.is_empty())
}

/// `loado.exe --mcp`: MCP server for AI programs (no window).
pub fn run_mcp() {
    mcp::run();
}

/// `loado.exe --cli …`: the terminal command. Returns the exit code.
pub fn run_cli(args: Vec<String>) -> i32 {
    if args.first().is_some_and(|a| a == "mcp") {
        mcp::run();
        return 0;
    }
    cli::run(args)
}

/// `loado.exe --cleanup`: run by the uninstaller.
pub fn cleanup() {
    clients::disconnect_all();
    let _ = terminal::set(false);
    let _ = background::autostart::set(false);
}

/// Whether this start should not open the window: at sign-in, or because an
/// AI needs LOADO.
fn is_quiet_start(args: &[String]) -> bool {
    args.iter().any(|a| a == background::BACKGROUND_ARG) || std::fs::OpenOptions::new().read(true).write(true).open(ipc::quiet_start_pipe()).is_ok()
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let mut builder = tauri::Builder::default();
    if test_instance().is_none() {
        // Must come first: a second start just brings the open window forward.
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            if !is_quiet_start(&args) {
                background::show_main(app);
            }
        }));
    }
    builder
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .setup(|app| {
            let handle = app.handle();
            app.manage(SettingsStore::load(paths::config_dir(handle)?.join("settings.json")));

            let tools = tools::Tools::resolve(handle)?;
            if let Err(e) = tools.ensure() {
                eprintln!("[loado] {e}");
            }
            app.manage(tools.clone());
            app.manage(infocache::InfoCache::default());
            app.manage(folders::FolderQuestions::default());
            app.manage(background::Finished::default());
            app.manage(new_version::NewVersion::default());
            app.manage(Downloads::load(paths::data_dir(handle)?.join("downloads.json")));
            preview::prepare(handle)?;
            app.manage(preview::Previews::default());

            // Leftovers of downloads that won't be continued.
            let downloads = app.state::<Downloads>();
            if let Ok(work) = downloads::work_root(handle) {
                downloads.clean_work_root(&work);
            }
            background::create_tray(handle)?;
            if !is_quiet_start(&std::env::args().collect::<Vec<_>>()) {
                background::show_main(handle);
            }
            tauri::async_runtime::spawn(updater::background_loop(tools));
            tauri::async_runtime::spawn(new_version::background_loop(handle.clone()));
            tauri::async_runtime::spawn(background::quit_when_unused(handle.clone()));
            #[cfg(windows)]
            tauri::async_runtime::spawn(ipc::server::serve(handle.clone()));
            // Continues what was running when LOADO was closed.
            let app = handle.clone();
            tauri::async_runtime::spawn(async move { app.state::<Downloads>().schedule(&app) });
            let app = handle.clone();
            std::thread::spawn(move || restore_integrations(&app));
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                let app = window.app_handle();
                if app.state::<SettingsStore>().get().keep_running {
                    api.prevent_close();
                    let _ = window.hide();
                    // The UI stops a playing preview.
                    let _ = window.emit("app:hidden", ());
                    explain_background(app);
                    return;
                }
                // Closing with running downloads asks first (the UI shows a
                // dialog and calls `quit_app` if the user wants to quit).
                let active = app.state::<Downloads>().active_count();
                if active > 0 {
                    api.prevent_close();
                    let _ = window.emit("app:confirm-close", active);
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::analyze_url,
            commands::find_links,
            commands::search,
            commands::captions,
            commands::open_preview,
            commands::close_preview,
            commands::save_pictures,
            commands::show_pictures,
            commands::clipboard_link,
            commands::start_download,
            commands::start_downloads,
            commands::retry_download,
            commands::cancel_download,
            commands::remove_download,
            commands::clear_history,
            commands::list_downloads,
            commands::open_download,
            commands::reveal_download,
            commands::get_settings,
            commands::update_settings,
            commands::pick_download_dir,
            commands::reset_download_dir,
            commands::open_download_dir,
            commands::remove_ai_folder,
            commands::app_info,
            commands::ai_clients,
            commands::connect_client,
            commands::disconnect_client,
            commands::copy_ai_text,
            commands::update_ytdlp,
            commands::new_version,
            commands::check_new_version,
            commands::install_new_version,
            commands::quit_app,
        ])
        .build(tauri::generate_context!())
        .expect("error while running LOADO")
        .run(|app, event| {
            // The window is gone but LOADO is meant to stay.
            if let RunEvent::ExitRequested { code: None, api, .. } = event
                && (app.state::<SettingsStore>().get().keep_running || background::REPLACING_WINDOW.load(Ordering::SeqCst))
            {
                api.prevent_exit();
            }
        });
}

/// Says once where LOADO went when its window was closed.
fn explain_background(app: &AppHandle) {
    let store = app.state::<SettingsStore>();
    if store.get().background_explained {
        return;
    }
    let _ = store.update(|s| s.background_explained = true);
    let _ = app
        .notification()
        .builder()
        .title("LOADO läuft im Hintergrund weiter")
        .body("Du findest es unten rechts neben der Uhr. In den Einstellungen kannst du das ausschalten.")
        .show();
}

/// After an update: the installer may have run the old version's uninstaller,
/// which takes LOADO out of the AI programs, the PATH and the autostart.
fn restore_integrations(app: &AppHandle) {
    if test_instance().is_some() {
        return;
    }
    let store = app.state::<SettingsStore>();
    let settings = store.get();
    if settings.terminal_command
        && let Err(e) = terminal::set(true)
    {
        eprintln!("[loado] terminal command: {e}");
    }
    if settings.autostart
        && let Err(e) = background::autostart::set(true)
    {
        eprintln!("[loado] autostart: {e}");
    }
    let version = app.package_info().version.to_string();
    if settings.last_version.as_deref() != Some(&version) {
        for client in clients::status().iter().filter(|c| c.installed && !c.connected && settings.connected_clients.iter().any(|id| id == c.id.id())) {
            if let Err(e) = clients::connect(client.id) {
                eprintln!("[loado] {}: {e}", client.label);
            }
        }
        let _ = store.update(|s| s.last_version = Some(version));
        remember_clients(&store);
    }
}

/// Notes which AI programs are connected, for `restore_integrations`.
pub(crate) fn remember_clients(store: &SettingsStore) {
    let connected: Vec<String> = clients::status().iter().filter(|c| c.connected).map(|c| c.id.id().to_string()).collect();
    if store.get().connected_clients != connected {
        let _ = store.update(|s| s.connected_clients = connected);
    }
}
