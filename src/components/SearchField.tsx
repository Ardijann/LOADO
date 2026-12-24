import { ArrowRight, Loader2, Search, X } from "lucide-react";
import { type KeyboardEvent, useEffect, useRef, useState } from "react";
import { api } from "../lib/api";
import { describeError } from "../lib/errors";
import { formatCount, formatDuration } from "../lib/format";
import { whatIs } from "../lib/input";
import type { AppError, Hit } from "../lib/types";
import { Button } from "./ui";

type Found = { words: string; hits?: Hit[]; error?: AppError };

/** Takes links and opens them, or words and looks for videos. */
export function SearchField({
  text,
  onText,
  onOpen,
  busy,
  onCovering,
}: {
  text: string;
  onText: (text: string) => void;
  onOpen: (text: string) => void;
  /** A link is being opened. */
  busy: boolean;
  /** The results lie over the page (or don't any more). */
  onCovering: (covering: boolean) => void;
}) {
  const [found, setFound] = useState<Found | null>(null);
  const box = useRef<HTMLDivElement>(null);
  const field = useRef<HTMLInputElement>(null);
  /** The words whose results are wanted; answers to older ones are dropped. */
  const wanted = useRef<string | null>(null);
  const typed = whatIs(text);
  const searching = found !== null && !found.hits && !found.error;

  const show = (next: Found | null) => {
    wanted.current = next?.words ?? null;
    setFound(next);
    onCovering(next !== null);
  };

  const go = (input: string) => {
    const kind = whatIs(input);
    if (kind === "nothing") return field.current?.focus();
    if (kind !== "words") {
      show(null);
      return onOpen(input);
    }
    const words = input.trim();
    show({ words });
    api.search(words).then(
      (hits) => wanted.current === words && setFound({ words, hits }),
      (error: AppError) => wanted.current === words && setFound({ words, error }),
    );
  };

  const covering = found !== null;
  useEffect(() => {
    if (!covering) return;
    const outside = (e: PointerEvent) => {
      if (box.current?.contains(e.target as Node)) return;
      wanted.current = null;
      setFound(null);
      onCovering(false);
    };
    window.addEventListener("pointerdown", outside);
    return () => window.removeEventListener("pointerdown", outside);
  }, [covering, onCovering]);

  /** Escape closes; the arrows walk through the field and the results. */
  const onKey = (e: KeyboardEvent) => {
    if (!found) return;
    if (e.key === "Escape") {
      show(null);
      field.current?.focus();
      return;
    }
    const step = { ArrowDown: 1, ArrowUp: -1 }[e.key];
    if (!step) return;
    e.preventDefault();
    const stops = [field.current, ...(box.current?.querySelectorAll<HTMLElement>("[data-hit]") ?? [])];
    const now = stops.indexOf(document.activeElement as HTMLElement);
    stops[Math.min(stops.length - 1, Math.max(0, now + step))]?.focus();
  };

  return (
    <div ref={box} onKeyDown={onKey} className="relative z-20">
      <form
        onSubmit={(e) => {
          e.preventDefault();
          // Straight from the field: Enter may come before React has the text.
          go(field.current?.value ?? "");
        }}
        className="flex h-[58px] items-center gap-3 rounded-2xl border border-border bg-surface pr-1.5 pl-[18px] shadow-card transition-colors focus-within:border-accent"
      >
        {busy || searching ? (
          <Loader2 role="status" aria-label="Lädt" className="size-5 shrink-0 animate-spin text-accent" />
        ) : (
          <Search aria-hidden="true" className="size-5 shrink-0 text-faint" />
        )}
        <input
          ref={field}
          value={text}
          autoFocus
          spellCheck={false}
          autoComplete="off"
          aria-label="Link oder Suchwörter"
          placeholder="Link oder Suchwörter"
          onChange={(e) => onText(e.target.value)}
          onPaste={(e) => {
            // A pasted link needs no Enter. Lines of a list stay apart.
            const pasted = e.clipboardData.getData("text").trim();
            const all = e.currentTarget.selectionEnd === text.length && !e.currentTarget.selectionStart;
            if (!all || !whatIs(pasted).startsWith("link")) return;
            e.preventDefault();
            const line = pasted.replace(/\s+/g, " ");
            onText(line);
            go(line);
          }}
          className="h-full min-w-0 flex-1 bg-transparent text-[15px] outline-none placeholder:text-faint"
        />
        {typed.startsWith("link") && (
          <span className="shrink-0 rounded-full bg-accent-soft px-2.5 py-1 text-xs font-semibold text-accent">
            {typed === "links" ? "Mehrere Links" : "Link erkannt"}
          </span>
        )}
        {text && (
          <button
            type="button"
            aria-label="Eingabe leeren"
            onClick={() => {
              onText("");
              show(null);
              field.current?.focus();
            }}
            className="shrink-0 rounded-md p-1.5 text-faint hover:bg-surface-2 hover:text-text"
          >
            <X className="size-4" />
          </button>
        )}
        <button type="submit" className="h-11 shrink-0 rounded-xl bg-accent px-6 text-sm font-semibold text-accent-fg hover:bg-accent-hover">
          {typed.startsWith("link") ? "Öffnen" : "Suchen"}
        </button>
      </form>

      {found && (
        <section
          aria-label="Suchergebnisse"
          className="animate-rise absolute inset-x-0 top-full mt-2 flex max-h-[62vh] flex-col overflow-hidden rounded-2xl border border-border bg-surface shadow-card"
        >
          <header className="flex items-center justify-between gap-4 border-b border-border py-2 pr-2 pl-5 text-[13px] text-muted">
            <span className="truncate" aria-live="polite">
              {searching ? `Suche nach „${found.words}“ …` : `${found.hits?.length ?? 0} Videos zu „${found.words}“`}
            </span>
            <button type="button" aria-label="Ergebnisse schließen" onClick={() => show(null)} className="rounded-md p-1.5 hover:bg-surface-2 hover:text-text">
              <X className="size-4" />
            </button>
          </header>
          {found.error && <Problem error={found.error} onRetry={() => go(found.words)} />}
          {searching && <Waiting />}
          {found.hits && (
            <ul className="overflow-y-auto p-2">
              {found.hits.map((hit) => (
                <li key={hit.url}>
                  <HitRow
                    hit={hit}
                    onPick={() => {
                      onText(hit.url);
                      go(hit.url);
                    }}
                  />
                </li>
              ))}
              {found.hits.length === 0 && <li className="p-6 text-center text-sm text-muted">Dazu gibt es keine Videos.</li>}
            </ul>
          )}
        </section>
      )}
    </div>
  );
}

