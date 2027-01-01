import { Check, FolderOpen, Loader2, Monitor, Moon, RefreshCw, Sun, X } from "lucide-react";
import { useEffect, useState, type ReactNode } from "react";
import { InstallButton } from "../components/Sidebar";
import { Button, IconButton, Segmented, Toggle } from "../components/ui";
import { useDownloads } from "../hooks/useDownloads";
import type { NewVersion } from "../hooks/useNewVersion";
import { useSettings } from "../hooks/useSettings";
import { api } from "../lib/api";
import { describeError } from "../lib/errors";
import { type AiClient, type AppError, type AppInfo, type FileNamePattern, isActive, type Theme } from "../lib/types";

function Section({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section className="mt-8">
      <h2 className="mb-2.5 px-1 text-xs font-semibold tracking-wide text-muted uppercase">{title}</h2>
      <div className="divide-y divide-border rounded-2xl border border-border bg-surface shadow-card">{children}</div>
    </section>
  );
}

function Row({ label, hint, children }: { label: string; hint?: ReactNode; children: ReactNode }) {
  return (
    <div className="flex items-center gap-6 px-5 py-4">
      <div className="min-w-0 flex-1">
        <p className="text-sm font-medium">{label}</p>
        {hint && <div className="mt-0.5 text-xs text-muted">{hint}</div>}
      </div>
      {children}
    </div>
  );
}

const FILE_NAMES: { value: FileNamePattern; label: string; example: string }[] = [
  { value: "title", label: "Titel", example: "Mein Video.mp4" },
  { value: "titleChannel", label: "Titel - Kanal", example: "Mein Video - Kanalname.mp4" },
  { value: "channelTitle", label: "Kanal - Titel", example: "Kanalname - Mein Video.mp4" },
];

/** A part of LOADO, and a button that looks for a newer version of it. */
function VersionRow({ label, hint, check }: { label: string; hint: string; check: () => Promise<string> }) {
  const [state, setState] = useState<{ kind: "idle" | "checking" } | { kind: "result"; text: string; error?: boolean }>({
    kind: "idle",
  });

  const start = async () => {
    setState({ kind: "checking" });
    try {
      setState({ kind: "result", text: await check() });
    } catch (e) {
      setState({ kind: "result", text: describeError(e as AppError).title, error: true });
    }
  };

  return (
    <Row label={label} hint={state.kind === "result" ? <span className={state.error ? "text-danger" : ""}>{state.text}</span> : hint}>
      <Button label={`${label}: jetzt prüfen`} onClick={() => void start()} disabled={state.kind === "checking"}>
        {state.kind === "checking" ? (
          <Loader2 className="size-4 animate-spin" aria-hidden="true" />
        ) : (
          <RefreshCw className="size-4" aria-hidden="true" />
        )}
        Jetzt prüfen
      </Button>
    </Row>
  );
}

