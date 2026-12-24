import type { ReactNode } from "react";
import { formatCount, formatDate, formatDuration } from "../lib/format";
import type { MediaInfo, Preset } from "../lib/types";
import { FormatPicker } from "./FormatPicker";
import { PlatformBadge, PlatformIcon } from "./PlatformIcon";
import { Player } from "./Player";

/** An opened video or piece of music: what it is, a player, and the download. */
export function VideoCard({
  info,
  visible,
  downloadDir,
  onDownload,
}: {
  info: MediaInfo;
  /** False while another page of LOADO is shown. */
  visible: boolean;
  downloadDir: string | null;
  onDownload: (preset: Preset, saveAs: boolean) => Promise<unknown>;
}) {
  const views = formatCount(info.viewCount);
  const likes = formatCount(info.likeCount);
  const facts = [formatDuration(info.duration), views && `${views} Aufrufe`, likes && `${likes} Likes`, formatDate(info.uploadDate)];

  return (
    <Card>
      <header className="px-4 pt-4 pb-3.5">
        <p className="flex items-center gap-2 text-[13px] text-muted">
          <PlatformBadge platform={info.platform} url={info.url} />
          <span className="truncate">{info.uploader}</span>
        </p>
        <h2 title={info.title} className="selectable mt-2 line-clamp-2 text-lg leading-snug font-bold tracking-tight">
          {info.title}
        </h2>
        <p className="mt-1 text-[13px] text-muted">{facts.filter(Boolean).join(" · ")}</p>
      </header>
      <FormatPicker info={info} downloadDir={downloadDir} onDownload={onDownload} />
      {info.hasVideo ? (
        <div className="border-t border-border p-2">
          <Player info={info} visible={visible} />
        </div>
      ) : (
        <div className="grid place-items-center border-t border-border p-6">
          {info.thumbnail ? <img src={info.thumbnail} alt="" className="max-h-60 rounded-xl" /> : <PlatformIcon platform={info.platform} className="size-14" />}
        </div>
      )}
    </Card>
  );
}

/** The card's outline while LOADO asks for the video. */
export function VideoCardWaiting() {
  return (
    <Card busy>
      <div className="space-y-3 p-4">
        <div className="skeleton h-4 w-1/4 rounded" />
        <div className="skeleton h-6 w-3/4 rounded" />
        <p className="text-[13px] text-muted">Video wird gesucht …</p>
      </div>
      <div className="border-t border-border p-4">
        <div className="skeleton h-10 rounded-xl" />
      </div>
      <div className="border-t border-border p-2">
        <div className="skeleton aspect-video rounded-xl" />
      </div>
    </Card>
  );
}

function Card({ busy, children }: { busy?: boolean; children: ReactNode }) {
  return (
    <article aria-busy={busy} className="overflow-hidden rounded-2xl border border-border bg-surface shadow-card">
      {children}
    </article>
  );
}
