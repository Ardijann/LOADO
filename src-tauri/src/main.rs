// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        // Started by an AI program: talks over stdin/stdout, no window.
        Some("--mcp") => loado_lib::run_mcp(),
        // The terminal command (see src-tauri/cli).
        Some("--cli") => std::process::exit(loado_lib::run_cli(args.collect())),
        // Before uninstalling: takes LOADO out of other programs' settings.
        Some("--cleanup") => loado_lib::cleanup(),
        _ => loado_lib::run(),
    }
}
