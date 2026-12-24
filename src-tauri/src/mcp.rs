//! MCP server mode (`loado.exe --mcp`): lets AIs use LOADO.
//!
//! The AI program starts this process and talks JSON-RPC over stdin/stdout
//! (Model Context Protocol). Every tool call is forwarded to the LOADO app
//! (`bridge`), which is started in the background if needed. Downloads
//! therefore appear in LOADO like any other download, and keep running there
//! when the AI program is closed.
//!
//! Two generations of the protocol are spoken: since 2026-07-28 every request
//! carries its own version and client (in `_meta`); before that a connection
//! began with `initialize`.

use std::collections::HashMap;
use std::future::Future;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};
use tokio::sync::watch;

use crate::answers;
use crate::bridge::{self, Failure};
use crate::ipc::{DownloadParams, Request};

const MODERN_PROTOCOL: &str = "2026-07-28";
/// Versions with `initialize`, newest first.
const LEGACY_PROTOCOLS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
/// Answer to every call within this time: several AI programs give up after
/// 60 seconds. What isn't done by then continues in LOADO.
const ANSWER_WITHIN: Duration = Duration::from_secs(50);
const HEARTBEAT: Duration = Duration::from_secs(2);
const MAX_URLS: usize = 50;

const META_VERSION: &str = "io.modelcontextprotocol/protocolVersion";
const META_CLIENT: &str = "io.modelcontextprotocol/clientInfo";
const META_SERVER: &str = "io.modelcontextprotocol/serverInfo";

const INSTRUCTIONS: &str = "\
LOADO is the video and audio downloader installed on the user's computer. Use it whenever the user wants to download, save, \
clip or convert to MP3 something from YouTube, TikTok, Instagram, X/Twitter, Facebook, Vimeo, Twitch, SoundCloud or \
another video site. Do not write a download script and do not install yt-dlp or ffmpeg: LOADO already contains them, keeps \
them up to date, retries and resumes by itself, and shows the user the progress.

Typical use: call download with the link (search_videos finds a YouTube link if there is none). It needs no preparation; \
get_video_info is only needed to look up chapters, qualities or the videos of a playlist. The answer contains the full path of \
the saved file. Longer downloads keep running in LOADO; call wait_for_downloads until they are finished.

Files go to the user's download folder. To put them into a project, pass folder as an absolute path; LOADO asks the user once \
per folder. Videos that need a login, are private, age-restricted or copy-protected cannot be downloaded by any means here: \
tell the user the reason instead of trying another tool. Results are in German; answer in the user's language.";

pub fn run() {
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("tokio runtime");
    runtime.block_on(serve());
}

async fn serve() {
    let (tx, mut rx) = unbounded_channel::<Value>();
    // A single writer keeps concurrent replies from interleaving on stdout.
    let writer = tokio::spawn(async move {
        let mut out = tokio::io::stdout();
        while let Some(msg) = rx.recv().await {
            let mut line = serde_json::to_vec(&msg).unwrap_or_default();
            line.push(b'\n');
            if out.write_all(&line).await.is_err() || out.flush().await.is_err() {
                break;
            }
        }
    });

    let mut server = Server { tx, client: None, running: Arc::default() };
    let mut lines = BufReader::new(tokio::io::stdin()).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        if line.trim().is_empty() {
            continue;
        }
        match serde_json::from_str::<Value>(&line) {
            Ok(msg) => server.dispatch(msg),
            Err(_) => server.send(json!({ "jsonrpc": "2.0", "id": null, "error": { "code": -32700, "message": "Parse error" } })),
        }
    }
    drop(server);
    let _ = writer.await;
}

/// Why the AI program is no longer interested in an answer.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Withdrawn {
    /// The user pressed stop: cancels what the call started.
    Canceled,
    /// It only got tired of waiting: the download goes on.
    TimedOut,
}

type Running = Arc<Mutex<HashMap<String, watch::Sender<Option<Withdrawn>>>>>;

struct Server {
    tx: UnboundedSender<Value>,
    /// Set by `initialize`.
    client: Option<String>,
    /// Tool calls that aren't answered yet, by request id.
    running: Running,
}

/// JSON-RPC error of a request.
struct RpcError {
    code: i32,
    message: String,
    data: Option<Value>,
}

impl RpcError {
    fn new(code: i32, message: impl Into<String>) -> Self {
        Self { code, message: message.into(), data: None }
    }
}

