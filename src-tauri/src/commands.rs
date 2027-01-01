//! Commands the UI can call. This is the complete surface between the
//! frontend and the system: the UI has no direct file or process access, and
//! it never passes file paths — folders and file names are always chosen in
//! a native dialog opened from here.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State};
use tauri_plugin_clipboard_manager::ClipboardExt;
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;

use crate::background;
use crate::captions::{self, Captions};
use crate::clients::{self, Client, ClientStatus};
use crate::downloads::{self, DownloadItem, DownloadRequest, Downloads, Origin};
use crate::error::AppError;
use crate::infocache::InfoCache;
use crate::media::Media;
use crate::new_version::{self, NewVersion};
use crate::platform::{self, MediaLink};
use crate::preset::Preset;
use crate::preview::{self, Choice, PictureKind, Preview, Previews, Saved};
use crate::search::{self, Hit};
use crate::settings::{FileName, Settings, SettingsStore, Theme};
use crate::terminal;
use crate::tools::Tools;
use crate::updater;

/// What a link leads to, for the preview.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Analysis {
    #[serde(flatten)]
    media: Media,
    /// The playlist a video link belongs to.
    playlist_url: Option<String>,
    /// The video was downloaded before and the file still exists.
    downloaded_id: Option<String>,
}

/// Validates the link and fetches its metadata for the preview.
#[tauri::command]
pub async fn analyze_url(tools: State<'_, Tools>, cache: State<'_, InfoCache>, downloads: State<'_, Downloads>, input: String) -> Result<Analysis, AppError> {
    let link = platform::parse_link(&input)?;
    let media = Media::from_ytdlp(&*cache.get(&tools, &link).await?, &link)?;
    Ok(Analysis { media, playlist_url: platform::playlist_of(&link), downloaded_id: downloads.find_finished(&link) })
}

/// Every link in a pasted text.
#[tauri::command]
pub fn find_links(text: String) -> Vec<MediaLink> {
    platform::find_all_links(&text)
}

#[tauri::command]
pub async fn search(tools: State<'_, Tools>, words: String) -> Result<Vec<Hit>, AppError> {
    search::youtube(&tools, &words, 24).await
}

/// `None` if the video has no subtitles.
#[tauri::command]
pub async fn captions(tools: State<'_, Tools>, cache: State<'_, InfoCache>, url: String) -> Result<Option<Captions>, AppError> {
    captions::read(&tools, &cache, &url).await
}

// ------------------------------------------------------------------- player

/// Loads a video for the player. `ticket` grows with every call and decides
/// which video is open; `None` if this one was closed in the meantime.
#[tauri::command]
pub async fn open_preview(app: AppHandle, ticket: u64, url: String) -> Result<Option<Preview>, AppError> {
    preview::open(&app, ticket, &url).await
}

#[tauri::command]
pub fn close_preview(previews: State<'_, Previews>, ticket: u64) {
    previews.close(ticket);
}

#[tauri::command]
pub async fn save_pictures(app: AppHandle, choice: Choice, kind: PictureKind) -> Result<Saved, AppError> {
    preview::save(&app, &choice, kind).await
}

/// Opens the folder with the pictures saved last.
#[tauri::command]
pub fn show_pictures(app: AppHandle, previews: State<'_, Previews>) -> Result<(), AppError> {
    let folder = previews.pictures()?.to_string_lossy().into_owned();
    app.opener().open_path(folder, None::<String>).map_err(|e| AppError::Internal(e.to_string()))
}

/// Returns a supported link from the clipboard, if there is one.
#[tauri::command]
pub fn clipboard_link(app: AppHandle) -> Option<MediaLink> {
    let text = app.clipboard().read_text().ok()?;
    // Ignore huge clipboard contents; a link is short.
    if text.len() > 4096 {
        return None;
    }
    platform::find_link(&text)
}

// ---------------------------------------------------------------- downloads

/// Queues a download. With `save_as`, a save dialog lets the user pick
/// folder and name first; `None` means the dialog was cancelled.
#[tauri::command]
pub async fn start_download(app: AppHandle, request: DownloadRequest, save_as: bool) -> Result<Option<DownloadItem>, AppError> {
    let custom_target = if save_as {
        let suggested = format!("{}.{}", downloads::sanitize_file_name(request.title.as_deref().unwrap_or("Video")), likely_extension(request.preset));
        let start_dir = downloads::target_dir(&app)?;
        let Some(path) = save_dialog(&app, start_dir, suggested).await else {
            return Ok(None);
        };
        Some(downloads::custom_target_from(&path).ok_or(AppError::InvalidUrl)?)
    } else {
        None
    };
    let downloads = app.state::<Downloads>();
    downloads.start(&app, request, Origin { custom_target, ..Origin::default() }).map(Some)
}

