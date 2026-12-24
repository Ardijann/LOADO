//! Where LOADO keeps its own files.
//!
//! A test instance (`LOADO_TEST_INSTANCE`, development builds only) gets its
//! own folder, so tests never see or change the user's settings and history.

use std::path::PathBuf;

use tauri::{AppHandle, Manager};

fn test_root() -> Option<PathBuf> {
    crate::test_instance().map(|name| std::env::temp_dir().join(format!("loado-test-{}", name.to_ascii_lowercase())))
}

/// Settings.
pub fn config_dir(app: &AppHandle) -> tauri::Result<PathBuf> {
    test_root().map_or_else(|| app.path().app_config_dir(), Ok)
}

/// History, yt-dlp copy, unfinished downloads.
pub fn data_dir(app: &AppHandle) -> tauri::Result<PathBuf> {
    test_root().map_or_else(|| app.path().app_local_data_dir(), Ok)
}

pub fn cache_dir(app: &AppHandle) -> tauri::Result<PathBuf> {
    test_root().map_or_else(|| app.path().app_cache_dir(), |r| Ok(r.join("cache")))
}
