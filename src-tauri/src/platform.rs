//! Supported platforms and link validation.
//!
//! Every link is checked here before it reaches yt-dlp: only http(s) links to
//! public hosts are accepted. The big platforms have their own variant (icon,
//! name, clipboard detection); any other site is `Other` and works if yt-dlp
//! has an extractor written for it (see `ytdlp::site_args`). Adding a
//! platform means adding a variant, its hosts and its name.

use std::net::IpAddr;

use serde::{Deserialize, Serialize};
use url::Url;

use crate::error::AppError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Platform {
    YouTube,
    TikTok,
    Instagram,
    X,
    Facebook,
    Reddit,
    Vimeo,
    Twitch,
    SoundCloud,
    /// Any other site.
    Other,
}

impl Platform {
    /// The platforms with their own hosts (all but `Other`).
    pub const NAMED: [Platform; 9] = [
        Platform::YouTube,
        Platform::TikTok,
        Platform::Instagram,
        Platform::X,
        Platform::Facebook,
        Platform::Reddit,
        Platform::Vimeo,
        Platform::Twitch,
        Platform::SoundCloud,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Platform::YouTube => "YouTube",
            Platform::TikTok => "TikTok",
            Platform::Instagram => "Instagram",
            Platform::X => "X",
            Platform::Facebook => "Facebook",
            Platform::Reddit => "Reddit",
            Platform::Vimeo => "Vimeo",
            Platform::Twitch => "Twitch",
            Platform::SoundCloud => "SoundCloud",
            Platform::Other => "Andere Seite",
        }
    }

    /// Registrable domains of the platform; subdomains (www., m., music.,
    /// vm., …) are accepted as well.
    fn domains(self) -> &'static [&'static str] {
        match self {
            Platform::YouTube => &["youtube.com", "youtu.be", "youtube-nocookie.com"],
            Platform::TikTok => &["tiktok.com"],
            Platform::Instagram => &["instagram.com"],
            Platform::X => &["x.com", "twitter.com"],
            Platform::Facebook => &["facebook.com", "fb.watch"],
            Platform::Reddit => &["reddit.com", "redd.it"],
            Platform::Vimeo => &["vimeo.com"],
            Platform::Twitch => &["twitch.tv"],
            Platform::SoundCloud => &["soundcloud.com"],
            Platform::Other => &[],
        }
    }

    pub fn from_host(host: &str) -> Self {
        let host = host.trim_end_matches('.').to_ascii_lowercase();
        Self::NAMED
            .into_iter()
            .find(|p| p.domains().iter().any(|d| host == *d || host.ends_with(&format!(".{d}"))))
            .unwrap_or(Platform::Other)
    }
}

/// A validated link.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MediaLink {
    pub url: String,
    pub platform: Platform,
}

/// Validates user input. Accepts links without scheme ("youtu.be/abc").
pub fn parse_link(input: &str) -> Result<MediaLink, AppError> {
    let input = input.trim();
    if input.is_empty() || input.chars().any(char::is_whitespace) {
        return Err(AppError::InvalidUrl);
    }
    let with_scheme = if input.contains("://") { input.to_string() } else { format!("https://{input}") };
    let mut url = Url::parse(&with_scheme).map_err(|_| AppError::InvalidUrl)?;
    if !matches!(url.scheme(), "http" | "https") || !url.username().is_empty() || url.password().is_some() {
        return Err(AppError::InvalidUrl);
    }
    let host = url.host_str().ok_or(AppError::InvalidUrl)?.to_string();
    if !is_public_host(&host) {
        return Err(AppError::InvalidUrl);
    }
    let platform = Platform::from_host(&host);
    if platform == Platform::YouTube && is_channel_home(url.path()) {
        // A channel's front page mixes tabs; its video list is what people mean.
        let path = format!("{}/videos", url.path().trim_end_matches('/'));
        url.set_path(&path);
    }
    Ok(MediaLink { url: url.to_string(), platform })
}

/// Names on the public internet only: no IP addresses and no names of the
/// local network, so a link can never point LOADO at the user's own devices.
fn is_public_host(host: &str) -> bool {
    let h = host.trim_end_matches('.').to_ascii_lowercase();
    if !h.contains('.') || h.trim_matches(['[', ']']).parse::<IpAddr>().is_ok() {
        return false;
    }
    let tld = h.rsplit('.').next().unwrap_or_default();
    !matches!(tld, "local" | "localhost" | "internal" | "intranet" | "lan" | "home" | "corp" | "test" | "invalid" | "example" | "onion")
        && !h.ends_with(".home.arpa")
}

