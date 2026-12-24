import { CheckCircle2, FolderOpen, Play, RotateCw, X, XCircle } from "lucide-react";
import { useState } from "react";
import { useDownloads } from "../hooks/useDownloads";
import { api } from "../lib/api";
import { describeError } from "../lib/errors";
import { fileName, formatBytes, formatDuration, formatPercent, formatSection, formatSpeed, shortUrl } from "../lib/format";
import { presetLabel } from "../lib/presets";
import { type AppError, type DownloadItem, isActive } from "../lib/types";
import { AiBadge, IconButton, SectionBadge, Thumb } from "./ui";

const STEP_TEXT: Record<string, string> = {
  Merger: "Video und Ton werden zusammengefügt …",
  ExtractAudio: "Audio wird umgewandelt …",
  Metadata: "Titelinfos werden eingebettet …",
  EmbedThumbnail: "Cover wird eingebettet …",
  ThumbnailsConvertor: "Cover wird vorbereitet …",
  VideoRemuxer: "Video wird umgepackt …",
  FFmpegFixupM4a: "Datei wird repariert …",
  MoveFiles: "Wird gespeichert …",
};

function ProgressBar({ value }: { value: number | null }) {
  const indeterminate = value == null;
  return (
    <div
      role="progressbar"
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={indeterminate ? undefined : Math.round(value * 100)}
      className="relative h-1.5 overflow-hidden rounded-full bg-surface-2"
    >
      {indeterminate ? (
        <div className="absolute inset-y-0 w-1/3 animate-[indeterminate_1.2s_ease-in-out_infinite] rounded-full bg-accent/70" />
      ) : (
        <div
          className="h-full rounded-full bg-accent transition-[width] duration-300 ease-out"
          style={{ width: `${Math.max(2, value * 100)}%` }}
        />
      )}
    </div>
  );
}

function StatusLine({ item }: { item: DownloadItem }) {
  switch (item.status) {
    case "queued":
      return <span>Wartet …</span>;
    case "preparing":
      return <span>{item.step === "Update" ? "Download-Engine wird aktualisiert, gleich geht es weiter …" : "Wird vorbereitet …"}</span>;
    case "downloading": {
      const parts = [
        formatPercent(item.progress),
        item.totalBytes ? `${formatBytes(item.downloadedBytes)} von ${formatBytes(item.totalBytes)}` : null,
        formatSpeed(item.speed),
        item.eta ? `noch ${formatDuration(item.eta)}` : null,
      ].filter(Boolean);
      return <span className="tabular-nums">{parts.join(" · ")}</span>;
    }
    case "processing":
      return <span>{(item.step && STEP_TEXT[item.step]) || "Wird verarbeitet …"}</span>;
    case "done":
      return (
        <span className="flex min-w-0 items-center gap-1.5">
          <CheckCircle2 className="size-3.5 shrink-0 text-emerald-500" aria-hidden="true" />
          <span className="shrink-0">Fertig{item.fileSize ? ` · ${formatBytes(item.fileSize)}` : ""}</span>
          <span className="truncate text-faint" title={item.filePath ?? undefined}>
            · {fileName(item.filePath)}
          </span>
        </span>
      );
    case "failed": {
      const text = item.error ? describeError(item.error) : null;
      return (
        <span className="flex min-w-0 items-center gap-1.5 text-danger" title={item.error?.detail ?? text?.hint}>
          <XCircle className="size-3.5 shrink-0" aria-hidden="true" />
          <span className="truncate">{text?.title ?? "Fehlgeschlagen"}</span>
        </span>
      );
    }
    case "canceled":
      return <span>Abgebrochen</span>;
  }
}

/** Open / show-in-folder buttons for a finished download, with an inline error. */
export function useFileActions(id: string) {
  const [error, setError] = useState<string | null>(null);
  const run = async (fn: (id: string) => Promise<void>) => {
    try {
      setError(null);
      await fn(id);
    } catch (e) {
      setError(describeError(e as AppError).title);
    }
  };
  return { error, open: () => void run(api.openDownload), reveal: () => void run(api.revealDownload) };
}

function DownloadRow({ item }: { item: DownloadItem }) {
  const { retry, cancel, dismiss } = useDownloads();
  const files = useFileActions(item.id);
  const active = isActive(item.status);
  const done = item.status === "done" && !item.fileMissing;

  return (
    <li className="animate-rise flex items-center gap-3.5 rounded-xl border border-border bg-surface p-2.5 pr-3">
      <Thumb src={item.thumbnail} platform={item.platform} />

      <div className="min-w-0 flex-1">
        <div className="flex min-w-0 items-center gap-2">
          <p className="truncate text-sm font-medium" title={item.title}>
            {item.title === item.url ? shortUrl(item.url) : item.title}
          </p>
          <span className="shrink-0 rounded-md bg-surface-2 px-1.5 py-px text-[11px] font-semibold text-muted">
            {presetLabel(item.preset)}
          </span>
          {item.section && <SectionBadge label={formatSection(item.section) ?? ""} />}
          {item.source === "ai" && <AiBadge client={item.client} />}
        </div>
        {active && item.status !== "queued" && (
          <div className="mt-2">
            <ProgressBar value={item.status === "downloading" ? item.progress : null} />
          </div>
        )}
        <div className="mt-1.5 flex min-w-0 text-xs text-muted">
          {files.error ? <span className="text-danger">{files.error}</span> : <StatusLine item={item} />}
        </div>
      </div>

      <div className="flex shrink-0 items-center gap-1">
        {active && (
          <IconButton label="Abbrechen" onClick={() => void cancel(item.id)}>
            <X className="size-4" aria-hidden="true" />
          </IconButton>
        )}
        {done && (
          <>
            <IconButton label="Öffnen" tone="primary" onClick={files.open}>
              <Play className="size-3.5" aria-hidden="true" />
              Öffnen
            </IconButton>
            <IconButton label="Im Ordner zeigen" onClick={files.reveal}>
              <FolderOpen className="size-4" aria-hidden="true" />
            </IconButton>
          </>
        )}
        {(item.status === "failed" || item.status === "canceled") && (
          <IconButton label="Erneut versuchen" onClick={() => void retry(item.id)}>
            <RotateCw className="size-4" aria-hidden="true" />
          </IconButton>
        )}
        {!active && (
          <IconButton label="Aus der Liste entfernen" onClick={() => void dismiss(item.id)}>
            <X className="size-4" aria-hidden="true" />
          </IconButton>
        )}
      </div>
    </li>
  );
}

/** Downloads of this session (finished ones also stay in the history). */
export function DownloadList() {
  const { items, sessionIds } = useDownloads();
  const visible = items.filter((i) => sessionIds.has(i.id)).sort((a, b) => b.createdAt - a.createdAt);
  if (visible.length === 0) return null;
  const running = visible.filter((i) => isActive(i.status)).length;

  return (
    <section className="mt-10" aria-label="Downloads">
      <div className="mb-3 flex items-baseline gap-2">
        <h2 className="font-display text-base font-semibold">Downloads</h2>
        {running > 0 && <span className="text-xs text-muted">{running} aktiv</span>}
      </div>
      <ul className="flex flex-col gap-2">
        {visible.map((item) => (
          <DownloadRow key={item.id} item={item} />
        ))}
      </ul>
    </section>
  );
}
