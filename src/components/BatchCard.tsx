import { Check, CheckCheck, Download, ExternalLink, Loader2 } from "lucide-react";
import { type ReactNode, useMemo, useState } from "react";
import { useDownloads } from "../hooks/useDownloads";
import { formatDuration } from "../lib/format";
import { BATCH_OPTIONS, pick } from "../lib/presets";
import type { DownloadRequest, Platform } from "../lib/types";
import { Button, IconButton, Thumb } from "./ui";

export interface BatchRow {
  /** Everything but the format. */
  request: Omit<DownloadRequest, "preset">;
  platform: Platform;
  title: string;
  /** Shown before the title, e.g. the position in the playlist. */
  number?: number;
  duration?: number | null;
}

/** Longer lists start with nothing selected, so a click doesn't load a whole channel. */
const PRESELECT_MAX = 50;

/**
 * Several videos at once — a playlist or a bunch of pasted links: choose
 * which ones, choose one format, download.
 */
export function BatchCard({
  header,
  rows,
  playlist,
  onOpen,
}: {
  header: ReactNode;
  rows: BatchRow[];
  /** Name of the folder the files go into. */
  playlist?: string;
  /** Shows a single video with its player. */
  onOpen: (url: string) => void;
}) {
  const { items, startMany } = useDownloads();
  const [selected, setSelected] = useState<ReadonlySet<number>>(() => new Set(rows.length <= PRESELECT_MAX ? rows.keys() : []));
  const [format, setFormat] = useState("best");
  const [state, setState] = useState<"idle" | "starting" | "added">("idle");
  const option = pick(BATCH_OPTIONS, format);
  const all = selected.size === rows.length;

  const saved = useMemo(() => {
    const done = items.filter((i) => i.status === "done" && !i.fileMissing && !i.section);
    return new Set(done.map((i) => `${i.url} ${i.playlistItem ?? ""}`));
  }, [items]);

  const toggle = (i: number) => {
    setState("idle");
    setSelected((prev) => {
      const next = new Set(prev);
      if (!next.delete(i)) next.add(i);
      return next;
    });
  };

  const go = async () => {
    setState("starting");
    try {
      const requests = rows.filter((_, i) => selected.has(i)).map((r) => ({ ...r.request, preset: option.preset }));
      await startMany(requests, playlist);
      setState("added");
    } catch {
      setState("idle");
    }
  };

  const n = selected.size;
  return (
    <article className="animate-rise rounded-2xl border border-border bg-surface p-2 shadow-card" aria-label="Mehrere Videos">
      <div className="flex items-end gap-4 px-2.5 pt-2.5 pb-3">
        <div className="min-w-0 flex-1">{header}</div>
        <Button
          onClick={() => {
            setState("idle");
            setSelected(new Set(all ? [] : rows.keys()));
          }}
        >
          <CheckCheck className="size-4" aria-hidden="true" />
          {all ? "Keine" : "Alle"} auswählen
        </Button>
      </div>

      <ul className="max-h-[46vh] overflow-y-auto rounded-xl border border-border" aria-label="Videos">
        {rows.map((row, i) => {
          const on = selected.has(i);
          return (
            <li key={`${row.request.url} ${row.request.playlistItem ?? ""} ${i}`} className="flex items-center gap-1 border-b border-border pr-2 last:border-b-0">
              <label className="flex min-w-0 flex-1 cursor-pointer items-center gap-3 px-3 py-2 transition-colors hover:bg-surface-2/60">
                <input type="checkbox" checked={on} onChange={() => toggle(i)} className="size-4 shrink-0 accent-[var(--accent)]" />
                {row.number != null && <span className="w-7 shrink-0 text-right text-xs text-faint tabular-nums">{row.number}</span>}
                <Thumb src={row.request.thumbnail ?? null} platform={row.platform} className="w-16" />
                <span className="min-w-0 flex-1 truncate text-sm font-medium" title={row.title}>
                  {row.title}
                </span>
                {saved.has(`${row.request.url} ${row.request.playlistItem ?? ""}`) && (
                  <span className="inline-flex shrink-0 items-center gap-1 text-xs text-muted">
                    <Check className="size-3.5 text-emerald-500" aria-hidden="true" />
                    Schon geladen
                  </span>
                )}
                {row.duration != null && <span className="shrink-0 text-xs text-muted tabular-nums">{formatDuration(row.duration)}</span>}
              </label>
              {row.request.playlistItem == null && (
                <IconButton label="Einzeln öffnen" onClick={() => onOpen(row.request.url)}>
                  <ExternalLink className="size-4" aria-hidden="true" />
                </IconButton>
              )}
            </li>
          );
        })}
      </ul>

      <div className="flex flex-wrap items-center gap-3 px-2.5 pt-3.5 pb-2">
        <div role="radiogroup" aria-label="Qualität" className="flex flex-1 flex-wrap gap-1.5">
          {BATCH_OPTIONS.map((o) => (
            <button
              key={o.key}
              type="button"
              role="radio"
              aria-checked={o.key === option.key}
              title={o.hint}
              onClick={() => setFormat(o.key)}
              className={`h-9 rounded-lg border px-3 text-sm transition-colors ${
                o.key === option.key ? "border-accent bg-accent-soft font-semibold text-accent" : "border-border bg-surface hover:border-faint"
              }`}
            >
              {o.label}
            </button>
          ))}
        </div>
        <button
          type="button"
          disabled={n === 0 || state !== "idle"}
          onClick={() => void go()}
          className="flex h-10 min-w-[190px] shrink-0 items-center justify-center gap-2 rounded-xl bg-accent px-5 text-sm font-semibold text-accent-fg transition-colors hover:bg-accent-hover disabled:opacity-50"
        >
          {state === "starting" ? (
            <Loader2 className="size-4 animate-spin" aria-hidden="true" />
          ) : state === "added" ? (
            <Check className="size-4" aria-hidden="true" />
          ) : (
            <Download className="size-4" aria-hidden="true" />
          )}
          {state === "added" ? "Hinzugefügt" : `${n} ${n === 1 ? "Video" : "Videos"} herunterladen`}
        </button>
      </div>
    </article>
  );
}