/// "/@name", "/channel/UC…", "/c/name" or "/user/name" without a tab.
fn is_channel_home(path: &str) -> bool {
    let parts: Vec<&str> = path.split('/').filter(|p| !p.is_empty()).collect();
    match parts.as_slice() {
        [name] => name.starts_with('@') && name.len() > 1,
        ["channel" | "c" | "user", _] => true,
        _ => false,
    }
}

/// The playlist a YouTube video link belongs to ("watch?v=…&list=PL…").
/// Automatic mixes ("RD…") are endless and private lists need a login.
pub fn playlist_of(link: &MediaLink) -> Option<String> {
    if link.platform != Platform::YouTube {
        return None;
    }
    let url = Url::parse(&link.url).ok()?;
    let list = url.query_pairs().find(|(k, _)| k == "list")?.1.into_owned();
    let ok = !list.starts_with("RD") && !matches!(list.as_str(), "WL" | "LL" | "LM") && list.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    (ok && list.len() > 2).then(|| format!("https://www.youtube.com/playlist?list={list}"))
}

/// Identifies the medium behind a link, so that "youtu.be/ID", "…/shorts/ID"
/// and "…/watch?v=ID&t=5" count as the same video.
pub fn media_key(link: &MediaLink) -> String {
    let Ok(url) = Url::parse(&link.url) else { return link.url.clone() };
    let host = url.host_str().unwrap_or_default().to_ascii_lowercase();
    let host = ["www.", "m.", "mobile.", "old.", "music."].iter().find_map(|p| host.strip_prefix(p)).unwrap_or(&host).to_string();
    let path = url.path().trim_end_matches('/');
    match link.platform {
        Platform::YouTube => {
            let parts: Vec<&str> = path.split('/').filter(|p| !p.is_empty()).collect();
            let id = match parts.as_slice() {
                ["watch"] => url.query_pairs().find(|(k, _)| k == "v").map(|(_, v)| v.into_owned()),
                ["shorts" | "live" | "embed" | "v", id, ..] => Some(id.to_string()),
                [id] if host == "youtu.be" => Some(id.to_string()),
                _ => None,
            };
            match id {
                Some(id) => format!("youtube:{id}"),
                None => format!("{host}{path}?{}", url.query().unwrap_or_default()),
            }
        }
        Platform::Vimeo => vimeo_id(&url).map_or_else(|| format!("{host}{path}"), |(id, _)| format!("vimeo:{id}")),
        // Here the query only holds tracking parameters.
        Platform::TikTok | Platform::Instagram | Platform::X | Platform::Reddit | Platform::SoundCloud => format!("{host}{path}"),
        Platform::Facebook | Platform::Twitch | Platform::Other => format!("{host}{path}?{}", url.query().unwrap_or_default()),
    }
}

/// Id and, for unlisted videos, the hash of a Vimeo video.
fn vimeo_id(url: &Url) -> Option<(String, Option<String>)> {
    let parts: Vec<&str> = url.path().split('/').filter(|p| !p.is_empty()).collect();
    let at = parts.iter().position(|p| p.len() > 4 && p.bytes().all(|b| b.is_ascii_digit()))?;
    let in_path = parts.get(at + 1).filter(|h| h.len() >= 8 && h.bytes().all(|b| b.is_ascii_hexdigit())).map(|h| h.to_string());
    let hash = in_path.or_else(|| url.query_pairs().find(|(k, _)| k == "h").map(|(_, v)| v.into_owned()));
    Some((parts[at].to_string(), hash))
}

/// The address yt-dlp is given. Vimeo's normal pages need a login; the player
/// other sites embed shows public videos without one.
pub fn fetch_url(link: &MediaLink) -> String {
    if link.platform == Platform::Vimeo
        && let Some((id, hash)) = Url::parse(&link.url).ok().as_ref().and_then(vimeo_id)
    {
        let hash = hash.map(|h| format!("?h={h}")).unwrap_or_default();
        return format!("https://player.vimeo.com/video/{id}{hash}");
    }
    link.url.clone()
}

