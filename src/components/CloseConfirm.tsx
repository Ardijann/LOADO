import { AlertTriangle } from "lucide-react";
import { useEffect, useState } from "react";
import { api } from "../lib/api";
import { Button } from "./ui";

/** Asks before quitting while downloads are running (triggered by the window's close button). */
export function CloseConfirm() {
  const [count, setCount] = useState<number | null>(null);

  useEffect(() => {
    const unlisten = api.onConfirmClose(setCount);
    return () => {
      void unlisten.then((fn) => fn());
    };
  }, []);

  useEffect(() => {
    if (count == null) return;
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && setCount(null);
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [count]);

  if (count == null) return null;

  return (
    <div className="fixed inset-0 z-50 grid place-items-center bg-black/40 p-6 backdrop-blur-[2px]" role="presentation">
      <div
        role="alertdialog"
        aria-modal="true"
        aria-labelledby="close-title"
        className="animate-rise w-full max-w-sm rounded-2xl border border-border bg-surface p-6 shadow-card"
      >
        <div className="grid size-10 place-items-center rounded-full bg-danger-soft text-danger">
          <AlertTriangle className="size-5" aria-hidden="true" />
        </div>
        <h2 id="close-title" className="mt-4 font-display text-lg font-semibold">
          {count === 1 ? "Ein Download läuft noch" : `${count} Downloads laufen noch`}
        </h2>
        <p className="mt-1.5 text-sm text-muted">
          Wenn du LOADO jetzt beendest, {count === 1 ? "geht er" : "gehen sie"} beim nächsten Start von selbst weiter.
        </p>
        <div className="mt-6 flex justify-end gap-2">
          <Button variant="primary" onClick={() => setCount(null)}>
            Weiter herunterladen
          </Button>
          <Button variant="danger" onClick={() => void api.quitApp()}>
            Beenden
          </Button>
        </div>
      </div>
    </div>
  );
}
