// AIs: the MCP protocol exactly as AI programs speak it.
import { spawn } from "node:child_process";
import { existsSync, mkdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { BUNNY, EXE, TIKTOK, ZOO, probe, run, sleep, testInstance, ui } from "./lib.mjs";

const app = testInstance("ai", 9334, { LOADO_TEST_ALLOW_FOLDER: "yes" });
const MODERN = { "io.modelcontextprotocol/protocolVersion": "2026-07-28", "io.modelcontextprotocol/clientCapabilities": {}, "io.modelcontextprotocol/clientInfo": { name: "codex-mcp-client", version: "1" } };

/** Minimal MCP client over a child process's stdio. */
function mcpClient() {
  const child = spawn(EXE, ["--mcp"], { env: app.env, stdio: ["pipe", "pipe", "ignore"] });
  const pending = new Map();
  const notifications = [];
  let buffer = "";
  let nextId = 1;
  child.stdout.setEncoding("utf8").on("data", (chunk) => {
    const lines = (buffer + chunk).split("\n");
    buffer = lines.pop();
    for (const line of lines.filter(Boolean)) {
      const msg = JSON.parse(line); // anything else would break AI programs, too
      if (msg.id != null) pending.get(msg.id)?.(msg);
      else notifications.push(msg);
    }
  });
  const write = (msg) => child.stdin.write(JSON.stringify({ jsonrpc: "2.0", ...msg }) + "\n");
  const request = (method, params) => {
    const id = nextId++;
    const answer = new Promise((r) => pending.set(id, r));
    write({ id, method, params });
    return Object.assign(answer, { id });
  };
  const tool = async (name, args = {}, _meta = undefined) => {
    const res = await request("tools/call", { name, arguments: args, _meta });
    return { text: res.result?.content?.[0]?.text ?? JSON.stringify(res.error), isError: !!res.result?.isError, data: res.result?.structuredContent, raw: res };
  };
  return { child, request, tool, notifications, notify: (method, params) => write({ method, params }), close: () => child.stdin.end() };
}

run(app, async (check) => {
  // LOADO isn't running yet: the first call starts it, without a window.
  const mcp = mcpClient();
  const init = (await mcp.request("initialize", { protocolVersion: "2025-06-18", capabilities: {}, clientInfo: { name: "claude-ai", version: "1" } })).result;
  check("handshake", init.serverInfo.name === "loado" && init.protocolVersion === "2025-06-18" && init.instructions.includes("Do not write a download script"));
  mcp.notify("notifications/initialized");
  let t0 = Date.now();
  let r = await mcp.tool("wait_for_downloads");
  check("starts LOADO by itself", !r.isError && r.text.includes("läuft gerade kein Download"), `${Date.now() - t0} ms`);
  check("…without opening a window", !(await app.page(2500).then(() => true, () => false)));

  t0 = Date.now();
  r = await mcp.tool("download", { url: ZOO, format: "mp3", file_name: "..\\..\\Zoo" }, { progressToken: "p1" });
  const file = r.data?.downloads?.[0]?.filePath;
  check("download answers with the file", !r.isError && existsSync(file) && file === join(app.dir, "Zoo.mp3"), `${Date.now() - t0} ms ${file}`);
  const steps = mcp.notifications.filter((n) => n.params?.progressToken === "p1").map((n) => n.params.progress);
  check("progress always grows", steps.length > 1 && steps.every((s, i) => i === 0 || s > steps[i - 1]), steps.slice(0, 8));
  t0 = Date.now();
  r = await mcp.tool("download", { url: "https://youtu.be/jNQXAC9IVRw", format: "mp3", file_name: "Zoo" });
  check("asking again returns the same file at once", r.data.downloads[0].existing && r.data.downloads[0].filePath === file && Date.now() - t0 < 1000, `${Date.now() - t0} ms`);

  // Several links, one of them bad; into a project folder.
  const project = join(app.root, "Projekt");
  mkdirSync(project);
  r = await mcp.tool("download", { urls: [ZOO, TIKTOK, "https://youtu.be/aaaaaaaaaaa"], format: "compatible", folder: join(project, "videos") });
  const states = r.data.downloads.map((d) => d.status);
  check("several links at once, each with its result", !r.isError && states.join() === "done,done,failed", r.text);
  check("saved into the project folder", r.data.downloads.slice(0, 2).every((d) => d.filePath.startsWith(join(project, "videos")) && existsSync(d.filePath)));
  check("exact reason for the failure", r.data.downloads[2].error.code === "unavailable");
  check("folder remembered", JSON.parse(readFileSync(join(app.data, "settings.json"), "utf8")).aiFolders.length === 1);
  r = await mcp.tool("download", { url: ZOO, folder: "C:\\Windows\\Temp" });
  check("system folder refused", r.isError && r.data.error.code === "folder_invalid", r.text);

  // Clips
  const [video, sound] = await Promise.all([mcp.tool("download", { url: BUNNY, start: "1:00", end: "1:10", format: "1080p" }), mcp.tool("download", { url: BUNNY, format: "mp3", start: 120, end: 135 })]);
  const clip = probe(video.data.downloads[0].filePath);
  check("video clip is exact", Math.abs(clip.duration - 10) < 0.15 && clip.codecs.includes("h264"), `${clip.duration} s ${clip.codecs}`);
  check("audio clip is exact", Math.abs(probe(sound.data.downloads[0].filePath).duration - 15) < 0.2);
  r = await mcp.tool("download", { url: BUNNY, start: "20:00" });
  check("impossible clip explained", r.isError && r.text.includes("[invalid_section]"), r.text);

  // Playlist
  r = await mcp.tool("get_video_info", { url: "https://www.youtube.com/playlist?list=PLa1F2ddGya_-UvuAqHAksYnB0qL9yWDO6" });
  check("playlist is described", !r.isError && r.text.startsWith("Playlist:") && r.text.includes("  1. "), r.text.slice(0, 160));

  // Errors
  r = await mcp.tool("download", { url: ZOO, format: "gif" });
  check("unknown format explained", r.isError && r.data.error.code === "unknown_format", r.text);
  r = await mcp.tool("download", {});
  check("missing link explained", r.isError && r.data.error.code === "missing_parameter", r.text);

  // Stop button in the AI program: cancels the download, no answer follows.
  const stopped = mcp.request("tools/call", { name: "download", arguments: { url: BUNNY, format: "best" } });
  let answered = false;
  void stopped.then(() => (answered = true));
  const active = async () => (await mcp.tool("list_downloads", { status: "active" })).data.downloads;
  for (let i = 0; i < 60 && !(await active()).length; i++) await sleep(250);
  mcp.notify("notifications/cancelled", { requestId: stopped.id, reason: "User pressed stop" });
  await sleep(2000);
  check("stop cancels the download", (await active()).length === 0 && !answered);

  // An AI program that gives up waiting must not cancel it.
  const late = mcp.request("tools/call", { name: "download", arguments: { url: BUNNY, format: "best" } });
  for (let i = 0; i < 60 && !(await active()).length; i++) await sleep(250);
  mcp.notify("notifications/cancelled", { requestId: late.id, reason: "Request timed out" });
  await sleep(1000);
  const [running] = await active();
  check("a timeout keeps it running", !!running, running?.status);
  r = await mcp.tool("cancel_download", { id: running?.id });
  check("cancel_download", r.text.includes("abgebrochen"), r.text);

  // The newer protocol, without a handshake
  const modern = mcpClient();
  const found = (await modern.request("server/discover", { _meta: MODERN })).result;
  check("newer protocol: discover", found.supportedVersions.includes("2026-07-28") && found.resultType === "complete");
  r = await modern.tool("retry_download", { id: running?.id }, MODERN);
  check("newer protocol: call waits up to a minute", r.raw.result.resultType === "complete" && r.raw.result._meta["io.modelcontextprotocol/serverInfo"].name === "loado", r.text);
  modern.close();

  mcp.close();

  // The window shows it all.
  await app.stopBackground();
  const page = await app.start();
  const u = ui(page);
  await u.nav("Verlauf");
  const history = page.getByRole("list", { name: "Verlauf" }).locator("li");
  await history.first().waitFor();
  check("history names the AI", (await history.filter({ hasText: "Claude" }).count()) >= 4, await history.count());
  await app.shot(page, "30-ai-history");
  await u.nav("Einstellungen");
  check("allowed folder is listed", (await page.getByRole("list", { name: "Erlaubte Ordner" }).locator("li").count()) === 1);
});
