//! The terminal command `loado`.
//!
//! LOADO itself is a windowed program and can't write to a terminal. This
//! small console program starts it with `--cli` and passes everything on.
//! It is installed as `<LOADO>\binaries\cli\loado.exe`.

use std::io::{Read, Write};
use std::process::{Command, ExitCode, Stdio};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn main() -> ExitCode {
    let app = std::env::current_exe().ok().and_then(|exe| Some(exe.ancestors().nth(3)?.join("loado.exe"))).filter(|p| p.is_file());
    let Some(app) = app else {
        eprintln!("LOADO wurde nicht gefunden. Bitte LOADO neu installieren.");
        return ExitCode::from(1);
    };
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let mut command = Command::new(app);
    // Only the MCP mode reads input; anything else must not swallow it.
    let input = if args.first().is_some_and(|a| a == "mcp") { Stdio::inherit() } else { Stdio::null() };
    command.arg("--cli").args(args).stdin(input).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut command, CREATE_NO_WINDOW);
    let mut child = match command.spawn() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("LOADO konnte nicht gestartet werden: {e}");
            return ExitCode::from(1);
        }
    };
    let out = child.stdout.take().map(|r| std::thread::spawn(move || pass_on(r, std::io::stdout())));
    let err = child.stderr.take().map(|r| std::thread::spawn(move || pass_on(r, std::io::stderr())));
    for thread in [out, err].into_iter().flatten() {
        let _ = thread.join();
    }
    match child.wait() {
        Ok(status) => ExitCode::from(status.code().unwrap_or(1).clamp(0, 255) as u8),
        Err(_) => ExitCode::from(1),
    }
}

/// Passes on whole lines: a terminal needs complete characters.
fn pass_on(mut from: impl Read, mut to: impl Write) {
    let mut pending = Vec::new();
    let mut buffer = [0u8; 8192];
    loop {
        let n = match from.read(&mut buffer) {
            Ok(0) | Err(_) => break,
            Ok(n) => n,
        };
        pending.extend_from_slice(&buffer[..n]);
        if let Some(end) = pending.iter().rposition(|b| *b == b'\n') {
            let rest = pending.split_off(end + 1);
            if to.write_all(&pending).and_then(|()| to.flush()).is_err() {
                return;
            }
            pending = rest;
        }
    }
    let _ = to.write_all(&pending);
    let _ = to.flush();
}
