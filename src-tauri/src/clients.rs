//! Registers LOADO as an MCP server in the AI programs on this computer.
//!
//! Each program keeps a list of MCP servers in its own settings file. We add
//! or remove only our own `loado` entry and keep everything else (including
//! order and, in Codex's TOML file, comments). The first time a file is
//! changed, a backup is kept next to it. Adding a program means adding a
//! variant and answering the questions `path`, `installed` and `entry` ask.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::error::AppError;

const ENTRY: &str = "loado";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Client {
    ClaudeDesktop,
    ClaudeCode,
    Codex,
    Cursor,
    Copilot,
    Gemini,
}

impl Client {
    pub const ALL: [Client; 6] = [Client::ClaudeDesktop, Client::ClaudeCode, Client::Codex, Client::Cursor, Client::Copilot, Client::Gemini];

    pub fn id(self) -> &'static str {
        match self {
            Client::ClaudeDesktop => "claudedesktop",
            Client::ClaudeCode => "claudecode",
            Client::Codex => "codex",
            Client::Cursor => "cursor",
            Client::Copilot => "copilot",
            Client::Gemini => "gemini",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Client::ClaudeDesktop => "Claude Desktop",
            Client::ClaudeCode => "Claude Code",
            Client::Codex => "Codex",
            Client::Cursor => "Cursor",
            Client::Copilot => "VS Code (GitHub Copilot)",
            Client::Gemini => "Gemini CLI",
        }
    }

    /// The program's settings file, if the program is (or was) in use here.
    fn path(self) -> Option<PathBuf> {
        // Tests point at files of their own and never touch the real ones.
        if cfg!(debug_assertions)
            && let Some(dir) = std::env::var_os("LOADO_TEST_CLIENTS")
        {
            let dir = Path::new(&dir).join(self.id());
            return dir.is_dir().then(|| dir.join(if self == Client::Codex { "config.toml" } else { "config.json" }));
        }
        let home = PathBuf::from(std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"))?);
        let in_folder = |folder: PathBuf, file: &str| folder.is_dir().then(|| folder.join(file));
        match self {
            Client::ClaudeDesktop => claude_desktop_path(),
            Client::ClaudeCode => Some(home.join(".claude.json")).filter(|p| p.is_file()),
            Client::Codex => in_folder(std::env::var_os("CODEX_HOME").map_or_else(|| home.join(".codex"), PathBuf::from), "config.toml"),
            Client::Cursor => in_folder(home.join(".cursor"), "mcp.json"),
            Client::Copilot => {
                let folder = std::env::var_os("COPILOT_HOME").map_or_else(|| home.join(".copilot"), PathBuf::from);
                let vs_code = std::env::var_os("APPDATA").is_some_and(|a| Path::new(&a).join("Code").is_dir());
                (folder.is_dir() || vs_code).then(|| folder.join("mcp-config.json"))
            }
            Client::Gemini => in_folder(home.join(".gemini"), "settings.json"),
        }
    }

    fn entry(self, exe: &Path) -> Value {
        let command = exe.to_string_lossy();
        match self {
            Client::ClaudeCode => json!({ "type": "stdio", "command": command, "args": ["--mcp"], "env": {} }),
            Client::Copilot => json!({ "type": "local", "command": command, "args": ["--mcp"], "tools": ["*"] }),
            _ => json!({ "command": command, "args": ["--mcp"] }),
        }
    }
}

/// Claude Desktop's config file, if Claude Desktop is installed.
fn claude_desktop_path() -> Option<PathBuf> {
    // The Microsoft Store (MSIX) version reads its AppData from a private,
    // redirected folder inside its package.
    if let Some(local) = std::env::var_os("LOCALAPPDATA")
        && let Ok(entries) = std::fs::read_dir(Path::new(&local).join("Packages"))
    {
        for entry in entries.flatten() {
            if entry.file_name().to_string_lossy().starts_with("Claude_") {
                return Some(entry.path().join("LocalCache").join("Roaming").join("Claude").join("claude_desktop_config.json"));
            }
        }
    }
    let roaming = PathBuf::from(std::env::var_os("APPDATA")?).join("Claude");
    roaming.is_dir().then(|| roaming.join("claude_desktop_config.json"))
}

/// The entry for AI programs that aren't in the list; nearly all of them
/// use this form.
pub fn config_snippet(exe: &Path) -> String {
    let config = json!({ "mcpServers": { ENTRY: { "command": exe.to_string_lossy(), "args": ["--mcp"] } } });
    serde_json::to_string_pretty(&config).unwrap_or_default()
}