/** Lets AI programs (via MCP) and the terminal use LOADO. */
function AiSection() {
  const { settings, update, removeAiFolder } = useSettings();
  const [clients, setClients] = useState<AiClient[] | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [copied, setCopied] = useState<"config" | "instructions" | null>(null);

  useEffect(() => {
    void api.aiClients().then(setClients).catch(() => setClients([]));
  }, []);

  useEffect(() => {
    if (!copied) return;
    const t = setTimeout(() => setCopied(null), 2000);
    return () => clearTimeout(t);
  }, [copied]);

  const attempt = async (what: () => Promise<void>) => {
    setError(null);
    try {
      await what();
    } catch (e) {
      setError(describeError(e as AppError).title);
    }
  };
  const toggle = async ({ id, connected }: AiClient) => {
    setBusy(id);
    await attempt(async () => setClients(await (connected ? api.disconnectClient(id) : api.connectClient(id))));
    setBusy(null);
  };
  const copy = (text: "config" | "instructions") => attempt(async () => (await api.copyAiText(text), setCopied(text)));

  if (!settings) return null;
  const installed = clients?.filter((c) => c.installed) ?? [];
  const missing = clients?.filter((c) => !c.installed) ?? [];
  const connected = installed.some((c) => c.connected);

  return (
    <Section title="KI-Zugriff">
      <Row
        label="KIs dürfen LOADO benutzen"
        hint="Verbundene KIs können dann suchen, herunterladen und nachsehen, was fertig ist. Alles erscheint auch hier in LOADO."
      >
        <Toggle label="KIs dürfen LOADO benutzen" checked={settings.aiAccess} onChange={(aiAccess) => void update({ aiAccess })} />
      </Row>
      {installed.map((c) => (
        <Row
          key={c.id}
          label={c.label}
          hint={
            c.connected ? (
              <span className="inline-flex items-center gap-1 font-medium text-emerald-600 dark:text-emerald-400">
                <Check className="size-3.5" aria-hidden="true" />
                Verbunden
              </span>
            ) : (
              "Nicht verbunden"
            )
          }
        >
          <Button
            variant={c.connected ? "secondary" : "primary"}
            disabled={busy !== null}
            label={`${c.label} ${c.connected ? "trennen" : "verbinden"}`}
            onClick={() => void toggle(c)}
          >
            {busy === c.id && <Loader2 className="size-4 animate-spin" aria-hidden="true" />}
            {c.connected ? "Trennen" : "Verbinden"}
          </Button>
        </Row>
      ))}
      {connected && (
        <p className="px-5 py-3.5 text-xs leading-relaxed text-muted">
          Starte das Programm nach dem Verbinden einmal neu. Danach kannst du zum Beispiel schreiben:{" "}
          <span className="font-medium text-text">„Lade https://youtu.be/… als MP3 herunter“</span> oder{" "}
          <span className="font-medium text-text">„Such das neueste Video von … und lade es in bester Qualität“</span>.
        </p>
      )}
      <Row
        label="Andere KI verbinden"
        hint={
          <>
            {missing.length > 0 && <>Nicht gefunden: {missing.map((c) => c.label).join(", ")}. </>}
            Kopiere den Eintrag in die MCP-Einstellungen des Programms. Die Anleitung sagt einer KI, dass sie LOADO nehmen soll,
            statt selbst etwas zu programmieren.
          </>
        }
      >
        <div className="flex shrink-0 gap-2">
          <Button onClick={() => void copy("config")}>{copied === "config" ? "Kopiert" : "Eintrag kopieren"}</Button>
          <Button onClick={() => void copy("instructions")}>{copied === "instructions" ? "Kopiert" : "Anleitung kopieren"}</Button>
        </div>
      </Row>
      <Row
        label="Terminal-Befehl „loado“"
        hint={
          <>
            Für KIs und Skripte ohne MCP, zum Beispiel <code className="font-mono text-text">loado download &lt;Link&gt;</code>. Gilt in neu
            geöffneten Terminals.
          </>
        }
      >
        <Toggle
          label="Terminal-Befehl loado"
          checked={settings.terminalCommand}
          onChange={(terminalCommand) => void update({ terminalCommand }).then((e) => setError(e && describeError(e).title))}
        />
      </Row>
      <div className="px-5 py-4">
        <p className="text-sm font-medium">Erlaubte Ordner</p>
        <p className="mt-0.5 text-xs text-muted">
          KIs speichern in deinen Speicherort. Will eine KI in einen anderen Ordner speichern, fragt LOADO dich vorher.
        </p>
        {settings.aiFolders.length > 0 && (
          <ul className="mt-3 flex flex-col gap-1.5" aria-label="Erlaubte Ordner">
            {settings.aiFolders.map((folder) => (
              <li key={folder} className="flex items-center gap-2 rounded-lg bg-surface-2 py-1 pr-1 pl-3 text-xs">
                <span className="selectable min-w-0 flex-1 truncate" title={folder}>
                  {folder}
                </span>
                <IconButton label={`Nicht mehr erlauben: ${folder}`} onClick={() => void removeAiFolder(folder)}>
                  <X className="size-4" aria-hidden="true" />
                </IconButton>
              </li>
            ))}
          </ul>
        )}
      </div>
      {error && (
        <p role="alert" className="px-5 py-3.5 text-xs text-danger">
          {error}
        </p>
      )}
    </Section>
  );
}

const UP_TO_DATE = "Ist auf dem neuesten Stand.";

