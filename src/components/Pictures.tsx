import { FolderOpen, X } from "lucide-react";
import { useState } from "react";
import { usePreviewProgress } from "../hooks/usePreview";
import { api } from "../lib/api";
import { describeError } from "../lib/errors";
import { formatClock, formatPercent } from "../lib/format";
import type { AppError, PictureChoice, PictureKind, Preview, SavedPictures } from "../lib/types";
import { Button, Segmented } from "./ui";

/** A picture somebody wants to keep. */
export type Moment = { at: number; picture: HTMLCanvasElement };

type Range = "moments" | "seconds" | "all";
type Work = { busy: true } | { saved: SavedPictures } | { error: AppError };

let saving: Promise<unknown> = Promise.resolve();
/** Resolves when no pictures are being saved (any more). */
export const picturesSaved = () => saving;

const count = (n: number) => (n === 1 ? "1 Bild" : `${n.toLocaleString("de-DE")} Bilder`);

/** Saves pictures of the video in full quality. */
export function Pictures({
  video,
  moments,
  onMoments,
  onJump,
}: {
  video: Preview;
  moments: Moment[];
  onMoments: (moments: Moment[]) => void;
  onJump: (seconds: number) => void;
}) {
  const [range, setRange] = useState<Range>("moments");
  const [kind, setKind] = useState<PictureKind>("png");
  const [work, setWork] = useState<Work | null>(null);
  const busy = work !== null && "busy" in work;

  const amount = {
    moments: moments.length,
    seconds: Math.ceil(video.duration),
    all: Math.round(video.duration * video.fps),
  }[range];

  const save = () => {
    const choice: PictureChoice = { moments: { moments: moments.map((m) => m.at) }, seconds: { every: 1 }, all: "all" as const }[range];
    setWork({ busy: true });
    saving = api.savePictures(choice, kind).then(
      (saved) => setWork({ saved }),
      (error: AppError) => setWork({ error }),
    );
  };

  return (
    <section aria-label="Bilder" className="border-t border-border px-4 py-3">
      <div className="flex flex-wrap items-center gap-2">
        <Segmented<Range>
          label="Welche Bilder"
          value={range}
          onChange={setRange}
          options={[
            { value: "moments", label: "Gemerkte Bilder" },
            { value: "seconds", label: "Eins pro Sekunde" },
            { value: "all", label: "Alle" },
          ]}
        />
        <Segmented<PictureKind>
          label="Bildformat"
          value={kind}
          onChange={setKind}
          options={[
            { value: "png", label: "PNG" },
            { value: "jpg", label: "JPG" },
            { value: "webp", label: "WebP" },
          ]}
        />
        <span className="flex-1" />
        <Button onClick={save} disabled={busy || amount === 0}>
          {busy ? <Working /> : amount === 0 ? "Bilder speichern" : `${count(amount)} speichern`}
        </Button>
      </div>

      {range === "moments" && moments.length === 0 && (
        <p className="mt-2 text-[13px] text-muted">Halte das Video an der passenden Stelle an und klicke auf „Bild merken“.</p>
      )}
      {range === "moments" && moments.length > 0 && (
        <ul aria-label="Gemerkte Bilder" className="mt-3 flex gap-2 overflow-x-auto pb-1">
          {moments.map((m) => (
            <li key={m.at} className="group relative shrink-0">
              <button type="button" aria-label={`Zu ${formatClock(m.at, true)} springen`} onClick={() => onJump(m.at)} className="block overflow-hidden rounded-lg">
                <Copy of={m.picture} />
                <span className="absolute bottom-1 left-1 rounded bg-black/70 px-1 text-[11px] text-white tabular-nums">{formatClock(m.at, true)}</span>
              </button>
              <button
                type="button"
                aria-label={`Bild bei ${formatClock(m.at, true)} entfernen`}
                onClick={() => onMoments(moments.filter((other) => other !== m))}
                className="absolute top-1 right-1 rounded-full bg-black/70 p-1 text-white opacity-0 group-hover:opacity-100 focus-visible:opacity-100"
              >
                <X className="size-3" />
              </button>
            </li>
          ))}
        </ul>
      )}

      {work && "saved" in work && (
        <p role="status" className="mt-3 flex items-center gap-3 text-[13px] text-muted">
          {count(work.saved.count)} gespeichert ({work.saved.width} × {work.saved.height})
          <button type="button" onClick={() => void api.showPictures().catch((error: AppError) => setWork({ error }))} className="flex items-center gap-1.5 font-medium text-accent hover:underline">
            <FolderOpen className="size-4" />
            Ordner öffnen
          </button>
        </p>
      )}
      {work && "error" in work && (
        <p role="alert" className="mt-3 text-[13px] text-danger">
          {describeError(work.error).title}
        </p>
      )}
    </section>
  );
}

function Working() {
  const progress = usePreviewProgress();
  const label = progress?.step === "write" ? "Speichert" : "Lädt das Original";
  return <>{`${label} … ${(progress?.step !== "open" && formatPercent(progress?.fraction)) || ""}`}</>;
}

/** Draws a kept picture; the browser doesn't let pages read it as a file. */
function Copy({ of }: { of: HTMLCanvasElement }) {
  return (
    <canvas
      width={of.width}
      height={of.height}
      ref={(el) => {
        el?.getContext("2d")?.drawImage(of, 0, 0);
      }}
      className="h-[72px] w-auto"
    />
  );
}