/// Queues several downloads at once. Those of a playlist go into a folder of
/// that name inside the download folder.
#[tauri::command]
pub async fn start_downloads(app: AppHandle, requests: Vec<DownloadRequest>, playlist: Option<String>) -> Result<Vec<DownloadItem>, AppError> {
    let folder = match playlist {
        Some(name) => Some(downloads::target_dir(&app)?.join(downloads::sanitize_file_name(&name))),
        None => None,
    };
    app.state::<Downloads>().start_all(&app, requests, Origin { folder, ..Origin::default() })
}

fn likely_extension(preset: Preset) -> &'static str {
    match preset {
        Preset::Mp3 => "mp3",
        Preset::M4a => "m4a",
        _ => "mp4",
    }
}

async fn save_dialog(app: &AppHandle, dir: PathBuf, file_name: String) -> Option<PathBuf> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let mut dialog = app.dialog().file().set_title("Speichern unter").set_directory(dir).set_file_name(file_name);
    if let Some(window) = app.get_webview_window("main") {
        dialog = dialog.set_parent(&window);
    }
    dialog.save_file(move |p| {
        let _ = tx.send(p.and_then(|p| p.into_path().ok()));
    });
    rx.await.ok().flatten()
}

#[tauri::command]
pub fn retry_download(app: AppHandle, downloads: State<'_, Downloads>, id: String) -> Result<(), AppError> {
    downloads.retry(&app, &id)
}

#[tauri::command]
pub fn cancel_download(app: AppHandle, downloads: State<'_, Downloads>, id: String) {
    downloads.cancel(&app, &id);
}

#[tauri::command]
pub fn remove_download(downloads: State<'_, Downloads>, id: String) {
    downloads.remove(&id);
}

#[tauri::command]
pub fn clear_history(downloads: State<'_, Downloads>) {
    downloads.clear_history();
}

#[tauri::command]
pub fn list_downloads(downloads: State<'_, Downloads>) -> Vec<DownloadItem> {
    downloads.list()
}

/// Opens a finished download with the default app.
#[tauri::command]
pub fn open_download(app: AppHandle, downloads: State<'_, Downloads>, id: String) -> Result<(), AppError> {
    let path = downloads.finished_file(&id)?;
    if !path.is_file() {
        return Err(AppError::FileMissing);
    }
    app.opener()
        .open_path(path.to_string_lossy(), None::<&str>)
        .map_err(|e| AppError::Internal(e.to_string()))
}

/// Shows a finished download selected in Explorer.
#[tauri::command]
pub fn reveal_download(app: AppHandle, downloads: State<'_, Downloads>, id: String) -> Result<(), AppError> {
    let path = downloads.finished_file(&id)?;
    if !path.is_file() {
        return Err(AppError::FileMissing);
    }
    app.opener().reveal_item_in_dir(&path).map_err(|e| AppError::Internal(e.to_string()))
}

// ----------------------------------------------------------------- settings

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsView {
    #[serde(flatten)]
    settings: Settings,
    /// Where downloads actually go right now.
    effective_download_dir: Option<String>,
}

fn settings_view(app: &AppHandle, settings: Settings) -> SettingsView {
    let effective_download_dir = downloads::target_dir(app).ok().map(|p| p.to_string_lossy().into_owned());
    SettingsView { settings, effective_download_dir }
}

#[tauri::command]
pub fn get_settings(app: AppHandle, store: State<'_, SettingsStore>) -> SettingsView {
    settings_view(&app, store.get())
}

/// Settings the UI may change directly. The download folder is only changed
/// through `pick_download_dir` / `reset_download_dir`.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsPatch {
    file_name: Option<FileName>,
    theme: Option<Theme>,
    clipboard_detection: Option<bool>,
    ai_access: Option<bool>,
    keep_running: Option<bool>,
    autostart: Option<bool>,
    notifications: Option<bool>,
    terminal_command: Option<bool>,
}

#[tauri::command]
pub fn update_settings(app: AppHandle, store: State<'_, SettingsStore>, patch: SettingsPatch) -> Result<SettingsView, AppError> {
    // These two reach outside LOADO; only noted if that worked.
    if let Some(on) = patch.autostart {
        background::autostart::set(on)?;
    }
    if let Some(on) = patch.terminal_command {
        terminal::set(on)?;
    }
    let s = store.update(|s| {
        if let Some(v) = patch.autostart {
            s.autostart = v;
        }
        if let Some(v) = patch.terminal_command {
            s.terminal_command = v;
        }
        if let Some(v) = patch.keep_running {
            s.keep_running = v;
        }
        if let Some(v) = patch.notifications {
            s.notifications = v;
        }
        if let Some(v) = patch.file_name {
            s.file_name = v;
        }
        if let Some(v) = patch.theme {
            s.theme = v;
        }
        if let Some(v) = patch.clipboard_detection {
            s.clipboard_detection = v;
        }
        if let Some(v) = patch.ai_access {
            s.ai_access = v;
        }
    })?;
    Ok(settings_view(&app, s))
}