export function SettingsView({ info, onInfo, newVersion }: { info: AppInfo | null; onInfo: (i: AppInfo) => void; newVersion: NewVersion }) {
  const busy = useDownloads().items.some((i) => isActive(i.status));
  const { settings, update, pickDownloadDir, resetDownloadDir } = useSettings();

  // Refresh versions when the page opens (yt-dlp may have updated in the background).
  useEffect(() => {
    void api.appInfo().then(onInfo).catch(() => {});
  }, []); // eslint-disable-line react-hooks/exhaustive-deps

  if (!settings) return null;

  return (
    <div className="mx-auto w-full max-w-[760px] px-10 pt-14 pb-12">
      <h1 className="font-display text-[28px] leading-tight font-semibold tracking-tight">Einstellungen</h1>

      <Section title="Speichern">
        <Row
          label="Speicherort"
          hint={
            <span className="selectable block truncate" title={settings.effectiveDownloadDir ?? undefined}>
              {settings.effectiveDownloadDir ?? "–"}
            </span>
          }
        >
          <div className="flex shrink-0 gap-2">
            {settings.downloadDir && <Button onClick={() => void resetDownloadDir()}>Standard</Button>}
            <Button onClick={() => void api.openDownloadDir().catch(() => {})}>
              <FolderOpen className="size-4" aria-hidden="true" />
              Öffnen
            </Button>
            <Button variant="primary" onClick={() => void pickDownloadDir()}>
              Ändern …
            </Button>
          </div>
        </Row>
        <div className="px-5 py-4">
          <p className="text-sm font-medium">Dateiname</p>
          <p className="mt-0.5 text-xs text-muted">
            Für einzelne Downloads kannst du Ort und Namen mit „Speichern unter …“ frei wählen.
          </p>
          <div role="radiogroup" aria-label="Dateiname" className="mt-3 grid grid-cols-3 gap-2">
            {FILE_NAMES.map((f) => {
              const active = settings.fileName === f.value;
              return (
                <button
                  key={f.value}
                  type="button"
                  role="radio"
                  aria-checked={active}
                  onClick={() => void update({ fileName: f.value })}
                  className={`rounded-xl border px-3.5 py-2.5 text-left transition-colors ${
                    active ? "border-accent bg-accent-soft" : "border-border hover:border-faint"
                  }`}
                >
                  <span className={`block text-sm font-semibold ${active ? "text-accent" : ""}`}>{f.label}</span>
                  <span className="mt-0.5 block truncate text-xs text-muted">{f.example}</span>
                </button>
              );
            })}
          </div>
        </div>
      </Section>

      <Section title="Allgemein">
        <Row label="Darstellung">
          <Segmented<Theme>
            label="Darstellung"
            value={settings.theme}
            onChange={(theme) => void update({ theme })}
            options={[
              { value: "system", label: "System", icon: Monitor },
              { value: "light", label: "Hell", icon: Sun },
              { value: "dark", label: "Dunkel", icon: Moon },
            ]}
          />
        </Row>
        <Row label="Links aus der Zwischenablage vorschlagen" hint="Kopierst du einen Link, bietet LOADO ihn beim Wechsel in die App an.">
          <Toggle
            label="Links aus der Zwischenablage vorschlagen"
            checked={settings.clipboardDetection}
            onChange={(clipboardDetection) => void update({ clipboardDetection })}
          />
        </Row>
        <Row label="Im Hintergrund weiterlaufen" hint="Schließt du das Fenster, laufen Downloads weiter. LOADO findest du dann unten rechts neben der Uhr.">
          <Toggle label="Im Hintergrund weiterlaufen" checked={settings.keepRunning} onChange={(keepRunning) => void update({ keepRunning })} />
        </Row>
        <Row label="Mit Windows starten" hint="LOADO startet ohne Fenster und ist sofort bereit.">
          <Toggle label="Mit Windows starten" checked={settings.autostart} onChange={(autostart) => void update({ autostart })} />
        </Row>
        <Row label="Benachrichtigen, wenn alles fertig ist" hint="Nur, wenn LOADO gerade nicht im Vordergrund ist.">
          <Toggle
            label="Benachrichtigen, wenn alles fertig ist"
            checked={settings.notifications}
            onChange={(notifications) => void update({ notifications })}
          />
        </Row>
      </Section>

      <AiSection />

      <Section title="Über">
        <VersionRow
          label={`Download-Engine (yt-dlp ${info?.ytDlp ?? "…"})`}
          hint="Wird täglich automatisch aktualisiert, damit Downloads weiter funktionieren, wenn Plattformen sich ändern."
          check={async () => {
            const { version, updated } = await api.updateYtDlp();
            if (info) onInfo({ ...info, ytDlp: version ?? info.ytDlp });
            return updated ? `Aktualisiert auf ${version}.` : UP_TO_DATE;
          }}
        />
        {newVersion.version ? (
          <Row
            label={`LOADO ${newVersion.version} ist da`}
            hint={newVersion.error ?? (busy ? "Geht, sobald die Downloads fertig sind." : `Du hast ${info?.version ?? "eine ältere Version"}. LOADO startet dabei einmal neu.`)}
          >
            <InstallButton update={newVersion} disabled={busy} />
          </Row>
        ) : (
          <VersionRow
            label={`LOADO ${info?.version ?? ""}`}
            hint="Läuft komplett auf deinem Computer – ohne Konto, ohne Server. Neue Versionen werden dir angeboten."
            check={async () => ((await api.checkNewVersion()) ? "" : UP_TO_DATE)}
          />
        )}
      </Section>
    </div>
  );
}
