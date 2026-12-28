//! The spoken words of a video, taken from its subtitles.

use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::error::AppError;
use crate::infocache::{self, InfoCache};
use crate::platform;
use crate::process::ProcessTree;
use crate::tools::Tools;
use crate::ytdlp;

/// Something that is said, and when (in seconds).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Line {
    pub at: f64,
    pub text: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Captions {
    pub language: String,
    /// Written by speech recognition instead of a person.
    pub automatic: bool,
    pub lines: Vec<Line>,
}

#[derive(Debug, Clone, PartialEq)]
struct Track {
    name: String,
    automatic: bool,
}

impl Track {
    fn language(&self) -> &str {
        self.name.strip_suffix("-orig").unwrap_or(&self.name)
    }

    fn speaks(&self, language: &str) -> bool {
        short(&self.name) == short(language)
    }
}

/// "de" for "de-DE", and for TikTok's "deu-DE".
fn short(language: &str) -> String {
    let code = language.split(['-', '_']).next().unwrap_or_default().to_ascii_lowercase();
    match code.as_str() {
        "deu" | "ger" => "de".into(),
        "eng" => "en".into(),
        _ => code,
    }
}

/// The language of the video itself. YouTube marks the sound it was uploaded
/// with; the other sound tracks are dubbed.
fn spoken(info: &Value) -> Option<&str> {
    const ORIGINAL: i64 = 10;
    let formats = info["formats"].as_array().into_iter().flatten();
    let marked = formats.filter(|f| f["language_preference"].as_i64() >= Some(ORIGINAL)).find_map(|f| f["language"].as_str());
    marked.or(info["language"].as_str())
}

/// Points for a track; the best one is shown. The video's own language beats
/// every translation, and a person's work beats speech recognition. `None`:
/// useless, like a live chat or a machine translation nobody asked for.
fn points(track: &Track, spoken: Option<&str>) -> Option<u32> {
    // A dubbed video has an "-orig" track for every language it is dubbed in.
    let marked = track.name.ends_with("-orig");
    let original = spoken.map_or(marked, |s| track.speaks(s));
    let known = if track.speaks("de") {
        2
    } else if track.speaks("en") {
        1
    } else {
        0
    };
    match (track.automatic, original) {
        _ if track.name == "live_chat" => None,
        (false, true) => Some(100),
        (false, false) if known > 0 => Some(80 + known),
        (true, true) => Some(90 + u32::from(marked)),
        (false, false) => Some(40),
        // Without a known language, English is most likely what is spoken.
        (true, false) if known > 0 && spoken.is_none() => Some(20 - known),
        (true, false) => None,
    }
}

fn choose(info: &Value) -> Option<Track> {
    let spoken = spoken(info);
    let tracks = |field: &str, automatic: bool| {
        let named = info[field].as_object().into_iter().flat_map(Map::iter);
        named.filter(|(_, files)| files.as_array().is_some_and(|f| !f.is_empty())).map(|(name, _)| Track { name: name.clone(), automatic }).collect::<Vec<_>>()
    };
    let mut all = tracks("subtitles", false);
    all.extend(tracks("automatic_captions", true));
    let mut best: Option<(u32, Track)> = None;
    for track in all {
        if let Some(p) = points(&track, spoken)
            && best.as_ref().is_none_or(|(most, _)| p > *most)
        {
            best = Some((p, track));
        }
    }
    best.map(|(_, track)| track)
}

/// `None` if nobody wrote or recognised any words.
pub async fn read(tools: &Tools, cache: &InfoCache, url: &str) -> Result<Option<Captions>, AppError> {
    let info = cache.get(tools, &platform::parse_link(url)?).await?;
    let Some(track) = choose(&info) else { return Ok(None) };
    // yt-dlp reads the name as a pattern, so it must be a plain one.
    if track.name.contains(|c: char| !c.is_ascii_alphanumeric() && !"-_".contains(c)) {
        return Ok(None);
    }
    let folder = TempFolder::create("captions")?;
    let lines = load(tools, &info, &track, &folder.0).await?;
    Ok((!lines.is_empty()).then(|| Captions { language: track.language().to_string(), automatic: track.automatic, lines }))
}

/// Deleted again when it goes out of scope.
struct TempFolder(std::path::PathBuf);

