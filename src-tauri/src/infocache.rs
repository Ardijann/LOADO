//! Remembers what yt-dlp found out about a video.
//!
//! Asking a platform about a video takes several seconds. The preview, the
//! player, the transcript and the download all need the same answer, so it is
//! asked for once and reused (`--load-info-json`). The media links in the
//! answer expire after some hours; entries are dropped long before that, and
//! a download that fails anyway forgets the entry and asks again.

use std::collections::HashMap;
use std::future::Future;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::error::AppError;
use crate::platform::{self, MediaLink};
use crate::tools::Tools;
use crate::ytdlp;

const TTL: Duration = Duration::from_secs(30 * 60);
/// Each entry is up to a few MB.
const MAX_ENTRIES: usize = 10;

struct Entry {
    keys: Vec<String>,
    at: Instant,
    info: Arc<Value>,
}

#[derive(Default)]
pub struct InfoCache {
    entries: Mutex<Vec<Entry>>,
    /// Lets a second request for the same video wait for the first one.
    running: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
}

impl InfoCache {
    /// yt-dlp's JSON for a link, from memory if it was asked for recently.
    pub async fn get(&self, tools: &Tools, link: &MediaLink) -> Result<Arc<Value>, AppError> {
        self.get_with(link, || ytdlp::dump_json(tools, link)).await
    }

    async fn get_with<F, Fut>(&self, link: &MediaLink, fetch: F) -> Result<Arc<Value>, AppError>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = Result<Value, AppError>>,
    {
        let key = platform::media_key(link);
        if let Some(hit) = self.lookup(&key) {
            return Ok(hit);
        }
        let gate = self.running.lock().unwrap().entry(key.clone()).or_default().clone();
        let guard = gate.lock().await;
        if let Some(hit) = self.lookup(&key) {
            return Ok(hit);
        }
        let result = fetch().await.map(Arc::new);
        if let Ok(info) = &result
            && is_reusable(info)
        {
            self.insert(key.clone(), info.clone());
        }
        drop(guard);
        self.running.lock().unwrap().remove(&key);
        result
    }

    fn lookup(&self, key: &str) -> Option<Arc<Value>> {
        let mut entries = self.entries.lock().unwrap();
        entries.retain(|e| e.at.elapsed() < TTL);
        entries.iter().find(|e| e.keys.iter().any(|k| k == key)).map(|e| e.info.clone())
    }

    fn insert(&self, key: String, info: Arc<Value>) {
        // The page's own address may differ from the link that was used.
        let page = info.get("webpage_url").and_then(Value::as_str).and_then(|u| platform::parse_link(u).ok()).map(|l| platform::media_key(&l));
        let mut keys = vec![key];
        keys.extend(page.filter(|p| *p != keys[0]));
        let mut entries = self.entries.lock().unwrap();
        entries.retain(|e| !e.keys.iter().any(|k| keys.contains(k)));
        entries.insert(0, Entry { keys, at: Instant::now(), info });
        entries.truncate(MAX_ENTRIES);
    }

    pub fn forget(&self, link: &MediaLink) {
        let key = platform::media_key(link);
        self.entries.lock().unwrap().retain(|e| !e.keys.contains(&key));
    }
}

/// Only complete answers about a single, finished video are worth keeping.
fn is_reusable(info: &Value) -> bool {
    let playlist = matches!(info.get("_type").and_then(Value::as_str), Some("playlist" | "multi_video"));
    let live = matches!(info.get("live_status").and_then(Value::as_str), Some("is_live" | "is_upcoming" | "post_live"));
    !playlist && !live && info.get("formats").and_then(Value::as_array).is_some_and(|f| !f.is_empty())
}

/// Writes an answer to a file for `--load-info-json`. `for_ffmpeg`: clips are
/// fetched by FFmpeg, which needs plain links instead of pieces.
pub async fn write_file(info: &Value, path: &Path, for_ffmpeg: bool) -> Result<(), AppError> {
    let bytes = if for_ffmpeg { serde_json::to_vec(&plain_links(info.clone()))? } else { serde_json::to_vec(info)? };
    tokio::fs::write(path, bytes).await?;
    Ok(())
}

/// Undoes YouTube's "dashy" split: the pieces are ranges of one plain file.
fn plain_links(mut info: Value) -> Value {
    for f in info.get_mut("formats").and_then(Value::as_array_mut).into_iter().flatten() {
        let Some(f) = f.as_object_mut() else { continue };
        let split = f.get("protocol").and_then(Value::as_str) == Some("http_dash_segments");
        let plain = f.get("url").and_then(Value::as_str).is_some_and(|u| u.contains("googlevideo.com/videoplayback"));
        if split && plain {
            f.remove("fragments");
            f.insert("protocol".into(), "https".into());
        }
    }
    info
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::atomic::{AtomicU32, Ordering};

    fn video(id: &str) -> Value {
        json!({ "id": id, "webpage_url": format!("https://www.youtube.com/watch?v={id}"), "formats": [{ "url": "https://x" }] })
    }

    #[tokio::test]
    async fn asks_once_per_video() {
        let cache = InfoCache::default();
        let calls = AtomicU32::new(0);
        let fetch = || async {
            calls.fetch_add(1, Ordering::SeqCst);
            tokio::time::sleep(Duration::from_millis(30)).await;
            Ok(video("aaaaaaaaaaa"))
        };
        let short = platform::parse_link("https://youtu.be/aaaaaaaaaaa").unwrap();
        let long = platform::parse_link("https://www.youtube.com/watch?v=aaaaaaaaaaa&t=9").unwrap();
        let (a, b) = tokio::join!(cache.get_with(&short, fetch), cache.get_with(&long, fetch));
        assert_eq!(a.unwrap()["id"], b.unwrap()["id"]);
        assert_eq!(calls.load(Ordering::SeqCst), 1, "parallel requests share one answer");
        cache.get_with(&short, fetch).await.unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        cache.forget(&long);
        cache.get_with(&short, fetch).await.unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 2, "forgotten entries are asked for again");
        assert!(cache.running.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn failures_and_live_streams_are_not_kept() {
        let cache = InfoCache::default();
        let link = platform::parse_link("https://youtu.be/bbbbbbbbbbb").unwrap();
        assert!(cache.get_with(&link, || async { Err(AppError::Timeout) }).await.is_err());
        let live = json!({ "id": "b", "live_status": "is_live", "formats": [{}] });
        cache.get_with(&link, || async { Ok(live) }).await.unwrap();
        assert!(cache.entries.lock().unwrap().is_empty());
        for i in 0..15 {
            cache.insert(format!("k{i}"), Arc::new(json!({})));
        }
        assert_eq!(cache.entries.lock().unwrap().len(), MAX_ENTRIES);
    }

    #[test]
    fn ffmpeg_gets_plain_links() {
        let info = json!({ "formats": [
            { "format_id": "299", "protocol": "http_dash_segments", "url": "https://rr1.googlevideo.com/videoplayback?x", "fragments": [1, 2] },
            { "format_id": "dash", "protocol": "http_dash_segments", "url": "https://other/manifest.mpd", "fragments": [1] }
        ]});
        let out = plain_links(info);
        assert_eq!(out["formats"][0]["protocol"], "https");
        assert!(out["formats"][0].get("fragments").is_none());
        assert_eq!(out["formats"][1]["protocol"], "http_dash_segments");
    }
}
