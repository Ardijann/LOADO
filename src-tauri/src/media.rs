//! Media information shown in the preview, derived from yt-dlp's JSON.

use serde::{Deserialize, Serialize};

use crate::error::AppError;
use crate::platform::{self, MediaLink, Platform};

/// What the UI needs to show a preview and offer qualities.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaInfo {
    pub id: String,
    /// Canonical page URL as reported by the platform.
    pub url: String,
    pub platform: Platform,
    pub title: String,
    pub uploader: Option<String>,
    /// Seconds.
    pub duration: Option<f64>,
    pub thumbnail: Option<String>,
    pub view_count: Option<u64>,
    pub like_count: Option<u64>,
    /// ISO date (YYYY-MM-DD).
    pub upload_date: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    /// Available video qualities as the shorter frame side (1080 = 1080p),
    /// highest first. Using the shorter side keeps vertical videos honest:
    /// a 1080×1920 TikTok is 1080p, not 1920p.
    pub qualities: Vec<u32>,
    pub best: Option<BestVideo>,
    /// Highest quality available as H.264 (the "compatible" preset).
    pub compatible_quality: Option<u32>,
    /// False for music and podcasts.
    pub has_video: bool,
    pub has_audio: bool,
    /// Chapters as set by the uploader (YouTube), useful for picking a section.
    pub chapters: Vec<Chapter>,
}

/// What a link leads to.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Media {
    Video(Box<MediaInfo>),
    Playlist(PlaylistInfo),
}

