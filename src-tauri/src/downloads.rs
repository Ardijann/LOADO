//! Download manager: a queue that runs up to `MAX_PARALLEL` yt-dlp processes,
//! tracks their progress and reports every change to the UI as a
//! `download:update` event. Finished downloads form the history, which is
//! kept in downloads.json.
//!
//! Each download works in its own temporary folder; only the finished file is
//! moved to the target folder (under a free name), so the user's folder never
//! sees partial files. Downloads cut off by closing LOADO (or by a crash)
//! continue by themselves on the next start, from where they stopped if the
//! platform allows it.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::sync::oneshot;

use crate::background;
use crate::clip::{self, Section};
use crate::error::{AppError, ErrorInfo, ExtractError};
use crate::infocache::{self, InfoCache};
use crate::media::MediaInfo;
use crate::paths;
use crate::platform::{self, MediaLink, Platform};
use crate::preset::Preset;
use crate::process::ProcessTree;
use crate::progress::{self, Stage, Tracker};
use crate::settings::SettingsStore;
use crate::store;
use crate::tools::Tools;
use crate::updater;
use crate::ytdlp;

pub const UPDATE_EVENT: &str = "download:update";
pub const MAX_PARALLEL: usize = 3;
const EMIT_INTERVAL: Duration = Duration::from_millis(250);
const LOG_LINES: usize = 80;
/// A download that was interrupted this often is no longer restarted by
/// itself, in case it is what makes LOADO stop.
const MAX_RESUMES: u32 = 3;
/// Failed downloads stay in the list this long.
const KEEP_FAILED_MS: u64 = 14 * 24 * 60 * 60 * 1000;

/// What to download. Everything but link and format is optional; missing
/// details are filled in once the platform was asked.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadRequest {
    pub url: String,
    pub preset: Preset,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub uploader: Option<String>,
    #[serde(default)]
    pub thumbnail: Option<String>,
    /// Only this part of the video ("Ausschnitt").
    #[serde(default)]
    pub section: Option<Section>,
    /// Position of the video in its post (see `PlaylistEntry::item`).
    #[serde(default)]
    pub playlist_item: Option<u32>,
}

/// Where a download goes and who asked for it.
#[derive(Debug, Clone, Default)]
pub struct Origin {
    pub source: Source,
    /// Name of the AI program, e.g. "Claude".
    pub client: Option<String>,
    /// Folder other than the download folder.
    pub folder: Option<PathBuf>,
    /// Folder and name chosen for this one download.
    pub custom_target: Option<CustomTarget>,
}

/// Who started a download: the user in the app, or an AI.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Source {
    #[default]
    App,
    Ai,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Status {
    Queued,
    Preparing,
    Downloading,
    Processing,
    Done,
    Failed,
    Canceled,
}

impl Status {
    /// A yt-dlp process is running for it.
    pub fn is_running(self) -> bool {
        matches!(self, Status::Preparing | Status::Downloading | Status::Processing)
    }

