import { CheckCircle2, FolderOpen, ListVideo } from "lucide-react";
import { type ReactNode, useCallback, useEffect, useRef, useState } from "react";
import { BatchCard, type BatchRow } from "../components/BatchCard";
import { ClipboardHint } from "../components/ClipboardHint";
import { DownloadList } from "../components/DownloadList";
import { ErrorCard } from "../components/ErrorCard";
import { PLATFORM_NAMES, PlatformBadge, PlatformIcon } from "../components/PlatformIcon";
import { SearchField } from "../components/SearchField";
import { VideoCard, VideoCardWaiting } from "../components/VideoCard";
import { useClipboardLink } from "../hooks/useClipboardLink";
import { useDownloads } from "../hooks/useDownloads";
import { api } from "../lib/api";
import { shortUrl } from "../lib/format";
import { whatIs } from "../lib/input";
import type { Analysis, AppError, MediaInfo, MediaLink, Platform, PlaylistInfo, Preset } from "../lib/types";

type State =
  | { kind: "idle" }
  | { kind: "loading"; input: string }
  | { kind: "ready"; result: Analysis }
  | { kind: "links"; links: MediaLink[] }
  | { kind: "error"; input: string; error: AppError };

function isTextField(el: EventTarget | null): boolean {
  return el instanceof HTMLInputElement || el instanceof HTMLTextAreaElement || (el instanceof HTMLElement && el.isContentEditable);
}

export function DownloadView({
  visible,
  downloadDir,
  clipboardDetection,
}: {
  visible: boolean;
  downloadDir: string | null;
  clipboardDetection: boolean;
}) {
  const [input, setInput] = useState("");
  const downloads = useDownloads();
  const [state, setState] = useState<State>({ kind: "idle" });
  const [covered, setCovered] = useState(false);
  const request = useRef(0);
  const { link: clipLink, markSeen, dismiss } = useClipboardLink(clipboardDetection);

  const analyze = useCallback(
    async (raw: string) => {
      const text = raw.trim();
      if (!text) return;
      // Whatever the user picked, the pending suggestion is no longer relevant.
      markSeen(text);
      dismiss();
      // Only the latest request may update the view.
      const id = ++request.current;
      setState({ kind: "loading", input: text });
      try {
        let url = text;
        if (whatIs(text) === "links") {
          const links = await api.findLinks(text);
          if (id !== request.current) return;
          if (links.length > 1) return setState({ kind: "links", links });
          url = links[0]?.url ?? text;
        }
        const result = await api.analyzeUrl(url);
        if (id === request.current) setState({ kind: "ready", result });
      } catch (e) {
        if (id === request.current) setState({ kind: "error", input: text, error: e as AppError });
      }
    },
    [markSeen, dismiss],
  );

  // Ctrl+V anywhere on the page (not just in the field) takes the link.
  useEffect(() => {
    if (!visible) return;
    const onPaste = (e: ClipboardEvent) => {
      if (isTextField(e.target)) return;
      const text = e.clipboardData?.getData("text")?.trim();
      if (!text) return;
      e.preventDefault();
      setInput(text.replace(/\s+/g, " "));
      // Words wait for Enter, so they can be changed first.
      if (whatIs(text).startsWith("link")) void analyze(text);
    };
    document.addEventListener("paste", onPaste);
    return () => document.removeEventListener("paste", onPaste);
  }, [visible, analyze]);

  const download = useCallback(
    (info: MediaInfo, preset: Preset, saveAs: boolean) =>
      downloads.start(
        { url: info.url, preset, title: info.title, uploader: info.uploader, thumbnail: info.thumbnail },
        saveAs,
      ),
    [downloads],
  );

  const open = useCallback(
    (url: string) => {
      setInput(url);
      void analyze(url);
    },
    [analyze],
  );

  const hint = clipLink && clipLink.url !== input.trim() ? clipLink : null;

  return (
    <div className="mx-auto w-full max-w-[920px] px-10 pt-14 pb-12">
      <h1 className="font-display text-[28px] leading-tight font-semibold tracking-tight">
        Was möchtest du herunterladen?
      </h1>
      <p className="mt-1.5 mb-7 text-[15px] text-muted">
        Füge einen oder mehrere Links ein – oder suche nach einem Video.
      </p>

      <SearchField text={input} onText={setInput} onOpen={analyze} busy={state.kind === "loading"} onCovering={setCovered} />

      {hint && (
        <ClipboardHint
          link={hint}
          onUse={() => open(hint.url)}
          onDismiss={dismiss}
        />
      )}

      {/* Dimmed while the result list lies on top of it. */}
      <div className={`transition-opacity duration-300 ${covered ? "pointer-events-none opacity-30" : ""}`}>
        <section className="mt-8" aria-live="polite">
          {state.kind === "idle" && <EmptyState />}
          {state.kind === "loading" && <VideoCardWaiting />}
          {state.kind === "ready" && <Hints result={state.result} onOpen={open} />}
          {state.kind === "ready" && state.result.kind === "video" && (
            <VideoCard
              key={state.result.url}
              info={state.result}
              visible={visible}
              downloadDir={downloadDir}
              onDownload={(preset, saveAs) => download(state.result as MediaInfo, preset, saveAs)}
            />
          )}
          {state.kind === "ready" && state.result.kind === "playlist" && (
            <BatchCard
              key={state.result.url}
              header={<PlaylistHeader list={state.result} />}
              rows={playlistRows(state.result)}
              playlist={state.result.title}
              onOpen={open}
            />
          )}
          {state.kind === "links" && (
            <BatchCard
              key={state.links.map((l) => l.url).join(" ")}
              header={<h2 className="text-lg font-bold tracking-tight">{state.links.length} Links</h2>}
              rows={state.links.map((l) => ({
                request: { url: l.url },
                platform: l.platform,
                title: shortUrl(l.url, 90),
              }))}
              onOpen={open}
            />
          )}
          {state.kind === "error" && <ErrorCard error={state.error} onRetry={() => analyze(state.input)} />}
        </section>

        <DownloadList />
      </div>
    </div>
  );
}

