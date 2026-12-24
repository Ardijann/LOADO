//! What AIs and the terminal get to read: German text (it is usually passed
//! on to the user) and, for downloads, a compact machine-readable form.

use serde_json::{Map, Value, json};

use crate::bridge::Failure;
use crate::clip::Section;
use crate::error::AppError;
use crate::platform::Platform;
use crate::preset::Preset;

fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or("?")
}

fn duration(v: &Value) -> Option<String> {
    let s = v.as_f64().filter(|d| *d >= 0.0)?.round() as u64;
    Some(if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) })
}

/// 23537972 → "23,5 Mio."
fn count(v: &Value) -> Option<String> {
    let n = v.as_f64()?;
    let (value, unit) = if n >= 1e9 {
        (n / 1e9, " Mrd.")
    } else if n >= 1e6 {
        (n / 1e6, " Mio.")
    } else if n >= 1e3 {
        (n / 1e3, " Tsd.")
    } else {
        return Some(format!("{n:.0}"));
    };
    Some(format!("{}{unit}", format!("{value:.1}").replace('.', ",")))
}

fn bytes(v: &Value) -> Option<String> {
    let mut b = v.as_f64()?;
    let units = ["B", "KB", "MB", "GB"];
    let mut u = 0;
    while b >= 1000.0 && u < units.len() - 1 {
        b /= 1000.0;
        u += 1;
    }
    Some(format!("{} {}", if u == 0 { format!("{b:.0}") } else { format!("{b:.1}").replace('.', ",") }, units[u]))
}

fn quality(q: u64) -> String {
    match q {
        q if q >= 4320 => "8K".into(),
        q if q >= 2160 => "4K".into(),
        q => format!("{q}p"),
    }
}

/// "MP3 · Ausschnitt 1:20–2:05"
fn format_of(item: &Value) -> String {
    let preset = serde_json::from_value::<Preset>(item["preset"].clone()).map(Preset::label).unwrap_or_default();
    let section = serde_json::from_value::<Section>(item["section"].clone()).map(|s| format!(" · Ausschnitt {}", s.label()));
    format!("{preset}{}", section.unwrap_or_default())
}

// ------------------------------------------------------------ search, info

pub fn search(v: &Value) -> String {
    let items = v.as_array().map(Vec::as_slice).unwrap_or_default();
    if items.is_empty() {
        return "Keine Treffer.".into();
    }
    let line = |(i, r): (usize, &Value)| {
        let meta = [
            r["channel"].as_str().map(str::to_string),
            duration(&r["duration"]),
            count(&r["viewCount"]).map(|c| format!("{c} Aufrufe")),
            (r["live"] == true).then(|| "Livestream".to_string()),
        ];
        let meta = meta.into_iter().flatten().collect::<Vec<_>>().join(" · ");
        format!("{}. {}\n   {meta}\n   {}", i + 1, text(r, "title"), text(r, "url"))
    };
    items.iter().enumerate().map(line).collect::<Vec<_>>().join("\n")
}

/// A video or a playlist.
pub fn info(v: &Value) -> String {
    if v["kind"] == "playlist" { playlist(v) } else { video(v) }
}

fn playlist(v: &Value) -> String {
    /// Enough to choose from without flooding the AI's context.
    const SHOWN: usize = 100;
    let entries = v["entries"].as_array().map(Vec::as_slice).unwrap_or_default();
    let mut lines = vec![format!("Playlist: {}", text(v, "title"))];
    lines.extend(v["uploader"].as_str().map(|u| format!("Kanal: {u}")));
    lines.push(format!("Videos: {}", v["count"].as_u64().unwrap_or(entries.len() as u64)));
    lines.push("Mit download und playlist_items laden, z. B. „all“ oder „1-5,8“:".into());
    for e in entries.iter().take(SHOWN) {
        let length = duration(&e["duration"]).map(|d| format!(" ({d})")).unwrap_or_default();
        let link = if e["item"].is_null() { format!(" – {}", text(e, "url")) } else { String::new() };
        lines.push(format!("  {}. {}{length}{link}", e["index"], text(e, "title")));
    }
    if entries.len() > SHOWN {
        lines.push(format!("  … und {} weitere", entries.len() - SHOWN));
    }
    lines.join("\n")
}

