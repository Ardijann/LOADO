import { AlertCircle, ChevronDown, RotateCw } from "lucide-react";
import { useState } from "react";
import { describeError } from "../lib/errors";
import type { AppError } from "../lib/types";

export function ErrorCard({ error, onRetry }: { error: AppError; onRetry: () => void }) {
  const [open, setOpen] = useState(false);
  const text = describeError(error);

  return (
    <div role="alert" className="animate-rise flex gap-4 rounded-2xl border border-border bg-surface p-5 shadow-card">
      <div className="grid size-10 shrink-0 place-items-center rounded-full bg-danger-soft text-danger">
        <AlertCircle className="size-5" aria-hidden="true" />
      </div>
      <div className="min-w-0 flex-1">
        <h3 className="font-semibold">{text.title}</h3>
        <p className="mt-1 text-sm text-muted">{text.hint}</p>

        {(text.retry || error.detail) && (
          <div className="mt-4 flex items-center gap-2">
            {text.retry && (
              <button
                onClick={onRetry}
                className="flex h-9 items-center gap-2 rounded-xl border border-border bg-surface px-3.5 text-sm font-medium transition-colors hover:bg-surface-2"
              >
                <RotateCw className="size-4" aria-hidden="true" />
                Erneut versuchen
              </button>
            )}
            {error.detail && (
              <button
                onClick={() => setOpen((o) => !o)}
                aria-expanded={open}
                className="flex h-9 items-center gap-1 rounded-xl px-2.5 text-sm text-muted transition-colors hover:text-text"
              >
                Details
                <ChevronDown className={`size-4 transition-transform ${open ? "rotate-180" : ""}`} aria-hidden="true" />
              </button>
            )}
          </div>
        )}

        {open && error.detail && (
          <pre className="selectable mt-3 max-h-40 overflow-auto rounded-lg bg-surface-2 p-3 font-mono text-xs whitespace-pre-wrap text-muted">
            {error.detail}
          </pre>
        )}
      </div>
    </div>
  );
}
