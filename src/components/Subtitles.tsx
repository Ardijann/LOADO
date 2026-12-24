import { Check, ChevronDown, Copy, FileText } from "lucide-react";
import { memo, useEffect, useMemo, useRef, useState } from "react";
import { api } from "../lib/api";
import { describeError } from "../lib/errors";
import { formatClock } from "../lib/format";
import type { AppError, Captions } from "../lib/types";
import { IconButton } from "./ui";

const languages = new Intl.DisplayNames("de", { type: "language" });

function describe({ language, automatic }: Captions): string {
  let name = language;
  try {
    name = languages.of(language.replaceAll("_", "-")) ?? language;
  } catch {
    // Not every site uses proper language codes.
  }
  return automatic ? `${name}, automatisch erkannt` : name;
}

/** What is said in the video. Fetched when somebody wants to see it. */
export function Subtitles({ url, time, onJump }: { url: string; time: number; onJump: (seconds: number) => void }) {
  const [open, setOpen] = useState(false);
  const [answer, setAnswer] = useState<{ captions?: Captions | null; error?: AppError }>();
  const [copied, setCopied] = useState(false);
  const captions = answer?.captions;

  const toggle = () => {
    setOpen(!open);
    if (open || (answer && !answer.error)) return;
    setAnswer(undefined);
    api.captions(url).then(
      (captions) => setAnswer({ captions }),
      (error: AppError) => setAnswer({ error }),
    );
  };

  useEffect(() => {
    if (!copied) return;
    const timer = setTimeout(() => setCopied(false), 1500);
    return () => clearTimeout(timer);
  }, [copied]);

  const now = useMemo(() => captions?.lines.findLastIndex((line) => line.at <= time + 0.05) ?? -1, [captions, time]);

  return (
    <div className="border-t border-border">
      <div className="flex h-12 items-center gap-2 pr-3 pl-4">
        <button type="button" aria-expanded={open} onClick={toggle} className="flex h-full flex-1 items-center gap-2 text-left text-sm font-medium">
          <FileText aria-hidden="true" className="size-4 text-muted" />
          Transkript
          {open && captions && <span className="font-normal text-muted">{describe(captions)}</span>}
          <ChevronDown aria-hidden="true" className={`size-4 text-faint transition-transform ${open ? "rotate-180" : ""}`} />
        </button>
        {open && captions && (
          <IconButton
            label="Text kopieren"
            onClick={() => void navigator.clipboard.writeText(captions.lines.map((l) => l.text).join("\n")).then(() => setCopied(true))}
          >
            {copied ? <Check className="size-4" /> : <Copy className="size-4" />}
            {copied ? "Kopiert" : "Kopieren"}
          </IconButton>
        )}
      </div>
      {open && !answer && <p className="px-4 pb-4 text-sm text-muted">Wird geladen …</p>}
      {open && answer?.error && <p className="px-4 pb-4 text-sm text-danger">{describeError(answer.error).title}</p>}
      {open && captions === null && <p className="px-4 pb-4 text-sm text-muted">Dieses Video hat keine Untertitel.</p>}
      {open && captions && <Lines captions={captions} now={now} onJump={onJump} />}
    </div>
  );
}

const Lines = memo(function Lines({ captions, now, onJump }: { captions: Captions; now: number; onJump: (seconds: number) => void }) {
  const list = useRef<HTMLOListElement>(null);
  // Follows the video, but only inside the list: the page must not move.
  useEffect(() => {
    const line = list.current?.children[now] as HTMLElement | undefined;
    if (!line || list.current!.matches(":hover")) return;
    list.current!.scrollTo({ top: line.offsetTop - list.current!.clientHeight / 2, behavior: "smooth" });
  }, [now]);

  return (
    <ol ref={list} aria-label="Transkript" className="relative max-h-72 overflow-y-auto px-2 pb-3 text-sm">
      {captions.lines.map((line, i) => (
        <li key={i}>
          <button
            type="button"
            aria-current={i === now || undefined}
            onClick={() => onJump(line.at)}
            className={`flex w-full gap-4 rounded-lg px-2 py-1 text-left hover:bg-surface-2 ${i === now ? "font-medium text-accent" : ""}`}
          >
            <span className="w-14 shrink-0 text-right text-faint tabular-nums">{formatClock(line.at)}</span>
            <span className="selectable">{line.text}</span>
          </button>
        </li>
      ))}
    </ol>
  );
});