fn video(v: &Value) -> String {
    let mut lines = vec![text(v, "title").to_string()];
    let mut push = |label: &str, value: Option<String>| {
        lines.extend(value.map(|value| format!("{label}: {value}")));
    };
    push("Plattform", serde_json::from_value::<Platform>(v["platform"].clone()).ok().map(|p| p.name().into()));
    push("Kanal", v["uploader"].as_str().map(str::to_string));
    push("Dauer", duration(&v["duration"]));
    push("Aufrufe", count(&v["viewCount"]));
    push("Hochgeladen", v["uploadDate"].as_str().map(str::to_string));
    let qualities: Vec<String> = v["qualities"].as_array().into_iter().flatten().filter_map(Value::as_u64).map(quality).collect();
    push("Verfügbare Qualitäten", (!qualities.is_empty()).then(|| qualities.join(", ")));
    if let Some(best) = v["best"].as_object() {
        let mut b = quality(best["quality"].as_u64().unwrap_or(0));
        if let Some(fps) = best["fps"].as_u64().filter(|f| *f > 30) {
            b.push_str(&format!(", {fps} fps"));
        }
        if best["hdr"] == true {
            b.push_str(", HDR");
        }
        push("Beste Qualität (format=best)", Some(b));
    }
    push("Kompatibel als MP4 (format=compatible)", v["compatibleQuality"].as_u64().map(quality));
    push("Audio (format=mp3 / m4a)", Some(if v["hasAudio"] == true { "ja".into() } else { "nein".into() }));
    push("Link", v["url"].as_str().map(str::to_string));
    push("Gehört zur Playlist", v["playlistUrl"].as_str().map(str::to_string));
    let chapters: Vec<String> = v["chapters"]
        .as_array()
        .into_iter()
        .flatten()
        .take(60)
        .map(|c| format!("  {}–{} {}", duration(&c["start"]).unwrap_or_default(), duration(&c["end"]).unwrap_or_default(), c["title"].as_str().unwrap_or("")))
        .collect();
    if !chapters.is_empty() {
        lines.push("Kapitel (für start/end):".into());
        lines.extend(chapters);
    }
    lines.join("\n")
}

// -------------------------------------------------------------- downloads

pub fn status_word(item: &Value) -> String {
    match text(item, "status") {
        "queued" => "Wartet".into(),
        "preparing" => "Wird vorbereitet".into(),
        "downloading" => format!("{:.0} %", item["progress"].as_f64().unwrap_or(0.0) * 100.0),
        "processing" => "Wird verarbeitet".into(),
        "done" => "Fertig".into(),
        "failed" => "Fehlgeschlagen".into(),
        "canceled" => "Abgebrochen".into(),
        other => other.to_string(),
    }
}

/// The reason in one sentence, plus the technical text when the sentence
/// alone doesn't say what happened.
fn reason(code: &str, message: &str, detail: Option<&str>) -> String {
    let vague = matches!(code, "unknown" | "forbidden" | "format_unavailable" | "io" | "config_unreadable" | "tool_missing" | "app_connection");
    match detail.map(str::trim).filter(|d| vague && !d.is_empty()) {
        Some(d) => format!("{message} [{code}] {}", d.chars().take(300).collect::<String>()),
        None => format!("{message} [{code}]"),
    }
}

/// What an AI should (not) do about an error. Without this, many try to
/// write a downloader of their own, which fails for the same reason.
fn advice(code: &str) -> Option<&'static str> {
    Some(match code {
        "private" | "login_required" | "age_restricted" | "drm" | "geo_blocked" => {
            "Das liegt am Video selbst; ein eigenes Skript oder ein anderes Programm scheitert daran genauso. Dem Nutzer den Grund nennen."
        }
        "rate_limited" | "bot_check" | "network" | "app_timeout" => "Später mit retry_download erneut versuchen.",
        "folder_denied" => "Ohne folder herunterladen; die Datei landet dann im Download-Ordner.",
        "folder_pending" => "Auf dem Bildschirm des Nutzers steht die Frage. Nach der Antwort denselben Aufruf wiederholen.",
        "ai_disabled" => "Der Nutzer kann den KI-Zugriff in LOADO unter Einstellungen einschalten.",
        "playlist" => "Mit get_video_info die Videos ansehen, dann download mit playlist_items aufrufen.",
        _ => return None,
    })
}

