import { ClipboardPaste, X } from "lucide-react";
import { shortUrl } from "../lib/format";
import type { MediaLink } from "../lib/types";
import { PlatformIcon } from "./PlatformIcon";

export function ClipboardHint({
  link,
  onUse,
  onDismiss,
}: {
  link: MediaLink;
  onUse: () => void;
  onDismiss: () => void;
}) {
  return (
    <div className="animate-rise mt-3 flex items-center gap-3 rounded-xl border border-dashed border-border bg-surface/60 py-2 pr-2 pl-3 text-sm">
      <ClipboardPaste className="size-4 shrink-0 text-accent" aria-hidden="true" />
      <span className="shrink-0 text-muted">In der Zwischenablage:</span>
      <span className="flex min-w-0 items-center gap-1.5 font-medium">
        <PlatformIcon platform={link.platform} className="size-3.5 shrink-0" />
        <span className="truncate">{shortUrl(link.url, 60)}</span>
      </span>
      <span className="flex-1" />
      <button
        onClick={onUse}
        className="h-8 shrink-0 rounded-lg bg-accent-soft px-3 text-sm font-semibold text-accent transition-colors hover:bg-accent hover:text-accent-fg"
      >
        Übernehmen
      </button>
      <button
        onClick={onDismiss}
        aria-label="Hinweis ausblenden"
        className="grid size-8 shrink-0 place-items-center rounded-lg text-faint transition-colors hover:bg-surface-2 hover:text-text"
      >
        <X className="size-4" />
      </button>
    </div>
  );
}
