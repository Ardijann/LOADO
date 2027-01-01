//! Newer versions of LOADO itself (`updater` does the same for yt-dlp).
//!
//! LOADO only looks on its own whether there is one. It is installed when the
//! user says so, and never while something is being downloaded: the installer
//! ends LOADO, replaces it and starts it again.

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use tauri::{AppHandle, Emitter, Manager};

use crate::background;
use crate::downloads::Downloads;
use crate::error::AppError;
use crate::paths;
use crate::tools::Version;
use crate::updater;

const RELEASES: &str = "https://github.com/Ardijann/LOADO/releases";
const SUMS: &str = "SHA256SUMS.txt";
const EVENT: &str = "app:new-version";
const CHECK_INTERVAL: Duration = Duration::from_secs(12 * 60 * 60);
/// How soon it is tried again without a connection.
const LOOP_INTERVAL: Duration = Duration::from_secs(30 * 60);

#[derive(Default)]
pub struct NewVersion {
    found: Mutex<Option<String>>,
    /// Only one installation at a time.
    installing: tokio::sync::Mutex<()>,
}

impl NewVersion {
    pub fn found(&self) -> Option<String> {
        self.found.lock().unwrap().clone()
    }
}

/// Where the versions are. Development builds only look if a test tells them
/// where, so they never replace an installed LOADO.
fn releases() -> Option<String> {
    if cfg!(debug_assertions) { std::env::var("LOADO_TEST_RELEASES").ok() } else { Some(RELEASES.into()) }
}

fn folder(app: &AppHandle) -> Result<PathBuf, AppError> {
    Ok(paths::data_dir(app)?.join("update"))
}

/// Looks now and then for as long as LOADO runs.
pub async fn background_loop(app: AppHandle) {
    let state = app.state::<NewVersion>();
    let mut last: Option<Instant> = None;
    loop {
        // The installer that brought this version is no longer needed.
        if let (Ok(_guard), Ok(folder)) = (state.installing.try_lock(), folder(&app)) {
            let _ = std::fs::remove_dir_all(folder);
        }
        if last.is_none_or(|t| t.elapsed() >= CHECK_INTERVAL) {
            match check(&app).await {
                Ok(_) => last = Some(Instant::now()),
                Err(e) => eprintln!("[loado] looking for a new version failed: {e}"),
            }
        }
        tokio::time::sleep(LOOP_INTERVAL).await;
    }
}

/// The newest version, if it is newer than this one.
pub async fn check(app: &AppHandle) -> Result<Option<String>, AppError> {
    let Some(releases) = releases() else { return Ok(None) };
    let tag = updater::latest_tag(&releases).await?;
    let found = newer(&tag, &app.package_info().version.to_string());
    *app.state::<NewVersion>().found.lock().unwrap() = found.clone();
    let _ = app.emit(EVENT, &found);
    Ok(found)
}

/// "2.2.0" for the tag "v2.2.0", if that is newer than `current`.
fn newer(tag: &str, current: &str) -> Option<String> {
    let version = tag.strip_prefix('v')?;
    (Version::parse(version)? > Version::parse(current)?).then(|| version.to_string())
}

/// Downloads the newest version, checks it, and hands over to its installer.
pub async fn install(app: &AppHandle) -> Result<(), AppError> {
    let state = app.state::<NewVersion>();
    let _guard = state.installing.lock().await;
    let idle = || if app.state::<Downloads>().active_count() == 0 { Ok(()) } else { Err(AppError::DownloadsRunning) };
    idle()?;
    let (Some(version), Some(releases)) = (check(app).await?, releases()) else { return Ok(()) };

    let folder = folder(app)?;
    let _ = tokio::fs::remove_dir_all(&folder).await;
    tokio::fs::create_dir_all(&folder).await?;
    let name = format!("LOADO_{version}_x64-setup.exe");
    let installer = folder.join(&name);
    updater::fetch_checked(&format!("{releases}/download/v{version}"), &name, SUMS, &installer).await?;

    idle()?; // one may have been started in the meantime
    // Shows only its progress, keeps all settings, and starts LOADO again.
    std::process::Command::new(&installer).args(["/P", "/UPDATE", "/R"]).current_dir(std::env::temp_dir()).spawn()?;
    background::quit(app);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_newer_versions_are_offered() {
        let found = |tag| newer(tag, "2.1.9");
        assert_eq!(found("v2.1.10").as_deref(), Some("2.1.10"));
        assert_eq!(found("v3.0.0").as_deref(), Some("3.0.0"));
        for tag in ["v2.1.9", "v2.1.8", "v1.9.9", "2.2.0", "v2.2.0-beta", "latest", ""] {
            assert_eq!(found(tag), None, "{tag}");
        }
    }

    /// The published release has what `install` looks for.
    #[tokio::test]
    #[ignore = "network"]
    async fn live_release_can_be_fetched() {
        let tag = updater::latest_tag(RELEASES).await.unwrap();
        let name = format!("LOADO_{}_x64-setup.exe", newer(&tag, "0.0.1").unwrap());
        let file = std::env::temp_dir().join(format!("loado-new-version-{}.exe", std::process::id()));
        let result = updater::fetch_checked(&format!("{RELEASES}/download/{tag}"), &name, SUMS, &file).await;
        let _ = std::fs::remove_file(&file);
        result.unwrap();
    }
}
