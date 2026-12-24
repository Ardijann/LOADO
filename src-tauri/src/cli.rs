//! The terminal command: `loado download <link>` and friends.
//!
//! The console program in src-tauri/cli starts `loado.exe --cli …` and passes
//! its output through (a windowed program can't write to a terminal itself).
//! Results go to stdout, progress and errors to stderr. Exit code 0: all
//! good, 1: something failed, 2: wrong usage.

use std::io::Write;
use std::path::Path;

use serde_json::{Value, json};

use crate::answers;
use crate::bridge::{self, Failure};
use crate::ipc::{DownloadParams, Request};

const HELP: &str = "\
LOADO – Videos und Audio herunterladen

  loado download <Link> [<Link> …]   herunterladen und auf das Ende warten
      --format <Format>    best (Standard), compatible, 2160p … 360p, mp3, m4a
      --folder <Ordner>    anderer Zielordner, z. B. . (LOADO fragt einmal nach)
      --name <Name>        Dateiname ohne Endung
      --start / --end      nur ein Ausschnitt, z. B. --start 1:20 --end 2:05
      --items <Auswahl>    aus einer Playlist: all oder 1-5,8
      --again              auch laden, wenn die Datei schon da ist
      --no-wait            nicht warten
  loado info <Link>                  Titel, Qualitäten, Kapitel oder Playlist
  loado search <Suchwörter>          YouTube durchsuchen (--limit 10)
  loado list                         Downloads (--status active|done|failed)
  loado wait [<ID> …]                auf laufende Downloads warten
  loado cancel <ID>                  abbrechen
  loado retry <ID>                   erneut versuchen
  loado mcp                          MCP-Server über stdin/stdout

  --json gibt Ergebnisse als JSON aus. Strg+C beendet nur das Warten;
  Downloads laufen in LOADO weiter.";

/// Options that are followed by a value.
const WITH_VALUE: [&str; 9] = ["format", "folder", "name", "start", "end", "items", "limit", "status", "client"];
const SWITCHES: [&str; 4] = ["again", "no-wait", "json", "help"];

#[derive(Debug, Default, PartialEq)]
struct Args {
    words: Vec<String>,
    values: Vec<(String, String)>,
    switches: Vec<String>,
}

impl Args {
    fn parse(args: impl IntoIterator<Item = String>) -> Result<Self, String> {
        let mut out = Self::default();
        let mut args = args.into_iter();
        let mut only_words = false;
        while let Some(a) = args.next() {
            let a = if a == "-h" { "--help".to_string() } else { a };
            match a.strip_prefix("--") {
                Some("") if !only_words => only_words = true,
                Some(option) if !only_words => {
                    let (name, inline) = option.split_once('=').map_or((option, None), |(n, v)| (n, Some(v.to_string())));
                    if WITH_VALUE.contains(&name) {
                        let value = inline.or_else(|| args.next()).ok_or(format!("Nach --{name} fehlt etwas."))?;
                        out.values.push((name.into(), value));
                    } else if SWITCHES.contains(&name) && inline.is_none() {
                        out.switches.push(name.into());
                    } else {
                        return Err(format!("Unbekannte Option: --{name}"));
                    }
                }
                _ => out.words.push(a),
            }
        }
        Ok(out)
    }

    fn value(&self, name: &str) -> Option<String> {
        self.values.iter().rev().find(|(n, _)| n == name).map(|(_, v)| v.clone())
    }

    fn on(&self, name: &str) -> bool {
        self.switches.iter().any(|s| s == name)
    }
}

/// Prints and ends the program if nobody reads it any more (Ctrl+C).
fn print(to_stdout: bool, text: &str) {
    let ok = if to_stdout { writeln!(std::io::stdout(), "{text}") } else { writeln!(std::io::stderr(), "{text}") };
    if ok.is_err() {
        std::process::exit(1);
    }
}

/// Runs a command and returns the exit code.
pub fn run(args: Vec<String>) -> i32 {
    let args = match Args::parse(args) {
        Ok(a) => a,
        Err(e) => {
            print(false, &format!("{e}\n\n{HELP}"));
            return 2;
        }
    };
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("tokio runtime");
    let json = args.on("json");
    match runtime.block_on(execute(args)) {
        Ok(Output { text, data, ok }) => {
            print(true, &if json { data.unwrap_or_else(|| json!({ "text": text })).to_string() } else { text });
            if ok { 0 } else { 1 }
        }
        Err(Problem::Usage(e)) => {
            print(false, &format!("{e}\n\n{HELP}"));
            2
        }
        Err(Problem::Failed(f)) => {
            if json {
                print(true, &answers::failure_data(&f).to_string());
            } else {
                print(false, &answers::failure(&f));
            }
            1
        }
    }
}

struct Output {
    text: String,
    data: Option<Value>,
    ok: bool,
}

enum Problem {
    Usage(String),
    Failed(Failure),
}

impl From<Failure> for Problem {
    fn from(f: Failure) -> Self {
        Problem::Failed(f)
    }
}

