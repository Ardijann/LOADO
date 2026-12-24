//! User settings, stored as settings.json in the app's config folder.

use std::path::PathBuf;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::store;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FileName {
    #[default]
    Title,
    TitleChannel,
    ChannelTitle,
}

impl FileName {
    /// yt-dlp output template (without folder).
    pub fn template(self) -> &'static str {
        match self {
            FileName::Title => "%(title).150B.%(ext)s",
            FileName::TitleChannel => "%(title).120B - %(channel,uploader|Unbekannt).40B.%(ext)s",
            FileName::ChannelTitle => "%(channel,uploader|Unbekannt).40B - %(title).120B.%(ext)s",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// Target folder; `None` means the system Downloads folder.
    pub download_dir: Option<String>,
    pub file_name: FileName,
    pub theme: Theme,
    pub clipboard_detection: bool,
    /// Whether AIs may use LOADO (via MCP or the terminal command).
    pub ai_access: bool,
    /// Folders AIs may save into besides the download folder.
    pub ai_folders: Vec<String>,
    /// Closing the window keeps LOADO running next to the clock.
    pub keep_running: bool,
    /// The message about the above was shown once.
    pub background_explained: bool,
    /// Start (hidden) when the user signs in to Windows.
    pub autostart: bool,
    /// Tell the user when their downloads are done and LOADO isn't in front.
    pub notifications: bool,
    /// `loado` is available in terminals.
    pub terminal_command: bool,
    /// AI programs the user connected; restored after LOADO was updated.
    pub connected_clients: Vec<String>,
    /// Version that ran last, to notice updates.
    pub last_version: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            download_dir: None,
            file_name: FileName::Title,
            theme: Theme::System,
            clipboard_detection: true,
            ai_access: true,
            ai_folders: Vec::new(),
            keep_running: true,
            background_explained: false,
            autostart: false,
            notifications: true,
            terminal_command: false,
            connected_clients: Vec::new(),
            last_version: None,
        }
    }
}

pub struct SettingsStore {
    path: PathBuf,
    data: Mutex<Settings>,
}

impl SettingsStore {
    pub fn load(path: PathBuf) -> Self {
        let data = store::read_json(&path).unwrap_or_default();
        Self { path, data: Mutex::new(data) }
    }

    pub fn get(&self) -> Settings {
        self.data.lock().unwrap().clone()
    }

    /// Applies a change and persists it.
    pub fn update(&self, f: impl FnOnce(&mut Settings)) -> std::io::Result<Settings> {
        let mut data = self.data.lock().unwrap();
        let mut next = data.clone();
        f(&mut next);
        store::write_json(&self.path, &next)?;
        *data = next.clone();
        Ok(next)
    }

    /// The configured folder if it still exists.
    pub fn custom_download_dir(&self) -> Option<PathBuf> {
        self.get().download_dir.map(PathBuf::from).filter(|p| p.is_dir())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_fields_use_defaults() {
        let s: Settings = serde_json::from_str(r#"{ "theme": "dark" }"#).unwrap();
        assert_eq!(s.theme, Theme::Dark);
        assert!(s.clipboard_detection);
        assert_eq!(s.file_name, FileName::Title);
    }

    #[test]
    fn update_persists() {
        let path = std::env::temp_dir().join(format!("loado-settings-{}.json", std::process::id()));
        let store = SettingsStore::load(path.clone());
        store.update(|s| s.file_name = FileName::ChannelTitle).unwrap();
        assert_eq!(SettingsStore::load(path.clone()).get().file_name, FileName::ChannelTitle);
        std::fs::remove_file(path).unwrap();
    }
}
