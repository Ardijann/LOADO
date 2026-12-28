// Search, player, pictures and transcript.
import { execFileSync } from "node:child_process";
import { readdirSync } from "node:fs";
import { join, resolve } from "node:path";
import { ZOO, run, testInstance, ui } from "./lib.mjs";

const TALK = "https://www.youtube.com/watch?v=arj7oStGLkU"; // 14 minutes, subtitles by people
const DUBBED = "https://www.youtube.com/watch?v=c9r-m6r0rdg"; // German, dubbed in English by YouTube
const app = testInstance("player", 9336);
run(app, async (check) => {
  const page = await app.start();
  const u = ui(page);
  const button = (name) => page.getByRole("button", { name });
  const heading = () => page.locator("article h2").textContent();
  const video = page.locator("video");
  const seen = () => video.evaluate((v) => v.currentTime);

  // Search with the keyboard only
  await u.input.fill("me at the zoo jawed");
  await u.input.press("Enter");
  const results = page.getByRole("region", { name: "Suchergebnisse" });
  await results.locator("[data-hit]").first().waitFor({ timeout: 30_000 });
  check("search finds videos", (await results.locator("[data-hit]").count()) >= 10, await results.locator("[data-hit]").count());
  await page.waitForTimeout(800);
  await app.shot(page, "10-search");
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("ArrowUp");
  check("arrow keys reach the results", await results.locator("[data-hit]").first().evaluate((el) => el === document.activeElement));
  await page.keyboard.press("Escape");
  check("Escape closes the results", (await results.count()) === 0 && (await u.input.evaluate((el) => el === document.activeElement)));

  // Enter in the same moment as the text: opens the link, not a search.
  await u.input.evaluate((el, url) => {
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set.call(el, url);
    el.form.requestSubmit();
  }, ZOO);
  await page.locator("article h2").waitFor({ timeout: 60_000 });
  check("Enter right after pasting opens the link", (await results.count()) === 0 && (await heading()).includes("Me at the zoo"));

  // Player
  await video.waitFor({ timeout: 60_000 });
  await page.waitForFunction(() => document.querySelector("video").readyState >= 2);
  const strip = await page.getByRole("slider").evaluate(async (el) => {
    const img = new Image();
    img.src = getComputedStyle(el).backgroundImage.slice(5, -2);
    await img.decode();
    return img.naturalWidth / img.naturalHeight;
  });
  check("strip of small pictures", strip > 10, strip);
  await page.locator("article h2").click();
  for (let i = 0; i < 3; i++) {
    const before = await seen();
    await page.keyboard.press("ArrowRight");
    await page.waitForFunction((t) => document.querySelector("video").currentTime > t && !document.querySelector("video").seeking, before);
    await page.waitForTimeout(150);
  }
  const three = await seen();
  check("three frames forward", three > 0.17 && three < 0.24, three);
  await button("Dieses Bild merken").click();
  await button("Dieses Bild merken").click(); // the same one: only once
  const bar = await page.getByRole("slider").boundingBox();
  await page.mouse.click(bar.x + bar.width / 2, bar.y + 10);
  await page.waitForTimeout(500);
  check("click on the strip jumps", Math.abs((await seen()) - 9.5) < 0.3, await seen());
  await button("Dieses Bild merken").click();
  check("two pictures kept", (await page.getByRole("list", { name: "Gemerkte Bilder" }).locator("li").count()) === 2);
  await app.shot(page, "11-player");
  await button("2 Bilder speichern").click();
  await page.getByText("2 Bilder gespeichert").waitFor({ timeout: 60_000 });
  const folder = () => readdirSync(join(app.dir, "LOADO Frames")).sort();
  check("two PNG files", readdirSync(join(app.dir, "LOADO Frames", folder()[0])).filter((f) => f.endsWith(".png")).length === 2, folder().join());

  await page.getByRole("radio", { name: "Eins pro Sekunde" }).click();
  await page.getByRole("radio", { name: "JPG" }).click();
  await button("19 Bilder speichern").click();
  await page.getByText("19 Bilder gespeichert").waitFor({ timeout: 60_000 });
  const second = join(app.dir, "LOADO Frames", folder()[1]);
  check("one picture per second in a second folder", folder().length === 2 && readdirSync(second).length === 19, folder().join());
  const ffprobe = resolve("src-tauri/binaries/ffmpeg/ffprobe.exe");
  const codec = execFileSync(ffprobe, ["-v", "error", "-show_entries", "stream=codec_name", "-of", "csv=p=0", join(second, readdirSync(second)[0])], { encoding: "utf8" });
  check("JPG files are JPG", codec.trim() === "mjpeg", codec);

  // Playing: space bar on the page, not in the field
  await page.locator("article h2").click();
  await page.keyboard.press("Space");
  await page.waitForFunction(() => !document.querySelector("video").paused);
  await page.keyboard.press("k");
  check("space bar plays, K stops", await video.evaluate((v) => v.paused));

  // Transcript of another video; the first one's files go away.
  await u.open(TALK);
  await button("Transkript").click();
  const lines = page.getByRole("list", { name: "Transkript" }).getByRole("button");
  await lines.first().waitFor({ timeout: 60_000 });
  check("transcript", (await lines.count()) > 100 && (await page.getByText("Englisch", { exact: true }).count()) === 1, await lines.count());
  await video.waitFor({ timeout: 90_000 });
  await lines.nth(40).click();
  await page.waitForFunction(() => document.querySelector("video").currentTime > 60);
  await page.waitForTimeout(700);
  check("a line jumps to its place", (await lines.nth(40).getAttribute("aria-current")) === "true");
  await app.shot(page, "12-transcript");
  const kept = execFileSync("powershell", ["-NoProfile", "-Command", `(Get-ChildItem -Recurse -Directory '${app.data}' -Filter preview | Get-ChildItem -Directory).Count`], { encoding: "utf8" });
  check("only the open video is kept", kept.trim() === "1", kept.trim());

  await u.open(DUBBED);
  await button("Transkript").click();
  await lines.first().waitFor({ timeout: 60_000 });
  check("a German video has a German transcript", (await page.getByText(/^Deutsch.*automatisch erkannt/).count()) === 1, (await lines.allInnerTexts()).slice(0, 4).join(" "));
  await app.shot(page, "13-german");

  // Closing the window while pictures are being saved
  await u.open(ZOO);
  await video.waitFor({ timeout: 60_000 });
  await page.getByRole("radio", { name: "Eins pro Sekunde" }).click();
  await button("19 Bilder speichern").click();
  app.closeWindow();
  await page.getByText("Noch kein Video offen.").waitFor({ timeout: 60_000 });
  check("closing the window lets pictures finish", folder().length === 3 && readdirSync(join(app.dir, "LOADO Frames", folder()[2])).length === 19, folder().join());
});