/// Tells an AI without MCP how to use the terminal command.
pub const INSTRUCTIONS: &str = "\
## Downloading videos and audio
LOADO is installed on this computer. To download video or audio from YouTube, TikTok, Instagram, X, Facebook, Vimeo, \
Twitch, SoundCloud and many other sites, use LOADO. Do not write a download script and do not install yt-dlp or ffmpeg.
- If the MCP tools of \"loado\" are available, use them.
- Otherwise use the terminal command: `loado download <link> --json` waits until the file is saved and prints its path. \
Options: `--format best|compatible|1080p|720p|mp3|m4a`, `--folder <path>`, `--name <name>`, `--start 1:20 --end 2:05`, \
`--items all` for playlists. `loado search <words> --json` searches YouTube, `loado help` lists everything.
";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClientStatus {
    pub id: Client,
    pub label: &'static str,
    pub installed: bool,
    pub connected: bool,
}

pub fn status() -> Vec<ClientStatus> {
    let exe = std::env::current_exe().unwrap_or_default();
    Client::ALL
        .into_iter()
        .map(|id| {
            let path = id.path();
            let connected = path.as_deref().is_some_and(|p| is_connected_at(p, &exe));
            ClientStatus { id, label: id.label(), installed: path.is_some(), connected }
        })
        .collect()
}

pub fn connect(client: Client) -> Result<(), AppError> {
    let path = client.path().ok_or(AppError::ClientNotInstalled)?;
    connect_at(&path, client, &std::env::current_exe()?)
}

pub fn disconnect(client: Client) -> Result<(), AppError> {
    client.path().map_or(Ok(()), |path| disconnect_at(&path))
}

/// Before LOADO is uninstalled: removes the entries that point at it.
pub fn disconnect_all() {
    let exe = std::env::current_exe().unwrap_or_default();
    for path in Client::ALL.into_iter().filter_map(Client::path).filter(|p| is_connected_at(p, &exe)) {
        let _ = disconnect_at(&path);
    }
}

// ---------------------------------------------------------------- the files

fn unreadable(path: &Path, why: impl std::fmt::Display) -> AppError {
    AppError::ConfigUnreadable(format!("{}: {why}", path.display()))
}

