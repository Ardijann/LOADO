// The terminal command `loado`.
import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync } from "node:fs";
import { dirname, join } from "node:path";
import { EXE, ZOO, run, sleep, testInstance, ui } from "./lib.mjs";

const app = testInstance("cli", 9335, { LOADO_TEST_ALLOW_FOLDER: "yes" });
const CLI = join(dirname(EXE), "binaries", "cli", "loado.exe");

run(app, async (check) => {
  const project = join(app.root, "Projekt");
  mkdirSync(project);
  const page = await app.start();
  await ui(page).nav("Einstellungen");
  const loado = (...args) => {
    const r = spawnSync(CLI, args, { env: app.env, encoding: "utf8", cwd: project, timeout: 60_000 });
    return { code: r.status, out: r.stdout.trim(), err: r.stderr.trim() };
  };
  let c = loado("help");
  check("loado help", c.code === 0 && c.out.includes("loado download"));
  c = loado("download", ZOO, "--format", "m4a", "--folder", ".", "--json");
  const item = JSON.parse(c.out || "{}").downloads?.[0];
  check("loado download --folder . --json", c.code === 0 && existsSync(item?.filePath) && item.filePath.startsWith(project), c.out || c.err);
  check("…progress on stderr", /%|vorbereitet|verarbeitet/.test(c.err), c.err);
  c = loado("download", "https://youtu.be/aaaaaaaaaaa");
  check("failure: exit code 1 with a reason", c.code === 1 && c.out.includes("[unavailable]"), c.out);
  c = loado("quatsch");
  check("wrong usage: exit code 2", c.code === 2 && c.err.includes("Unbekannter Befehl"));
  c = loado("list", "--status", "done");
  check("umlauts and lists", c.code === 0 && c.out.includes("Fertig"), c.out.split("\n")[0]);

  // Switched off by the user
  await page.getByRole("switch", { name: "KIs dürfen LOADO benutzen" }).click();
  await sleep(300);
  c = loado("list");
  check("no access when switched off", c.code === 1 && c.err.includes("[ai_disabled]"), c.err);
});