/// Finds the first link in arbitrary text (e.g. the clipboard) that points at
/// a video or track of a known platform — not at a profile or a front page.
pub fn find_link(text: &str) -> Option<MediaLink> {
    text.split_whitespace().map(trim_link).filter(|t| looks_like_link(t)).filter_map(|t| parse_link(t).ok()).find(is_media_page)
}

/// Every link in a text, in order and without duplicates.
pub fn find_all_links(text: &str) -> Vec<MediaLink> {
    let mut seen = std::collections::HashSet::new();
    text.split_whitespace()
        .map(trim_link)
        .filter(|t| looks_like_link(t))
        .filter_map(|t| parse_link(t).ok())
        .filter(|l| seen.insert(media_key(l)))
        .collect()
}

fn trim_link(t: &str) -> &str {
    t.trim_matches(|c: char| matches!(c, '<' | '>' | '"' | '\'' | '(' | ')' | '[' | ']' | ',' | ';' | '„' | '“' | '”'))
}

fn looks_like_link(t: &str) -> bool {
    let lower = t.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("www.") {
        return true;
    }
    // Without a scheme only for hosts we know, so "z.B./usw." is no link.
    let host = lower.split('/').next().unwrap_or_default();
    lower.contains('/') && Platform::from_host(host) != Platform::Other
}

