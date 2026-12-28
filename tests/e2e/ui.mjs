// The pages: preview, errors, playlists, several links, history, settings.
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { TIKTOK, ZOO, run, testInstance, ui } from "./lib.mjs";

const app = testInstance("ui", 9331);
run(app, async (check) => {
  mkdirSync(join(app.root, "clients", "claudedesktop"), { recursive: true });
  mkdirSync(join(app.root, "clients", "codex"));
  const claude = join(app.root, "clients", "claudedesktop", "config.json");
  const codex = join(app.root, "clients", "codex", "config.toml");
  writeFileSync(claude, '{"keepMe":true}');
  writeFileSync(codex, "# meins\n");

  const page = await app.start();
  const u = ui(page);
  await page.emulateMedia({ colorScheme: "light" });
  await app.shot(page, "01-start");
  check("start page", (await page.locator("h1").textContent()).includes("herunterladen"));

  await u.open(ZOO);
  check("YouTube preview", (await page.locator("article h2").textContent()).includes("Me at the zoo"));
  check("download offered while the preview loads", await page.getByRole("button", { name: "Herunterladen" }).isEnabled());
  await page.locator("video").waitFor({ timeout: 60_000 });
  check("player ready", true);
  await app.shot(page, "02-youtube");

  await u.open(TIKTOK);
  check("TikTok preview", (await page.locator("article h2").textContent()).includes("Scramble"));
  await u.open("https://soundcloud.com/ethmusic/lostin-powers-she-so-heavy");
  check("music has no player", (await page.getByRole("region", { name: "Bilder" }).count()) === 0 && (await page.getByRole("radio", { name: "Video" }).isDisabled()));
  await app.shot(page, "03-soundcloud");
  await u.open("https://vimeo.com/22439234");
  check("Vimeo preview", (await page.locator("article h2").textContent()).includes("Mountain"), await page.locator("article h2").textContent());

  await u.open("https://www.youtube.com/watch?v=aaaaaaaaaaa");
  check("unavailable video explained", (await page.getByText("Dieses Video ist nicht verfügbar.").count()) > 0);
  await u.open("https://example.org/seite");
  check("unknown site explained", (await page.getByText("Hier findet LOADO kein Video.").count()) > 0);

  // Channel → list with selection
  await u.open("https://www.youtube.com/@BlenderOfficial");
  const boxes = page.getByRole("list", { name: "Videos" }).getByRole("checkbox");
  check("channel lists its videos", (await boxes.count()) === 500, await boxes.count());
  check("long lists start unselected", await page.getByRole("button", { name: "0 Videos herunterladen" }).isDisabled());
  await boxes.nth(1).check();
  await app.shot(page, "04-channel");
  check("selection is counted", (await page.getByRole("button", { name: "1 Video herunterladen" }).count()) === 1);

  // Several pasted links
  await u.open(`${ZOO} https://youtu.be/jNQXAC9IVRw https://vimeo.com/22439234 https://vimeo.com/76979871`);
  check("several links, duplicates removed", (await page.locator("article h2").textContent()) === "3 Links");
  await page.getByRole("radio", { name: "MP3" }).click();
  await page.getByRole("button", { name: "3 Videos herunterladen" }).click();
  await page.waitForFunction(() => [...document.querySelectorAll("section[aria-label=Downloads] li")].filter((l) => l.textContent.includes("Fertig")).length === 2, null, { timeout: 90_000 });
  // The third one is protected by Apple's FairPlay.
  await page.locator("section[aria-label=Downloads] li").filter({ hasText: "geschützt" }).waitFor({ timeout: 30_000 });
  check("copy-protected video is refused with the reason", true);
  check("both downloaded with their titles", app.files().length === 2 && app.files().some((f) => f.startsWith("Me at the zoo")), app.files().join(", "));
  await app.shot(page, "05-links");
  await u.open(ZOO);
  check("known video is pointed out", (await page.getByText("schon heruntergeladen").count()) === 1);

  // Closing hides the window; LOADO keeps running and starts afresh.
  await page.getByRole("button", { name: /Abspielen/ }).click({ timeout: 60_000 });
  await u.nav("Einstellungen");
  app.closeWindow();
  await page.getByText("Noch kein Video offen.").waitFor({ timeout: 5000 });
  check("closing the window keeps LOADO running", app.app().exitCode === null);
  check("closing puts the video away", (await page.locator("video, article").count()) === 0 && (await u.input.inputValue()) === "");
  check("closing leaves only the failed download in the list", (await u.rows().count()) === 1 && (await u.rows().innerText()).includes("geschützt"), await u.rows().allInnerTexts());

  // History
  await u.nav("Verlauf");
  const history = page.getByRole("list", { name: "Verlauf" }).locator("li");
  check("history", (await history.count()) === 2);
  await page.getByLabel("Verlauf durchsuchen").fill("vimeo");
  await page.waitForTimeout(200);
  check("history search", (await history.count()) === 1);
  await app.shot(page, "06-history");

  // Settings
  await u.nav("Einstellungen");
  await page.getByRole("radio", { name: "Dunkel" }).click();
  check("dark theme", (await page.evaluate(() => document.documentElement.dataset.theme)) === "dark");
  await page.getByRole("button", { name: "Claude Desktop verbinden" }).click();
  await page.getByRole("button", { name: "Claude Desktop trennen" }).waitFor();
  await page.getByRole("button", { name: "Codex verbinden" }).click();
  await page.getByRole("button", { name: "Codex trennen" }).waitFor();
  const c = JSON.parse(readFileSync(claude, "utf8"));
  check("Claude connected, other settings kept", c.keepMe === true && c.mcpServers.loado.args[0] === "--mcp");
  const t = readFileSync(codex, "utf8");
  check("Codex connected, comment kept", t.includes("# meins") && t.includes("[mcp_servers.loado]"));
  await page.waitForTimeout(300);
  await app.shot(page, "07-settings");
  await page.getByText("Erlaubte Ordner").first().scrollIntoViewIfNeeded();
  await app.shot(page, "08-settings-ai");
  await page.getByRole("button", { name: "Claude Desktop trennen" }).click();
  await page.getByRole("button", { name: "Claude Desktop verbinden" }).waitFor();
  check("disconnected again", !JSON.parse(readFileSync(claude, "utf8")).mcpServers.loado);
  const saved = JSON.parse(readFileSync(join(app.data, "settings.json"), "utf8"));
  check("settings saved in the test folder", saved.theme === "dark" && saved.connectedClients.join() === "codex", saved.connectedClients);
});
