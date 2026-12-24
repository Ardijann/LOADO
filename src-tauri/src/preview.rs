//! The opened video: a small copy of it that the player shows, and pictures
//! of single moments in full quality.
//!
//! One video is open at a time. Its files live in a folder of their own that
//! disappears together with it.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::{AppHandle, Emitter, Manager};
use tokio::io::{AsyncBufReadExt, AsyncRead, BufReader};
use tokio::process::Command;
use tokio::sync::{Notify, mpsc};
use tokio::task::JoinSet;

use crate::clip;
use crate::downloads;
use crate::error::{AppError, ExtractError};
use crate::infocache::{self, InfoCache};
use crate::platform::{self, MediaLink};
use crate::process::ProcessTree;
use crate::progress::{self, Tracker};
use crate::tools::{Tools, exe};
use crate::ytdlp;

const PROGRESS_EVENT: &str = "preview:progress";
/// From this length on the copy is smaller, or it would take minutes to load.
const LONG: f64 = 1800.0;
/// Pictures that are cut out at the same time.
const AT_ONCE: usize = 4;

/// What the player needs to know.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    file: PathBuf,
    /// Small pictures of the whole video side by side, in one file.
    strip: Option<PathBuf>,
    width: u32,
    height: u32,
    fps: f64,
    /// In seconds.
    duration: f64,
}

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "lowercase")]
enum Step {
    Open,
    /// Fetching the video in full quality.
    Fetch,
    /// Writing pictures.
    Write,
}

/// Which pictures to save.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Choice {
    /// At these times, in seconds.
    Moments(Vec<f64>),
    /// One after every so many seconds.
    Every(f64),
    /// All there are.
    All,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PictureKind {
    Png,
    Jpg,
    Webp,
}