impl Server {
    fn send(&self, msg: Value) {
        let _ = self.tx.send(msg);
    }

    /// Handles one incoming message. Tool calls run concurrently.
    fn dispatch(&mut self, msg: Value) {
        let Some(method) = msg.get("method").and_then(Value::as_str) else { return }; // a response; we send no requests
        let params = msg.get("params").cloned().unwrap_or_else(|| json!({}));
        let Some(id) = msg.get("id").filter(|id| !id.is_null()).cloned() else {
            if method == "notifications/cancelled" {
                self.withdraw(&params);
            }
            return;
        };
        let modern = match is_modern(method, &params) {
            Ok(m) => m,
            Err(e) => return self.send(error_reply(&id, e)),
        };
        if method == "initialize" {
            self.client = params.get("clientInfo").map(client_name);
        }
        if method != "tools/call" {
            let answer = answer(method, &params, modern);
            return self.send(answer.map_or_else(|e| error_reply(&id, e), |r| reply(&id, r)));
        }

        let name = params.get("name").and_then(Value::as_str).unwrap_or_default().to_string();
        if !tool_definitions().as_array().is_some_and(|t| t.iter().any(|t| t["name"] == name.as_str())) {
            return self.send(error_reply(&id, RpcError::new(-32602, format!("Unknown tool: {name}"))));
        }
        let (withdraw, withdrawn) = watch::channel(None);
        let key = id.to_string();
        self.running.lock().unwrap().insert(key.clone(), withdraw);
        let call = Call {
            args: params.get("arguments").cloned().unwrap_or_else(|| json!({})),
            client: params.pointer("/_meta").and_then(|m| m.get(META_CLIENT)).map(client_name).or_else(|| self.client.clone()),
            progress: Progress {
                token: params.pointer("/_meta/progressToken").cloned(),
                tx: self.tx.clone(),
                last: Arc::default(),
                withdrawn: withdrawn.clone(),
            },
            withdrawn,
            deadline: Instant::now() + ANSWER_WITHIN,
        };
        let (tx, running) = (self.tx.clone(), self.running.clone());
        tokio::spawn(async move {
            let withdrawn = call.withdrawn.clone();
            let outcome = call.run(&name).await;
            running.lock().unwrap().remove(&key);
            // A withdrawn request gets no answer.
            if withdrawn.borrow().is_none() {
                let _ = tx.send(reply(&id, decorate(tool_result(outcome), modern, None)));
            }
        });
    }

    fn withdraw(&self, params: &Value) {
        let Some(id) = params.get("requestId") else { return };
        let reason = params.get("reason").and_then(Value::as_str).unwrap_or_default().to_lowercase();
        let why = if reason.contains("timed out") || reason.contains("timeout") { Withdrawn::TimedOut } else { Withdrawn::Canceled };
        if let Some(call) = self.running.lock().unwrap().get(&id.to_string()) {
            let _ = call.send(Some(why));
        }
    }
}

fn reply(id: &Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

fn error_reply(id: &Value, e: RpcError) -> Value {
    let mut error = json!({ "code": e.code, "message": e.message });
    if let Some(data) = e.data {
        error["data"] = data;
    }
    json!({ "jsonrpc": "2.0", "id": id, "error": error })
}

fn supported_versions() -> Vec<&'static str> {
    std::iter::once(MODERN_PROTOCOL).chain(LEGACY_PROTOCOLS).collect()
}

/// Which generation of the protocol a request uses.
fn is_modern(method: &str, params: &Value) -> Result<bool, RpcError> {
    match params.pointer("/_meta").and_then(|m| m.get(META_VERSION)).and_then(Value::as_str) {
        Some(MODERN_PROTOCOL) => Ok(true),
        Some(other) => Err(RpcError {
            code: -32022,
            message: "Unsupported protocol version".into(),
            data: Some(json!({ "supported": supported_versions(), "requested": other })),
        }),
        None if method == "server/discover" => Err(RpcError::new(-32602, format!("Missing _meta[\"{META_VERSION}\"]"))),
        None => Ok(false),
    }
}

fn server_info() -> Value {
    json!({ "name": "loado", "title": "LOADO", "version": env!("CARGO_PKG_VERSION") })
}

