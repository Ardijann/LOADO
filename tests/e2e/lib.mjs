// Shared helpers for the end-to-end tests. Every test starts its own LOADO
// (`LOADO_TEST_INSTANCE`) with its own folders, so tests can run side by side
// and never touch an installed LOADO, its settings or its files.
import { execFileSync, spawn } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readdirSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { chromium } from "playwright-core";

export const EXE = resolve("src-tauri/target/debug/loado.exe");
export const ZOO = "https://www.youtube.com/watch?v=jNQXAC9IVRw"; // 19 seconds
export const BUNNY = "https://www.youtube.com/watch?v=aqz-KE-bpKQ"; // 10 minutes, 4K
export const TIKTOK = "https://www.tiktok.com/@scout2015/video/6718335390845095173";
export const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

/** Starts isolated LOADOs. `name`: letters and digits; `port`: for remote debugging. */
export function testInstance(name, port, extraEnv = {}) {
  if (!existsSync(EXE)) throw new Error("Build it first: pnpm tauri build --debug --no-bundle");
  const root = mkdtempSync(join(tmpdir(), `loado-e2e-${name}-`));
  const dir = join(root, "downloads");
  const shots = resolve("e2e-screenshots");
  mkdirSync(dir);
  mkdirSync(shots, { recursive: true });
  // Where the app keeps the test instance's settings and history (paths.rs).
  const data = join(tmpdir(), `loado-test-${name.toLowerCase()}`);
  rmSync(data, { recursive: true, force: true });
  const env = {
    ...process.env,
    LOADO_TEST_INSTANCE: name,
    LOADO_DOWNLOAD_DIR: dir,
    LOADO_TEST_CLIENTS: join(root, "clients"),
    LOADO_MCP_LAUNCH_INSIDE: "1",
    WEBVIEW2_USER_DATA_FOLDER: join(root, "webview"),
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}`,
    ...extraEnv,
  };
  let app = null;
  let browser = null;

  const start = async (args = []) => {
    app = spawn(EXE, args, { env, stdio: "ignore" });
    app.exited = new Promise((r) => app.once("exit", r));
    return args.length ? null : page();
  };
  /** The window's page, once it is there. */
  const page = async (timeout = 30_000) => {
    const deadline = Date.now() + timeout;
    while (Date.now() < deadline) {
      try {
        browser = await chromium.connectOverCDP(`http://127.0.0.1:${port}`);
        const found = browser.contexts().flatMap((c) => c.pages()).find((p) => p.url().startsWith("http://tauri.localhost"));
        if (found) {
          await found.waitForSelector("h1");
          await sleep(500); // a window that has just opened loses key presses
          return found;
        }
        await browser.close();
      } catch {
        /* not up yet */
      }
      await sleep(300);
    }
    throw new Error("no window");
  };
  /** Presses the window's close button. */
  const closeWindow = () =>
    execFileSync("powershell", ["-NoProfile", "-Command", `(Get-Process -Id ${app.pid}).CloseMainWindow() | Out-Null`]);
  const kill = async () => {
    await browser?.close().catch(() => {});
    if (app && app.exitCode === null) {
      spawn("taskkill", ["/PID", String(app.pid), "/T", "/F"], { stdio: "ignore" });
      await Promise.race([app.exited, sleep(5000)]);
    }
  };
  /** Ends the LOADO that `--mcp` started (only the AI test has one). */
  const stopBackground = async () => {
    const script = `Get-CimInstance Win32_Process -Filter "Name='loado.exe'" | Where-Object { $_.ExecutablePath -eq '${EXE}' -and $_.CommandLine -like '*--background*' } | ForEach-Object { taskkill /PID $_.ProcessId /T /F }`;
    execFileSync("powershell", ["-NoProfile", "-Command", script], { stdio: "ignore" });
    await sleep(500);
  };
  const cleanUp = async () => {
    await kill();
    if (name === "ai") await stopBackground();
    await sleep(500);
    for (const d of [root, data]) rmSync(d, { recursive: true, force: true, maxRetries: 5, retryDelay: 300 });
  };
  return { root, dir, data, env, start, page, closeWindow, kill, stopBackground, cleanUp, app: () => app, files: () => readdirSync(dir), shot: (p, n) => p.screenshot({ path: join(shots, `${n}.png`) }) };
}

const FFPROBE = resolve("src-tauri/binaries/ffmpeg/ffprobe.exe");
export function probe(file) {
  const show = "stream=codec_type,codec_name,height:format=duration:format_tags=title,artist";
  const out = JSON.parse(execFileSync(FFPROBE, ["-v", "error", "-show_entries", show, "-of", "json", file], { encoding: "utf8" }));
  return { codecs: out.streams.map((s) => s.codec_name), duration: Number(out.format.duration), tags: out.format.tags ?? {} };
}

/** Tool processes started by an app (and its children). */
export function toolProcesses(pid) {
  const script = `$all = Get-CimInstance Win32_Process | Select-Object ProcessId,ParentProcessId,Name; $ids = @(${pid}); do { $n = $ids.Count; $ids = @($ids + ($all | Where-Object { $ids -contains $_.ParentProcessId }).ProcessId | Select-Object -Unique) } while ($ids.Count -gt $n); ($all | Where-Object { $ids -contains $_.ProcessId -and $_.Name -match 'yt-dlp|ffmpeg|deno' }).Name -join ','`;
  return execFileSync("powershell", ["-NoProfile", "-Command", script], { encoding: "utf8" }).trim();
}

/** Common steps on LOADO's pages. */
export function ui(page) {
  const input = page.getByLabel("Link oder Suchwörter");
  const rows = () => page.locator("section[aria-label=Downloads] li");
  return {
    input,
    rows,
    nav: (name) => page.getByRole("navigation").getByRole("button", { name }).click(),
    open: async (text) => {
      await input.fill(text);
      await input.press("Enter");
      await page.waitForSelector(".skeleton", { timeout: 2000 }).catch(() => {});
      await page.waitForFunction(() => document.querySelector("article h2, [role=alert]") && !document.querySelector("[aria-label=Lädt]"), null, { timeout: 90_000 });
    },
    /** Picks a format and downloads; resolves with the finished row's text. */
    download: async (mode, chip) => {
      await page.getByRole("radio", { name: mode }).click();
      await page.getByRole("radio", { name: chip }).first().click();
      const n = await rows().count();
      await page.getByRole("button", { name: /^(Herunterladen|Hinzugefügt)$/ }).click();
      await page.waitForFunction((n) => document.querySelectorAll("section[aria-label=Downloads] li").length > n, n);
      const row = rows().first();
      await row.getByText(/Fertig|Abgebrochen/).or(row.locator(".text-danger")).first().waitFor({ timeout: 120_000 });
      return row.innerText();
    },
  };
}

export function checker() {
  const results = [];
  const check = (name, ok, info = "") => {
    results.push({ name, ok: !!ok });
    console.log(`${ok ? "✓" : "✗"} ${name}${info !== "" ? ` — ${String(info).replace(/\s*\n\s*/g, " | ").slice(0, 220)}` : ""}`);
  };
  const finish = () => {
    const failed = results.filter((r) => !r.ok).length;
    console.log(`\n${results.length - failed}/${results.length} checks passed`);
    return failed;
  };
  return { check, finish };
}

/** Runs a test and always cleans up after it. */
export async function run(instance, body) {
  const { check, finish } = checker();
  try {
    await body(check);
  } catch (e) {
    check("no unexpected error", false, e.stack ?? e);
  } finally {
    await instance.cleanUp();
  }
  process.exit(finish() ? 1 : 0);
}