impl PictureKind {
    /// File name ending and FFmpeg's options for the best quality.
    fn output(self) -> (&'static str, &'static [&'static str]) {
        match self {
            Self::Png => ("png", &["-c:v", "png"]),
            Self::Jpg => ("jpg", &["-c:v", "mjpeg", "-q:v", "2", "-pix_fmt", "yuvj444p", "-strict", "unofficial"]),
            Self::Webp => ("webp", &["-c:v", "libwebp", "-quality", "92"]),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Saved {
    count: usize,
    folder: String,
    width: u32,
    height: u32,
}

/// The open video.
#[derive(Clone)]
struct Video {
    link: MediaLink,
    title: String,
    fps: f64,
    full: Option<(PathBuf, Facts)>,
    pictures: Option<PathBuf>,
}

struct Open {
    folder: PathBuf,
    leave: Arc<Notify>,
    /// Missing until the copy is ready.
    video: Option<Video>,
}

impl Drop for Open {
    fn drop(&mut self) {
        self.leave.notify_one();
        let folder = std::mem::take(&mut self.folder);
        // Windows keeps the files locked until the last program has let go.
        std::thread::spawn(move || {
            for _ in 0..20 {
                if std::fs::remove_dir_all(&folder).is_ok() || !folder.exists() {
                    return;
                }
                std::thread::sleep(Duration::from_millis(250));
            }
        });
    }
}

#[derive(Default)]
struct Current {
    /// The highest ticket so far. Requests may arrive out of order; one with
    /// a lower ticket is out of date.
    ticket: u64,
    open: Option<Open>,
}

#[derive(Default)]
pub struct Previews(Mutex<Current>);

impl Previews {
    /// Works on the open video, if it is still the one with this folder.
    fn with<T>(&self, folder: &Path, f: impl FnOnce(&mut Open) -> T) -> Option<T> {
        self.0.lock().unwrap().open.as_mut().filter(|o| o.folder == folder).map(f)
    }

    /// Closes the video with this ticket, even if it has yet to be opened.
    pub fn close(&self, ticket: u64) {
        let mut current = self.0.lock().unwrap();
        if ticket >= current.ticket {
            *current = Current { ticket: ticket + 1, open: None };
        }
    }

    /// The folder with the pictures saved last.
    pub fn pictures(&self) -> Result<PathBuf, AppError> {
        let current = self.0.lock().unwrap();
        let folder = current.open.as_ref().and_then(|o| o.video.as_ref()?.pictures.clone());
        folder.filter(|f| f.is_dir()).ok_or(AppError::FileMissing)
    }
}

fn root(app: &AppHandle) -> Result<PathBuf, AppError> {
    Ok(crate::paths::data_dir(app)?.join("preview"))
}

/// Empties the folder, in case a crash left something behind, and lets the
/// page read what will be in it.
pub fn prepare(app: &AppHandle) -> Result<(), AppError> {
    let root = root(app)?;
    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(root.with_file_name("frames")); // up to 2.0
    // Must exist first: Windows may keep it elsewhere, and only then is that
    // place allowed as well.
    std::fs::create_dir_all(&root)?;
    app.asset_protocol_scope().allow_directory(&root, true).map_err(|e| AppError::Internal(e.to_string()))
}

/// Opens a video in place of the last one. `None` if it was closed again
/// before it was ready.
pub async fn open(app: &AppHandle, ticket: u64, url: &str) -> Result<Option<Preview>, AppError> {
    let link = platform::parse_link(url)?;
    let folder = root(app)?.join(ticket.to_string());
    let leave = Arc::new(Notify::new());
    let previews = app.state::<Previews>();
    {
        let mut current = previews.0.lock().unwrap();
        if ticket <= current.ticket {
            return Ok(None);
        }
        *current = Current { ticket, open: Some(Open { folder: folder.clone(), leave: leave.clone(), video: None }) };
    }
    std::fs::create_dir_all(&folder)?;

    // Leaving drops the work, and with it every program it has started.
    let ready = tokio::select! {
        ready = make_copy(app, &link, &folder) => ready,
        () = leave.notified() => return Ok(None),
    };
    let (preview, title) = ready?;
    let video = Video { link, title, fps: preview.fps, full: None, pictures: None };
    Ok(previews.with(&folder, |o| o.video = Some(video)).map(|()| preview))
}

async fn make_copy(app: &AppHandle, link: &MediaLink, folder: &Path) -> Result<(Preview, String), AppError> {
    let tools = app.state::<Tools>().inner().clone();
    let info = app.state::<InfoCache>().get(&tools, link).await?;
    let long = info["duration"].as_f64().is_some_and(|d| d >= LONG);
    let mut file = fetch(app, link, folder, "copy", &copy_choice(if long { 360 } else { 720 }), Step::Open).await?;
    let mut facts = facts(&tools, &file).await?;
    if !facts.playable() {
        file = playable(&tools, &file, folder).await?;
        facts = self::facts(&tools, &file).await?;
    }
    let strip = strip(&tools, &file, &facts, folder).await;
    let Facts { width, height, fps, duration, .. } = facts;
    let title = info["title"].as_str().unwrap_or("Video").to_string();
    Ok((Preview { file, strip, width, height, fps, duration }, title))
}

/// Which files yt-dlp should take: H.264 first, because every PC plays it,
/// and no larger than `lines` on the shorter side (videos may be upright).
fn copy_choice(lines: u32) -> String {
    let mut wishes = Vec::new();
    for codec in ["[vcodec~='^(avc|h264)']", "[vcodec!~='^(hev|hvc|h265|bytevc)']", ""] {
        for side in ["height", "width"] {
            wishes.push(format!("bv*[{side}<={lines}]{codec}+ba[ext=m4a]/b[{side}<={lines}]{codec}"));
        }
    }
    wishes.join("/") + "/wv*+ba/w"
}

/// Lets yt-dlp fetch one version of the video as `<name>.<ending>`.
async fn fetch(app: &AppHandle, link: &MediaLink, folder: &Path, name: &str, choice: &str, step: Step) -> Result<PathBuf, AppError> {
    let first = fetch_once(app, link, folder, name, choice, step).await;
    if !matches!(first, Err(AppError::Extract { kind: ExtractError::Forbidden, .. })) {
        return first;
    }
    // The addresses have expired: ask for new ones.
    app.state::<InfoCache>().forget(link);
    fetch_once(app, link, folder, name, choice, step).await
}

async fn fetch_once(app: &AppHandle, link: &MediaLink, folder: &Path, name: &str, choice: &str, step: Step) -> Result<PathBuf, AppError> {
    let tools = app.state::<Tools>().inner().clone();
    let known = folder.join(format!("{name}.json"));
    infocache::write_file(&*app.state::<InfoCache>().get(&tools, link).await?, &known, false).await?;
    let mut cmd = ytdlp::command(&tools);
    cmd.args(ytdlp::site_args(link.platform)).args(ytdlp::TRANSFER_ARGS);
    // The copy for the player leaves most of the line to a running download.
    let busy = app.state::<downloads::Downloads>().active_count() > 0;
    cmd.args(["-N", if busy && matches!(step, Step::Open) { "1" } else { "8" }]);
    cmd.args(["--force-overwrites", "--merge-output-format", "mp4/mkv", "--format", choice]);
    cmd.arg("--paths").arg(folder).arg("--output").arg(format!("{name}.%(ext)s"));
    cmd.args(["--progress-template", progress::DOWNLOAD_TEMPLATE, "--progress-template", progress::POSTPROCESS_TEMPLATE]);
    cmd.args(["--print", progress::PLAN_TEMPLATE, "--print", progress::FILE_TEMPLATE]);
    cmd.arg("--load-info-json").arg(&known);

    let mut tracker = Tracker::new();
    let mut report = Reporter::new(app, step);
    let (ok, rest) = follow(cmd, |line| {
        let known = tracker.feed(line);
        if known {
            report.at(tracker.fraction());
        }
        known
    })
    .await?;
    if !ok {
        return Err(AppError::from_ytdlp(&rest));
    }
    tracker.final_path.map(PathBuf::from).filter(|p| p.is_file()).ok_or(AppError::FileMissing)
}

/// Tells the page how far something is, a few times per second.
struct Reporter<'a> {
    app: &'a AppHandle,
    step: Step,
    last: Option<Instant>,
}

impl<'a> Reporter<'a> {
    fn new(app: &'a AppHandle, step: Step) -> Self {
        Self { app, step, last: None }
    }

    fn at(&mut self, fraction: Option<f64>) {
        if self.last.is_none_or(|t| t.elapsed().as_millis() > 150) {
            self.last = Some(Instant::now());
            let _ = self.app.emit(PROGRESS_EVENT, serde_json::json!({ "step": self.step, "fraction": fraction }));
        }
    }
}

/// Runs a program and shows `take` every line it prints. Returns whether it
/// succeeded, and the last lines `take` had no use for.
async fn follow(mut cmd: Command, mut take: impl FnMut(&str) -> bool) -> Result<(bool, String), AppError> {
    fn forward(from: impl AsyncRead + Unpin + Send + 'static, to: mpsc::UnboundedSender<String>) {
        tokio::spawn(async move {
            let mut lines = BufReader::new(from).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                if to.send(line).is_err() {
                    break;
                }
            }
        });
    }
    let mut child = cmd.spawn()?;
    let _tree = ProcessTree::attach(&child)?;
    let (tx, mut lines) = mpsc::unbounded_channel();
    child.stdout.take().into_iter().for_each(|out| forward(out, tx.clone()));
    child.stderr.take().into_iter().for_each(|err| forward(err, tx.clone()));
    drop(tx);
    let mut rest = Vec::new();
    while let Some(line) = lines.recv().await {
        if !take(&line) {
            rest.push(line);
        }
    }
    let ok = child.wait().await?.success();
    Ok((ok, rest.split_off(rest.len().saturating_sub(40)).join("\n")))
}

fn ffmpeg(tools: &Tools, program: &str) -> Command {
    let mut cmd = ytdlp::quiet_command(&tools.ffmpeg_dir.join(exe(program)));
    cmd.args(["-hide_banner", "-loglevel", "error"]);
    if program == "ffmpeg" {
        cmd.args(["-nostdin", "-y"]);
    }
    cmd
}

/// Runs FFmpeg to the end; its complaints become the error.
async fn finish(mut cmd: Command) -> Result<Vec<u8>, AppError> {
    let child = cmd.spawn()?;
    let _tree = ProcessTree::attach(&child)?;
    let done = child.wait_with_output().await?;
    if done.status.success() { Ok(done.stdout) } else { Err(AppError::Internal(format!("FFmpeg: {}", String::from_utf8_lossy(&done.stderr).trim()))) }
}

#[derive(Debug, Clone, PartialEq)]
struct Facts {
    codec: String,
    width: u32,
    height: u32,
    fps: f64,
    duration: f64,
}

impl Facts {
    /// Windows only plays H.265 with an extension from its store.
    fn playable(&self) -> bool {
        matches!(self.codec.as_str(), "h264" | "vp8" | "vp9" | "av1")
    }

    fn read(json: &[u8]) -> Option<Self> {
        let all: Value = serde_json::from_slice(json).ok()?;
        let video = &all["streams"][0];
        let rate = |field: &str| {
            let (a, b) = video[field].as_str()?.split_once('/')?;
            Some(a.parse::<f64>().ok()? / b.parse::<f64>().ok()?).filter(|r| r.is_finite() && *r > 0.0)
        };
        let seconds = |v: &Value| v.as_str()?.parse::<f64>().ok().filter(|s| *s > 0.0);
        Some(Self {
            codec: video["codec_name"].as_str()?.to_string(),
            width: video["width"].as_u64()?.try_into().ok()?,
            height: video["height"].as_u64()?.try_into().ok()?,
            fps: rate("avg_frame_rate").or_else(|| rate("r_frame_rate"))?,
            duration: seconds(&video["duration"]).or_else(|| seconds(&all["format"]["duration"]))?,
        })
    }
}

async fn facts(tools: &Tools, file: &Path) -> Result<Facts, AppError> {
    let mut cmd = ffmpeg(tools, "ffprobe");
    cmd.args(["-select_streams", "v", "-show_streams", "-show_format", "-of", "json"]).arg(file);
    Facts::read(&finish(cmd).await?).ok_or_else(|| AppError::Internal("Das Video lässt sich nicht lesen".into()))
}

/// The same video, frame by frame, as H.264.
async fn playable(tools: &Tools, file: &Path, folder: &Path) -> Result<PathBuf, AppError> {
    let encoder = clip::encoder(tools).await.ok_or_else(|| AppError::Internal("Kein H.264-Encoder gefunden".into()))?;
    let target = folder.join("playable.mp4");
    let mut cmd = ffmpeg(tools, "ffmpeg");
    cmd.arg("-i").arg(file).args(encoder.args).args(["-fps_mode", "passthrough", "-c:a", "aac"]).arg(&target);
    finish(cmd).await?;
    Ok(target)
}

/// How many small pictures fill a strip that is 16 times as wide as high.
fn strip_tiles(width: u32, height: u32) -> u32 {
    (16.0 * f64::from(height) / f64::from(width.max(1))).round().clamp(6.0, 48.0) as u32
}

/// Looks only at key frames, which takes well under a second. The player
/// works without the strip, so a failure doesn't matter.
async fn strip(tools: &Tools, file: &Path, facts: &Facts, folder: &Path) -> Option<PathBuf> {
    let tiles = strip_tiles(facts.width, facts.height);
    let target = folder.join("strip.jpg");
    let mut cmd = ffmpeg(tools, "ffmpeg");
    cmd.args(["-skip_frame", "nokey"]).arg("-i").arg(file);
    cmd.arg("-vf").arg(format!("fps={}:round=up,tpad=stop_mode=clone:stop={tiles},scale=-2:96,tile={tiles}x1", f64::from(tiles) / facts.duration));
    cmd.args(["-frames:v", "1", "-q:v", "4", "-update", "1"]).arg(&target);
    let done = tokio::time::timeout(Duration::from_secs(20), finish(cmd)).await;
    (matches!(done, Ok(Ok(_))) && target.is_file()).then_some(target)
}

/// Saves pictures from the best version of the video. Stops when the video is
/// closed.
pub async fn save(app: &AppHandle, choice: &Choice, kind: PictureKind) -> Result<Saved, AppError> {
    let previews = app.state::<Previews>();
    let open = previews.0.lock().unwrap().open.as_ref().and_then(|o| Some((o.folder.clone(), o.leave.clone(), o.video.clone()?)));
    let (folder, leave, video) = open.ok_or(AppError::FileMissing)?;
    let target = OnceLock::new();
    let saved = tokio::select! {
        saved = save_to(app, &folder, &video, choice, kind, &target) => saved,
        () = leave.notified() => Err(AppError::FileMissing),
    };
    if let (Err(_), Some(target)) = (&saved, target.get()) {
        let _ = tokio::fs::remove_dir_all(target).await;
    }
    saved
}

async fn save_to(app: &AppHandle, folder: &Path, video: &Video, choice: &Choice, kind: PictureKind, target: &OnceLock<PathBuf>) -> Result<Saved, AppError> {
    let previews = app.state::<Previews>();
    let tools = app.state::<Tools>().inner().clone();
    let (source, facts) = match &video.full {
        Some(full) => full.clone(),
        None => {
            let file = fetch(app, &video.link, folder, "full", "bv*/b", Step::Fetch).await?;
            let full = (file.clone(), facts(&tools, &file).await?);
            previews.with(folder, |o| o.video.as_mut().map(|v| v.full = Some(full.clone())));
            full
        }
    };

    let title = downloads::sanitize_file_name(&video.title).replace('.', " ");
    let all = downloads::target_dir(app)?.join("LOADO Frames");
    let target = target.get_or_init(|| downloads::unique_path(&all, title.trim()));
    tokio::fs::create_dir_all(target).await?;
    let mut report = Reporter::new(app, Step::Write);
    let report = |fraction: f64| report.at(Some(fraction));
    match choice {
        Choice::Moments(moments) => write_some(&tools, &source, target, moments, video.fps, kind, report).await?,
        Choice::Every(seconds) => write_all(&tools, &source, target, &facts, Some(seconds.max(0.1)), kind, report).await?,
        Choice::All => write_all(&tools, &source, target, &facts, None, kind, report).await?,
    }
    let count = std::fs::read_dir(target)?.count();
    if count == 0 {
        return Err(AppError::Internal("Es ist kein Bild entstanden".into()));
    }
    previews.with(folder, |o| o.video.as_mut().map(|v| v.pictures = Some(target.clone())));
    let name = target.file_name().unwrap_or_default().to_string_lossy().into_owned();
    Ok(Saved { count, folder: name, width: facts.width, height: facts.height })
}

/// 83.5 → "01m23.500s"
fn stamp(seconds: f64) -> String {
    let ms = (seconds.max(0.0) * 1000.0).round() as u64;
    let (h, m, s) = (ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60);
    let hours = if h > 0 { format!("{h}h") } else { String::new() };
    format!("{hours}{m:02}m{s:02}.{:03}s", ms % 1000)
}

/// FFmpeg jumps straight to every moment, so ten pictures of a long film are
/// as quick as ten of a short one.
async fn write_some(tools: &Tools, source: &Path, target: &Path, moments: &[f64], fps: f64, kind: PictureKind, mut report: impl FnMut(f64)) -> Result<(), AppError> {
    let (ending, options) = kind.output();
    let mut waiting = moments.iter().copied().filter(|m| m.is_finite() && *m >= 0.0);
    let mut running = JoinSet::new();
    let mut done = 0;
    loop {
        while running.len() < AT_ONCE
            && let Some(moment) = waiting.next()
        {
            let picture = target.join(format!("Bild {}.{ending}", stamp(moment)));
            // FFmpeg takes the first frame that isn't before the given time:
            // half a frame earlier is safely between this one and the last.
            let from = (moment - 0.5 / fps).max(0.0);
            let cut = |seek: [&str; 2], last: bool| {
                let mut cmd = ffmpeg(tools, "ffmpeg");
                cmd.args(seek).arg("-i").arg(source).args(["-map", "0:v:0"]);
                if !last {
                    cmd.args(["-frames:v", "1"]);
                }
                cmd.args(options).args(["-update", "1"]).arg(&picture);
                cmd
            };
            let (exact, last) = (cut(["-ss", &format!("{from:.6}")], false), cut(["-sseof", "-3"], true));
            let picture = picture.clone();
            running.spawn(async move {
                finish(exact).await?;
                // Behind the last frame of the best version: take that one.
                if !picture.is_file() {
                    finish(last).await?;
                }
                Ok::<_, AppError>(())
            });
        }
        let Some(result) = running.join_next().await else { return Ok(()) };
        result.map_err(|e| AppError::Internal(e.to_string()))??;
        done += 1;
        report(f64::from(done) / moments.len() as f64);
    }
}

async fn write_all(tools: &Tools, source: &Path, target: &Path, facts: &Facts, every: Option<f64>, kind: PictureKind, mut report: impl FnMut(f64)) -> Result<(), AppError> {
    let (ending, options) = kind.output();
    let expected = every.map_or(facts.duration * facts.fps, |e| facts.duration / e).max(1.0);
    let mut cmd = ffmpeg(tools, "ffmpeg");
    cmd.args(["-progress", "pipe:1"]).arg("-i").arg(source).args(["-map", "0:v:0", "-fps_mode", "passthrough"]);
    if let Some(seconds) = every {
        cmd.args(["-vf", &format!("fps=1/{seconds}:round=up")]);
    }
    cmd.args(options).arg(target.join(format!("Bild %06d.{ending}")));
    let (ok, complaints) = follow(cmd, |line| {
        if let Some(n) = line.strip_prefix("frame=").and_then(|n| n.trim().parse::<f64>().ok()) {
            report((n / expected).min(1.0));
        }
        line.contains('=') && !line.contains(' ')
    })
    .await?;
    if ok { Ok(()) } else { Err(AppError::Internal(format!("FFmpeg: {complaints}"))) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn understands_ffprobe() {
        let read = |v: Value| Facts::read(v.to_string().as_bytes());
        let video = read(serde_json::json!({
            "streams": [{ "codec_name": "h264", "width": 1280, "height": 720, "avg_frame_rate": "30000/1001", "r_frame_rate": "60/1", "duration": "12.5" }],
            "format": { "duration": "13" }
        }))
        .unwrap();
        assert!((video.fps - 29.97).abs() < 0.01 && video.duration == 12.5 && video.playable());
        // Matroska keeps the length elsewhere and sometimes has no average.
        let video = read(serde_json::json!({
            "streams": [{ "codec_name": "hevc", "width": 720, "height": 1280, "avg_frame_rate": "0/0", "r_frame_rate": "25/1" }],
            "format": { "duration": "13" }
        }))
        .unwrap();
        assert!(video.fps == 25.0 && video.duration == 13.0 && !video.playable());
        assert_eq!(read(serde_json::json!({ "streams": [] })), None);
    }

    #[test]
    fn names_and_strips() {
        assert_eq!(stamp(83.5), "01m23.500s");
        assert_eq!(stamp(3600.0 * 2.0 + 5.0), "2h00m05.000s");
        assert_eq!((strip_tiles(1920, 1080), strip_tiles(1080, 1920), strip_tiles(0, 9)), (9, 28, 48));
        assert!(copy_choice(720).starts_with("bv*[height<=720][vcodec~='^(avc|h264)']+ba[ext=m4a]/"));
    }

    /// A film in which the brightness of every frame is its number.
    async fn film(tools: &Tools, folder: &Path, fps: u32) -> PathBuf {
        let file = folder.join(format!("film{fps}.mkv"));
        let mut cmd = ffmpeg(tools, "ffmpeg");
        cmd.args(["-f", "lavfi", "-i", &format!("color=black:s=64x64:r={fps}:d=4,format=gray,geq=lum=N"), "-c:v", "ffv1", "-g", "30"]).arg(&file);
        finish(cmd).await.unwrap();
        file
    }

    #[tokio::test]
    #[ignore = "needs FFmpeg"]
    async fn live_pictures_show_exactly_the_chosen_frame() {
        let tools = Tools::for_tests();
        let folder = std::env::temp_dir().join(format!("loado-pictures-{}", std::process::id()));
        let target = folder.join("out");
        std::fs::create_dir_all(&target).unwrap();
        let brightness = async |name: String| {
            let mut cmd = ffmpeg(&tools, "ffmpeg");
            cmd.arg("-i").arg(target.join(name)).args(["-f", "rawvideo", "-pix_fmt", "gray", "-"]);
            finish(cmd).await.unwrap()[2000]
        };
        // The copy has 25 frames per second, the best version 25 and then 50.
        let frames = [0u32, 1, 37, 60, 99];
        let moments: Vec<f64> = frames.iter().map(|n| f64::from(*n) / 25.0).collect();
        for (fps, factor) in [(25, 1), (50, 2)] {
            let source = film(&tools, &folder, fps).await;
            write_some(&tools, &source, &target, &moments, 25.0, PictureKind::Png, |_| {}).await.unwrap();
            for (n, at) in frames.iter().zip(&moments) {
                let seen = u32::from(brightness(format!("Bild {}.png", stamp(*at))).await);
                assert!(seen.abs_diff(n * factor) < factor, "frame {n} at {fps} fps shows {seen}");
            }
        }
        // One per second, and all of them.
        let facts = Facts { codec: String::new(), width: 64, height: 64, fps: 25.0, duration: 4.0 };
        let source = film(&tools, &folder, 25).await;
        for (every, seen) in [(None, vec![(1, 0), (2, 1), (100, 99)]), (Some(1.0), vec![(1, 0), (2, 25), (4, 75)])] {
            write_all(&tools, &source, &target, &facts, every, PictureKind::Png, |f| assert!(f <= 1.0)).await.unwrap();
            for (n, expected) in seen {
                assert_eq!(brightness(format!("Bild {n:06}.png")).await, expected, "picture {n}, every {every:?}");
            }
        }
        // A moment behind the end gives the last frame.
        write_some(&tools, &film(&tools, &folder, 25).await, &target, &[9.0], 25.0, PictureKind::Png, |_| {}).await.unwrap();
        assert_eq!(brightness("Bild 00m09.000s.png".into()).await, 99);
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