impl TempFolder {
    fn create(purpose: &str) -> std::io::Result<Self> {
        use std::sync::atomic::{AtomicU32, Ordering};
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let name = format!("loado-{purpose}-{}-{}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed));
        let path = std::env::temp_dir().join(name);
        std::fs::create_dir_all(&path).map(|()| Self(path))
    }
}

impl Drop for TempFolder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

async fn load(tools: &Tools, info: &Value, track: &Track, folder: &Path) -> Result<Vec<Line>, AppError> {
    tools.ensure()?;
    let known = folder.join("video.json");
    infocache::write_file(info, &known, false).await?;
    let mut cmd = ytdlp::command(tools);
    cmd.args(["--quiet", "--skip-download", "--sub-format", "json3/vtt", "--output", "text"]);
    cmd.arg(if track.automatic { "--write-auto-subs" } else { "--write-subs" });
    cmd.arg("--sub-langs").arg(format!("^{}$", track.name));
    cmd.arg("--paths").arg(folder).arg("--load-info-json").arg(&known);

    let child = cmd.spawn()?;
    let _tree = ProcessTree::attach(&child)?;
    let done = tokio::time::timeout(Duration::from_secs(60), child.wait_with_output()).await.map_err(|_| AppError::Timeout)??;
    if !done.status.success() {
        return Err(AppError::from_ytdlp(&String::from_utf8_lossy(&done.stderr)));
    }
    for (ending, parse) in [("json3", from_json3 as fn(&str) -> Vec<Line>), ("vtt", from_vtt)] {
        if let Ok(text) = tokio::fs::read_to_string(folder.join(format!("text.{}.{ending}", track.name))).await {
            return Ok(parse(&text));
        }
    }
    Ok(Vec::new())
}

/// Collects lines; empty ones and repetitions are left out. Captions that
/// roll upwards show every line again together with the next one.
#[derive(Default)]
struct Collector(Vec<Line>);

impl Collector {
    fn add(&mut self, at: f64, text: &str, rolling: bool) {
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        let shown = self.0.last().map_or("", |l| l.text.as_str());
        let new = match text.strip_prefix(shown) {
            Some(rest) if !shown.is_empty() && (rest.is_empty() || rolling && rest.starts_with(' ')) => rest.trim_start(),
            _ => &text,
        };
        if !new.is_empty() {
            let new = new.to_string();
            self.0.push(Line { at, text: new });
        }
    }
}

/// YouTube's own format.
fn from_json3(text: &str) -> Vec<Line> {
    #[derive(Deserialize)]
    struct File {
        #[serde(default)]
        events: Vec<Event>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Event {
        #[serde(default)]
        t_start_ms: f64,
        #[serde(default)]
        segs: Vec<Piece>,
    }
    #[derive(Deserialize)]
    struct Piece {
        #[serde(default)]
        utf8: String,
    }
    let mut lines = Collector::default();
    for event in serde_json::from_str::<File>(text).map(|f| f.events).unwrap_or_default() {
        lines.add(event.t_start_ms / 1000.0, &event.segs.iter().map(|p| p.utf8.as_str()).collect::<String>(), false);
    }
    lines.0
}

/// WebVTT, used by nearly everyone else: a line with the times, then the
/// words until the next empty line.
fn from_vtt(text: &str) -> Vec<Line> {
    let mut lines = Collector::default();
    let mut now: Option<f64> = None;
    for row in text.lines().map(str::trim) {
        if let Some((from, _)) = row.split_once("-->") {
            now = clock(from.trim());
        } else if row.is_empty() {
            now = None;
        } else if let Some(at) = now {
            lines.add(at, &plain(row), true);
        }
    }
    lines.0
}

/// "1:02:03.500" or "02:03.500" in seconds.
fn clock(text: &str) -> Option<f64> {
    text.split(':').try_fold(0.0, |sum, part| Some(sum * 60.0 + part.replace(',', ".").parse::<f64>().ok()?))
}

/// Without markup like `<c.yellow>`, and with `&amp;` and friends resolved.
fn plain(row: &str) -> String {
    let mut out = String::new();
    for (i, part) in row.split('<').enumerate() {
        out.push_str(if i == 0 { part } else { part.split_once('>').map_or("", |(_, after)| after) });
    }
    for (code, sign) in [("&nbsp;", " "), ("&lt;", "<"), ("&gt;", ">"), ("&quot;", "\""), ("&#39;", "'"), ("&amp;", "&")] {
        out = out.replace(code, sign);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn chosen(info: Value) -> Option<(String, bool)> {
        choose(&info).map(|t| (t.name, t.automatic))
    }

    #[test]
    fn prefers_people_and_the_spoken_language() {
        let f = json!([{ "ext": "vtt" }]);
        let pick = |n: &str, a: bool| Some((n.to_string(), a));
        assert_eq!(chosen(json!({ "language": "en-US", "subtitles": { "de": f, "en": f }, "automatic_captions": { "en-orig": f } })), pick("en", false));
        assert_eq!(chosen(json!({ "language": "fr", "subtitles": { "it": f, "en": f, "de": f } })), pick("de", false));
        assert_eq!(chosen(json!({ "language": "fr", "subtitles": { "it": f }, "automatic_captions": { "de": f, "fr": f, "fr-orig": f } })), pick("fr-orig", true));
        assert_eq!(chosen(json!({ "subtitles": { "live_chat": f }, "automatic_captions": { "de": f, "en": f } })), pick("en", true));
        assert_eq!(chosen(json!({ "language": "ja", "automatic_captions": { "de": f } })), None, "a machine translation");
        assert_eq!(chosen(json!({ "subtitles": { "de": [] } })), None);
        assert_eq!(chosen(json!({})), None);
    }

    #[test]
    fn german_videos_get_german_words() {
        let f = json!([{ "ext": "vtt" }]);
        let pick = |n: &str, a: bool| Some((n.to_string(), a));
        // Dubbed in English by YouTube: both languages are called original.
        let auto = json!({ "ab": f, "en-orig": f, "en": f, "de-orig": f, "de": f });
        assert_eq!(chosen(json!({ "language": "de-DE", "automatic_captions": auto })), pick("de-orig", true));
        let formats = json!([{ "language": "en-US", "language_preference": 5 }, { "language": "de-DE", "language_preference": 10 }]);
        assert_eq!(chosen(json!({ "language": "en-US", "formats": formats, "automatic_captions": auto })), pick("de-orig", true));
        // Translated by a person, but only into English.
        assert_eq!(chosen(json!({ "language": "de", "subtitles": { "en": f }, "automatic_captions": auto })), pick("de-orig", true));
        assert_eq!(chosen(json!({ "subtitles": { "eng-US": f, "deu-DE": f } })), pick("deu-DE", false), "TikTok's names");
    }

    #[test]
    fn reads_youtube_captions() {
        let text = json!({ "events": [
            { "tStartMs": 0, "dDurationMs": 9000 },
            { "tStartMs": 1500, "segs": [{ "utf8": "Hallo" }, { "utf8": " zusammen" }] },
            { "tStartMs": 2000, "segs": [{ "utf8": "\n" }] },
            { "tStartMs": 4000, "segs": [{ "utf8": "Heute\ngeht es los" }] },
        ]});
        let line = |at, text: &str| Line { at, text: text.into() };
        assert_eq!(from_json3(&text.to_string()), [line(1.5, "Hallo zusammen"), line(4.0, "Heute geht es los")]);
        assert!(from_json3("kaputt").is_empty());
    }

    #[test]
    fn reads_vtt_and_drops_rolling_repeats() {
        let text = "WEBVTT\r\nKind: captions\r\n\r\n1\r\n00:01.000 --> 00:02.000 align:start\r\n<c.gelb>Eins</c> &amp; zwei\r\n\r\n01:00:02,500 --> 01:00:04.000\r\nEins & zwei\r\nEins & zwei drei\r\n\r\nNOTE nicht zeigen\r\n";
        let lines = from_vtt(text);
        assert_eq!(lines.iter().map(|l| (l.at, l.text.as_str())).collect::<Vec<_>>(), [(1.0, "Eins & zwei"), (3602.5, "drei")]);
        assert!(clock("quatsch").is_none());
    }

    #[tokio::test]
    #[ignore = "network"]
    async fn live_captions_youtube() {
        let found = read(&Tools::for_tests(), &InfoCache::default(), "https://www.youtube.com/watch?v=arj7oStGLkU").await.unwrap().expect("captions");
        assert_eq!((found.language.as_str(), found.automatic), ("en", false));
        assert!(found.lines.len() > 100 && found.lines.is_sorted_by(|a, b| a.at <= b.at), "{}", found.lines.len());
    }

    /// A German video that YouTube has dubbed in English.
    #[tokio::test]
    #[ignore = "network"]
    async fn live_captions_dubbed() {
        let found = read(&Tools::for_tests(), &InfoCache::default(), "https://www.youtube.com/watch?v=c9r-m6r0rdg").await.unwrap().expect("captions");
        let words = found.lines.iter().flat_map(|l| l.text.split(' ')).filter(|w| ["und", "ich", "nicht", "das"].contains(&w.to_lowercase().as_str())).count();
        assert!(found.language.starts_with("de") && words > 20, "{} {words}", found.language);
    }
}
