// A newer LOADO: offered, refused if something is wrong, and installed. The
// releases come from a small server here, and the "installer" is a copy of
// LOADO, which shows what it was started with.
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { createServer } from "node:http";
import { BUNNY, EXE, run, sleep, testInstance, ui } from "./lib.mjs";

const PORT = 9347;
const NAME = "LOADO_99.0.0_x64-setup.exe";
const installer = readFileSync(EXE);
const goodSum = createHash("sha256").update(installer).digest("hex");
let tag = "v0.0.1";
let sum = "0".repeat(64);
const server = createServer((req, res) => {
  if (req.url === "/latest") res.writeHead(302, { location: `http://127.0.0.1:${PORT}/tag/${tag}` }).end();
  else if (req.url === "/download/v99.0.0/SHA256SUMS.txt") res.end(`${sum} *${NAME}\n`);
  else if (req.url === `/download/v99.0.0/${NAME}`) res.end(installer);
  else res.writeHead(404).end();
}).listen(PORT, "127.0.0.1");

const app = testInstance("update", 9337, { LOADO_TEST_RELEASES: `http://127.0.0.1:${PORT}` });
/** Runs PowerShell with the processes that were started from the test's update folder as `$all`. */
const started = (then) => {
  const script = `$all = @(Get-CimInstance Win32_Process -Filter "Name='${NAME}'" | Where-Object { $_.ExecutablePath -like '*loado-test-update*' }); ${then}`;
  return execFileSync("powershell", ["-NoProfile", "-Command", script], { encoding: "utf8" }).trim();
};

run(app, async (check) => {
  const page = await app.start();
  const u = ui(page);
  const card = page.getByRole("region", { name: "Neue Version" });
  const install = card.getByRole("button");

  await u.nav("Einstellungen");
  await page.getByRole("button", { name: /^LOADO .*jetzt prüfen/ }).click();
  await page.getByText("Ist auf dem neuesten Stand.").waitFor({ timeout: 15_000 });
  check("nothing offered without a newer version", (await card.count()) === 0);

  tag = "v99.0.0";
  await page.getByRole("button", { name: /^LOADO .*jetzt prüfen/ }).click();
  await card.waitFor({ timeout: 15_000 });
  check("newer version offered", (await card.innerText()).includes("LOADO 99.0.0 ist da"));
  check("…in the settings as well", (await page.getByRole("button", { name: "Installieren" }).count()) === 2);
  await page.getByText("LOADO startet dabei einmal neu").scrollIntoViewIfNeeded();
  await app.shot(page, "40-update");

  await install.click();
  await card.getByText("Das hat nicht geklappt").waitFor({ timeout: 30_000 });
  check("wrong checksum: refused, LOADO stays", app.app().exitCode === null && started("$all.Count") === "0");

  sum = goodSum;
  await u.nav("Download");
  await u.open(BUNNY);
  await page.getByRole("button", { name: "Herunterladen" }).click();
  await card.getByText("sobald die Downloads fertig sind").waitFor({ timeout: 15_000 });
  check("not while something is downloading", await install.isDisabled());
  const refused = await page.evaluate(() => window.__TAURI_INTERNALS__.invoke("install_new_version").then(() => "", (e) => e.code));
  check("…not even if asked to", refused === "downloads_running", refused);
  await u.rows().first().getByRole("button", { name: /abbrechen/i }).click();
  await u.rows().first().getByText("Abgebrochen").waitFor({ timeout: 15_000 });

  await install.click();
  await Promise.race([app.app().exited, sleep(30_000)]);
  check("LOADO ends for its installer", app.app().exitCode === 0, app.app().exitCode);
  const line = started("$all[0].CommandLine");
  check("installer started for an update", line.endsWith("/P /UPDATE /R"), line);
  started("$all | ForEach-Object { taskkill /PID $_.ProcessId /T /F }");
}).finally(() => server.close());