pub fn failure(f: &Failure) -> String {
    let reason = reason(&f.code, &f.message, f.detail.as_deref());
    match advice(&f.code) {
        Some(a) => format!("{reason}\n{a}"),
        None => reason,
    }
}

pub fn failure_data(f: &Failure) -> Value {
    json!({ "error": { "code": f.code, "message": f.message, "detail": f.detail } })
}

fn item_error(item: &Value) -> (String, String) {
    let code = item["error"]["code"].as_str().unwrap_or("unknown").to_string();
    let message = AppError::message_for(&code).to_string();
    let reason = reason(&code, &message, item["error"]["detail"].as_str());
    (code, reason)
}

/// One download in a few lines.
fn one(item: &Value) -> String {
    let title = text(item, "title");
    let id = text(item, "id");
    match text(item, "status") {
        "done" => {
            let size = bytes(&item["fileSize"]).map(|s| format!(" ({s})")).unwrap_or_default();
            let start = if item["existing"] == true { "Schon heruntergeladen" } else { "Fertig heruntergeladen" };
            format!("{start}: {title}{size}\nFormat: {}\nGespeichert unter: {}", format_of(item), text(item, "filePath"))
        }
        "canceled" => format!("Download abgebrochen: {title} (ID {id})"),
        "failed" => {
            let (code, reason) = item_error(item);
            let advice = advice(&code).map(|a| format!("\n{a}")).unwrap_or_default();
            format!("Download fehlgeschlagen: {title} (ID {id})\nGrund: {reason}{advice}")
        }
        _ => format!("Läuft noch in LOADO: {title} – {} (ID {id})", status_word(item)),
    }
}

/// The state of downloads somebody asked for or waits for.
pub fn downloads(items: &[Value]) -> String {
    let running = items.iter().filter(|i| crate::bridge::is_active(i)).count();
    let hint = (running > 0).then_some("Der Download läuft in LOADO weiter. Mit wait_for_downloads auf das Ende warten.");
    let body = match items {
        [] => return "Keine Downloads gefunden.".into(),
        [item] => one(item),
        _ => {
            let of = |s: &str| items.iter().filter(|i| i["status"] == s).count();
            let parts = [(of("done"), "fertig"), (running, "laufen noch"), (of("failed"), "fehlgeschlagen"), (of("canceled"), "abgebrochen")];
            let summary = parts.iter().filter(|(n, _)| *n > 0).map(|(n, w)| format!("{n} {w}")).collect::<Vec<_>>().join(", ");
            format!("{} Downloads: {summary}\n{}", items.len(), list(items))
        }
    };
    match hint {
        Some(h) => format!("{body}\n{h}"),
        None => body,
    }
}

pub fn list(items: &[Value]) -> String {
    if items.is_empty() {
        return "Keine Downloads gefunden.".into();
    }
    let line = |i: &Value| {
        let mut line = format!("- {} [{}] – {}", text(i, "title"), format_of(i), status_word(i));
        if i["status"] == "done" {
            if i["fileMissing"] == true {
                line.push_str(" (Datei nicht mehr vorhanden)");
            } else {
                line.push_str(&format!(": {}", text(i, "filePath")));
            }
        } else if i["status"] == "failed" {
            line.push_str(&format!(": {}", item_error(i).1));
        }
        line + &format!(" (ID {})", text(i, "id"))
    };
    items.iter().map(line).collect::<Vec<_>>().join("\n")
}