/// A playlist, a channel, an album — or a post with several videos.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaylistInfo {
    pub url: String,
    pub platform: Platform,
    pub title: String,
    pub uploader: Option<String>,
    /// Number of entries on the platform; may be more than listed here.
    pub count: u64,
    pub entries: Vec<PlaylistEntry>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaylistEntry {
    /// Position in the playlist, from 1.
    pub index: u32,
    pub url: String,
    pub title: String,
    pub uploader: Option<String>,
    pub duration: Option<f64>,
    pub thumbnail: Option<String>,
    /// Set when the video has no page of its own (one of several videos in a
    /// post): `url` is the post and this is the video's position in it.
    pub item: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Chapter {
    pub start: f64,
    pub end: f64,
    pub title: String,
}

#[derive(Debug, Deserialize)]
struct RawChapter {
    start_time: Option<f64>,
    end_time: Option<f64>,
    title: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BestVideo {
    pub quality: u32,
    pub fps: Option<u32>,
    pub hdr: bool,
}

#[derive(Debug, Deserialize)]
struct Raw {
    #[serde(rename = "_type")]
    kind: Option<String>,
    id: String,
    title: Option<String>,
    fulltitle: Option<String>,
    uploader: Option<String>,
    channel: Option<String>,
    creator: Option<String>,
    duration: Option<f64>,
    thumbnail: Option<String>,
    view_count: Option<f64>,
    like_count: Option<f64>,
    upload_date: Option<String>,
    live_status: Option<String>,
    is_live: Option<bool>,
    webpage_url: Option<String>,
    original_url: Option<String>,
    width: Option<f64>,
    height: Option<f64>,
    #[serde(default)]
    formats: Vec<RawFormat>,
    #[serde(default)]
    chapters: Option<Vec<RawChapter>>,
}

#[derive(Debug, Deserialize)]
struct RawFormat {
    vcodec: Option<String>,
    acodec: Option<String>,
    width: Option<f64>,
    height: Option<f64>,
    fps: Option<f64>,
    dynamic_range: Option<String>,
    format_note: Option<String>,
}

impl RawFormat {
    /// Smaller sites often don't say which codec a file has; only "none"
    /// means that there is no picture.
    fn has_picture(&self) -> bool {
        let storyboard = self.format_note.as_deref().is_some_and(|n| n.contains("storyboard"));
        !storyboard && self.vcodec.as_deref() != Some("none")
    }

    /// A video of known size.
    fn is_video(&self) -> bool {
        self.has_picture() && (self.height.is_some() || self.width.is_some())
    }

    /// HEVC needs a paid codec extension on Windows; see `preset::NO_HEVC`.
    fn is_hevc(&self) -> bool {
        let v = self.vcodec.as_deref().unwrap_or_default().to_ascii_lowercase();
        ["hev", "hvc", "h265", "bytevc"].iter().any(|p| v.starts_with(p))
    }

    fn is_h264(&self) -> bool {
        let v = self.vcodec.as_deref().unwrap_or_default().to_ascii_lowercase();
        v.starts_with("avc") || v.starts_with("h264")
    }

    fn has_audio(&self) -> bool {
        self.acodec.as_deref() != Some("none") && (self.acodec.is_some() || self.has_picture())
    }

    /// Shorter frame side, i.e. the "p" value.
    fn quality(&self) -> Option<u32> {
        match (self.width, self.height) {
            (Some(w), Some(h)) => Some(w.min(h) as u32),
            (None, Some(h)) => Some(h as u32),
            (Some(w), None) => Some(w as u32),
            (None, None) => None,
        }
    }
}

impl Media {
    pub fn from_ytdlp(json: &serde_json::Value, link: &MediaLink) -> Result<Self, AppError> {
        if matches!(json.get("_type").and_then(|t| t.as_str()), Some("playlist" | "multi_video")) {
            PlaylistInfo::from_ytdlp(json, link).map(Media::Playlist)
        } else {
            let mut info = MediaInfo::from_ytdlp(json, link.platform)?;
            if link.platform == Platform::Vimeo {
                // Not the address of the player it was read from.
                info.url = link.url.clone();
            }
            Ok(Media::Video(Box::new(info)))
        }
    }
}

impl PlaylistInfo {
    fn from_ytdlp(json: &serde_json::Value, link: &MediaLink) -> Result<Self, AppError> {
        let text = |v: &serde_json::Value, key: &str| v.get(key).and_then(|t| t.as_str()).map(|t| t.trim().to_string()).filter(|t| !t.is_empty());
        let mut raw = Vec::new();
        flatten(json, &mut raw);
        let page = text(json, "webpage_url").unwrap_or_else(|| link.url.clone());

        let mut entries = Vec::new();
        for (i, e) in raw.iter().enumerate() {
            let index = e.get("playlist_index").and_then(|n| n.as_u64()).map_or(i as u32 + 1, |n| n as u32);
            let title = text(e, "title");
            // Placeholders YouTube leaves for videos nobody can watch.
            if matches!(title.as_deref(), Some("[Private video]" | "[Deleted video]")) {
                continue;
            }
            // Listed entries link to their own page; complete ones (several
            // videos in one post) only have the post they came from.
            let own = match text(e, "_type").as_deref() {
                Some("url" | "url_transparent") => text(e, "url"),
                _ => text(e, "webpage_url").filter(|u| *u != page && *u != link.url),
            };
            let own = own.and_then(|u| platform::parse_link(&u).ok()).filter(|l| platform::media_key(l) != platform::media_key(link));
            let (url, item) = match own {
                Some(l) => (l.url, None),
                None if e.get("formats").is_some() => (link.url.clone(), Some(index)),
                None => continue,
            };
            entries.push(PlaylistEntry {
                index,
                url,
                title: title.or_else(|| text(e, "id")).unwrap_or_else(|| format!("Video {index}")),
                uploader: text(e, "channel").or_else(|| text(e, "uploader")),
                duration: e.get("duration").and_then(|d| d.as_f64()).filter(|d| *d > 0.0),
                thumbnail: text(e, "thumbnail").or_else(|| widest_thumbnail(e)).filter(|t| t.starts_with("https://")),
                item,
            });
        }
        if entries.is_empty() {
            return Err(AppError::Extract { kind: crate::error::ExtractError::Unavailable, detail: "Die Playlist enthält keine Videos.".into() });
        }
        Ok(Self {
            url: page,
            platform: link.platform,
            title: text(json, "title").or_else(|| text(json, "id")).unwrap_or_else(|| "Playlist".into()),
            uploader: text(json, "channel").or_else(|| text(json, "uploader")),
            count: json.get("playlist_count").and_then(|n| n.as_u64()).unwrap_or(0).max(entries.len() as u64),
            entries,
        })
    }
}

/// Playlists can contain playlists (e.g. the tabs of a channel).
fn flatten<'a>(json: &'a serde_json::Value, out: &mut Vec<&'a serde_json::Value>) {
    for e in json.get("entries").and_then(|e| e.as_array()).into_iter().flatten() {
        if e.get("entries").is_some() {
            flatten(e, out);
        } else if e.is_object() {
            out.push(e);
        }
    }
}

/// The widest picture in yt-dlp's "thumbnails" list.
pub fn widest_thumbnail(entry: &serde_json::Value) -> Option<String> {
    let pictures = entry["thumbnails"].as_array()?;
    let widest = pictures.iter().filter(|p| p["url"].is_string()).max_by_key(|p| p["width"].as_u64())?;
    widest["url"].as_str().map(str::to_owned)
}

impl MediaInfo {
    pub fn from_ytdlp(json: &serde_json::Value, platform: Platform) -> Result<Self, AppError> {
        let raw = Raw::deserialize(json)?;

        if matches!(raw.kind.as_deref(), Some("playlist" | "multi_video")) {
            return Err(AppError::Playlist);
        }
        match raw.live_status.as_deref() {
            Some("is_live") => return Err(AppError::LiveStream),
            Some("is_upcoming") => return Err(AppError::Upcoming),
            _ if raw.is_live == Some(true) => return Err(AppError::LiveStream),
            _ => {}
        }

        let all_videos: Vec<&RawFormat> = raw.formats.iter().filter(|f| f.is_video()).collect();
        // Mirror the download presets: HEVC only if nothing else exists.
        let playable: Vec<&RawFormat> = all_videos.iter().copied().filter(|f| !f.is_hevc()).collect();
        let videos = if playable.is_empty() { all_videos } else { playable };

        let mut qualities: Vec<u32> = videos.iter().filter_map(|f| f.quality()).filter(|q| *q > 0).collect();
        qualities.sort_unstable_by(|a, b| b.cmp(a));
        qualities.dedup();

        let best = qualities.first().map(|&top| {
            let at_top: Vec<&&RawFormat> = videos.iter().filter(|f| f.quality() == Some(top)).collect();
            BestVideo {
                quality: top,
                fps: at_top
                    .iter()
                    .filter_map(|f| f.fps)
                    .fold(None, |m: Option<f64>, x| Some(m.map_or(x, |m| m.max(x))))
                    .map(|f| f.round() as u32),
                hdr: at_top
                    .iter()
                    .any(|f| f.dynamic_range.as_deref().is_some_and(|d| d != "SDR")),
            }
        });

        let has_audio = raw.formats.iter().any(RawFormat::has_audio);
        let compatible_quality = videos.iter().filter(|f| f.is_h264()).filter_map(|f| f.quality()).max();

        let title = raw
            .title
            .or(raw.fulltitle)
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| raw.id.clone());

        Ok(Self {
            url: raw.webpage_url.or(raw.original_url).unwrap_or_default(),
            platform,
            title,
            uploader: raw.channel.or(raw.uploader).or(raw.creator),
            duration: raw.duration.filter(|d| *d > 0.0),
            thumbnail: raw.thumbnail.filter(|t| t.starts_with("https://")),
            view_count: raw.view_count.map(|v| v as u64),
            like_count: raw.like_count.map(|v| v as u64),
            upload_date: raw.upload_date.as_deref().and_then(iso_date),
            width: raw.width.map(|v| v as u32),
            height: raw.height.map(|v| v as u32),
            qualities,
            best,
            compatible_quality,
            has_video: raw.formats.iter().any(RawFormat::has_picture),
            has_audio,
            chapters: raw
                .chapters
                .unwrap_or_default()
                .into_iter()
                .filter_map(|c| {
                    Some(Chapter {
                        start: c.start_time?,
                        end: c.end_time?,
                        title: c.title.unwrap_or_default().trim().to_string(),
                    })
                })
                .collect(),
            id: raw.id,
        })
    }
}