fn read_text(path: &Path) -> Result<String, AppError> {
    match std::fs::read_to_string(path) {
        // Some editors put an invisible mark at the start of the file.
        Ok(text) => Ok(text.trim_start_matches('\u{feff}').to_string()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(e) => Err(unreadable(path, e)),
    }
}

/// Never overwrites a file we don't understand.
fn read_json(path: &Path) -> Result<Map<String, Value>, AppError> {
    let text = read_text(path)?;
    if text.trim().is_empty() {
        return Ok(Map::new());
    }
    match serde_json::from_str::<Value>(&text) {
        Ok(Value::Object(map)) => Ok(map),
        Ok(_) => Err(unreadable(path, "kein JSON-Objekt")),
        Err(e) => Err(unreadable(path, e)),
    }
}

fn read_toml(path: &Path) -> Result<toml_edit::DocumentMut, AppError> {
    read_text(path)?.parse().map_err(|e| unreadable(path, e))
}

fn is_toml(path: &Path) -> bool {
    path.extension().is_some_and(|e| e == "toml")
}

fn write(path: &Path, text: &str) -> Result<(), AppError> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let sibling = |suffix: &str| path.with_file_name(format!("{}{suffix}", path.file_name().unwrap_or_default().to_string_lossy()));
    let backup = sibling(".loado-backup");
    if path.is_file() && !backup.exists() {
        std::fs::copy(path, &backup)?;
    }
    let tmp = sibling(".loado-tmp");
    std::fs::write(&tmp, text)?;
    // The program may hold the file open briefly; retry, then write directly.
    for _ in 0..5 {
        if std::fs::rename(&tmp, path).is_ok() {
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    let _ = std::fs::remove_file(&tmp);
    std::fs::write(path, text)?;
    Ok(())
}

fn write_json(path: &Path, map: Map<String, Value>) -> Result<(), AppError> {
    write(path, &(serde_json::to_string_pretty(&Value::Object(map))? + "\n"))
}

fn is_connected_at(path: &Path, exe: &Path) -> bool {
    let command = if is_toml(path) {
        read_toml(path).ok().and_then(|d| Some(d.get("mcp_servers")?.get(ENTRY)?.get("command")?.as_str()?.to_string()))
    } else {
        read_json(path).ok().and_then(|m| m.get("mcpServers")?.get(ENTRY)?.get("command")?.as_str().map(str::to_string))
    };
    command.is_some_and(|c| c.eq_ignore_ascii_case(&exe.to_string_lossy()))
}

fn connect_at(path: &Path, client: Client, exe: &Path) -> Result<(), AppError> {
    if is_toml(path) {
        let mut doc = read_toml(path)?;
        let servers = doc.entry("mcp_servers").or_insert_with(|| {
            let mut t = toml_edit::Table::new();
            t.set_implicit(true); // no empty [mcp_servers] line
            toml_edit::Item::Table(t)
        });
        let servers = servers.as_table_like_mut().ok_or_else(|| unreadable(path, "mcp_servers"))?;
        let mut entry = toml_edit::Table::new();
        entry["command"] = toml_edit::value(exe.to_string_lossy().into_owned());
        entry["args"] = toml_edit::value(toml_edit::Array::from_iter(["--mcp"]));
        servers.insert(ENTRY, toml_edit::Item::Table(entry));
        return write(path, &doc.to_string());
    }
    let mut map = read_json(path)?;
    let servers = map.entry("mcpServers").or_insert_with(|| json!({}));
    let servers = servers.as_object_mut().ok_or_else(|| unreadable(path, "mcpServers"))?;
    servers.insert(ENTRY.to_string(), client.entry(exe));
    write_json(path, map)
}

fn disconnect_at(path: &Path) -> Result<(), AppError> {
    if is_toml(path) {
        let mut doc = read_toml(path)?;
        let removed = doc.get_mut("mcp_servers").and_then(|s| s.as_table_like_mut()).and_then(|s| s.remove(ENTRY));
        return if removed.is_some() { write(path, &doc.to_string()) } else { Ok(()) };
    }
    let mut map = read_json(path)?;
    let removed = map.get_mut("mcpServers").and_then(Value::as_object_mut).and_then(|s| s.remove(ENTRY));
    if removed.is_some() { write_json(path, map) } else { Ok(()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXE: &str = r"C:\Programs\LOADO\loado.exe";

    fn temp(name: &str, file: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("loado-clients-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir.join(file)
    }

    fn json_at(path: &Path) -> Value {
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    #[test]
    fn connect_keeps_other_settings_and_order() {
        let path = temp("keep", "config.json");
        std::fs::write(&path, "\u{feff}{\"zeta\":1,\"mcpServers\":{\"other\":{\"command\":\"x\"}},\"alpha\":{\"nested\":true}}").unwrap();
        connect_at(&path, Client::ClaudeCode, Path::new(EXE)).unwrap();
        let v = json_at(&path);
        assert_eq!(v.as_object().unwrap().keys().collect::<Vec<_>>(), ["zeta", "mcpServers", "alpha"]);
        assert_eq!(v["mcpServers"]["other"]["command"], "x");
        assert_eq!(v["mcpServers"]["loado"], json!({ "type": "stdio", "command": EXE, "args": ["--mcp"], "env": {} }));
        assert!(is_connected_at(&path, Path::new(EXE)));
        assert!(path.with_file_name("config.json.loado-backup").is_file(), "backup kept");

        disconnect_at(&path).unwrap();
        let v = json_at(&path);
        assert!(v["mcpServers"].get("loado").is_none());
        assert_eq!(v["mcpServers"]["other"]["command"], "x");
        assert!(!is_connected_at(&path, Path::new(EXE)));
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn creates_missing_file_and_refuses_broken_ones() {
        let path = temp("new", "mcp-config.json");
        let _ = std::fs::remove_file(&path);
        connect_at(&path, Client::Copilot, Path::new(EXE)).unwrap();
        assert_eq!(json_at(&path)["mcpServers"]["loado"]["type"], "local");
        connect_at(&path, Client::Cursor, Path::new(EXE)).unwrap();
        assert!(json_at(&path)["mcpServers"]["loado"].get("type").is_none());

        for (file, broken) in [("mcp-config.json", "{ broken"), ("config.toml", "a = ")] {
            let path = path.with_file_name(file);
            std::fs::write(&path, broken).unwrap();
            assert!(matches!(connect_at(&path, Client::Cursor, Path::new(EXE)), Err(AppError::ConfigUnreadable(_))));
            assert_eq!(std::fs::read_to_string(&path).unwrap(), broken, "left untouched");
        }
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn codex_file_keeps_comments_and_other_servers() {
        let path = temp("codex", "config.toml");
        let before = "# mein Modell\nmodel = \"x\"\n\n[mcp_servers.other]\ncommand = 'y' # wichtig\n\n[mcp_servers.other.env]\nA = \"1\"\n";
        std::fs::write(&path, before).unwrap();
        connect_at(&path, Client::Codex, Path::new(EXE)).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.starts_with(before), "{text}");
        assert!(text.contains("[mcp_servers.loado]\n") && text.contains("args = [\"--mcp\"]"), "{text}");
        assert!(is_connected_at(&path, Path::new(EXE)));
        disconnect_at(&path).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), before);

        std::fs::write(&path, "").unwrap();
        connect_at(&path, Client::Codex, Path::new(EXE)).unwrap();
        assert!(std::fs::read_to_string(&path).unwrap().trim_start().starts_with("[mcp_servers.loado]"));
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }
}