    /// Not finished yet (running or waiting in the queue).
    pub fn is_active(self) -> bool {
        self == Status::Queued || self.is_running()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadItem {
    pub id: String,
    pub url: String,
    pub platform: Platform,
    pub title: String,
    pub uploader: Option<String>,
    pub thumbnail: Option<String>,
    pub preset: Preset,
    pub status: Status,
    /// Overall progress 0..1 while downloading.
    #[serde(default, skip_deserializing)]
    pub progress: Option<f64>,
    #[serde(default, skip_deserializing)]
    pub downloaded_bytes: Option<u64>,
    #[serde(default, skip_deserializing)]
    pub total_bytes: Option<u64>,
    /// Bytes per second.
    #[serde(default, skip_deserializing)]
    pub speed: Option<f64>,
    /// Seconds remaining.
    #[serde(default, skip_deserializing)]
    pub eta: Option<u64>,
    /// Running post-processing step (yt-dlp name, e.g. "Merger").
    #[serde(default, skip_deserializing)]
    pub step: Option<String>,
    #[serde(default)]
    pub file_path: Option<String>,
    #[serde(default)]
    pub file_size: Option<u64>,
    /// Set when the finished file is no longer where we saved it.
    #[serde(default, skip_deserializing)]
    pub file_missing: bool,
    #[serde(default)]
    pub error: Option<ErrorInfo>,
    pub created_at: u64,
    #[serde(default)]
    pub finished_at: Option<u64>,
    #[serde(default)]
    pub source: Source,
    /// Folder and name chosen with "Speichern unter", if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_target: Option<CustomTarget>,
    /// Folder other than the download folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    /// Only this part of the video was requested.
    #[serde(default)]
    pub section: Option<Section>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub playlist_item: Option<u32>,
    /// Name of the AI program that started it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client: Option<String>,
    /// How often it was continued after LOADO had been closed.
    #[serde(default)]
    pub resumes: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomTarget {
    pub dir: String,
    pub stem: String,
}

struct Entry {
    item: DownloadItem,
    link: MediaLink,
    cancel: Option<oneshot::Sender<()>>,
}

impl Entry {
    /// The item as the UI sees it (with the file-exists check applied).
    fn snapshot(&self) -> DownloadItem {
        let mut item = self.item.clone();
        item.file_missing = item.status == Status::Done && item.file_path.as_deref().is_some_and(|p| !Path::new(p).is_file());
        item
    }
}

pub struct Downloads {
    entries: Mutex<Vec<Entry>>,
    counter: AtomicU64,
    store_path: PathBuf,
    save_lock: Mutex<()>,
    /// LOADO is quitting: what is still active stays saved as active, so the
    /// next start continues it.
    closing: AtomicBool,
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

impl Downloads {
    /// Loads the saved list. Downloads that were still running or queued when
    /// LOADO was closed are queued again (`schedule` starts them).
    pub fn load(store_path: PathBuf) -> Self {
        let saved: Vec<DownloadItem> = store::read_json(&store_path).unwrap_or_default();
        let now = now_ms();
        let entries = saved
            .into_iter()
            .filter(|item| item.status != Status::Failed || now.saturating_sub(item.finished_at.unwrap_or(item.created_at)) < KEEP_FAILED_MS)
            .filter_map(|mut item| {
                let link = platform::parse_link(&item.url).ok()?;
                if item.status.is_active() {
                    if item.resumes < MAX_RESUMES {
                        item.status = Status::Queued;
                        item.resumes += 1;
                    } else {
                        item.status = Status::Failed;
                        item.error = Some(ErrorInfo::from(&AppError::Interrupted));
                        item.finished_at = Some(now);
                    }
                }
                Some(Entry { item, link, cancel: None })
            })
            .collect();
        let this = Self {
            entries: Mutex::new(entries),
            counter: AtomicU64::new(0),
            store_path,
            save_lock: Mutex::new(()),
            closing: AtomicBool::new(false),
        };
        // `resumes` must be on disk before a download can crash LOADO again.
        if this.active_count() > 0 {
            this.save();
        }
        this
    }

    /// Everything but cancelled downloads: finished ones are the history,
    /// failed ones can be retried, active ones continue on the next start.
    fn save(&self) {
        // Taken before the snapshot, so an older one is never written last.
        let _guard = self.save_lock.lock().unwrap();
        let snapshot: Vec<DownloadItem> = self
            .entries
            .lock()
            .unwrap()
            .iter()
            .filter(|e| e.item.status != Status::Canceled)
            .map(|e| e.item.clone())
            .collect();
        if let Err(e) = store::write_json(&self.store_path, &snapshot) {
            eprintln!("[loado] saving downloads failed: {e}");
        }
    }

    pub fn list(&self) -> Vec<DownloadItem> {
        self.entries.lock().unwrap().iter().map(Entry::snapshot).collect()
    }

    pub fn active_count(&self) -> usize {
        self.entries.lock().unwrap().iter().filter(|e| e.item.status.is_active()).count()
    }

    /// Removes the temporary folders of downloads that no longer exist.
    pub fn clean_work_root(&self, root: &Path) {
        let active: Vec<String> = self.entries.lock().unwrap().iter().filter(|e| e.item.status.is_active()).map(|e| e.item.id.clone()).collect();
        for entry in std::fs::read_dir(root).into_iter().flatten().flatten() {
            if !active.iter().any(|id| entry.file_name() == id.as_str()) {
                let _ = std::fs::remove_dir_all(entry.path());
            }
        }
    }

    pub fn start(&self, app: &AppHandle, req: DownloadRequest, origin: Origin) -> Result<DownloadItem, AppError> {
        self.start_all(app, vec![req], origin).map(|mut items| items.remove(0))
    }

    /// Queues downloads, in this order.
    pub fn start_all(&self, app: &AppHandle, requests: Vec<DownloadRequest>, origin: Origin) -> Result<Vec<DownloadItem>, AppError> {
        let mut new = Vec::new();
        for req in requests {
            let link = platform::parse_link(&req.url)?;
            let id = format!("{}-{}", now_ms(), self.counter.fetch_add(1, Ordering::Relaxed));
            let title = req.title.map(|t| t.trim().to_string()).filter(|t| !t.is_empty());
            let item = DownloadItem {
                id,
                url: link.url.clone(),
                platform: link.platform,
                title: title.unwrap_or_else(|| link.url.clone()),
                uploader: req.uploader,
                thumbnail: req.thumbnail.filter(|t| t.starts_with("https://")),
                preset: req.preset,
                status: Status::Queued,
                progress: None,
                downloaded_bytes: None,
                total_bytes: None,
                speed: None,
                eta: None,
                step: None,
                file_path: None,
                file_size: None,
                file_missing: false,
                error: None,
                created_at: now_ms(),
                finished_at: None,
                source: origin.source,
                custom_target: origin.custom_target.clone(),
                folder: origin.folder.as_ref().map(|f| f.to_string_lossy().into_owned()),
                section: req.section,
                playlist_item: req.playlist_item,
                client: origin.client.clone(),
                resumes: 0,
            };
            new.push((item, link));
        }
        let items: Vec<DownloadItem> = new.iter().map(|(i, _)| i.clone()).collect();
        {
            let mut entries = self.entries.lock().unwrap();
            for (item, link) in new {
                entries.insert(0, Entry { item, link, cancel: None });
            }
        }
        for item in &items {
            let _ = app.emit(UPDATE_EVENT, item);
        }
        self.save();
        self.schedule(app);
        Ok(items.into_iter().map(|i| self.get(&i.id).unwrap_or(i)).collect())
    }

    /// The newest finished download of a video whose file still exists.
    pub fn find_finished(&self, link: &MediaLink) -> Option<String> {
        let key = platform::media_key(link);
        let entries = self.entries.lock().unwrap();
        let mut done = entries.iter().filter(|e| e.item.status == Status::Done && platform::media_key(&e.link) == key).map(Entry::snapshot);
        done.find(|i| !i.file_missing).map(|i| i.id)
    }

    /// A download of the same video with the same options that is running or
    /// whose file still exists.
    pub fn find_same(&self, req: &DownloadRequest, origin: &Origin) -> Option<DownloadItem> {
        let key = platform::media_key(&platform::parse_link(&req.url).ok()?);
        let folder = origin.folder.as_ref().map(|f| f.to_string_lossy().into_owned());
        let same_start = |s: Option<Section>| s.map(|s| (s.start * 10.0).round() as u64);
        self.entries
            .lock()
            .unwrap()
            .iter()
            .filter(|e| e.item.status.is_active() || e.item.status == Status::Done)
            .filter(|e| platform::media_key(&e.link) == key && e.item.preset == req.preset && e.item.playlist_item == req.playlist_item)
            .filter(|e| e.item.folder == folder && e.item.custom_target == origin.custom_target)
            .filter(|e| match (e.item.section, req.section) {
                (None, None) => true,
                // An open end is filled in once the length is known.
                (Some(have), Some(want)) => same_start(Some(have)) == same_start(Some(want)) && (want.end.is_none() || have.end == want.end),
                _ => false,
            })
            .map(Entry::snapshot)
            .find(|i| !i.file_missing)
    }

    pub fn get(&self, id: &str) -> Option<DownloadItem> {
        self.entries.lock().unwrap().iter().find(|e| e.item.id == id).map(Entry::snapshot)
    }

    /// Starts queued downloads (oldest first) while slots are free.
    pub fn schedule(&self, app: &AppHandle) {
        let mut started = Vec::new();
        {
            let mut entries = self.entries.lock().unwrap();
            let mut running = entries.iter().filter(|e| e.item.status.is_running()).count();
            for e in entries.iter_mut().rev() {
                if running >= MAX_PARALLEL {
                    break;
                }
                if e.item.status != Status::Queued {
                    continue;
                }
                let (tx, rx) = oneshot::channel();
                e.cancel = Some(tx);
                e.item.status = Status::Preparing;
                running += 1;
                started.push((e.snapshot(), e.link.clone(), rx));
            }
        }
        for (item, link, rx) in started {
            let _ = app.emit(UPDATE_EVENT, &item);
            tauri::async_runtime::spawn(run(app.clone(), item, link, rx));
        }
    }

    pub fn retry(&self, app: &AppHandle, id: &str) -> Result<(), AppError> {
        let item = {
            let mut entries = self.entries.lock().unwrap();
            let e = entries.iter_mut().find(|e| e.item.id == id).ok_or_else(|| AppError::NotFound(id.into()))?;
            if e.item.status.is_active() {
                return Ok(());
            }
            let it = &mut e.item;
            it.resumes = 0;
            it.status = Status::Queued;
            (it.progress, it.downloaded_bytes, it.total_bytes, it.speed, it.eta) = (None, None, None, None, None);
            (it.step, it.file_path, it.file_size, it.error, it.finished_at) = (None, None, None, None, None);
            e.snapshot()
        };
        let _ = app.emit(UPDATE_EVENT, &item);
        self.save();
        self.schedule(app);
        Ok(())
    }

    pub fn cancel(&self, app: &AppHandle, id: &str) {
        let mut queued_item = None;
        let tx = {
            let mut entries = self.entries.lock().unwrap();
            let Some(e) = entries.iter_mut().find(|e| e.item.id == id) else { return };
            if e.item.status == Status::Queued {
                e.item.status = Status::Canceled;
                queued_item = Some(e.snapshot());
                None
            } else {
                e.cancel.take()
            }
        };
        if let Some(item) = queued_item {
            let _ = app.emit(UPDATE_EVENT, &item);
            self.save();
        }
        if let Some(tx) = tx {
            let _ = tx.send(());
        }
    }

    /// Stops everything because LOADO quits; the next start continues.
    pub fn shut_down(&self) {
        // Quitting properly may happen any number of times; only crashes count.
        self.entries.lock().unwrap().iter_mut().for_each(|e| e.item.resumes = 0);
        self.save();
        self.closing.store(true, Ordering::SeqCst);
        for e in self.entries.lock().unwrap().iter_mut() {
            if let Some(tx) = e.cancel.take() {
                let _ = tx.send(());
            }
        }
    }

    /// Removes an entry (finished, failed or cancelled) from list and history.
    /// The downloaded file itself is kept.
    pub fn remove(&self, id: &str) {
        self.entries.lock().unwrap().retain(|e| e.item.id != id || e.item.status.is_active());
        self.save();
    }

    /// Removes all finished downloads from the history (files are kept).
    pub fn clear_history(&self) {
        self.entries.lock().unwrap().retain(|e| e.item.status != Status::Done);
        self.save();
    }

    /// Path of a finished download. Only paths LOADO itself produced can be
    /// opened, so the UI can never make us open arbitrary files.
    pub fn finished_file(&self, id: &str) -> Result<PathBuf, AppError> {
        let entries = self.entries.lock().unwrap();
        let e = entries.iter().find(|e| e.item.id == id).ok_or_else(|| AppError::NotFound(id.into()))?;
        match (&e.item.status, &e.item.file_path) {
            (Status::Done, Some(p)) => Ok(PathBuf::from(p)),
            _ => Err(AppError::Internal("Download ist nicht abgeschlossen".into())),
        }
    }

    fn update(&self, app: &AppHandle, id: &str, f: impl FnOnce(&mut DownloadItem)) {
        if self.closing.load(Ordering::SeqCst) {
            return;
        }
        let (item, finished) = {
            let mut entries = self.entries.lock().unwrap();
            let Some(e) = entries.iter_mut().find(|e| e.item.id == id) else { return };
            let was_active = e.item.status.is_active();
            f(&mut e.item);
            let finished = was_active && !e.item.status.is_active();
            if finished {
                e.cancel = None;
            }
            (e.snapshot(), finished)
        };
        let _ = app.emit(UPDATE_EVENT, &item);
        if finished {
            self.save();
            background::download_finished(app, &item);
        }
    }
}

/// Folder finished files go to: the configured one, else the system
/// Downloads folder. `LOADO_DOWNLOAD_DIR` overrides it in development builds
/// so automated tests don't write into the real Downloads folder.
pub fn target_dir(app: &AppHandle) -> Result<PathBuf, AppError> {
    if cfg!(debug_assertions)
        && let Some(dir) = std::env::var_os("LOADO_DOWNLOAD_DIR")
    {
        return Ok(PathBuf::from(dir));
    }
    if let Some(dir) = app.try_state::<SettingsStore>().and_then(|s| s.custom_download_dir()) {
        return Ok(dir);
    }
    default_download_dir(app)
}

pub fn default_download_dir(app: &AppHandle) -> Result<PathBuf, AppError> {
    let p = app.path();
    Ok(p.download_dir().or_else(|_| p.home_dir())?)
}

/// Root of the per-download temporary folders.
pub fn work_root(app: &AppHandle) -> Result<PathBuf, AppError> {
    Ok(paths::data_dir(app)?.join("work"))
}

enum Outcome {
    Done { path: PathBuf, size: Option<u64> },
    Canceled,
}

async fn run(app: AppHandle, item: DownloadItem, link: MediaLink, mut cancel: oneshot::Receiver<()>) {
    let result = attempts(&app, &item, &link, &mut cancel).await;
    let downloads = app.state::<Downloads>();
    downloads.update(&app, &item.id, |it| {
        (it.speed, it.eta, it.step) = (None, None, None);
        it.finished_at = Some(now_ms());
        match result {
            Ok(Outcome::Done { path, size }) => {
                it.status = Status::Done;
                it.progress = Some(1.0);
                it.file_path = Some(path.to_string_lossy().into_owned());
                it.file_size = size;
            }
            Ok(Outcome::Canceled) => it.status = Status::Canceled,
            Err(e) => {
                it.status = Status::Failed;
                it.error = Some(ErrorInfo::from(&e));
            }
        }
    });
    downloads.schedule(&app);
}

/// Runs a download and repairs what can be repaired: refused or expired links
/// are fetched anew; if that doesn't help either, a newer yt-dlp is tried.
async fn attempts(app: &AppHandle, item: &DownloadItem, link: &MediaLink, cancel: &mut oneshot::Receiver<()>) -> Result<Outcome, AppError> {
    let work = work_root(app)?.join(&item.id);
    let mut failures = 0;
    let result = loop {
        let updates = updater::updates_so_far();
        let result = execute(app, item, link, &work, cancel).await;
        let Err(AppError::Extract { kind, detail }) = &result else { break result };
        failures += 1;
        if failures > 2 || !kind.worth_retry(detail) {
            break result;
        }
        app.state::<InfoCache>().forget(link);
        if *kind == ExtractError::Network {
            // Keeps what was transferred and continues after a short pause.
            let pause = Duration::from_secs(if failures == 1 { 3 } else { 10 });
            tokio::select! {
                _ = tokio::time::sleep(pause) => continue,
                _ = &mut *cancel => break Ok(Outcome::Canceled),
            }
        }
        if failures == 2 {
            app.state::<Downloads>().update(app, &item.id, |it| {
                it.status = Status::Preparing;
                it.step = Some("Update".into());
            });
            // A task of its own: cancelling must not stop a running update.
            let update = tokio::spawn(updater::heal(app.state::<Tools>().inner().clone(), updates));
            let updated = tokio::select! {
                r = update => r.unwrap_or(false),
                _ = &mut *cancel => break Ok(Outcome::Canceled),
            };
            if !updated {
                break result;
            }
        }
        remove_dir_with_retry(&work).await;
    };
    // Kept while quitting, so the next start can continue it.
    if !app.state::<Downloads>().closing.load(Ordering::SeqCst) {
        remove_dir_with_retry(&work).await;
    }
    result
}

async fn execute(app: &AppHandle, item: &DownloadItem, link: &MediaLink, work: &Path, cancel: &mut oneshot::Receiver<()>) -> Result<Outcome, AppError> {
    let id = item.id.as_str();
    let tools = app.state::<Tools>().inner().clone();
    tools.ensure()?;
    let downloads = app.state::<Downloads>();
    downloads.update(app, id, |it| {
        it.status = Status::Preparing;
        it.step = None;
        it.progress = None;
    });

    // One of several videos in a post can't be loaded from memory.
    let info = match item.playlist_item {
        Some(_) => None,
        None => {
            let cache = app.state::<InfoCache>();
            tokio::select! {
                r = cache.get(&tools, link) => Some(r?),
                _ = &mut *cancel => return Ok(Outcome::Canceled),
            }
        }
    };
    let mut section = item.section;
    if let Some(info) = &info {
        let media = MediaInfo::from_ytdlp(info, link.platform)?;
        section = section.map(|s| s.fit(media.duration)).transpose()?;
        downloads.update(app, id, |it| {
            it.section = section;
            if it.title == it.url {
                it.title = media.title;
            }
            it.uploader = it.uploader.take().or(media.uploader);
            it.thumbnail = it.thumbnail.take().or(media.thumbnail);
        });
    }

    let (target, template) = match (&item.custom_target, &item.folder) {
        (Some(c), _) => (PathBuf::from(&c.dir), format!("{}.%(ext)s", c.stem.replace('%', "%%"))),
        (None, folder) => {
            let template = app.state::<SettingsStore>().get().file_name.template().to_string();
            let dir = match folder {
                Some(f) => PathBuf::from(f),
                None => target_dir(app)?,
            };
            (dir, template)
        }
    };
    let (section_args, template) = match &section {
        Some(s) => {
            let video = !item.preset.is_audio();
            let encoder = if video { clip::encoder(&tools).await } else { None };
            let template = if item.custom_target.is_some() { template } else { s.name_template(&template) };
            (s.args(encoder.as_ref(), video), template)
        }
        None => (Vec::new(), template),
    };
    tokio::fs::create_dir_all(work).await?;

    let mut cmd = ytdlp::command(&tools);
    cmd.args(ytdlp::site_args(link.platform))
        .args(ytdlp::TRANSFER_ARGS)
        .args(["-N", "8"])
        .args(item.preset.args(link.platform, section.is_some()))
        .args(&section_args)
        // TikTok titles are cut-off descriptions ending in "..."; trim that
        // so file names don't end in "name....mp4".
        .args(["--replace-in-metadata", "title", r"[\s.…]+$", ""])
        .arg("-P")
        .arg(work)
        .arg("-o")
        .arg(&template)
        .args(["--progress-template", progress::DOWNLOAD_TEMPLATE])
        .args(["--progress-template", progress::POSTPROCESS_TEMPLATE])
        .args(["--print", progress::PLAN_TEMPLATE])
        .args(["--print", progress::FILE_TEMPLATE]);
    match (&info, item.playlist_item) {
        (Some(info), _) => {
            let file = work.join("info.json");
            infocache::write_file(info, &file, section.is_some()).await?;
            cmd.arg("--load-info-json").arg(file);
        }
        (None, n) => {
            cmd.args(["--playlist-items", &n.unwrap_or(1).to_string()]).arg("--").arg(platform::fetch_url(link));
        }
    }

    let mut child = cmd.spawn()?;
    let tree = ProcessTree::attach(&child)?;
    let mut out = BufReader::new(child.stdout.take().expect("piped stdout")).lines();
    let mut err = BufReader::new(child.stderr.take().expect("piped stderr")).lines();

    let mut tracker = Tracker::new();
    let mut log: VecDeque<String> = VecDeque::with_capacity(LOG_LINES);
    let mut last_emit = Instant::now() - EMIT_INTERVAL;
    let mut last_stage = tracker.stage;
    let (mut out_open, mut err_open) = (true, true);

    while out_open || err_open {
        let line = tokio::select! {
            l = out.next_line(), if out_open => match l {
                Ok(Some(l)) => l,
                _ => { out_open = false; continue; }
            },
            l = err.next_line(), if err_open => match l {
                Ok(Some(l)) => l,
                _ => { err_open = false; continue; }
            },
            _ = &mut *cancel => {
                tree.kill();
                let _ = child.kill().await;
                return Ok(Outcome::Canceled);
            }
        };

        if !tracker.feed(&line) {
            if cfg!(debug_assertions) {
                eprintln!("[yt-dlp {id}] {line}");
            }
            if log.len() == LOG_LINES {
                log.pop_front();
            }
            log.push_back(line);
            continue;
        }
        if tracker.stage != last_stage || last_emit.elapsed() >= EMIT_INTERVAL {
            last_stage = tracker.stage;
            last_emit = Instant::now();
            downloads.update(app, id, |it| apply_progress(it, &tracker));
        }
    }

    let status = tokio::select! {
        s = child.wait() => s?,
        _ = &mut *cancel => {
            tree.kill();
            let _ = child.kill().await;
            return Ok(Outcome::Canceled);
        }
    };
    if !status.success() {
        let text: Vec<String> = log.into_iter().collect();
        return Err(AppError::from_ytdlp(&text.join("\n")));
    }

    let produced = tracker
        .final_path
        .map(PathBuf::from)
        .filter(|p| p.is_file())
        .ok_or_else(|| AppError::Internal("yt-dlp hat keine Datei erzeugt".into()))?;
    let path = move_to_unique(&produced, &target).await?;
    let size = tokio::fs::metadata(&path).await.ok().map(|m| m.len());
    Ok(Outcome::Done { path, size })
}

fn apply_progress(it: &mut DownloadItem, t: &Tracker) {
    it.status = match t.stage {
        Stage::Preparing => Status::Preparing,
        Stage::Downloading => Status::Downloading,
        Stage::Processing => Status::Processing,
    };
    it.progress = t.fraction();
    it.downloaded_bytes = Some(t.downloaded_bytes());
    it.total_bytes = t.total_bytes();
    it.speed = t.speed;
    it.eta = t.eta;
    it.step = t.step.clone();
}

/// Serializes the "find free name + move" step so two downloads finishing at
/// once can't pick the same name (a rename would silently overwrite).
static MOVE_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn move_to_unique(src: &Path, dir: &Path) -> Result<PathBuf, AppError> {
    let _guard = MOVE_LOCK.lock().await;
    tokio::fs::create_dir_all(dir).await?;
    let name = src.file_name().ok_or_else(|| AppError::Internal("Ungültiger Dateiname".into()))?;
    let dest = unique_path(dir, &name.to_string_lossy());
    if tokio::fs::rename(src, &dest).await.is_err() {
        // Different drive: copy, then remove the temporary file.
        tokio::fs::copy(src, &dest).await?;
        let _ = tokio::fs::remove_file(src).await;
    }
    Ok(dest)
}

/// "Titel.mp4" → "Titel (2).mp4" … if the name is taken.
pub fn unique_path(dir: &Path, file_name: &str) -> PathBuf {
    let candidate = dir.join(file_name);
    if !candidate.exists() {
        return candidate;
    }
    let (stem, ext) = match file_name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s, format!(".{e}")),
        _ => (file_name, String::new()),
    };
    (2..)
        .map(|n| dir.join(format!("{stem} ({n}){ext}")))
        .find(|p| !p.exists())
        .expect("unbounded range")
}

/// Turns a title into a safe Windows file name (used as the suggestion in
/// the "Speichern unter" dialog).
pub fn sanitize_file_name(title: &str) -> String {
    let replaced: String = title
        .chars()
        .map(|c| if matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || c.is_control() { ' ' } else { c })
        .collect();
    let collapsed = replaced.split_whitespace().collect::<Vec<_>>().join(" ");
    let trimmed = collapsed.trim_matches(|c: char| c == '.' || c == ' ' || c == '…');
    let mut name: String = trimmed.chars().take(120).collect();
    name = name.trim_end_matches(['.', ' ']).to_string();
    const RESERVED: [&str; 22] = [
        "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8", "COM9", "LPT1", "LPT2",
        "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
    ];
    if name.is_empty() {
        "Download".to_string()
    } else if RESERVED.iter().any(|r| r.eq_ignore_ascii_case(&name)) {
        format!("{name}_")
    } else {
        name
    }
}

/// Splits a path chosen in the save dialog into folder and name stem. A
/// typed media extension is dropped, because the real one is only known
/// after the download (e.g. MKV instead of MP4).
pub fn custom_target_from(path: &Path) -> Option<CustomTarget> {
    let dir = path.parent()?.to_string_lossy().into_owned();
    let name = path.file_name()?.to_string_lossy().into_owned();
    let stem = match name.rsplit_once('.') {
        Some((s, ext)) if !s.is_empty() && ["mp4", "mkv", "webm", "mov", "mp3", "m4a", "opus", "ogg"].contains(&ext.to_ascii_lowercase().as_str()) => s.to_string(),
        _ => name,
    };
    let stem = sanitize_file_name(&stem);
    (!dir.is_empty()).then_some(CustomTarget { dir, stem })
}

/// Killed processes release their file handles with a short delay.
async fn remove_dir_with_retry(dir: &Path) {
    for _ in 0..10 {
        match tokio::fs::remove_dir_all(dir).await {
            Ok(()) => return,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
            Err(_) => tokio::time::sleep(Duration::from_millis(300)).await,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("loado-{tag}-{}-{}", std::process::id(), now_ms()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn unique_path_appends_counter() {
        let dir = temp_dir("unique");
        assert_eq!(unique_path(&dir, "Video.mp4"), dir.join("Video.mp4"));
        std::fs::write(dir.join("Video.mp4"), b"x").unwrap();
        assert_eq!(unique_path(&dir, "Video.mp4"), dir.join("Video (2).mp4"));
        std::fs::write(dir.join("Video (2).mp4"), b"x").unwrap();
        assert_eq!(unique_path(&dir, "Video.mp4"), dir.join("Video (3).mp4"));
        std::fs::write(dir.join("README"), b"x").unwrap();
        assert_eq!(unique_path(&dir, "README"), dir.join("README (2)"));
        std::fs::write(dir.join("Mr. Smith.mkv"), b"x").unwrap();
        assert_eq!(unique_path(&dir, "Mr. Smith.mkv"), dir.join("Mr. Smith (2).mkv"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn sanitizes_titles_for_windows() {
        assert_eq!(sanitize_file_name("AC/DC: Live? *2024*"), "AC DC Live 2024");
        assert_eq!(sanitize_file_name("  Ende mit Punkten...  "), "Ende mit Punkten");
        assert_eq!(sanitize_file_name("con"), "con_");
        assert_eq!(sanitize_file_name("???"), "Download");
        assert_eq!(sanitize_file_name(&"x".repeat(300)).len(), 120);
    }

    #[test]
    fn custom_target_strips_media_extension_only() {
        let t = custom_target_from(Path::new(r"C:\Videos\Mein Video.mp4")).unwrap();
        assert_eq!(t, CustomTarget { dir: r"C:\Videos".into(), stem: "Mein Video".into() });
        let t = custom_target_from(Path::new(r"C:\Videos\Version 1.5")).unwrap();
        assert_eq!(t.stem, "Version 1.5");
    }

    #[test]
    fn interrupted_downloads_continue_and_failures_are_kept() {
        let dir = temp_dir("store");
        let path = dir.join("downloads.json");
        let item = |id: &str, status: &str, extra: serde_json::Value| {
            let mut v = serde_json::json!({
                "id": id, "url": "https://youtu.be/jNQXAC9IVRw", "platform": "youtube", "title": "T",
                "uploader": null, "thumbnail": null, "preset": { "kind": "best" }, "status": status,
                "createdAt": now_ms(), "filePath": null
            });
            v.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
            v
        };
        let none = serde_json::json!({});
        let saved = vec![
            item("done", "done", none.clone()),
            item("running", "downloading", none.clone()),
            item("queued", "queued", none.clone()),
            item("stuck", "downloading", serde_json::json!({ "resumes": MAX_RESUMES })),
            item("failed", "failed", serde_json::json!({ "error": { "code": "private", "detail": "x" } })),
            item("old", "failed", serde_json::json!({ "createdAt": 1 })),
        ];
        std::fs::write(&path, serde_json::to_vec(&saved).unwrap()).unwrap();
        let status = |d: &Downloads, id: &str| d.get(id).map(|i| i.status);
        let d = Downloads::load(path.clone());
        assert_eq!(status(&d, "done"), Some(Status::Done));
        assert_eq!(status(&d, "running"), Some(Status::Queued));
        assert_eq!(status(&d, "queued"), Some(Status::Queued));
        assert_eq!(status(&d, "stuck"), Some(Status::Failed));
        assert_eq!(d.get("stuck").unwrap().error.unwrap().code, "interrupted");
        assert_eq!(status(&d, "old"), None, "old failures are dropped");
        assert_eq!(d.active_count(), 2);

        // Crashing again and again counts, quitting properly does not.
        assert_eq!(Downloads::load(path.clone()).get("running").unwrap().resumes, 2);
        // Quitting keeps active downloads active, and failures survive saving.
        d.shut_down();
        let again = Downloads::load(path);
        assert_eq!(status(&again, "running"), Some(Status::Queued));
        assert_eq!(again.get("running").unwrap().resumes, 1);
        let failed = again.get("failed").unwrap();
        assert_eq!((failed.status, failed.error.unwrap().code.as_str()), (Status::Failed, "private"));

        // Only the folders of downloads that continue are kept.
        let work = dir.join("work");
        for id in ["running", "gone"] {
            std::fs::create_dir_all(work.join(id)).unwrap();
        }
        again.clean_work_root(&work);
        assert!(work.join("running").is_dir() && !work.join("gone").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn recognizes_the_same_download() {
        let dir = temp_dir("same");
        let file = dir.join("a.mp4");
        std::fs::write(&file, b"x").unwrap();
        let saved = serde_json::json!([{
            "id": "a", "url": "https://www.youtube.com/watch?v=jNQXAC9IVRw", "platform": "youtube", "title": "T", "uploader": null, "thumbnail": null,
            "preset": { "kind": "best" }, "status": "done", "createdAt": 1, "filePath": file, "section": { "start": 5.0, "end": 19.0 }
        }]);
        let path = dir.join("downloads.json");
        std::fs::write(&path, saved.to_string()).unwrap();
        let d = Downloads::load(path);
        let req = |preset: Preset, section: Option<Section>| DownloadRequest {
            url: "https://youtu.be/jNQXAC9IVRw".into(), preset, title: None, uploader: None, thumbnail: None, section, playlist_item: None,
        };
        let open = Some(Section { start: 5.0, end: None });
        assert!(d.find_same(&req(Preset::Best, open), &Origin::default()).is_some());
        assert!(d.find_same(&req(Preset::Best, Some(Section { start: 5.0, end: Some(10.0) })), &Origin::default()).is_none());
        assert!(d.find_same(&req(Preset::Best, None), &Origin::default()).is_none());
        assert!(d.find_same(&req(Preset::Mp3, open), &Origin::default()).is_none());
        let elsewhere = Origin { folder: Some(r"C:\x".into()), ..Origin::default() };
        assert!(d.find_same(&req(Preset::Best, open), &elsewhere).is_none());
        std::fs::remove_file(&file).unwrap();
        assert!(d.find_same(&req(Preset::Best, open), &Origin::default()).is_none(), "the file is gone");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