/// "20240131" → "2024-01-31"
fn iso_date(d: &str) -> Option<String> {
    (d.len() == 8 && d.bytes().all(|b| b.is_ascii_digit())).then(|| format!("{}-{}-{}", &d[..4], &d[4..6], &d[6..]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn youtube_fixture() -> serde_json::Value {
        json!({
            "_type": "video",
            "id": "aqz-KE-bpKQ",
            "title": "Big Buck Bunny 60fps 4K",
            "channel": "Blender",
            "uploader": "Blender",
            "duration": 635,
            "thumbnail": "https://i.ytimg.com/vi/aqz-KE-bpKQ/maxresdefault.jpg",
            "view_count": 23_000_000,
            "upload_date": "20141110",
            "live_status": "not_live",
            "webpage_url": "https://www.youtube.com/watch?v=aqz-KE-bpKQ",
            "width": 3840, "height": 2160,
            "formats": [
                { "format_id": "sb0", "vcodec": "none", "acodec": "none", "width": 160, "height": 90, "format_note": "storyboard" },
                { "format_id": "140", "vcodec": "none", "acodec": "mp4a.40.2" },
                { "format_id": "137", "vcodec": "avc1.640028", "acodec": "none", "width": 1920, "height": 1080, "fps": 60, "dynamic_range": "SDR" },
                { "format_id": "313", "vcodec": "vp9", "acodec": "none", "width": 3840, "height": 2160, "fps": 30, "dynamic_range": "SDR" },
                { "format_id": "315", "vcodec": "vp9", "acodec": "none", "width": 3840, "height": 2160, "fps": 60, "dynamic_range": "HDR10" },
                { "format_id": "18", "vcodec": "avc1.42001E", "acodec": "mp4a.40.2", "width": 640, "height": 360, "fps": 30 }
            ]
        })
    }

    #[test]
    fn parses_youtube_video() {
        let info = MediaInfo::from_ytdlp(&youtube_fixture(), Platform::YouTube).unwrap();
        assert_eq!(info.title, "Big Buck Bunny 60fps 4K");
        assert_eq!(info.uploader.as_deref(), Some("Blender"));
        assert_eq!(info.upload_date.as_deref(), Some("2014-11-10"));
        assert_eq!(info.qualities, vec![2160, 1080, 360]);
        assert_eq!(info.best, Some(BestVideo { quality: 2160, fps: Some(60), hdr: true }));
        assert_eq!(info.compatible_quality, Some(1080));
        assert!(info.has_audio);
        assert_eq!(info.view_count, Some(23_000_000));
        assert!(info.chapters.is_empty());
    }

    #[test]
    fn parses_chapters() {
        let raw = json!({ "id": "x", "chapters": [
            { "start_time": 0.0, "end_time": 83.5, "title": " Intro " },
            { "start_time": 83.5, "end_time": 300.0, "title": "Song 1" },
            { "start_time": null, "end_time": 10.0, "title": "kaputt" }
        ]});
        let info = MediaInfo::from_ytdlp(&raw, Platform::YouTube).unwrap();
        assert_eq!(info.chapters, vec![
            Chapter { start: 0.0, end: 83.5, title: "Intro".into() },
            Chapter { start: 83.5, end: 300.0, title: "Song 1".into() },
        ]);
    }

    #[test]
    fn vertical_video_uses_shorter_side() {
        let raw = json!({
            "id": "6718335390845095173",
            "title": "Scramble up ur name",
            "uploader": "scout2015",
            "thumbnail": "https://p16.tiktokcdn.com/x.jpg",
            "width": 720, "height": 1280,
            "formats": [
                { "vcodec": "h264", "acodec": "aac", "width": 576, "height": 1024 },
                { "vcodec": "h265", "acodec": "aac", "width": 720, "height": 1280 },
                { "vcodec": "none", "acodec": "mp3" }
            ]
        });
        let info = MediaInfo::from_ytdlp(&raw, Platform::TikTok).unwrap();
        // The 720p version is HEVC-only, which Windows can't play by default.
        assert_eq!(info.qualities, vec![576]);
        assert_eq!(info.best.unwrap().quality, 576);
        assert_eq!(info.compatible_quality, Some(576));
        assert!(info.has_audio);
    }

    #[test]
    fn hevc_only_video_still_has_qualities() {
        let raw = json!({ "id": "x", "formats": [{ "vcodec": "hvc1.1.6", "acodec": "aac", "width": 1080, "height": 1920 }] });
        let info = MediaInfo::from_ytdlp(&raw, Platform::TikTok).unwrap();
        assert_eq!(info.qualities, vec![1080]);
        assert_eq!(info.compatible_quality, None);
    }

    #[test]
    fn tells_music_from_videos_without_details() {
        let info = |formats: serde_json::Value| MediaInfo::from_ytdlp(&json!({ "id": "x", "title": "T", "formats": formats }), Platform::Other).unwrap();
        let track = info(json!([{ "vcodec": "none", "acodec": "mp3" }]));
        assert_eq!((track.has_video, track.has_audio), (false, true));
        let bare = info(json!([{ "url": "https://x/v.mp4" }]));
        assert_eq!((bare.has_video, bare.has_audio, bare.qualities.len()), (true, true, 0));
        let sized = info(json!([{ "width": 1280, "height": 720 }]));
        assert_eq!(sized.qualities, [720]);
    }

    #[test]
    fn lists_playlist_entries() {
        let link = platform::parse_link("https://www.youtube.com/playlist?list=PL1").unwrap();
        let raw = json!({ "_type": "playlist", "id": "PL1", "title": "Mix", "channel": "C", "playlist_count": 900, "webpage_url": link.url, "entries": [
            { "_type": "url", "id": "a", "url": "https://www.youtube.com/watch?v=aaaaaaaaaaa", "title": "Eins", "duration": 10, "thumbnails": [{ "url": "https://i/s.jpg", "width": 10 }, { "url": "https://i/l.jpg", "width": 20 }] },
            { "_type": "url", "id": "b", "url": "https://www.youtube.com/watch?v=bbbbbbbbbbb", "title": "[Private video]" },
            { "_type": "playlist", "entries": [{ "_type": "url", "id": "c", "url": "https://www.youtube.com/watch?v=ccccccccccc", "title": null }] },
            null
        ]});
        let Media::Playlist(p) = Media::from_ytdlp(&raw, &link).unwrap() else { panic!() };
        assert_eq!((p.title.as_str(), p.count, p.entries.len()), ("Mix", 900, 2));
        assert_eq!(p.entries[0].thumbnail.as_deref(), Some("https://i/l.jpg"));
        assert_eq!((p.entries[1].title.as_str(), p.entries[1].item), ("c", None));
        assert!(Media::from_ytdlp(&json!({ "_type": "playlist", "entries": [] }), &link).is_err());
    }

    #[test]
    fn several_videos_in_one_post_are_addressed_by_position() {
        let link = platform::parse_link("https://x.com/a/status/1").unwrap();
        let entry = |id: &str| json!({ "id": id, "title": id, "webpage_url": "https://x.com/a/status/1", "formats": [{ "url": "https://v" }] });
        let raw = json!({ "_type": "playlist", "id": "1", "title": "Post", "webpage_url": "https://x.com/a/status/1", "entries": [entry("v1"), entry("v2")] });
        let Media::Playlist(p) = Media::from_ytdlp(&raw, &link).unwrap() else { panic!() };
        assert_eq!(p.entries.iter().map(|e| (e.url.as_str(), e.item)).collect::<Vec<_>>(), [("https://x.com/a/status/1", Some(1)), ("https://x.com/a/status/1", Some(2))]);
    }

    #[test]
    fn rejects_playlists_and_live() {
        let playlist = json!({ "_type": "playlist", "id": "PL1", "entries": [] });
        assert!(matches!(MediaInfo::from_ytdlp(&playlist, Platform::YouTube), Err(AppError::Playlist)));
        let live = json!({ "id": "x", "live_status": "is_live" });
        assert!(matches!(MediaInfo::from_ytdlp(&live, Platform::YouTube), Err(AppError::LiveStream)));
        let upcoming = json!({ "id": "x", "live_status": "is_upcoming" });
        assert!(matches!(MediaInfo::from_ytdlp(&upcoming, Platform::YouTube), Err(AppError::Upcoming)));
    }

    #[test]
    fn tolerates_sparse_metadata() {
        let info = MediaInfo::from_ytdlp(&json!({ "id": "abc" }), Platform::YouTube).unwrap();
        assert_eq!(info.title, "abc");
        assert!(info.qualities.is_empty());
        assert!(info.best.is_none());
        assert!(!info.has_audio);
        assert!(info.upload_date.is_none());
    }

    #[test]
    fn rejects_non_https_thumbnails() {
        let info = MediaInfo::from_ytdlp(&json!({ "id": "a", "thumbnail": "http://x/y.jpg" }), Platform::YouTube).unwrap();
        assert!(info.thumbnail.is_none());
    }
}