fn is_media_page(link: &MediaLink) -> bool {
    let Ok(url) = Url::parse(&link.url) else { return false };
    let host = url.host_str().unwrap_or_default();
    let path = url.path();
    let has = |needles: &[&str]| needles.iter().any(|n| path.contains(n));
    let segments = path.split('/').filter(|p| !p.is_empty()).count();
    match link.platform {
        Platform::YouTube | Platform::TikTok => segments > 0,
        Platform::Instagram => has(&["/p/", "/reel/", "/reels/", "/tv/"]),
        Platform::X => has(&["/status/"]),
        Platform::Facebook => host.ends_with("fb.watch") || has(&["/watch", "/reel/", "/videos/", "/share/"]),
        Platform::Vimeo => vimeo_id(&url).is_some(),
        Platform::Twitch => host.starts_with("clips.") || has(&["/videos/", "/clip/"]),
        Platform::SoundCloud => segments >= 2 || host.starts_with("on."),
        // Reddit shows its videos only after a login at the moment.
        Platform::Reddit | Platform::Other => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn link(url: &str) -> MediaLink {
        parse_link(url).unwrap()
    }

    #[test]
    fn recognizes_platforms() {
        for (input, want) in [
            ("https://www.youtube.com/watch?v=jNQXAC9IVRw", Platform::YouTube),
            ("https://youtube.com/shorts/abc123", Platform::YouTube),
            ("https://music.youtube.com/watch?v=abc", Platform::YouTube),
            ("youtu.be/jNQXAC9IVRw", Platform::YouTube),
            ("  www.youtube.com/watch?v=abc  ", Platform::YouTube),
            ("https://vm.tiktok.com/ZMabc123/", Platform::TikTok),
            ("tiktok.com/@user/video/1", Platform::TikTok),
            ("https://www.instagram.com/reel/abc/", Platform::Instagram),
            ("https://x.com/user/status/1", Platform::X),
            ("https://mobile.twitter.com/user/status/1", Platform::X),
            ("https://fb.watch/abc/", Platform::Facebook),
            ("https://old.reddit.com/r/videos/comments/abc/x/", Platform::Reddit),
            ("https://vimeo.com/76979871", Platform::Vimeo),
            ("https://clips.twitch.tv/Abc", Platform::Twitch),
            ("https://soundcloud.com/artist/track", Platform::SoundCloud),
            ("https://www.dailymotion.com/video/x8abc", Platform::Other),
            // Look-alikes never count as the platform they imitate.
            ("https://notyoutube.com/watch", Platform::Other),
            ("https://youtube.com.evil.net/watch", Platform::Other),
        ] {
            assert_eq!(link(input).platform, want, "{input}");
        }
    }

    #[test]
    fn rejects_garbage_and_local_addresses() {
        for input in [
            "",
            "hello world",
            "--exec calc.exe",
            "file:///C:/Windows/win.ini",
            "ftp://youtube.com/x",
            "https://user:pw@youtube.com/x",
            "http://localhost/x",
            "http://127.0.0.1/x",
            "http://192.168.0.1/admin",
            "http://[::1]/x",
            "http://2130706433/x",
            "http://router.local/x",
            "http://nas.lan/video",
        ] {
            assert!(matches!(parse_link(input), Err(AppError::InvalidUrl)), "{input}");
        }
    }

    #[test]
    fn channel_front_page_becomes_its_video_list() {
        assert_eq!(link("https://www.youtube.com/@BlenderOfficial").url, "https://www.youtube.com/@BlenderOfficial/videos");
        assert_eq!(link("youtube.com/channel/UCabc/").url, "https://youtube.com/channel/UCabc/videos");
        assert_eq!(link("https://www.youtube.com/@x/shorts").url, "https://www.youtube.com/@x/shorts");
        assert_eq!(link("https://www.youtube.com/watch?v=a").url, "https://www.youtube.com/watch?v=a");
    }

    #[test]
    fn finds_playlist_of_a_video_link() {
        assert_eq!(playlist_of(&link("https://www.youtube.com/watch?v=a&list=PLabc_1&index=2")).as_deref(), Some("https://www.youtube.com/playlist?list=PLabc_1"));
        assert_eq!(playlist_of(&link("https://www.youtube.com/watch?v=a&list=RDabc")), None);
        assert_eq!(playlist_of(&link("https://www.youtube.com/watch?v=a")), None);
        assert_eq!(playlist_of(&link("https://vimeo.com/1?list=PLabc")), None);
    }

    #[test]
    fn same_video_has_same_key() {
        let want = "youtube:jNQXAC9IVRw";
        for url in [
            "https://www.youtube.com/watch?v=jNQXAC9IVRw&t=5",
            "https://youtu.be/jNQXAC9IVRw?si=x",
            "https://m.youtube.com/shorts/jNQXAC9IVRw",
            "https://www.youtube.com/live/jNQXAC9IVRw",
        ] {
            assert_eq!(media_key(&link(url)), want, "{url}");
        }
        assert_eq!(media_key(&link("https://x.com/a/status/1?s=20")), media_key(&link("https://www.x.com/a/status/1/")));
        assert_ne!(media_key(&link("https://www.facebook.com/watch/?v=1")), media_key(&link("https://www.facebook.com/watch/?v=2")));
        assert_ne!(media_key(&link("https://www.youtube.com/playlist?list=A")), media_key(&link("https://www.youtube.com/playlist?list=B")));
    }

    #[test]
    fn vimeo_uses_the_embedded_player() {
        assert_eq!(fetch_url(&link("https://vimeo.com/76979871")), "https://player.vimeo.com/video/76979871");
        assert_eq!(fetch_url(&link("https://vimeo.com/channels/staffpicks/56015672#t=1")), "https://player.vimeo.com/video/56015672");
        assert_eq!(fetch_url(&link("https://vimeo.com/123456789/ab12cd34ef")), "https://player.vimeo.com/video/123456789?h=ab12cd34ef");
        assert_eq!(fetch_url(&link("https://vimeo.com/blender")), "https://vimeo.com/blender");
        assert_eq!(media_key(&link("https://vimeo.com/76979871")), media_key(&link("https://player.vimeo.com/video/76979871?h=1")));
    }

    #[test]
    fn finds_media_links_in_text() {
        let found = find_link("Schau mal: <https://youtu.be/jNQXAC9IVRw> echt lustig").unwrap();
        assert_eq!(found.url, "https://youtu.be/jNQXAC9IVRw");
        assert!(find_link("nur Text ohne Link, z.B./usw.").is_none());
        // Other sites and pages without a video are not suggested.
        assert!(find_link("https://example.com/video").is_none());
        assert!(find_link("https://x.com/home").is_none());
        assert!(find_link("https://www.reddit.com/r/videos/").is_none());
        assert_eq!(find_link("https://x.com/home https://x.com/a/status/12").unwrap().platform, Platform::X);
    }

    #[test]
    fn finds_all_links_once() {
        let text = "https://youtu.be/aaaaaaaaaaa\nhttps://www.youtube.com/watch?v=aaaaaaaaaaa\r\nvimeo.com/76979871, https://www.dailymotion.com/video/x1\nText";
        let urls: Vec<String> = find_all_links(text).into_iter().map(|l| l.url).collect();
        assert_eq!(urls, ["https://youtu.be/aaaaaaaaaaa", "https://vimeo.com/76979871", "https://www.dailymotion.com/video/x1"]);
    }
}