/// Adds what the newer protocol expects in every result.
fn decorate(mut result: Value, modern: bool, cache: Option<Duration>) -> Value {
    if modern {
        result["resultType"] = "complete".into();
        result["_meta"] = json!({ META_SERVER: server_info() });
        if let Some(ttl) = cache {
            result["ttlMs"] = (ttl.as_millis() as u64).into();
            result["cacheScope"] = "public".into();
        }
    }
    result
}

/// Answers for the requests that need no app access.
fn answer(method: &str, params: &Value, modern: bool) -> Result<Value, RpcError> {
    const STATIC: Option<Duration> = Some(Duration::from_secs(60 * 60));
    let result = match method {
        "initialize" => {
            let wanted = params.get("protocolVersion").and_then(Value::as_str);
            let version = LEGACY_PROTOCOLS.iter().find(|v| Some(**v) == wanted).unwrap_or(&LEGACY_PROTOCOLS[0]);
            json!({ "protocolVersion": version, "capabilities": { "tools": {} }, "serverInfo": server_info(), "instructions": INSTRUCTIONS })
        }
        "server/discover" => decorate(
            json!({ "supportedVersions": supported_versions(), "capabilities": { "tools": {} }, "instructions": INSTRUCTIONS }),
            modern,
            STATIC,
        ),
        "tools/list" => decorate(json!({ "tools": tool_definitions() }), modern, STATIC),
        "ping" => decorate(json!({}), modern, None),
        _ => return Err(RpcError::new(-32601, "Method not found")),
    };
    Ok(result)
}

/// A readable name for the AI program, shown in LOADO's list.
fn client_name(info: &Value) -> String {
    let field = |k: &str| info.get(k).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty());
    let name = field("name").unwrap_or("KI");
    let lower = name.to_lowercase();
    for (part, label) in [("claude-code", "Claude Code"), ("claude", "Claude"), ("codex", "Codex"), ("cursor", "Cursor"), ("copilot", "Copilot"), ("visual studio code", "Copilot"), ("gemini", "Gemini")] {
        if lower.contains(part) {
            return label.into();
        }
    }
    field("title").unwrap_or(name).chars().take(40).collect()
}

// ------------------------------------------------------------------ tools