function playlistRows(list: PlaylistInfo): BatchRow[] {
  return list.entries.map((e) => ({
    request: { url: e.url, title: e.title, uploader: e.uploader, thumbnail: e.thumbnail, playlistItem: e.item },
    platform: list.platform,
    title: e.title,
    number: e.index,
    duration: e.duration,
  }));
}

/** The core lists at most this many (ytdlp.rs); longer channels don't say how many they have. */
const MAX_ENTRIES = 500;

function PlaylistHeader({ list }: { list: PlaylistInfo }) {
  const shown = list.entries.length;
  return (
    <>
      <div className="flex min-w-0 items-center gap-2 text-[13px] text-muted">
        <PlatformBadge platform={list.platform} url={list.url} />
        {list.uploader && <span className="truncate">{list.uploader}</span>}
      </div>
      <h2 className="selectable mt-2 line-clamp-2 text-lg leading-snug font-bold tracking-tight" title={list.title}>
        {list.title}
      </h2>
      <p className="mt-1 text-[13px] text-muted">
        {shown < list.count
          ? `Die ersten ${shown} von ${list.count.toLocaleString("de-DE")} Videos`
          : `${shown >= MAX_ENTRIES ? "Die ersten " : ""}${shown} Videos`}
      </p>
    </>
  );
}

/** Things worth knowing about an opened video. */
function Hints({ result, onOpen }: { result: Analysis; onOpen: (url: string) => void }) {
  if (result.kind !== "video") return null;
  const { playlistUrl, downloadedId } = result;
  return (
    <>
      {downloadedId && (
        <Hint icon={<CheckCircle2 className="size-4 shrink-0 text-emerald-500" aria-hidden="true" />} text="Dieses Video hast du schon heruntergeladen.">
          <button type="button" onClick={() => void api.revealDownload(downloadedId).catch(() => {})} className={HINT_BUTTON}>
            <FolderOpen className="size-4" aria-hidden="true" />
            Im Ordner zeigen
          </button>
        </Hint>
      )}
      {playlistUrl && (
        <Hint icon={<ListVideo className="size-4 shrink-0 text-accent" aria-hidden="true" />} text="Dieses Video gehört zu einer Playlist.">
          <button type="button" onClick={() => onOpen(playlistUrl)} className={HINT_BUTTON}>
            Ganze Playlist anzeigen
          </button>
        </Hint>
      )}
    </>
  );
}

const HINT_BUTTON =
  "flex h-8 shrink-0 items-center gap-1.5 rounded-lg bg-surface-2 px-3 text-[13px] font-semibold transition-colors hover:bg-border";

function Hint({ icon, text, children }: { icon: ReactNode; text: string; children: ReactNode }) {
  return (
    <div className="animate-rise mb-3 flex items-center gap-3 rounded-xl border border-border bg-surface py-1.5 pr-1.5 pl-4 text-[13px]">
      {icon}
      <span className="min-w-0 flex-1 truncate">{text}</span>
      {children}
    </div>
  );
}

const SHOWN_PLATFORMS: Platform[] = ["youtube", "tiktok", "instagram", "x", "facebook", "vimeo", "twitch", "soundcloud"];

function EmptyState() {
  return (
    <div className="flex flex-col items-center rounded-2xl border border-dashed border-border px-6 py-12 text-center">
      <div className="flex flex-wrap items-center justify-center gap-2.5">
        {SHOWN_PLATFORMS.map((p) => (
          <span key={p} title={PLATFORM_NAMES[p]} className="grid size-10 place-items-center rounded-xl bg-surface shadow-card">
            <PlatformIcon platform={p} className="size-5" />
          </span>
        ))}
      </div>
      <p className="mt-4 text-sm font-medium">Noch kein Video offen.</p>
      <p className="mt-1 max-w-sm text-sm text-muted">
        Links mit Strg+V einfügen, auch mehrere auf einmal, eine Playlist oder einen Kanal. Viele weitere Seiten funktionieren
        ebenfalls.
      </p>
    </div>
  );
}
