#!/usr/bin/env node
/**
 * Builds the terminal command (src-tauri/cli) and puts it where the app
 * bundle picks it up: src-tauri/binaries/cli/loado.exe.
 */
import { spawnSync } from "node:child_process";
import { copyFileSync, mkdirSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const TAURI = join(dirname(fileURLToPath(import.meta.url)), "..", "src-tauri");
const target = join(TAURI, "target", "cli");
const args = ["build", "--release", "--locked", "--manifest-path", join(TAURI, "cli", "Cargo.toml"), "--target-dir", target];
const { status } = spawnSync("cargo", args, { stdio: "inherit" });
if (status !== 0) process.exit(status ?? 1);
const out = join(TAURI, "binaries", "cli");
mkdirSync(out, { recursive: true });
copyFileSync(join(target, "release", "loado.exe"), join(out, "loado.exe"));
