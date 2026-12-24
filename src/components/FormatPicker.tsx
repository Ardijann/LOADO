import { Check, Download, Film, FolderInput, Loader2, Music } from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import { AUDIO_OPTIONS, type FormatChoice, type Mode, loadChoice, pick, saveChoice, videoOptions } from "../lib/presets";
import type { MediaInfo, Preset } from "../lib/types";
import { Segmented } from "./ui";

export function FormatPicker({
  info,
  downloadDir,
  onDownload,
}: {
  info: MediaInfo;
  downloadDir: string | null;
  /** Resolves to null if the user cancelled the "save as" dialog. */
  onDownload: (preset: Preset, saveAs: boolean) => Promise<unknown>;
}) {
  const [choice, setChoice] = useState<FormatChoice>(loadChoice);
  const [state, setState] = useState<"idle" | "starting" | "added">("idle");

  const video = useMemo(() => videoOptions(info), [info]);
  const hasVideo = info.hasVideo;
  const mode: Mode = hasVideo ? choice.mode : "audio";
  const options = mode === "video" ? video : AUDIO_OPTIONS;
  const selected = pick(options, mode === "video" ? choice.video : choice.audio);

  useEffect(() => saveChoice(choice), [choice]);
  useEffect(() => {
    if (state !== "added") return;
    const t = setTimeout(() => setState("idle"), 1600);
    return () => clearTimeout(t);
  }, [state]);

  const folder = downloadDir?.split(/[\\/]/).filter(Boolean).pop();

  const go = async (saveAs: boolean) => {
    setState("starting");
    try {
      const item = await onDownload(selected.preset, saveAs);
      setState(item ? "added" : "idle");
    } catch {
      setState("idle");
    }
  };

  return (
    <div className="border-t border-border bg-surface-2/40 px-4 pt-3.5 pb-4">
      <div className="flex items-start gap-3">
        <Segmented<Mode>
          label="Art des Downloads"
          value={mode}
          onChange={(m) => setChoice((c) => ({ ...c, mode: m }))}
          options={[
            { value: "video", label: "Video", icon: Film, disabled: !hasVideo },
            { value: "audio", label: "Audio", icon: Music },
          ]}
        />
        <div role="radiogroup" aria-label="Qualität" className="flex flex-wrap gap-1.5">
          {options.map((o) => {
            const active = o.key === selected.key;
            return (
              <button
                key={o.key}
                type="button"
                role="radio"
                aria-checked={active}
                onClick={() => setChoice((c) => (mode === "video" ? { ...c, video: o.key } : { ...c, audio: o.key }))}
                className={`flex h-9 items-center gap-1.5 rounded-lg border px-3 text-sm transition-colors ${
                  active
                    ? "border-accent bg-accent-soft font-semibold text-accent"
                    : "border-border bg-surface text-text hover:border-faint"
                }`}
              >
                {o.label}
                {o.badge && <span className={`text-xs ${active ? "text-accent" : "text-muted"}`}>{o.badge}</span>}
              </button>
            );
          })}
        </div>
      </div>

      <div className="mt-3.5 flex items-center gap-2">
        <p className="mr-2 min-w-0 flex-1 text-xs leading-relaxed text-muted">
          {selected.hint}
          {folder && (
            <>
              {" "}
              Speichert in <span className="font-medium text-text">{folder}</span>.
            </>
          )}
        </p>
        <button
          type="button"
          disabled={state === "starting"}
          onClick={() => void go(true)}
          title="Ordner und Dateinamen für diesen Download wählen"
          className="flex h-10 shrink-0 items-center gap-2 rounded-xl border border-border bg-surface px-3.5 text-sm font-medium transition-colors hover:bg-surface-2 disabled:opacity-60"
        >
          <FolderInput className="size-4" aria-hidden="true" />
          Speichern unter …
        </button>
        <button
          type="button"
          disabled={state === "starting"}
          onClick={() => void go(false)}
          className="flex h-10 min-w-[150px] shrink-0 items-center justify-center gap-2 rounded-xl bg-accent px-5 text-sm font-semibold text-accent-fg transition-colors hover:bg-accent-hover disabled:opacity-60"
        >
          {state === "starting" ? (
            <Loader2 className="size-4 animate-spin" aria-hidden="true" />
          ) : state === "added" ? (
            <Check className="size-4" aria-hidden="true" />
          ) : (
            <Download className="size-4" aria-hidden="true" />
          )}
          {state === "added" ? "Hinzugefügt" : "Herunterladen"}
        </button>
      </div>
    </div>
  );
}
