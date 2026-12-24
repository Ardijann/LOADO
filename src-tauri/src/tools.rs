//! Locations of the external tools (yt-dlp, FFmpeg, Deno).
//!
//! They come with LOADO. Newer versions of yt-dlp are put into the app's data
//! folder (see `updater`); the newest one is used.

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

use tauri::{AppHandle, Manager};

use crate::error::AppError;
use crate::paths;

const YT_DLP: &str = "yt-dlp";

/// A yt-dlp version: a date, sometimes with a further number.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(Vec<u32>);

impl Version {
    pub fn parse(text: &str) -> Option<Self> {
        let parts: Option<Vec<u32>> = text.trim().split('.').map(|p| p.parse().ok()).collect();
        parts.filter(|p| p.len() >= 3).map(Self)
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, part) in self.0.iter().enumerate() {
            if i == 0 { write!(f, "{part}")? } else { write!(f, ".{part:02}")? }
        }
        Ok(())
    }
}

#[derive(Debug, Clone)]
struct YtDlp {
    folder: PathBuf,
    version: Option<Version>,
}

#[derive(Debug, Clone)]
pub struct Tools {
    /// Changes when a newer version has been installed.
    yt_dlp: Arc<RwLock<YtDlp>>,
    pub ffmpeg_dir: PathBuf,
    pub deno: PathBuf,
    pub cache_dir: PathBuf,
    /// Writable folder for newer versions of yt-dlp.
    pub tools_dir: PathBuf,
}

impl Tools {
    pub fn resolve(app: &AppHandle) -> Result<Self, AppError> {
        let bin = app.path().resource_dir()?.join("binaries");
        Ok(Self::in_dir(&bin, paths::cache_dir(app)?.join(YT_DLP), paths::data_dir(app)?.join("tools")))
    }

    pub fn in_dir(bin: &Path, cache_dir: PathBuf, tools_dir: PathBuf) -> Self {
        Self {
            yt_dlp: Arc::new(RwLock::new(newest(bin, &tools_dir))),
            ffmpeg_dir: bin.join("ffmpeg"),
            deno: bin.join(exe("deno")),
            cache_dir,
            tools_dir,
        }
    }

    #[cfg(test)]
    pub fn for_tests() -> Self {
        let temp = std::env::temp_dir();
        Self::in_dir(&Path::new(env!("CARGO_MANIFEST_DIR")).join("binaries"), temp.join("loado-test-cache"), temp.join("loado-test-tools"))
    }

    pub fn yt_dlp(&self) -> PathBuf {
        self.yt_dlp.read().unwrap().folder.join(exe(YT_DLP))
    }

    pub fn yt_dlp_version(&self) -> Option<Version> {
        self.yt_dlp.read().unwrap().version.clone()
    }

    /// Moves a checked version to its place and uses it from now on. The old
    /// one stays until the next start, because it may be running.
    pub fn adopt(&self, from: &Path, version: &Version) -> Result<(), AppError> {
        let folder = self.tools_dir.join(format!("{YT_DLP}-{version}"));
        let _ = std::fs::remove_dir_all(&folder);
        // A virus scanner may still be looking at the new files.
        let mut tries = 0;
        while let Err(e) = std::fs::rename(from, &folder) {
            tries += 1;
            if tries == 20 {
                return Err(e.into());
            }
            std::thread::sleep(std::time::Duration::from_millis(250));
        }
        *self.yt_dlp.write().unwrap() = YtDlp { folder, version: Some(version.clone()) };
        Ok(())
    }

    /// Fails with a clear message if a tool is missing (e.g. a broken install).
    pub fn ensure(&self) -> Result<(), AppError> {
        for (name, path) in [(YT_DLP, self.yt_dlp()), ("FFmpeg", self.ffmpeg_dir.join(exe("ffmpeg"))), ("Deno", self.deno.clone())] {
            if !path.is_file() {
                return Err(AppError::ToolMissing(format!("{name} nicht gefunden: {}", path.display())));
            }
        }
        Ok(())
    }
}

