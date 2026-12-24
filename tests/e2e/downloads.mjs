// Real downloads: the files themselves, clean cancelling, "save as".
import { execFileSync } from "node:child_process";
import { existsSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { BUNNY, TIKTOK, ZOO, probe, run, sleep, testInstance, toolProcesses, ui } from "./lib.mjs";

const app = testInstance("downloads", 9332);
run(app, async (check) => {
  const page = await app.start();
  const u = ui(page);
  const newest = (ext, before) => app.files().find((f) => f.endsWith(ext) && !before.includes(f));

  await u.open(ZOO);
  let row = await u.download("Video", /^Beste/);
  check("best quality", row.includes("Fertig") && app.files().length === 1, row);
  const best = probe(join(app.dir, app.files()[0]));
  check("best has picture and sound", best.codecs.length >= 2 && Math.abs(best.duration - 19) < 1, best.codecs);
  row = await u.download("Video", /^Beste/);
  check("second copy gets its own name", app.files().some((f) => /\(\d\)\./.test(f)), app.files());

  let before = app.files();
  await u.download("Video", /Kompatibel/);
  const mp4 = newest(".mp4", before);
  check("compatible is H.264 with AAC", ["h264", "aac"].every((c) => probe(join(app.dir, mp4)).codecs.includes(c)), mp4);
  before = app.files();
  await u.download("Audio", /MP3/);
  const mp3 = probe(join(app.dir, newest(".mp3", before)));
  check("MP3 with cover and title", mp3.codecs.includes("mp3") && mp3.codecs.includes("mjpeg") && mp3.tags.title === "Me at the zoo", mp3.tags.title);

  // Save as
  const target = join(app.dir, "Eigener Name.mp4");
  await page.getByRole("radio", { name: "Video" }).click();
  await page.getByRole("radio", { name: /Kompatibel/ }).click();
  await page.getByRole("button", { name: "Speichern unter …" }).click();
  execFileSync("powershell", ["-NoProfile", "-ExecutionPolicy", "Bypass", "-File", join("tests", "e2e", "save-dialog.ps1"), "-Path", target]);
  for (let i = 0; i < 60 && !existsSync(target); i++) await sleep(500);
  check("save as", existsSync(target));

  await u.open(TIKTOK);
  before = app.files();
  await u.download("Video", /^Beste/);
  const tt = app.files().find((f) => !before.includes(f));
  check("TikTok plays without extra codecs", probe(join(app.dir, tt)).codecs.includes("h264") && !/\.\.+mp4$/.test(tt), tt);

  await u.open(BUNNY);
  await page.getByRole("radio", { name: /^Beste/ }).click();
  before = app.files();
  await page.getByRole("button", { name: "Herunterladen" }).click();
  const big = u.rows().first();
  await big.getByText(/\d %.*\/s/).waitFor({ timeout: 60_000 });
  await app.shot(page, "10-downloading");
  check("progress with speed", true, await big.innerText());
  await big.getByRole("button", { name: "Abbrechen" }).click();
  await big.getByText("Abgebrochen").waitFor({ timeout: 10_000 });
  await u.nav("Verlauf");
  await sleep(2000);
  check("cancelled download leaves nothing behind", app.files().length === before.length && readdirSync(join(app.data, "work")).length === 0, readdirSync(join(app.data, "work")));
  await u.nav("Download");
  await u.open("https://www.youtube.com/watch?v=aaaaaaaaaaa");
  await sleep(1500);
  const left = toolProcesses(app.app().pid);
  check("no tools keep running", left === "", left);
});
