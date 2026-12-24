//! The other end of `ipc`: how the MCP mode and the terminal command talk to
//! the app. Starts the app if it isn't running.

use std::time::Duration;

use serde_json::Value;

use crate::ipc::{Request, Response};

/// Longest time the app may take for one answer (asking a slow platform).
const CALL_TIMEOUT: Duration = Duration::from_secs(150);
const POLL_INTERVAL: Duration = Duration::from_millis(700);

#[derive(Debug, Clone)]
pub struct Failure {
    /// Stable identifier, see `AppError::code`.
    pub code: String,
    /// German sentence for the user.
    pub message: String,
    pub detail: Option<String>,
}

impl Failure {
    pub fn new(code: &str, message: impl Into<String>) -> Self {
        Self { code: code.into(), message: message.into(), detail: None }
    }
}

fn unpack(response: Response) -> Result<Value, Failure> {
    match response {
        Response::Ok(v) => Ok(v),
        Response::Error { code, message, detail } => Err(Failure { code, message, detail }),
    }
}

/// Sends a request, starting the app first if needed.
#[cfg(windows)]
pub async fn call(req: &Request) -> Result<Value, Failure> {
    match pipe::send(req, CALL_TIMEOUT).await {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            start::app().await?;
            call_running(req).await
        }
        other => unpack(other.map_err(no_connection)?),
    }
}

/// Sends a request only if the app runs. Used while waiting for a download:
/// if the user closes LOADO meanwhile, it must not pop up again.
#[cfg(windows)]
async fn call_running(req: &Request) -> Result<Value, Failure> {
    unpack(pipe::send(req, CALL_TIMEOUT).await.map_err(no_connection)?)
}

#[cfg(windows)]
fn no_connection(e: std::io::Error) -> Failure {
    match e.kind() {
        std::io::ErrorKind::NotFound | std::io::ErrorKind::BrokenPipe | std::io::ErrorKind::UnexpectedEof => {
            Failure::new("app_closed", "LOADO wurde beendet. Nicht fertige Downloads gehen beim nächsten Start von LOADO weiter.")
        }
        std::io::ErrorKind::TimedOut => Failure::new("app_timeout", "LOADO antwortet nicht."),
        _ => Failure { detail: Some(e.to_string()), ..Failure::new("app_connection", "Keine Verbindung zu LOADO.") },
    }
}

#[cfg(not(windows))]
pub async fn call(_req: &Request) -> Result<Value, Failure> {
    Err(Failure::new("unsupported_system", "LOADO gibt es bisher nur für Windows."))
}

#[cfg(not(windows))]
async fn call_running(req: &Request) -> Result<Value, Failure> {
    call(req).await
}

pub fn is_active(item: &Value) -> bool {
    matches!(item["status"].as_str(), Some("queued" | "preparing" | "downloading" | "processing"))
}

/// Follows downloads until all are finished, reporting every look at them.
/// Never returns while one is active; the caller limits the time.
pub async fn follow(items: &mut [Value], mut report: impl FnMut(&[Value])) -> Result<(), Failure> {
    loop {
        report(items);
        let ids: Vec<String> = items.iter().filter(|i| is_active(i)).filter_map(|i| i["id"].as_str().map(str::to_string)).collect();
        if ids.is_empty() {
            return Ok(());
        }
        tokio::time::sleep(POLL_INTERVAL).await;
        let fresh = call_running(&Request::StatusAll { ids: ids.clone() }).await?;
        let fresh = fresh.as_array().cloned().unwrap_or_default();
        for item in items.iter_mut().filter(|i| i["id"].as_str().is_some_and(|id| ids.iter().any(|x| x == id))) {
            match fresh.iter().find(|f| f["id"] == item["id"]) {
                Some(f) => {
                    let existing = item["existing"].take();
                    *item = f.clone();
                    if existing == true {
                        item["existing"] = existing;
                    }
                }
                // Taken off the list in the app.
                None => item["status"] = "canceled".into(),
            }
        }
    }
}

#[cfg(windows)]
mod pipe {
    use std::time::Duration;

    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    use tokio::net::windows::named_pipe::ClientOptions;

    use crate::ipc::{Request, Response, pipe_name};

    const ERROR_PIPE_BUSY: i32 = 231;

    /// Sends one request. `Err(NotFound)` means the app isn't running.
    pub async fn send(req: &Request, timeout: Duration) -> std::io::Result<Response> {
        tokio::time::timeout(timeout, exchange(req)).await.unwrap_or_else(|_| Err(std::io::ErrorKind::TimedOut.into()))
    }