/// The newest yt-dlp: the one that came with LOADO, or one from an update.
/// Updates that aren't needed any more are deleted.
fn newest(bin: &Path, tools_dir: &Path) -> YtDlp {
    let bundled = bin.join(YT_DLP);
    let version = std::fs::read_to_string(bundled.join("VERSION")).ok().and_then(|v| Version::parse(&v));
    let mut best = YtDlp { folder: bundled, version };
    let mut old = vec![tools_dir.join("new")];
    for folder in std::fs::read_dir(tools_dir).into_iter().flatten().flatten().map(|e| e.path()) {
        let version = folder.file_name().and_then(|n| Version::parse(n.to_str()?.strip_prefix("yt-dlp-")?));
        let Some(version) = version else { continue };
        if folder.join(exe(YT_DLP)).is_file() && Some(&version) > best.version.as_ref() {
            let previous = std::mem::replace(&mut best, YtDlp { folder, version: Some(version) });
            old.push(previous.folder);
        } else {
            old.push(folder);
        }
    }
    for folder in old.iter().filter(|f| f.starts_with(tools_dir)) {
        let _ = std::fs::remove_dir_all(folder);
    }
    // Up to 2.0 there was one file that updated itself.
    let _ = std::fs::remove_file(tools_dir.join(exe(YT_DLP)));
    let _ = std::fs::remove_file(tools_dir.join("bundled.json"));
    best
}

pub fn exe(name: &str) -> String {
    if cfg!(windows) { format!("{name}.exe") } else { name.to_string() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_as_dates() {
        let v = |t: &str| Version::parse(t).unwrap();
        assert!(v("2026.12.12") > v("2026.09.30") && v("2026.12.12.1") > v("2026.12.12"));
        assert_eq!(v("2026.09.03\n").to_string(), "2026.09.03");
        assert!(Version::parse("latest").is_none() && Version::parse("../2026.1.1").is_none());
    }

    #[test]
    fn uses_the_newest_and_tidies_up() {
        let dir = std::env::temp_dir().join(format!("loado-tools-{}", std::process::id()));
        let (bin, own) = (dir.join("bin"), dir.join("tools"));
        let add = |folder: PathBuf| {
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(folder.join(exe(YT_DLP)), "x").unwrap();
        };
        add(bin.join(YT_DLP));
        std::fs::write(bin.join(YT_DLP).join("VERSION"), "2026.10.01").unwrap();
        for v in ["2026.09.01", "2026.12.01", "2026.11.01"] {
            add(own.join(format!("yt-dlp-{v}")));
        }
        std::fs::create_dir_all(own.join("yt-dlp-2027.01.01")).unwrap(); // broken: no program
        std::fs::write(own.join(exe(YT_DLP)), "old single file").unwrap();

        let tools = Tools::in_dir(&bin, dir.join("cache"), own.clone());
        assert_eq!(tools.yt_dlp(), own.join("yt-dlp-2026.12.01").join(exe(YT_DLP)));
        assert_eq!(std::fs::read_dir(&own).unwrap().count(), 1);

        // LOADO itself brings a newer one.
        std::fs::write(bin.join(YT_DLP).join("VERSION"), "2027.02.01").unwrap();
        let tools = Tools::in_dir(&bin, dir.join("cache"), own.clone());
        assert_eq!(tools.yt_dlp(), bin.join(YT_DLP).join(exe(YT_DLP)));
        assert_eq!(std::fs::read_dir(&own).unwrap().count(), 0);

        // An update is used at once.
        add(own.join("new"));
        tools.clone().adopt(&own.join("new"), &Version::parse("2027.03.01").unwrap()).unwrap();
        assert!(tools.yt_dlp().is_file() && tools.yt_dlp().starts_with(&own));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