pub fn tool_definitions() -> Value {
    let id_list = json!({ "type": "array", "items": { "type": "string" }, "description": "Download IDs. Leave out to mean every download that is still running." });
    json!([
        {
            "name": "download",
            "title": "Herunterladen",
            "description": "Download videos or audio from a link and save them on the user's computer. Use this instead of writing a script or running yt-dlp. Works with YouTube, TikTok, Instagram, X/Twitter, Facebook, Vimeo, Twitch, SoundCloud and many other sites. Returns the full path of each saved file. Pass url for one link or urls for several (downloaded in parallel). To get only a part of a video, pass start and/or end: only that part is transferred and the cut is exact. For playlists and channels pass playlist_items. Asking again for something already saved returns the existing file. Waits up to 50 seconds; longer downloads keep running and can be followed with wait_for_downloads.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "url": { "type": "string", "description": "Link to a video, track, post, playlist or channel" },
                    "urls": { "type": "array", "items": { "type": "string" }, "maxItems": MAX_URLS, "description": "Several links instead of url" },
                    "format": {
                        "type": "string",
                        "enum": ["best", "compatible", "2160p", "1440p", "1080p", "720p", "480p", "360p", "mp3", "m4a"],
                        "default": "best",
                        "description": "best = highest quality; compatible = H.264 MP4 that plays and edits everywhere; 2160p to 360p = that resolution or the next lower one; mp3 / m4a = audio only"
                    },
                    "folder": { "type": "string", "description": "Absolute path of the folder to save into, e.g. inside the current project. The user is asked once per folder. Default: the user's download folder" },
                    "file_name": { "type": "string", "description": "File name without folder and extension (only with a single video). Default: the video's title" },
                    "start": { "type": "string", "description": "Start of the part to download, e.g. 1:20 or 1:02:03. Default: beginning" },
                    "end": { "type": "string", "description": "End of the part to download, e.g. 2:05. Default: end of the video" },
                    "playlist_items": { "type": "string", "description": "Which videos of a playlist or channel: \"all\" or positions like \"1-5,8\" (see get_video_info). They are saved in a subfolder named after the playlist" },
                    "again": { "type": "boolean", "default": false, "description": "Download again even if the file is already there" },
                    "wait": { "type": "boolean", "default": true, "description": "false returns as soon as the download is queued" }
                }
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "openWorldHint": true }
        },
        {
            "name": "wait_for_downloads",
            "title": "Auf Downloads warten",
            "description": "Wait until downloads are finished and get the paths of the saved files. Returns after at most 50 seconds; if something is still running then, call it again.",
            "inputSchema": { "type": "object", "properties": { "ids": id_list } },
            "annotations": { "readOnlyHint": true, "openWorldHint": false }
        },
        {
            "name": "get_video_info",
            "title": "Video-Infos abrufen",
            "description": "Look up a link without downloading: title, channel, duration, chapters (with times, useful for start/end) and available qualities, or the numbered videos of a playlist or channel. Not needed before download.",
            "inputSchema": {
                "type": "object",
                "properties": { "url": { "type": "string", "description": "Link to a video, playlist or channel" } },
                "required": ["url"]
            },
            "annotations": { "readOnlyHint": true, "openWorldHint": true }
        },
        {
            "name": "search_videos",
            "title": "YouTube durchsuchen",
            "description": "Search YouTube by keywords. Returns title, channel, duration, views and link per result.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "Search terms" },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 25, "default": 5, "description": "Number of results" }
                },
                "required": ["query"]
            },
            "annotations": { "readOnlyHint": true, "openWorldHint": true }
        },
        {
            "name": "list_downloads",
            "title": "Downloads anzeigen",
            "description": "List LOADO's downloads (running, finished, failed) with status, progress, file path and ID, newest first.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "status": { "type": "string", "enum": ["active", "done", "failed", "all"], "default": "all" },
                    "query": { "type": "string", "description": "Filter by title, channel, link or file name" },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 100, "default": 20 }
                }
            },
            "annotations": { "readOnlyHint": true, "openWorldHint": false }
        },
        {
            "name": "cancel_download",
            "title": "Download abbrechen",
            "description": "Cancel a running or queued download.",
            "inputSchema": { "type": "object", "properties": { "id": { "type": "string", "description": "Download ID" } }, "required": ["id"] },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true, "openWorldHint": false }
        },
        {
            "name": "retry_download",
            "title": "Erneut versuchen",
            "description": "Start a failed or canceled download again. LOADO already retries temporary problems by itself, so this mainly helps after a while.",
            "inputSchema": { "type": "object", "properties": { "id": { "type": "string", "description": "Download ID" } }, "required": ["id"] },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "openWorldHint": true }
        }
    ])
}

/// What a tool found out: text, and data if there is more than text to it.
struct Answer {
    text: String,
    data: Option<Value>,
    is_error: bool,
}

impl Answer {
    fn text(text: String) -> Self {
        Self { text, data: None, is_error: false }
    }

    fn downloads(items: &[Value]) -> Self {
        // Partial success is no error; the text says what failed.
        let is_error = !items.is_empty() && items.iter().all(|i| matches!(i["status"].as_str(), Some("failed" | "canceled")));
        Self { text: answers::downloads(items), data: Some(answers::download_data(items)), is_error }
    }
}

fn tool_result(outcome: Result<Answer, Failure>) -> Value {
    let a = outcome.unwrap_or_else(|f| Answer { text: answers::failure(&f), data: Some(answers::failure_data(&f)), is_error: true });
    let mut result = json!({ "content": [{ "type": "text", "text": a.text }], "isError": a.is_error });
    if let Some(data) = a.data {
        result["structuredContent"] = data;
    }
    result
}

/// Progress messages; they also keep the AI program from giving up.
#[derive(Clone)]
struct Progress {
    token: Option<Value>,
    tx: UnboundedSender<Value>,
    last: Arc<Mutex<f64>>,
    withdrawn: watch::Receiver<Option<Withdrawn>>,
}

impl Progress {
    /// The protocol wants the number to grow with every message.
    fn report(&self, percent: f64, message: &str) {
        let Some(token) = &self.token else { return };
        if self.withdrawn.borrow().is_some() {
            return;
        }
        let mut last = self.last.lock().unwrap();
        *last = percent.max(*last + 0.01);
        let params = json!({ "progressToken": token, "progress": (*last * 100.0).round() / 100.0, "total": 100, "message": message });
        let _ = self.tx.send(json!({ "jsonrpc": "2.0", "method": "notifications/progress", "params": params }));
    }

