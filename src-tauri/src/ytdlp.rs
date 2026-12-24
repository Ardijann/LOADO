//! Running yt-dlp.
//!
//! yt-dlp is always started directly (never through a shell) with a fixed set
//! of base arguments, and the link is passed after `--` so it can never be
//! read as an option.

use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use tokio::process::Command;

use crate::error::AppError;
use crate::platform::{self, MediaLink, Platform};
use crate::process::ProcessTree;
use crate::tools::{Tools, Version};

const ANALYZE_TIMEOUT: Duration = Duration::from_secs(90);
/// Most entries of a playlist or channel that are listed.
pub const MAX_PLAYLIST_ENTRIES: u32 = 500;

/// For every kind of transfer.
pub const TRANSFER_ARGS: &[&str] = &[
    "--quiet", "--progress", "--newline", "--no-simulate", "--no-mtime", // what is printed and stored
    "--no-playlist", "--socket-timeout", "30", "--retries", "5", "--fragment-retries", "10",
];

/// A program without a window whose output is read, and that ends with us.
pub fn quiet_command(program: &Path) -> Command {
    let mut cmd = Command::new(program);
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// A yt-dlp command with LOADO's base configuration.
pub fn command(tools: &Tools) -> Command {
    let mut cmd = quiet_command(&tools.yt_dlp());
    cmd.arg("--ignore-config") // never pick up a user's global yt-dlp config
        .arg("--no-colors")
        .args(["--encoding", "utf-8"])
        .arg("--ffmpeg-location")
        .arg(&tools.ffmpeg_dir)
        .arg("--js-runtimes")
        .arg(format!("deno:{}", tools.deno.display()))
        .arg("--cache-dir")
        .arg(&tools.cache_dir)
        .env("PYTHONUTF8", "1")
        .env("PYTHONIOENCODING", "utf-8");
    cmd
}

/// Extraction arguments that depend on the site.
pub fn site_args(platform: Platform) -> &'static [&'static str] {
    match platform {
        // Offers files in pieces, which are fetched in parallel (faster, and
        // not slowed down by YouTube's limit per connection).
        Platform::YouTube => &["--extractor-args", "youtube:formats=dashy"],
        Platform::Vimeo => &["--referer", "https://vimeo.com/"],
        // Unknown sites only through an extractor written for them. The
        // generic one would fetch and search any page a link points to.
        Platform::Other => &["--use-extractors", "default,-generic"],
        _ => &[],
    }
}

/// The version a yt-dlp program says it has; `None` if it doesn't start.
pub async fn version_of(program: &Path) -> Option<Version> {
    let mut cmd = quiet_command(program);
    cmd.args(["--ignore-config", "--version"]);
    let child = cmd.spawn().ok()?;
    let _tree = ProcessTree::attach(&child).ok()?;
    let out = tokio::time::timeout(Duration::from_secs(60), child.wait_with_output()).await.ok()?.ok()?;
    Version::parse(&String::from_utf8_lossy(&out.stdout)).filter(|_| out.status.success())
}

/// Fetches metadata for a video, or the entry list of a playlist, as yt-dlp's
/// JSON. Use `InfoCache::get` instead unless a fresh answer is needed.
pub async fn dump_json(tools: &Tools, link: &MediaLink) -> Result<serde_json::Value, AppError> {
    let range = format!("1:{MAX_PLAYLIST_ENTRIES}");
    let mut args = vec!["--no-playlist", "--playlist-items", &range];
    args.extend(site_args(link.platform));
    run_json(tools, &args, &platform::fetch_url(link)).await.map(unwrap_single)
}

/// Posts (X, Instagram, …) come as a list even if they hold just one video.
fn unwrap_single(mut json: serde_json::Value) -> serde_json::Value {
    let is_list = json.get("_type").and_then(|t| t.as_str()) == Some("playlist");
    if let Some([entry]) = json.get_mut("entries").and_then(|e| e.as_array_mut()).map(Vec::as_mut_slice)
        && is_list
        && entry.get("formats").is_some()
    {
        return entry.take();
    }
    json
}

