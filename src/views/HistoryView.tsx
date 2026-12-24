import { Check, FolderOpen, History, Play, RotateCw, Search, Trash2, X } from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import { useFileActions } from "../components/DownloadList";
import { PLATFORM_NAMES, PlatformIcon } from "../components/PlatformIcon";
import { AiBadge, Button, IconButton, SectionBadge, Thumb } from "../components/ui";
import { useDownloads } from "../hooks/useDownloads";
import { formatBytes, formatSection, formatWhen } from "../lib/format";
import { presetLabel } from "../lib/presets";
import type { DownloadItem } from "../lib/types";

function HistoryRow({ item }: { item: DownloadItem }) {
  const { start, remove } = useDownloads();
  const files = useFileActions(item.id);
  const [queued, setQueued] = useState(false);

  useEffect(() => {
    if (!queued) return;
    const t = setTimeout(() => setQueued(false), 1600);
    return () => clearTimeout(t);
  }, [queued]);

  const again = async () => {
    const created = await start({
      url: item.url,
      preset: item.preset,
      title: item.title,
      uploader: item.uploader,
      thumbnail: item.thumbnail,
      section: item.section,
      playlistItem: item.playlistItem,
    });
    if (created) setQueued(true);
  };

  const meta = [item.uploader, presetLabel(item.preset), formatBytes(item.fileSize), formatWhen(item.finishedAt ?? item.createdAt)]
    .filter(Boolean)
    .join(" · ");

  return (
    <li className="flex items-center gap-3.5 rounded-xl px-2.5 py-2 transition-colors hover:bg-surface">
      <div className={item.fileMissing ? "opacity-50" : ""}>
        <Thumb src={item.thumbnail} platform={item.platform} className="w-20" />
      </div>
      <div className="min-w-0 flex-1">
        <div className="flex min-w-0 items-center gap-2">
          <p className={`truncate text-sm font-medium ${item.fileMissing ? "text-muted" : ""}`} title={item.title}>
            {item.title}
          </p>
          {item.section && <SectionBadge label={formatSection(item.section) ?? ""} />}
          {item.source === "ai" && <AiBadge client={item.client} />}
        </div>
        <p className="mt-0.5 flex min-w-0 items-center gap-1.5 text-xs text-muted">
          <PlatformIcon platform={item.platform} className="size-3 shrink-0" />
          {files.error ? (
            <span className="text-danger">{files.error}</span>
          ) : item.fileMissing ? (
            <span>Datei nicht mehr vorhanden · {formatWhen(item.finishedAt ?? item.createdAt)}</span>
          ) : (
            <span className="truncate">{meta}</span>
          )}
        </p>
      </div>
      <div className="flex shrink-0 items-center gap-1">
        {!item.fileMissing && (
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
        <IconButton label="Erneut herunterladen" onClick={() => void again()}>
          {queued ? <Check className="size-4 text-accent" aria-hidden="true" /> : <RotateCw className="size-4" aria-hidden="true" />}
        </IconButton>
        <IconButton label="Aus dem Verlauf entfernen (die Datei bleibt erhalten)" onClick={() => void remove(item.id)}>
          <X className="size-4" aria-hidden="true" />
        </IconButton>
      </div>
    </li>
  );
}

export function HistoryView() {
  const { items, clearHistory } = useDownloads();
  const [query, setQuery] = useState("");
  const [confirmClear, setConfirmClear] = useState(false);

  const done = useMemo(
    () =>
      items
        .filter((i) => i.status === "done")
        .sort((a, b) => (b.finishedAt ?? b.createdAt) - (a.finishedAt ?? a.createdAt)),
    [items],
  );
  const q = query.trim().toLowerCase();
  const shown = q ? done.filter((i) => `${i.title} ${i.uploader ?? ""} ${PLATFORM_NAMES[i.platform]}`.toLowerCase().includes(q)) : done;

  return (
    <div className="mx-auto w-full max-w-[860px] px-10 pt-14 pb-12">
      <div className="flex items-end gap-4">
        <div className="flex-1">
          <h1 className="font-display text-[28px] leading-tight font-semibold tracking-tight">Verlauf</h1>
          <p className="mt-1.5 text-[15px] text-muted">
            {done.length === 0 ? "Noch nichts heruntergeladen." : `${done.length} ${done.length === 1 ? "Download" : "Downloads"}`}
          </p>
        </div>
        {done.length > 0 &&
          (confirmClear ? (
            <div className="flex items-center gap-2">
              <span className="text-sm text-muted">Verlauf leeren? Dateien bleiben erhalten.</span>
              <Button variant="danger" onClick={() => void clearHistory().then(() => setConfirmClear(false))}>
                Leeren
              </Button>
              <Button onClick={() => setConfirmClear(false)}>Abbrechen</Button>
            </div>
          ) : (
            <Button onClick={() => setConfirmClear(true)}>
              <Trash2 className="size-4" aria-hidden="true" />
              Verlauf leeren
            </Button>
          ))}
      </div>

      {done.length > 0 ? (
        <>
          <label className="mt-7 flex h-11 items-center gap-2.5 rounded-xl border border-border bg-surface px-3.5 transition-[border-color,box-shadow] focus-within:border-accent focus-within:ring-4 focus-within:ring-accent-soft">
            <Search className="size-4 text-faint" aria-hidden="true" />
            <input
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder="Nach Titel oder Kanal suchen"
              aria-label="Verlauf durchsuchen"
              className="h-full flex-1 bg-transparent text-sm outline-none placeholder:text-faint focus-visible:outline-none"
            />
          </label>
          <ul className="mt-4 flex flex-col gap-0.5" aria-label="Verlauf">
            {shown.map((item) => (
              <HistoryRow key={item.id} item={item} />
            ))}
          </ul>
          {shown.length === 0 && <p className="mt-10 text-center text-sm text-muted">Keine Treffer für „{query}“.</p>}
        </>
      ) : (
        <div className="mt-8 flex flex-col items-center rounded-2xl border border-dashed border-border px-6 py-14 text-center">
          <div className="grid size-12 place-items-center rounded-2xl bg-surface text-muted shadow-card">
            <History className="size-5" aria-hidden="true" />
          </div>
          <p className="mt-4 text-sm font-medium">Fertige Downloads erscheinen hier.</p>
          <p className="mt-1 max-w-sm text-sm text-muted">Von hier aus kannst du sie öffnen oder erneut herunterladen.</p>
        </div>
      )}
    </div>
  );
}