/// Lets the user choose the download folder. `None` if cancelled.
#[tauri::command]
pub async fn pick_download_dir(app: AppHandle) -> Result<Option<SettingsView>, AppError> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let mut dialog = app.dialog().file().set_title("Speicherort wählen");
    if let Ok(dir) = downloads::target_dir(&app) {
        dialog = dialog.set_directory(dir);
    }
    if let Some(window) = app.get_webview_window("main") {
        dialog = dialog.set_parent(&window);
    }
    dialog.pick_folder(move |p| {
        let _ = tx.send(p.and_then(|p| p.into_path().ok()));
    });
    let Some(dir) = rx.await.ok().flatten() else {
        return Ok(None);
    };
    let store = app.state::<SettingsStore>();
    let s = store.update(|s| s.download_dir = Some(dir.to_string_lossy().into_owned()))?;
    Ok(Some(settings_view(&app, s)))
}

#[tauri::command]
pub fn reset_download_dir(app: AppHandle, store: State<'_, SettingsStore>) -> Result<SettingsView, AppError> {
    let s = store.update(|s| s.download_dir = None)?;
    Ok(settings_view(&app, s))
}

#[tauri::command]
pub fn open_download_dir(app: AppHandle) -> Result<(), AppError> {
    let dir = downloads::target_dir(&app)?;
    std::fs::create_dir_all(&dir)?;
    app.opener()
        .open_path(dir.to_string_lossy(), None::<&str>)
        .map_err(|e| AppError::Internal(e.to_string()))
}

// ---------------------------------------------------------------- AI access

/// Takes back that AIs may save into a folder.
#[tauri::command]
pub fn remove_ai_folder(app: AppHandle, store: State<'_, SettingsStore>, folder: String) -> Result<SettingsView, AppError> {
    let s = store.update(|s| s.ai_folders.retain(|f| *f != folder))?;
    Ok(settings_view(&app, s))
}

/// The AI programs LOADO knows, and whether they know LOADO.
#[tauri::command]
pub fn ai_clients() -> Vec<ClientStatus> {
    clients::status()
}

/// Registers LOADO as an MCP server (the user clicked "Verbinden").
#[tauri::command]
pub fn connect_client(store: State<'_, SettingsStore>, client: Client) -> Result<Vec<ClientStatus>, AppError> {
    clients::connect(client)?;
    crate::remember_clients(&store);
    Ok(clients::status())
}

#[tauri::command]
pub fn disconnect_client(store: State<'_, SettingsStore>, client: Client) -> Result<Vec<ClientStatus>, AppError> {
    clients::disconnect(client)?;
    crate::remember_clients(&store);
    Ok(clients::status())
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AiText {
    /// The MCP entry, for programs that aren't in the list.
    Config,
    /// A note for an AI's instructions (AGENTS.md, CLAUDE.md, …).
    Instructions,
}

/// Copies something for connecting other AIs to the clipboard.
#[tauri::command]
pub fn copy_ai_text(app: AppHandle, text: AiText) -> Result<(), AppError> {
    let text = match text {
        AiText::Config => clients::config_snippet(&std::env::current_exe()?),
        AiText::Instructions => clients::INSTRUCTIONS.to_string(),
    };
    app.clipboard().write_text(text).map_err(|e| AppError::Internal(e.to_string()))
}

// ---------------------------------------------------------------- app info

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub version: String,
    pub yt_dlp: Option<String>,
    pub tools_ok: bool,
}

#[tauri::command]
pub async fn app_info(app: AppHandle, tools: State<'_, Tools>) -> Result<AppInfo, AppError> {
    let tools_ok = tools.ensure().is_ok();
    let yt_dlp = tools.yt_dlp_version().map(|v| v.to_string());
    Ok(AppInfo { version: app.package_info().version.to_string(), yt_dlp, tools_ok })
}

/// Checks for a newer yt-dlp and installs it. Returns the version in use.
#[tauri::command]
pub async fn update_ytdlp(tools: State<'_, Tools>) -> Result<updater::UpdateResult, AppError> {
    updater::update_now(&tools).await
}

/// A newer LOADO that was found already.
#[tauri::command]
pub fn new_version(state: State<'_, NewVersion>) -> Option<String> {
    state.found()
}

/// Looks for a newer LOADO right now.
#[tauri::command]
pub async fn check_new_version(app: AppHandle) -> Result<Option<String>, AppError> {
    new_version::check(&app).await
}

/// Installs it. LOADO ends and comes back as the new version.
#[tauri::command]
pub async fn install_new_version(app: AppHandle) -> Result<(), AppError> {
    new_version::install(&app).await
}

/// Quits even though downloads are running (after the user confirmed). They
/// continue on the next start.
#[tauri::command]
pub fn quit_app(app: AppHandle) {
    background::quit(&app);
}
