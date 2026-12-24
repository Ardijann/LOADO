//! Local connection between the running app and the programs AIs use: the MCP
//! mode (`mcp`) and the terminal command (`cli`). It is a Windows named pipe
//! that only accepts connections from this computer.
//!
//! Requests go through the same code paths as clicks in the UI: links are
//! validated, downloads show up in the app's list and history. Files land in
//! the user's download folder or in a folder the user allowed (`folders`); a
//! requested file name is reduced to a plain name.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// One request per connection, one JSON line each way. An AI program may
/// still run the previous version's MCP mode after LOADO was updated, so
/// fields are only ever added, with a default.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "method", content = "params", rename_all = "camelCase")]
pub enum Request {
    Ping,
    Search { query: String, limit: u32 },
    Info { url: String },
    Download(Box<DownloadParams>),
    Status { id: String },
    /// Several at once; unknown ids are left out.
    StatusAll { ids: Vec<String> },
    List { status: String, query: Option<String>, limit: u32 },
    Cancel { id: String },
    Retry { id: String },
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DownloadParams {
    pub url: String,
    pub format: String,
    #[serde(default)]
    pub file_name: Option<String>,
    #[serde(default)]
    pub start: Option<String>,
    #[serde(default)]
    pub end: Option<String>,
    /// Full path of a folder other than the download folder.
    #[serde(default)]
    pub folder: Option<String>,
    /// For playlists: "all" or positions like "1-5,8". The answer is then a
    /// list of downloads instead of one.
    #[serde(default)]
    pub playlist_items: Option<String>,
    /// Download again even if the file is already there.
    #[serde(default)]
    pub again: bool,
    /// The AI program that asks, e.g. "Claude".
    #[serde(default)]
    pub client: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Response {
    Ok(Value),
    Error {
        code: String,
        message: String,
        /// Technical reason, if there is more to say than the message.
        #[serde(default)]
        detail: Option<String>,
    },
}

/// Per-user pipe name, so two Windows users never talk to each other's app.
pub fn pipe_name() -> String {
    if let Some(test) = crate::test_instance() {
        return format!(r"\\.\pipe\loado-test-{test}");
    }
    let user: String = std::env::var("USERNAME")
        .unwrap_or_default()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        .collect();
    format!(r"\\.\pipe\loado-{}", if user.is_empty() { "user" } else { &user })
}

/// Exists while an AI starts LOADO: tells the new app to stay in the
/// background. (Explorer, which starts it, can't pass arguments.)
pub fn quiet_start_pipe() -> String {
    format!("{}-quiet", pipe_name())
}

/// "1-3,7" → [1, 2, 3, 7]; "all" → everything up to `count`.
pub fn parse_positions(text: &str, count: usize) -> Option<Vec<usize>> {
    let text = text.trim().to_lowercase();
    if matches!(text.as_str(), "all" | "alle" | "*") {
        return Some((1..=count).collect());
    }
    let mut out = Vec::new();
    for part in text.split(',').map(str::trim).filter(|p| !p.is_empty()) {
        let (from, to) = match part.split_once('-') {
            Some((a, b)) => (a.trim().parse().ok()?, if b.trim().is_empty() { count } else { b.trim().parse().ok()? }),
            None => {
                let n: usize = part.parse().ok()?;
                (n, n)
            }
        };
        if from == 0 || to < from {
            return None;
        }
        out.extend((from..=to.min(count)).filter(|n| !out.contains(n)).collect::<Vec<_>>());
    }
    (!out.is_empty()).then_some(out)
}

// ------------------------------------------------------------- app side

#[cfg(windows)]
pub mod server {
    use std::path::Path;

    use tauri::{AppHandle, Manager};
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
    use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};

    use super::*;
    use crate::clip::Section;
    use crate::downloads::{self, DownloadItem, DownloadRequest, Downloads, Origin, Source, Status};
    use crate::error::{AppError, ErrorInfo};
    use crate::folders;
    use crate::infocache::InfoCache;
    use crate::media::Media;
    use crate::platform::{self, MediaLink};
    use crate::preset::Preset;
    use crate::settings::SettingsStore;
    use crate::tools::Tools;
    use crate::search;

    /// Far more than any request needs.
    const MAX_REQUEST_BYTES: u64 = 1024 * 1024;

    /// Accepts connections until the app exits.
    pub async fn serve(app: AppHandle) {
        let name = pipe_name();
        let options = || {
            let mut o = ServerOptions::new();
            o.reject_remote_clients(true);
            o
        };
        // first_pipe_instance: never attach to a pipe some other process owns.
        let mut server = match options().first_pipe_instance(true).create(&name) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("[loado] AI connection unavailable: {e}");
                return;
            }
        };
        loop {
            if server.connect().await.is_err() {
                // The other side was gone again before it was accepted.
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
                let _ = server.disconnect();
                continue;
            }
            let client = server;
            server = loop {
                match options().create(&name) {
                    Ok(s) => break s,
                    Err(e) => {
                        eprintln!("[loado] AI connection: {e}");
                        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
                    }
                }
            };
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                let _ = handle_connection(app, client).await;
            });
        }
    }

    async fn handle_connection(app: AppHandle, pipe: NamedPipeServer) -> std::io::Result<()> {
        let (reader, mut writer) = tokio::io::split(pipe);
        let mut lines = BufReader::new(reader.take(MAX_REQUEST_BYTES)).lines();
        if let Some(line) = lines.next_line().await? {
            let response = match serde_json::from_str::<Request>(&line) {
                Ok(req) => match handle(&app, req).await {
                    Ok(v) => Response::Ok(v),
                    Err(e) => {
                        let ErrorInfo { code, detail } = ErrorInfo::from(&e);
                        Response::Error { code, message: e.message(), detail }
                    }
                },
                Err(e) => Response::Error { code: "bad_request".into(), message: e.to_string(), detail: None },
            };
            let mut out = serde_json::to_vec(&response)?;
            out.push(b'\n');
            writer.write_all(&out).await?;
            writer.flush().await?;
        }
        Ok(())
    }

    async fn handle(app: &AppHandle, req: Request) -> Result<Value, AppError> {
        if !matches!(req, Request::Ping) && !app.state::<SettingsStore>().get().ai_access {
            return Err(AppError::AiDisabled);
        }
        let tools = app.state::<Tools>().inner().clone();
        let downloads = app.state::<Downloads>();
        let find = |id: &str| downloads.get(id).ok_or_else(|| AppError::NotFound(id.to_string()));

        match req {
            Request::Ping => Ok(json!({ "version": app.package_info().version.to_string() })),

            Request::Search { query, limit } => Ok(serde_json::to_value(search::youtube(&tools, &query, limit).await?)?),

            Request::Info { url } => {
                let link = platform::parse_link(&url)?;
                let info = app.state::<InfoCache>().get(&tools, &link).await?;
                let mut value = serde_json::to_value(Media::from_ytdlp(&info, &link)?)?;
                if let (Some(list), Some(v)) = (platform::playlist_of(&link), value.as_object_mut()) {
                    v.insert("playlistUrl".into(), list.into());
                }
                Ok(value)
            }

            Request::Download(params) => download(app, *params).await,

            Request::Status { id } => Ok(serde_json::to_value(find(&id)?)?),

            Request::StatusAll { ids } => Ok(serde_json::to_value(ids.iter().filter_map(|id| downloads.get(id)).collect::<Vec<_>>())?),

            Request::List { status, query, limit } => {
                let q = query.unwrap_or_default().to_lowercase();
                let mut items: Vec<DownloadItem> = downloads
                    .list()
                    .into_iter()
                    .filter(|i| match status.as_str() {
                        "active" => i.status.is_active(),
                        "done" => i.status == Status::Done,
                        "failed" => matches!(i.status, Status::Failed | Status::Canceled),
                        _ => true,
                    })
                    .filter(|i| {
                        q.is_empty()
                            || i.title.to_lowercase().contains(&q)
                            || i.url.to_lowercase().contains(&q)
                            || i.uploader.as_deref().unwrap_or_default().to_lowercase().contains(&q)
                            || i.file_path.as_deref().and_then(|p| Path::new(p).file_name()).is_some_and(|n| n.to_string_lossy().to_lowercase().contains(&q))
                    })
                    .collect();
                items.sort_by_key(|i| std::cmp::Reverse(i.finished_at.unwrap_or(i.created_at)));
                items.truncate(limit.clamp(1, 100) as usize);
                Ok(serde_json::to_value(items)?)
            }

            Request::Cancel { id } => {
                let item = find(&id)?;
                downloads.cancel(app, &id);
                Ok(json!({ "canceled": item.status.is_active() }))
            }

            Request::Retry { id } => {
                downloads.retry(app, &id)?;
                Ok(serde_json::to_value(find(&id)?)?)
            }
        }
    }

    /// Queues what was asked for and answers right away; the platform is only
    /// asked once the download runs.
    async fn download(app: &AppHandle, p: DownloadParams) -> Result<Value, AppError> {
        let downloads = app.state::<Downloads>();
        let preset = Preset::from_name(&p.format).ok_or(AppError::UnknownFormat(p.format))?;
        let section = Section::from_input(p.start.as_deref(), p.end.as_deref())?;
        let link = platform::parse_link(&p.url)?;
        let client = p.client.map(|c| c.chars().filter(|c| !c.is_control()).take(40).collect::<String>()).filter(|c| !c.trim().is_empty());
        let folder = match p.folder.as_deref().map(str::trim).filter(|f| !f.is_empty()) {
            Some(f) => {
                let folder = folders::allow(app, f, client.as_deref().unwrap_or("Eine KI")).await?;
                (folder != downloads::target_dir(app)?).then_some(folder)
            }
            None => None,
        };
        let mut origin = Origin { source: Source::Ai, client, folder, custom_target: None };

        if let Some(items) = p.playlist_items.as_deref().map(str::trim).filter(|i| !i.is_empty()) {
            return playlist(app, &link, items, preset, origin, p.again).await;
        }

        if let Some(name) = p.file_name.as_deref().map(str::trim).filter(|n| !n.is_empty()) {
            // A plain name in the folder; separators and ".." are stripped.
            let dir = origin.folder.clone().map_or_else(|| downloads::target_dir(app), Ok)?;
            origin.custom_target = downloads::custom_target_from(&dir.join(downloads::sanitize_file_name(name)));
        }
        let request = DownloadRequest { url: link.url, preset, title: None, uploader: None, thumbnail: None, section, playlist_item: None };
        if let Some(same) = downloads.find_same(&request, &origin).filter(|_| !p.again) {
            return existing(&same);
        }
        Ok(serde_json::to_value(downloads.start(app, request, origin)?)?)
    }

    /// A download that needn't start again because the file is there already
    /// (or on its way).
    fn existing(item: &DownloadItem) -> Result<Value, AppError> {
        let mut v = serde_json::to_value(item)?;
        v["existing"] = true.into();
        Ok(v)
    }

    async fn playlist(app: &AppHandle, link: &MediaLink, positions: &str, preset: Preset, mut origin: Origin, again: bool) -> Result<Value, AppError> {
        // A video link that belongs to a playlist: the playlist is meant.
        let link = match platform::playlist_of(link) {
            Some(url) => platform::parse_link(&url)?,
            None => link.clone(),
        };
        let info = app.state::<InfoCache>().get(app.state::<Tools>().inner(), &link).await?;
        let Media::Playlist(list) = Media::from_ytdlp(&info, &link)? else {
            return Err(AppError::Internal("Der Link führt zu einem einzelnen Video, nicht zu einer Playlist (playlist_items weglassen).".into()));
        };
        let last = list.entries.last().map_or(0, |e| e.index as usize);
        let wanted = parse_positions(positions, last)
            .ok_or_else(|| AppError::Internal(format!("playlist_items „{positions}“ ist ungültig (z. B. „all“ oder „1-5,8“; die Playlist hat {last} Einträge).")))?;
        origin.folder = Some(list_folder(app, &origin, &list.title)?);

        let downloads = app.state::<Downloads>();
        let mut items = Vec::new();
        let mut new = Vec::new();
        for e in list.entries.iter().filter(|e| wanted.contains(&(e.index as usize))) {
            let request = DownloadRequest {
                url: e.url.clone(),
                preset,
                title: Some(e.title.clone()),
                uploader: e.uploader.clone(),
                thumbnail: e.thumbnail.clone(),
                section: None,
                playlist_item: e.item,
            };
            match downloads.find_same(&request, &origin).filter(|_| !again) {
                Some(same) => items.push(existing(&same)?),
                None => new.push(request),
            }
        }
        for item in downloads.start_all(app, new, origin)? {
            items.push(serde_json::to_value(item)?);
        }
        Ok(json!({ "playlist": list.title, "items": items }))
    }

    /// Videos of a playlist go into a folder named after it.
    fn list_folder(app: &AppHandle, origin: &Origin, title: &str) -> Result<std::path::PathBuf, AppError> {
        let base = origin.folder.clone().map_or_else(|| downloads::target_dir(app), Ok)?;
        Ok(base.join(downloads::sanitize_file_name(title)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wire_format_stays_compatible() {
        // As version 1.3 sends it.
        let old = json!({ "method": "download", "params": { "url": "https://youtu.be/x", "format": "mp3", "file_name": null, "start": "1:20", "end": null } });
        let Request::Download(p) = serde_json::from_value(old).unwrap() else { panic!() };
        assert_eq!((p.format.as_str(), p.start.as_deref(), p.again, p.folder), ("mp3", Some("1:20"), false, None));
        assert_eq!(serde_json::to_value(Request::Ping).unwrap()["method"], "ping");
        let old: Response = serde_json::from_value(json!({ "Error": { "code": "x", "message": "y" } })).or_else(|_| serde_json::from_value(json!({ "error": { "code": "x", "message": "y" } }))).unwrap();
        assert!(matches!(old, Response::Error { detail: None, .. }));
    }

    #[test]
    fn pipe_name_is_local_and_clean() {
        let name = pipe_name();
        assert!(name.starts_with(r"\\.\pipe\loado-"));
        assert!(!name[r"\\.\pipe\".len()..].contains('\\'));
    }

    #[test]
    fn reads_playlist_positions() {
        assert_eq!(parse_positions("all", 3), Some(vec![1, 2, 3]));
        assert_eq!(parse_positions("1-3, 7,2", 10), Some(vec![1, 2, 3, 7]));
        assert_eq!(parse_positions("8-", 10), Some(vec![8, 9, 10]));
        assert_eq!(parse_positions("1-1000000000", 4), Some(vec![1, 2, 3, 4]));
        for bad in ["", "0", "3-1", "x", "20"] {
            assert_eq!(parse_positions(bad, 10), None, "{bad}");
        }
    }
}