    fn report_items(&self, items: &[Value]) {
        let part = |i: &Value| if bridge::is_active(i) { i["progress"].as_f64().unwrap_or(0.0) } else { 1.0 };
        let percent = items.iter().map(part).sum::<f64>() / items.len().max(1) as f64 * 100.0;
        let message = match items {
            [item] => answers::status_word(item),
            _ => format!("{} von {} fertig", items.iter().filter(|i| !bridge::is_active(i)).count(), items.len()),
        };
        self.report(percent, &message);
    }

    /// Reports in regular intervals while something without a percentage runs.
    async fn during<T>(&self, message: &str, work: impl Future<Output = T>) -> T {
        tokio::pin!(work);
        let mut tick = tokio::time::interval(HEARTBEAT);
        loop {
            tokio::select! {
                r = &mut work => return r,
                _ = tick.tick() => self.report(0.0, message),
            }
        }
    }
}

struct Call {
    args: Value,
    client: Option<String>,
    progress: Progress,
    withdrawn: watch::Receiver<Option<Withdrawn>>,
    deadline: Instant,
}

impl Call {
    /// A text argument; numbers are accepted too (seconds for start/end).
    fn text(&self, key: &str) -> Option<String> {
        match self.args.get(key) {
            Some(Value::String(v)) if !v.trim().is_empty() => Some(v.trim().to_string()),
            Some(Value::Number(n)) => Some(n.to_string()),
            _ => None,
        }
    }

    fn needed(&self, key: &str) -> Result<String, Failure> {
        self.text(key).ok_or_else(|| Failure::new("missing_parameter", format!("Parameter „{key}“ fehlt.")))
    }

    fn flag(&self, key: &str, default: bool) -> bool {
        match self.args.get(key) {
            Some(Value::Bool(b)) => *b,
            Some(Value::String(s)) => s.eq_ignore_ascii_case("true") || (default && !s.eq_ignore_ascii_case("false")),
            _ => default,
        }
    }

    fn number(&self, key: &str, default: u32) -> u32 {
        let v = self.args.get(key);
        v.and_then(Value::as_u64).or_else(|| v?.as_str()?.trim().parse().ok()).map_or(default, |v| v.min(1000) as u32)
    }

    /// A list of texts; also accepts a single one.
    fn texts(&self, key: &str) -> Vec<String> {
        match self.args.get(key) {
            Some(Value::Array(a)) => a.iter().filter_map(Value::as_str).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect(),
            _ => self.text(key).into_iter().collect(),
        }
    }

    async fn run(mut self, name: &str) -> Result<Answer, Failure> {
        match name {
            "search_videos" => {
                let req = Request::Search { query: self.needed("query")?, limit: self.number("limit", 5) };
                Ok(Answer::text(answers::search(&self.ask("Sucht", &req).await?)))
            }
            "get_video_info" => {
                let req = Request::Info { url: self.needed("url")? };
                Ok(Answer::text(answers::info(&self.ask("Fragt die Plattform", &req).await?)))
            }
            "list_downloads" => {
                let status = self.text("status").unwrap_or_else(|| "all".into());
                let req = Request::List { status, query: self.text("query"), limit: self.number("limit", 20) };
                let items = self.ask("Liest die Liste", &req).await?;
                let items = items.as_array().map(Vec::as_slice).unwrap_or_default();
                Ok(Answer { text: answers::list(items), data: Some(answers::download_data(items)), is_error: false })
            }
            "cancel_download" => {
                let v = self.ask("Bricht ab", &Request::Cancel { id: self.needed("id")? }).await?;
                Ok(Answer::text(if v["canceled"] == true { "Download abgebrochen.".into() } else { "Der Download lief nicht mehr.".into() }))
            }
            "retry_download" => {
                let item = self.ask("Startet", &Request::Retry { id: self.needed("id")? }).await?;
                self.follow(vec![item], true).await
            }
            "wait_for_downloads" => {
                let ids = self.texts("ids");
                let req = if ids.is_empty() { Request::List { status: "active".into(), query: None, limit: 100 } } else { Request::StatusAll { ids: ids.clone() } };
                let items = self.ask("Liest die Liste", &req).await?.as_array().cloned().unwrap_or_default();
                if items.is_empty() {
                    return match ids.first() {
                        None => Ok(Answer::text("Es läuft gerade kein Download.".into())),
                        Some(id) => Err(Failure::new("not_found", format!("Kein Download mit der ID {id}."))),
                    };
                }
                self.follow(items, false).await
            }
            "download" => self.download().await,
            other => Err(Failure::new("unknown_tool", format!("Unbekanntes Werkzeug: {other}"))),
        }
    }