pub async fn run_json(tools: &Tools, extra: &[&str], target: &str) -> Result<serde_json::Value, AppError> {
    tools.ensure()?;
    let mut cmd = command(tools);
    cmd.args(["--dump-single-json", "--flat-playlist"])
        .args(extra)
        .args(["--socket-timeout", "20"])
        .arg("--")
        .arg(target);

    let child = cmd.spawn()?;
    // Dropping the tree (e.g. on timeout) ends yt-dlp and all its children.
    let _tree = ProcessTree::attach(&child)?;
    let output = tokio::time::timeout(ANALYZE_TIMEOUT, child.wait_with_output())
        .await
        .map_err(|_| AppError::Timeout)??;

    let stderr = String::from_utf8_lossy(&output.stderr);
    if cfg!(debug_assertions) && !stderr.trim().is_empty() {
        eprintln!("[yt-dlp] {}", stderr.trim());
    }
    if !output.status.success() {
        return Err(AppError::from_ytdlp(&stderr));
    }
    Ok(serde_json::from_slice(&output.stdout)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Real network test against YouTube and TikTok. Run with:
    /// `cargo test -- --ignored live_`
    #[tokio::test]
    #[ignore]
    async fn live_analyze_youtube_and_tiktok() {
        let tools = Tools::for_tests();
        for url in ["https://www.youtube.com/watch?v=jNQXAC9IVRw", "https://www.tiktok.com/@scout2015/video/6718335390845095173"] {
            let link = crate::platform::parse_link(url).unwrap();
            let raw = dump_json(&tools, &link).await.unwrap_or_else(|e| panic!("{url}: {e}"));
            let info = crate::media::MediaInfo::from_ytdlp(&raw, link.platform).unwrap();
            assert!(!info.title.is_empty());
            assert!(info.thumbnail.is_some());
            assert!(!info.qualities.is_empty(), "{url}: no qualities");
            println!("{url} -> {:?} {:?}", info.title, info.qualities);
        }
    }

    #[tokio::test]
    #[ignore]
    async fn live_unavailable_video_is_classified() {
        let tools = Tools::for_tests();
        let link = |u: &str| crate::platform::parse_link(u).unwrap();
        let err = dump_json(&tools, &link("https://www.youtube.com/watch?v=aaaaaaaaaaa")).await.unwrap_err();
        assert_eq!(err.code(), "unavailable", "{err}");
        // A site nobody wrote an extractor for is refused without a request.
        let err = dump_json(&tools, &link("https://example.org/video")).await.unwrap_err();
        assert_eq!(err.code(), "unsupported_url", "{err}");
    }

    /// The other named platforms and one site without its own variant.
    #[tokio::test]
    #[ignore]
    async fn live_analyze_other_sites() {
        let tools = Tools::for_tests();
        let urls = [
            "https://vimeo.com/76979871",
            "https://soundcloud.com/ethmusic/lostin-powers-she-so-heavy",
            "https://www.dailymotion.com/video/x5kesuj",
            "https://www.instagram.com/p/aye83DjauH/",
            "https://x.com/captainamerica/status/719944021058060289",
            "https://www.facebook.com/watch/?v=647537299265662",
            "https://clips.twitch.tv/FaintLightGullWholeWheat",
        ];
        let mut all = tokio::task::JoinSet::new();
        for url in urls {
            let tools = tools.clone();
            all.spawn(async move { (url, dump_json(&tools, &platform::parse_link(url).unwrap()).await) });
        }
        let results = all.join_all().await;
        for (url, r) in &results {
            println!("{url} -> {:?}", r.as_ref().map(|v| v["title"].clone()).map_err(ToString::to_string));
        }
        assert!(results.iter().all(|(_, r)| r.is_ok()));
    }

    #[tokio::test]
    #[ignore]
    async fn live_playlist_is_listed() {
        let tools = Tools::for_tests();
        let link = crate::platform::parse_link("https://www.youtube.com/@BlenderOfficial").unwrap();
        let raw = dump_json(&tools, &link).await.unwrap();
        let crate::media::Media::Playlist(p) = crate::media::Media::from_ytdlp(&raw, &link).unwrap() else { panic!("not a playlist") };
        println!("{} – {} of {}", p.title, p.entries.len(), p.count);
        assert!(p.entries.len() > 20 && p.entries.iter().all(|e| e.item.is_none() && e.duration.is_some()));
    }

    #[test]
    fn single_video_posts_are_unwrapped() {
        let v = unwrap_single(serde_json::json!({ "_type": "playlist", "entries": [{ "id": "v", "formats": [] }] }));
        assert_eq!(v["id"], "v");
        let list = serde_json::json!({ "_type": "playlist", "entries": [{ "_type": "url", "url": "x" }] });
        assert_eq!(unwrap_single(list.clone()), list, "a playlist with one listed video stays a playlist");
    }
}
