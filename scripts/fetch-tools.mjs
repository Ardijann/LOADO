#!/usr/bin/env node
/**
 * Downloads the external tools LOADO bundles (yt-dlp, FFmpeg, Deno) into
 * src-tauri/binaries/ and verifies every download against the checksum file
 * the upstream project publishes next to it.
 *
 * Usage: pnpm fetch-tools [--force]
 */
import { createHash } from "node:crypto";
import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, writeFileSync, rmSync, readdirSync, copyFileSync, cpSync } from "node:fs";
import { join, dirname, basename } from "node:path";
import { fileURLToPath } from "node:url";
import { tmpdir } from "node:os";

const ROOT = join(dirname(fileURLToPath(import.meta.url)), "..");
const OUT = join(ROOT, "src-tauri", "binaries");
const MANIFEST = JSON.parse(readFileSync(join(ROOT, "scripts", "tools.json"), "utf8"));
const STAMP = join(OUT, ".versions.json");
const force = process.argv.includes("--force");

if (process.platform !== "win32") {
  console.error("fetch-tools currently supports Windows only.");
  process.exit(1);
}

async function download(url) {
  const res = await fetch(url, { redirect: "follow" });
  if (!res.ok) throw new Error(`GET ${url} -> ${res.status}`);
  return Buffer.from(await res.arrayBuffer());
}

function sha256(buf) {
  return createHash("sha256").update(buf).digest("hex");
}

/**
 * Finds the hash for `file` in a "<hash>  <name>" style checksum list. A
 * checksum file that holds exactly one hash (Deno publishes PowerShell
 * Get-FileHash output per asset) is taken as that file's hash.
 */
function expectedHash(sumsText, file) {
  for (const line of sumsText.split(/\r?\n/)) {
    const m = line.trim().match(/^([a-f0-9]{64})\s+\*?(.+)$/i);
    if (m && basename(m[2].trim()) === file) return m[1].toLowerCase();
  }
  const all = sumsText.match(/\b[a-f0-9]{64}\b/gi) ?? [];
  if (all.length === 1) return all[0].toLowerCase();
  throw new Error(`No checksum for ${file}`);
}

async function fetchVerified(url, sumsUrl, file) {
  const [buf, sums] = await Promise.all([download(url), download(sumsUrl)]);
  const want = expectedHash(sums.toString("utf8"), file);
  const got = sha256(buf);
  if (got !== want) throw new Error(`Checksum mismatch for ${file}: ${got} != ${want}`);
  console.log(`  ✓ ${file} (${(buf.length / 1e6).toFixed(1)} MB, sha256 ok)`);
  return buf;
}

function unzip(zipBuf, name) {
  const dir = join(tmpdir(), `loado-${name}-${Date.now()}`);
  mkdirSync(dir, { recursive: true });
  const zip = join(dir, `${name}.zip`);
  writeFileSync(zip, zipBuf);
  // Windows 10+ ships bsdtar, which can extract zip archives.
  const tar = join(process.env.SystemRoot ?? "C:\\Windows", "System32", "tar.exe");
  const r = spawnSync(tar, ["-xf", zip, "-C", dir], { stdio: "inherit" });
  if (r.status !== 0) throw new Error(`Extracting ${name} failed`);
  return dir;
}

function findFile(dir, file) {
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const p = join(dir, entry.name);
    if (entry.isDirectory()) {
      const hit = findFile(p, file);
      if (hit) return hit;
    } else if (entry.name.toLowerCase() === file.toLowerCase()) {
      return p;
    }
  }
  return null;
}

const tools = {
  // The folder variant: starts much faster than the single file.
  async "yt-dlp"({ version, asset }) {
    const base = `https://github.com/yt-dlp/yt-dlp/releases/download/${version}`;
    const buf = await fetchVerified(`${base}/${asset}`, `${base}/SHA2-256SUMS`, asset);
    const dir = unzip(buf, "yt-dlp");
    const target = join(OUT, "yt-dlp");
    rmSync(target, { recursive: true, force: true });
    rmSync(join(OUT, "yt-dlp.exe"), { force: true });
    cpSync(dirname(findFile(dir, "yt-dlp.exe")), target, { recursive: true, filter: (f) => !f.endsWith("yt-dlp.zip") });
    writeFileSync(join(target, "VERSION"), version);
    rmSync(dir, { recursive: true, force: true });
  },

  async deno({ version }) {
    const file = "deno-x86_64-pc-windows-msvc.zip";
    const base = `https://github.com/denoland/deno/releases/download/${version}`;
    const buf = await fetchVerified(`${base}/${file}`, `${base}/${file}.sha256sum`, file);
    const dir = unzip(buf, "deno");
    copyFileSync(findFile(dir, "deno.exe"), join(OUT, "deno.exe"));
    rmSync(dir, { recursive: true, force: true });
  },

  // BtbN keeps only the last build of each month for good: pick one of those.
  async ffmpeg({ release, asset }) {
    const base = `https://github.com/BtbN/FFmpeg-Builds/releases/download/${release}`;
    const buf = await fetchVerified(`${base}/${asset}`, `${base}/checksums.sha256`, asset);
    const dir = unzip(buf, "ffmpeg");
    const bin = dirname(findFile(dir, "ffmpeg.exe"));
    const target = join(OUT, "ffmpeg");
    rmSync(target, { recursive: true, force: true });
    mkdirSync(target, { recursive: true });
    for (const f of readdirSync(bin)) {
      // ffplay (and the SDL it needs) is a media player we never use.
      if (/^ffplay/i.test(f)) continue;
      if (/\.(exe|dll)$/i.test(f)) copyFileSync(join(bin, f), join(target, f));
    }
    const license = findFile(dir, "LICENSE.txt");
    if (license) copyFileSync(license, join(target, "LICENSE.txt"));
    rmSync(dir, { recursive: true, force: true });
  },
};

mkdirSync(OUT, { recursive: true });
const stamp = existsSync(STAMP) ? JSON.parse(readFileSync(STAMP, "utf8")) : {};

for (const [name, spec] of Object.entries(MANIFEST)) {
  const key = JSON.stringify(spec);
  if (!force && stamp[name] === key) {
    console.log(`${name}: up to date`);
    continue;
  }
  console.log(`${name}: downloading…`);
  await tools[name](spec);
  stamp[name] = key;
  writeFileSync(STAMP, JSON.stringify(stamp, null, 2));
}
console.log("All tools ready in src-tauri/binaries/");