function HitRow({ hit, onPick }: { hit: Hit; onPick: () => void }) {
  const views = formatCount(hit.viewCount);
  const facts = [hit.channel, views && `${views} Aufrufe`].filter(Boolean).join(" · ");
  const badge = hit.live ? "LIVE" : formatDuration(hit.duration);
  return (
    <button
      type="button"
      data-hit
      onClick={onPick}
      className="group flex w-full items-center gap-4 rounded-xl p-2 text-left hover:bg-surface-2 focus-visible:bg-surface-2"
    >
      <span className="relative aspect-video w-36 shrink-0 overflow-hidden rounded-lg bg-surface-2">
        {hit.thumbnail && <img src={hit.thumbnail} alt="" loading="lazy" className="size-full object-cover" />}
        {badge && (
          <span className={`absolute right-1 bottom-1 rounded px-1 text-[11px] font-semibold text-white ${hit.live ? "bg-red-600" : "bg-black/75"}`}>{badge}</span>
        )}
      </span>
      <span className="min-w-0 flex-1">
        <span className="line-clamp-2 text-sm font-semibold">{hit.title}</span>
        <span className="mt-1 block truncate text-[13px] text-muted">{facts}</span>
      </span>
      <ArrowRight aria-hidden="true" className="mr-2 size-4 shrink-0 text-faint opacity-0 group-hover:opacity-100 group-focus-visible:opacity-100" />
    </button>
  );
}

function Waiting() {
  return (
    <div aria-hidden="true" className="space-y-4 p-4">
      {[70, 55, 62].map((width) => (
        <div key={width} className="flex items-center gap-4">
          <div className="skeleton aspect-video w-36 rounded-lg" />
          <div className="skeleton h-4 rounded" style={{ width: `${width}%` }} />
        </div>
      ))}
    </div>
  );
}

function Problem({ error, onRetry }: { error: AppError; onRetry: () => void }) {
  const { title, hint } = describeError(error);
  return (
    <div role="alert" className="flex items-center justify-between gap-4 p-5 text-sm">
      <p>
        <strong className="font-semibold">{title}</strong> <span className="text-muted">{hint}</span>
      </p>
      <Button onClick={onRetry}>Nochmal</Button>
    </div>
  );
}