    async fn exchange(req: &Request) -> std::io::Result<Response> {
        let pipe = loop {
            match ClientOptions::new().open(pipe_name()) {
                Ok(p) => break p,
                Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY) => tokio::time::sleep(Duration::from_millis(50)).await,
                Err(e) => return Err(e),
            }
        };
        let (reader, mut writer) = tokio::io::split(pipe);
        let mut line = serde_json::to_vec(req)?;
        line.push(b'\n');
        writer.write_all(&line).await?;
        writer.flush().await?;
        let mut answer = String::new();
        if BufReader::new(reader).read_line(&mut answer).await? == 0 {
            return Err(std::io::ErrorKind::UnexpectedEof.into());
        }
        serde_json::from_str(&answer).map_err(std::io::Error::other)
    }
}

/// Starting the app for an AI.
///
/// Claude Desktop keeps the processes it starts in its own environment, in
/// which the AppData folder is redirected into Claude's package. A LOADO
/// started there would use separate settings and history — and would be
/// closed together with Claude. So LOADO is handed to Windows Explorer to
/// start, which runs it like a normal Start-menu launch.
#[cfg(windows)]
pub mod start {
    use std::os::windows::process::CommandExt;
    use std::path::Path;
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    use tokio::net::windows::named_pipe::ServerOptions;

    use super::{Failure, pipe};
    use crate::background::BACKGROUND_ARG;
    use crate::ipc::{Request, quiet_start_pipe};

    const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    /// Starts the app without a window and waits until it answers.
    pub async fn app() -> Result<(), Failure> {
        let exe = std::env::current_exe().map_err(|e| Failure::new("app_start", e.to_string()))?;
        // While this pipe exists, an app that starts stays in the background.
        let _quiet = ServerOptions::new().create(quiet_start_pipe()).ok();
        type Starter = fn(&Path) -> std::io::Result<()>;
        // Tests keep the app inside their sandbox so they never touch real data.
        let attempts: Vec<(Starter, Duration)> = if cfg!(debug_assertions) && std::env::var_os("LOADO_MCP_LAUNCH_INSIDE").is_some() {
            vec![(direct, Duration::from_secs(30))]
        } else {
            vec![(via_shell, Duration::from_secs(15)), (direct, Duration::from_secs(20))]
        };
        for (start, wait) in attempts {
            if let Err(e) = start(&exe) {
                eprintln!("[loado] start failed: {e}");
                continue;
            }
            let deadline = Instant::now() + wait;
            while Instant::now() < deadline {
                tokio::time::sleep(Duration::from_millis(250)).await;
                if pipe::send(&Request::Ping, Duration::from_secs(5)).await.is_ok() {
                    return Ok(());
                }
            }
        }
        Err(Failure::new("app_start", "LOADO konnte nicht gestartet werden."))
    }

    pub fn via_shell(target: &Path) -> std::io::Result<()> {
        let windir = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
        Command::new(Path::new(&windir).join("explorer.exe"))
            .arg(target)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map(|_| ())
    }

    /// Fallback: start directly, leaving the parent's job if it allows that.
    /// No inherited handles: stdout belongs to the MCP stream.
    pub fn direct(exe: &Path) -> std::io::Result<()> {
        let spawn = |flags: u32| {
            Command::new(exe)
                .arg(BACKGROUND_ARG)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .creation_flags(flags)
                .spawn()
                .map(|_| ())
        };
        spawn(CREATE_BREAKAWAY_FROM_JOB | CREATE_NO_WINDOW).or_else(|_| spawn(CREATE_NO_WINDOW))
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// Run from a terminal opened by Claude Desktop, whose child processes see
        /// a redirected AppData folder: `cargo test -- --ignored live_launch`
        #[test]
        #[ignore]
        fn live_launch_escapes_appdata_redirection() {
            let appdata = std::path::PathBuf::from(std::env::var("APPDATA").unwrap());
            let local = std::env::var("LOCALAPPDATA").unwrap();
            let Some(package) = std::fs::read_dir(Path::new(&local).join("Packages"))
                .unwrap()
                .flatten()
                .find(|e| e.file_name().to_string_lossy().starts_with("Claude_"))
                .map(|e| e.path().join("LocalCache").join("Roaming"))
            else {
                return; // not running under Claude Desktop: nothing to escape from
            };
            let dir = std::env::temp_dir().join(format!("loado-launch-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            let name = format!("loado-probe-shell-{}", std::process::id());
            let script = dir.join(format!("{name}.cmd"));
            std::fs::write(&script, format!("@echo x> \"%APPDATA%\\{name}.txt\"\r\n")).unwrap();
            via_shell(&script).unwrap();
            std::thread::sleep(Duration::from_secs(3));
            let file = appdata.join(format!("{name}.txt"));
            let ok = file.exists() && !package.join(format!("{name}.txt")).exists();
            let _ = std::fs::remove_file(file);
            let _ = std::fs::remove_dir_all(&dir);
            assert!(ok, "a program started via the shell must write to the real AppData");
        }
    }
}