async fn execute(args: Args) -> Result<Output, Problem> {
    let (command, words) = match args.words.split_first() {
        Some((c, w)) if !args.on("help") => (c.as_str(), w),
        _ => return Ok(Output { text: HELP.into(), data: None, ok: true }),
    };
    let first = |what: &str| words.first().cloned().ok_or_else(|| Problem::Usage(format!("Es fehlt: {what}")));
    let show = |text: String, data: Value| Ok(Output { text, data: Some(data), ok: true });
    match command {
        "help" => Ok(Output { text: HELP.into(), data: None, ok: true }),
        "version" => Ok(Output { text: format!("LOADO {}", env!("CARGO_PKG_VERSION")), data: None, ok: true }),
        "info" => {
            let v = bridge::call(&Request::Info { url: first("ein Link")? }).await?;
            show(answers::info(&v), v)
        }
        "search" => {
            first("ein Suchbegriff")?;
            let limit = args.value("limit").and_then(|l| l.parse().ok()).unwrap_or(10);
            let v = bridge::call(&Request::Search { query: words.join(" "), limit }).await?;
            show(answers::search(&v), v)
        }
        "list" => {
            let limit = args.value("limit").and_then(|l| l.parse().ok()).unwrap_or(20);
            let query = (!words.is_empty()).then(|| words.join(" "));
            let v = bridge::call(&Request::List { status: args.value("status").unwrap_or_else(|| "all".into()), query, limit }).await?;
            let items = v.as_array().map(Vec::as_slice).unwrap_or_default();
            show(answers::list(items), answers::download_data(items))
        }
        "cancel" => {
            let v = bridge::call(&Request::Cancel { id: first("eine ID")? }).await?;
            show(if v["canceled"] == true { "Download abgebrochen.".into() } else { "Der Download lief nicht mehr.".into() }, v)
        }
        "retry" => {
            let item = bridge::call(&Request::Retry { id: first("eine ID")? }).await?;
            finish(vec![item], &args).await
        }
        "wait" => {
            let req = if words.is_empty() { Request::List { status: "active".into(), query: None, limit: 100 } } else { Request::StatusAll { ids: words.to_vec() } };
            let items = bridge::call(&req).await?.as_array().cloned().unwrap_or_default();
            if items.len() < words.len() {
                return Err(Failure::new("not_found", "Mindestens einen dieser Downloads gibt es nicht.").into());
            }
            finish(items, &args).await
        }
        "download" => {
            first("ein Link")?;
            download(words, &args).await
        }
        other => Err(Problem::Usage(format!("Unbekannter Befehl: {other}"))),
    }
}

async fn download(urls: &[String], args: &Args) -> Result<Output, Problem> {
    if urls.len() > 1 && args.value("name").is_some() {
        return Err(Problem::Usage("--name geht nur mit einem einzelnen Link.".into()));
    }
    // Relative to where the command was typed.
    let folder = args.value("folder").map(|f| std::env::current_dir().unwrap_or_default().join(clean_dots(&f)).to_string_lossy().into_owned());
    let mut items = Vec::new();
    for url in urls {
        let params = DownloadParams {
            url: url.clone(),
            format: args.value("format").unwrap_or_else(|| "best".into()),
            file_name: args.value("name"),
            start: args.value("start"),
            end: args.value("end"),
            folder: folder.clone(),
            playlist_items: args.value("items"),
            again: args.on("again"),
            client: Some(args.value("client").unwrap_or_else(|| "Terminal".into())),
        };
        match bridge::call(&Request::Download(Box::new(params))).await {
            Ok(mut v) => match v["items"].take() {
                Value::Array(list) => items.extend(list),
                _ => items.push(v),
            },
            Err(f) if urls.len() == 1 => return Err(f.into()),
            Err(f) => items.push(json!({ "status": "failed", "title": url, "url": url, "id": "–", "error": { "code": f.code, "detail": f.detail } })),
        }
    }
    finish(items, args).await
}

/// "." and ".\x" without the dot, which `folders` would keep in the path.
fn clean_dots(folder: &str) -> String {
    let parts = Path::new(folder).components().filter(|c| !matches!(c, std::path::Component::CurDir));
    parts.collect::<std::path::PathBuf>().to_string_lossy().into_owned()
}

/// Waits (unless told not to) and says how it went.
async fn finish(mut items: Vec<Value>, args: &Args) -> Result<Output, Problem> {
    if !args.on("no-wait") {
        let mut last = String::new();
        bridge::follow(&mut items, |items| {
            let now = match items {
                [] => String::new(),
                [item] => format!("{}: {}", item["title"].as_str().unwrap_or("?"), answers::status_word(item)),
                _ => format!("{} von {} fertig", items.iter().filter(|i| !bridge::is_active(i)).count(), items.len()),
            };
            if now != last && items.iter().any(bridge::is_active) {
                print(false, &now);
                last = now;
            }
        })
        .await?;
    }
    let ok = !items.iter().any(|i| matches!(i["status"].as_str(), Some("failed" | "canceled")));
    let text = answers::downloads(&items).replace("Mit wait_for_downloads", "Mit „loado wait“").replace("Mit get_video_info", "Mit „loado info“");
    Ok(Output { text, data: Some(answers::download_data(&items)), ok })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(line: &str) -> Result<Args, String> {
        Args::parse(line.split(' ').map(str::to_string))
    }

    #[test]
    fn reads_arguments() {
        let a = parse("download https://youtu.be/x --format mp3 --folder=C:\\a --again https://youtu.be/y").unwrap();
        assert_eq!(a.words, ["download", "https://youtu.be/x", "https://youtu.be/y"]);
        assert_eq!((a.value("format").as_deref(), a.value("folder").as_deref(), a.on("again"), a.on("json")), (Some("mp3"), Some("C:\\a"), true, false));
        assert_eq!(parse("search -- --x").unwrap().words, ["search", "--x"]);
        assert!(parse("download x --formt mp3").is_err());
        assert!(parse("download x --format").is_err());
        assert!(parse("-h").unwrap().on("help"));
    }

    #[test]
    fn cleans_relative_folders() {
        assert_eq!(clean_dots("."), "");
        assert_eq!(Path::new(&clean_dots("./videos")), Path::new("videos"));
    }
}