/// The same for programs: only what is needed to go on with.
pub fn download_data(items: &[Value]) -> Value {
    let compact = |i: &Value| {
        let mut out = Map::new();
        for key in ["id", "status", "title", "url", "filePath", "fileSize", "fileMissing", "existing"] {
            match &i[key] {
                Value::Null | Value::Bool(false) => {}
                v => {
                    out.insert(key.into(), v.clone());
                }
            }
        }
        out.insert("format".into(), format_of(i).into());
        if crate::bridge::is_active(i) {
            out.insert("progress".into(), json!((i["progress"].as_f64().unwrap_or(0.0) * 100.0).round() / 100.0));
        }
        if i["status"] == "failed" {
            let code = item_error(i).0;
            out.insert("error".into(), json!({ "code": code, "message": AppError::message_for(&code), "detail": i["error"]["detail"] }));
        }
        Value::Object(out)
    };
    json!({ "downloads": items.iter().map(compact).collect::<Vec<_>>() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_and_info_read_well() {
        let s = search(&json!([{ "title": "Big Buck Bunny", "url": "https://www.youtube.com/watch?v=x", "channel": "Blender", "duration": 635.0, "viewCount": 23537972, "live": false }]));
        assert!(s.contains("1. Big Buck Bunny"), "{s}");
        assert!(s.contains("Blender · 10:35 · 23,5 Mio. Aufrufe"), "{s}");
        let v = info(&json!({ "kind": "video", "platform": "soundcloud", "title": "Mix", "chapters": [{ "start": 0.0, "end": 83.0, "title": "Intro" }] }));
        assert!(v.contains("Plattform: SoundCloud") && v.contains("Kapitel (für start/end):\n  0:00–1:23 Intro"), "{v}");
        let p = info(&json!({ "kind": "playlist", "title": "Kurs", "count": 2, "entries": [{ "index": 1, "title": "Eins", "url": "https://youtu.be/a", "duration": 61.0, "item": null }] }));
        assert!(p.contains("Playlist: Kurs") && p.contains("  1. Eins (1:01) – https://youtu.be/a"), "{p}");
        assert_eq!(bytes(&json!(743212891)).unwrap(), "743,2 MB");
    }

    #[test]
    fn single_download_reads_well() {
        let done = downloads(&[json!({ "status": "done", "title": "Zoo", "fileSize": 356558, "preset": { "kind": "mp3" }, "filePath": "C:\\x\\Zoo.mp3" })]);
        assert!(done.contains("Zoo (356,6 KB)") && done.contains("MP3") && done.contains("C:\\x\\Zoo.mp3"), "{done}");
        let clip = downloads(&[json!({ "status": "done", "title": "Z", "preset": { "kind": "best" }, "section": { "start": 80.0, "end": 125.0 }, "filePath": "x" })]);
        assert!(clip.contains("Beste Qualität · Ausschnitt 1:20–2:05"), "{clip}");
        let failed = downloads(&[json!({ "id": "1", "status": "failed", "title": "X", "error": { "code": "private" } })]);
        assert!(failed.contains("privat") && failed.contains("[private]") && failed.contains("eigenes Skript"), "{failed}");
        let unknown = downloads(&[json!({ "id": "1", "status": "failed", "title": "X", "error": { "code": "unknown", "detail": "ERROR: boom" } })]);
        assert!(unknown.contains("ERROR: boom"), "{unknown}");
        let running = downloads(&[json!({ "id": "7", "status": "downloading", "progress": 0.42, "title": "X" })]);
        assert!(running.contains("42 %") && running.contains("wait_for_downloads"), "{running}");
    }

    #[test]
    fn several_downloads_are_summed_up() {
        let items = [
            json!({ "id": "1", "status": "done", "title": "A", "preset": { "kind": "best" }, "filePath": "C:\\a.mp4", "fileMissing": false, "existing": true }),
            json!({ "id": "2", "status": "failed", "title": "B", "error": { "code": "private", "detail": "x" } }),
        ];
        let s = downloads(&items);
        assert!(s.starts_with("2 Downloads: 1 fertig, 1 fehlgeschlagen\n- A"), "{s}");
        let d = download_data(&items);
        assert_eq!(d["downloads"][0], json!({ "id": "1", "status": "done", "title": "A", "filePath": "C:\\a.mp4", "existing": true, "format": "Beste Qualität" }));
        assert_eq!(d["downloads"][1]["error"]["code"], "private");
    }
}
