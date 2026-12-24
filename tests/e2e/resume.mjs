// Queue, quitting with running downloads, continuing after a restart or crash.
import { execFileSync } from "node:child_process";
import { readFileSync, readdirSync, statSync } from "node:fs";
import { join } from "node:path";
import { BUNNY, ZOO, run, sleep, testInstance, ui } from "./lib.mjs";

const app = testInstance("resume", 9333);
const saved = () => JSON.parse(readFileSync(join(app.data, "downloads.json"), "utf8"));
const partial = () => readdirSync(join(app.data, "work"), { recursive: true, withFileTypes: true }).filter((f) => f.isFile() && f.name.includes(".part")).reduce((n, f) => n + statSync(join(f.parentPath, f.name)).size, 0);

run(app, async (check) => {
  let page = await app.start();
  let u = ui(page);
  // Without "keep running" closing the window quits, as in version 1.
  await u.nav("Einstellungen");
  await page.getByRole("switch", { name: "Im Hintergrund weiterlaufen" }).click();
  await u.nav("Download");

  await u.open(ZOO);
  const button = page.getByRole("button", { name: /^(Herunterladen|Hinzugefügt)$/ });
  await page.getByRole("radio", { name: /^Beste/ }).click();
  await page.evaluate(async (url) => {
    const requests = Array.from({ length: 5 }, () => ({ url, preset: { kind: "mp3" } }));
    await window.__TAURI_INTERNALS__.invoke("start_downloads", { requests, playlist: "Mein: Ordner?" });
  }, ZOO);
  await u.rows().nth(4).waitFor();
  check("at most three at once", (await u.rows().filter({ hasText: "Wartet" }).count()) >= 1);
  await page.waitForFunction(() => [...document.querySelectorAll("section[aria-label=Downloads] li")].filter((l) => l.textContent.includes("Fertig")).length === 5, null, { timeout: 60_000 });
  const folder = readdirSync(app.dir)[0];
  check("playlist folder with a valid name", readdirSync(join(app.dir, folder)).length === 5 && !/[:?]/.test(folder), folder);

  await u.open(BUNNY);
  await page.getByRole("radio", { name: /^Beste/ }).click();
  await button.click();
  await u.rows().first().getByText(/\d %/).waitFor({ timeout: 60_000 });
  app.closeWindow();
  await page.getByRole("alertdialog").waitFor({ timeout: 10_000 });
  await app.shot(page, "20-close-confirm");
  check("closing asks while something runs", true);
  await page.getByRole("button", { name: "Beenden" }).click().catch(() => {});
  await Promise.race([app.app().exited, sleep(10_000)]);
  check("quits", app.app().exitCode !== null);
  const kept = partial();
  check("unfinished download is kept", saved()[0].status !== "failed" && kept > 0, `${saved()[0].status}, ${(kept / 1e6).toFixed(1)} MB`);

  page = await app.start();
  u = ui(page);
  await u.rows().first().getByText(/\d %/).waitFor({ timeout: 60_000 });
  await sleep(500);
  const text = await u.rows().first().innerText();
  check("continues by itself after the restart", text.includes("Big Buck Bunny"), text);
  check("…from where it stopped", partial() >= kept * 0.9, `${(partial() / 1e6).toFixed(1)} MB`);

  // A crash (killed process) is no different.
  await app.kill();
  page = await app.start();
  u = ui(page);
  await u.rows().first().getByText(/\d %/).waitFor({ timeout: 60_000 });
  check("continues after a crash", saved().find((d) => d.title.startsWith("Big Buck"))?.resumes === 2, saved()[0].resumes);
  await u.rows().first().getByRole("button", { name: "Abbrechen" }).click();
  await u.rows().first().getByText("Abgebrochen").waitFor();

  // Failed downloads stay until they are dismissed.
  await page.evaluate(() => window.__TAURI_INTERNALS__.invoke("start_download", { request: { url: "https://youtu.be/aaaaaaaaaaa", preset: { kind: "best" } }, saveAs: false }));
  await u.rows().filter({ hasText: "nicht verfügbar" }).waitFor({ timeout: 30_000 });
  await app.kill();
  page = await app.start();
  u = ui(page);
  const failed = u.rows().filter({ hasText: "nicht verfügbar" });
  await failed.waitFor({ timeout: 10_000 }).catch(() => {});
  check("failed download is still there after a restart", (await failed.count()) === 1);
  await failed.getByRole("button", { name: "Aus der Liste entfernen" }).click();
  await sleep(500);
  check("…and can be removed", !saved().some((d) => d.status === "failed"));
  check("history survived", saved().filter((d) => d.status === "done").length === 5);

  // Windows' web view crashes: the page comes back without a restart.
  const cdp = await page.context().newCDPSession(page);
  void cdp.send("Page.crash").catch(() => {});
  await sleep(4000);
  page = await app.page();
  check("the page comes back after it crashed", (await page.locator("h1").count()) > 0);
  const script = `$b = Get-CimInstance Win32_Process -Filter "ParentProcessId=${app.app().pid} AND Name='msedgewebview2.exe'"; Stop-Process -Id $b.ProcessId -Force`;
  execFileSync("powershell", ["-NoProfile", "-Command", script]);
  await sleep(1000);
  page = await app.page();
  check("…and after the whole web view was killed", (await page.locator("h1").count()) > 0 && app.app().exitCode === null);
});
