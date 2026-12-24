//! Finding videos on YouTube by words.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::AppError;
use crate::platform;
use crate::tools::Tools;
use crate::ytdlp;

pub const MOST_HITS: u32 = 30;
const LONGEST_QUERY: usize = 200;

/// A video that matches the words.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Hit {
    pub url: String,
    pub title: String,
    pub channel: Option<String>,
    /// In seconds; missing for live streams.
    pub duration: Option<f64>,
    pub view_count: Option<u64>,
    pub live: bool,
    pub thumbnail: Option<String>,
}

/// One row of yt-dlp's answer; everything but the link may be missing.
#[derive(Deserialize)]
struct Row {
    url: String,
    title: Option<String>,
    channel: Option<String>,
    uploader: Option<String>,
    duration: Option<f64>,
    view_count: Option<f64>,
    live_status: Option<String>,
    #[serde(default)]
    thumbnails: Vec<Picture>,
}

#[derive(Deserialize)]
struct Picture {
    url: String,
    width: Option<u32>,
}

/// A result list shows small pictures; bigger ones only cost time.
const PICTURE_WIDTH: u32 = 320;

fn picture(all: Vec<Picture>) -> Option<String> {
    let mut usable: Vec<(u32, String)> = all.into_iter().filter(|p| p.url.starts_with("https:")).map(|p| (p.width.unwrap_or(0), p.url)).collect();
    usable.sort_by_key(|(width, _)| *width);
    let enough = usable.iter().position(|(width, _)| *width >= PICTURE_WIDTH);
    enough.map(|i| usable.swap_remove(i).1).or_else(|| usable.pop().map(|(_, url)| url))
}

impl Row {
    fn into_hit(self) -> Option<Hit> {
        let link = platform::parse_link(&self.url).ok()?;
        Some(Hit {
            url: link.url,
            title: self.title.unwrap_or_default(),
            channel: self.channel.or(self.uploader),
            duration: self.duration,
            view_count: self.view_count.map(|n| n as u64),
            live: matches!(self.live_status.as_deref(), Some("is_live" | "is_upcoming")),
            thumbnail: picture(self.thumbnails),
        })
    }
}

pub async fn youtube(tools: &Tools, words: &str, at_most: u32) -> Result<Vec<Hit>, AppError> {
    let words = words.trim();
    if words.is_empty() || words.chars().nth(LONGEST_QUERY).is_some() {
        return Err(AppError::InvalidQuery);
    }
    // The prefix keeps the words from ever being read as an option or a link.
    let target = format!("ytsearch{}:{words}", at_most.clamp(1, MOST_HITS));
    let mut answer = ytdlp::run_json(tools, &[], &target).await?;
    Ok(hits(answer["entries"].take()))
}

fn hits(rows: Value) -> Vec<Hit> {
    let Value::Array(rows) = rows else { return Vec::new() };
    rows.into_iter().filter_map(|row| Row::deserialize(row).ok()?.into_hit()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_rows_and_skips_what_is_no_video() {
        let found = hits(json!([
            { "url": "https://www.youtube.com/watch?v=jNQXAC9IVRw", "title": "Zoo", "uploader": "jawed", "duration": 19.0, "view_count": 5e8 },
            { "url": "https://www.youtube.com/watch?v=aqz-KE-bpKQ", "live_status": "is_live", "channel": "A", "uploader": "B" },
            { "url": "javascript:alert(1)", "title": "x" },
            { "title": "no link" },
        ]));
        assert_eq!(found.len(), 2);
        assert_eq!((found[0].channel.as_deref(), found[0].view_count, found[0].live), (Some("jawed"), Some(500_000_000), false));
        assert_eq!((found[1].channel.as_deref(), found[1].duration, found[1].live), (Some("A"), None, true));
        assert!(hits(Value::Null).is_empty());
    }

    #[test]
    fn takes_the_smallest_picture_that_is_sharp_enough() {
        let p = |width: Option<u32>, url: &str| Picture { url: url.into(), width };
        assert_eq!(picture(vec![p(Some(720), "https://big"), p(Some(360), "https://right"), p(Some(120), "https://tiny")]).unwrap(), "https://right");
        assert_eq!(picture(vec![p(None, "https://unknown"), p(Some(200), "https://small")]).unwrap(), "https://small");
        assert_eq!(picture(vec![p(Some(900), "http://open")]), None);
    }

    #[tokio::test]
    #[ignore = "network"]
    async fn live_search_youtube() {
        let tools = Tools::for_tests();
        let found = youtube(&tools, "big buck bunny blender", 3).await.unwrap();
        assert!((1..=3).contains(&found.len()), "{found:?}");
        assert!(found.iter().all(|h| h.url.contains("youtube.com/") && h.thumbnail.is_some()), "{found:?}");
        assert!(matches!(youtube(&tools, "  ", 3).await, Err(AppError::InvalidQuery)));
    }
}