    /// Asks the app, in the time this call has.
    async fn ask(&self, doing: &str, req: &Request) -> Result<Value, Failure> {
        let left = self.deadline.saturating_duration_since(Instant::now());
        self.progress.during(doing, tokio::time::timeout(left, bridge::call(req))).await.unwrap_or_else(|_| {
            // The app goes on and remembers the answer.
            Err(Failure::new("still_working", "Die Plattform antwortet langsam; LOADO arbeitet noch daran. Denselben Aufruf gleich noch einmal versuchen."))
        })
    }

    async fn download(&mut self) -> Result<Answer, Failure> {
        let mut urls = self.texts("urls");
        urls.extend(self.text("url").filter(|u| !urls.contains(u)));
        let file_name = self.text("file_name");
        match urls.len() {
            0 => return Err(Failure::new("missing_parameter", "Parameter „url“ fehlt.")),
            1 => {}
            n if n > MAX_URLS => return Err(Failure::new("too_many", format!("Höchstens {MAX_URLS} Links auf einmal."))),
            _ if file_name.is_some() => return Err(Failure::new("invalid_parameter", "„file_name“ geht nur mit einem einzelnen Link.")),
            _ => {}
        }
        let mut items = Vec::new();
        let mut first_failure = None;
        for url in &urls {
            let params = DownloadParams {
                url: url.clone(),
                format: self.text("format").unwrap_or_else(|| "best".into()),
                file_name: file_name.clone(),
                start: self.text("start"),
                end: self.text("end"),
                folder: self.text("folder"),
                playlist_items: self.text("playlist_items"),
                again: self.flag("again", false),
                client: self.client.clone(),
            };
            match self.ask("Startet den Download", &Request::Download(Box::new(params))).await {
                Ok(mut v) => match v["items"].take() {
                    Value::Array(list) => items.extend(list),
                    _ => items.push(v),
                },
                // One bad link must not hide what happened to the others.
                Err(f) => {
                    items.push(json!({ "status": "failed", "title": url, "url": url, "id": "–", "error": { "code": f.code, "detail": f.detail } }));
                    first_failure.get_or_insert(f);
                }
            }
        }
        if let (Some(f), 1) = (&first_failure, urls.len()) {
            return Err(f.clone());
        }
        if self.flag("wait", true) { self.follow(items, true).await } else { Ok(Answer::downloads(&items)) }
    }

    /// Waits for downloads. `own`: this call started them, so stopping it
    /// stops them, too.
    async fn follow(&mut self, mut items: Vec<Value>, own: bool) -> Result<Answer, Failure> {
        let started: Vec<String> = items
            .iter()
            .filter(|i| own && i["existing"] != true && bridge::is_active(i))
            .filter_map(|i| i["id"].as_str().map(str::to_string))
            .collect();
        let left = self.deadline.saturating_duration_since(Instant::now());
        let progress = self.progress.clone();
        let stopped = tokio::select! {
            r = tokio::time::timeout(left, bridge::follow(&mut items, |i| progress.report_items(i))) => {
                if let Ok(r) = r { r? }
                None
            }
            why = self.withdrawn.wait_for(Option::is_some) => why.ok().and_then(|w| *w),
        };
        if stopped == Some(Withdrawn::Canceled) {
            for id in started {
                let _ = bridge::call(&Request::Cancel { id }).await;
            }
        }
        Ok(Answer::downloads(&items))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn modern_params(version: &str) -> Value {
        json!({ "_meta": { META_VERSION: version, "io.modelcontextprotocol/clientCapabilities": {} } })
    }

    fn server() -> (Server, tokio::sync::mpsc::UnboundedReceiver<Value>) {
        let (tx, rx) = unbounded_channel();
        (Server { tx, client: None, running: Arc::default() }, rx)
    }

    #[test]
    fn older_protocol_starts_with_initialize() {
        let (mut s, mut rx) = server();
        s.dispatch(json!({ "jsonrpc": "2.0", "id": 0, "method": "initialize", "params": { "protocolVersion": "2025-03-26", "clientInfo": { "name": "claude-ai", "version": "1" } } }));
        let init = rx.try_recv().unwrap()["result"].take();
        assert_eq!(init["protocolVersion"], "2025-03-26");
        assert_eq!(init["serverInfo"]["name"], "loado");
        assert!(init.get("resultType").is_none(), "newer fields only for newer clients");
        assert_eq!(s.client.as_deref(), Some("Claude"));
        // A version we don't know is answered with the newest one we do.
        assert_eq!(answer("initialize", &json!({ "protocolVersion": "1999-01-01" }), false).ok().unwrap()["protocolVersion"], "2025-11-25");

        s.dispatch(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));
        assert!(rx.try_recv().is_err(), "notifications get no answer");
        s.dispatch(json!({ "jsonrpc": "2.0", "id": 1, "method": "resources/list" }));
        assert_eq!(rx.try_recv().unwrap()["error"]["code"], -32601);
    }

    #[test]
    fn newer_protocol_works_without_a_handshake() {
        let (mut s, mut rx) = server();
        s.dispatch(json!({ "jsonrpc": "2.0", "id": "a", "method": "server/discover", "params": modern_params(MODERN_PROTOCOL) }));
        let r = rx.try_recv().unwrap()["result"].take();
        assert_eq!(r["resultType"], "complete");
        assert_eq!(r["supportedVersions"][0], MODERN_PROTOCOL);
        assert_eq!(r["_meta"][META_SERVER]["name"], "loado");
        assert!(r["ttlMs"].is_u64() && r["cacheScope"] == "public" && r["instructions"].is_string());

        s.dispatch(json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": modern_params(MODERN_PROTOCOL) }));
        let r = rx.try_recv().unwrap()["result"].take();
        assert!(r["tools"].as_array().unwrap().len() == 7 && r["ttlMs"].is_u64());

        s.dispatch(json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/list", "params": modern_params("2030-01-01") }));
        let e = rx.try_recv().unwrap()["error"].take();
        assert_eq!((e["code"].as_i64(), e["data"]["requested"].as_str()), (Some(-32022), Some("2030-01-01")));
        s.dispatch(json!({ "jsonrpc": "2.0", "id": 4, "method": "server/discover" }));
        assert_eq!(rx.try_recv().unwrap()["error"]["code"], -32602);
        s.dispatch(json!({ "jsonrpc": "2.0", "id": 5, "method": "tools/call", "params": { "name": "nope" } }));
        assert_eq!(rx.try_recv().unwrap()["error"]["code"], -32602);
    }

    #[test]
    fn tools_are_well_formed() {
        for t in tool_definitions().as_array().unwrap() {
            assert_eq!(t["inputSchema"]["type"], "object", "{}", t["name"]);
            assert!(t["description"].as_str().unwrap().len() > 30);
            for r in t["inputSchema"]["required"].as_array().into_iter().flatten() {
                assert!(t["inputSchema"]["properties"].get(r.as_str().unwrap()).is_some());
            }
        }
    }

    #[test]
    fn names_ai_programs() {
        for (name, want) in [("claude-ai", "Claude"), ("claude-code", "Claude Code"), ("codex-mcp-client", "Codex"), ("gemini-cli-mcp-client", "Gemini"), ("Visual Studio Code", "Copilot"), ("my-agent", "my-agent")] {
            assert_eq!(client_name(&json!({ "name": name })), want);
        }
        assert_eq!(client_name(&json!({ "name": "x", "title": "Mein Agent" })), "Mein Agent");
    }

    #[tokio::test]
    async fn progress_always_grows() {
        let (tx, mut rx) = unbounded_channel();
        let (withdraw, withdrawn) = watch::channel(None);
        let p = Progress { token: Some(json!(7)), tx, last: Arc::default(), withdrawn };
        for percent in [0.0, 0.0, 40.0, 10.0, 41.0] {
            p.report(percent, "x");
        }
        let mut last = -1.0;
        for _ in 0..5 {
            let v = rx.try_recv().unwrap()["params"]["progress"].as_f64().unwrap();
            assert!(v > last, "{v} after {last}");
            last = v;
        }
        withdraw.send(Some(Withdrawn::Canceled)).unwrap();
        p.report(90.0, "x");
        assert!(rx.try_recv().is_err(), "silent once the request was withdrawn");
    }
}
