import { Camera, Maximize, Pause, Play, SkipBack, SkipForward, Volume2, VolumeX } from "lucide-react";
import { type KeyboardEvent, type PointerEvent, useCallback, useEffect, useRef, useState } from "react";
import { usePreview, usePreviewProgress } from "../hooks/usePreview";
import { api } from "../lib/api";
import { describeError } from "../lib/errors";
import { formatClock, formatPercent } from "../lib/format";
import type { MediaInfo, Preview } from "../lib/types";
import { type Moment, Pictures } from "./Pictures";
import { Subtitles } from "./Subtitles";
import { Button, IconButton } from "./ui";

/** Shows the video, and offers what can be taken out of it: pictures and words. */
export function Player({ info, visible }: { info: MediaInfo; visible: boolean }) {
  const { state, retry } = usePreview(info.url);
  // Upright videos get bars at the sides instead of filling the whole page.
  const shape = Math.max(info.width && info.height ? info.width / info.height : 16 / 9, 16 / 10);

  if (state.is === "ready") return <Opened video={state.video} url={info.url} shape={shape} visible={visible} />;
  return (
    <div className="relative overflow-hidden rounded-xl bg-black" style={{ aspectRatio: shape }}>
      {info.thumbnail && <img src={info.thumbnail} alt="" className="size-full object-contain opacity-60" />}
      <div className="absolute inset-x-0 bottom-0 bg-gradient-to-t from-black/80 p-4 pt-12 text-sm text-white">
        {state.is === "loading" ? (
          <Loading />
        ) : (
          <div role="alert" className="flex items-center justify-between gap-4">
            <p>Der Player bleibt aus: {describeError(state.error).title} Herunterladen kannst du trotzdem versuchen.</p>
            <Button onClick={retry}>Nochmal</Button>
          </div>
        )}
      </div>
    </div>
  );
}

function Loading() {
  const progress = usePreviewProgress();
  const fraction = progress?.step === "open" ? progress.fraction : null;
  return (
    <>
      <p>Player lädt … {formatPercent(fraction)}</p>
      <div className="mt-2 h-1 overflow-hidden rounded-full bg-white/25">
        <div className="h-full bg-white transition-[width]" style={{ width: `${(fraction ?? 0) * 100}%` }} />
      </div>
    </>
  );
}

function Opened({ video, url, shape, visible }: { video: Preview; url: string; shape: number; visible: boolean }) {
  const screen = useRef<HTMLVideoElement>(null);
  const stage = useRef<HTMLDivElement>(null);
  /** The time of the picture on the screen. */
  const [time, setTime] = useState(0);
  const [playing, setPlaying] = useState(false);
  const [muted, setMuted] = useState(false);
  const [moments, setMoments] = useState<Moment[]>([]);
  const frame = 1 / video.fps;

  // The browser tells the exact time of every picture it shows.
  useEffect(() => {
    const el = screen.current!;
    let handle = 0;
    const shown = (_: number, { mediaTime }: { mediaTime: number }) => {
      setTime(mediaTime);
      handle = el.requestVideoFrameCallback(shown);
    };
    handle = el.requestVideoFrameCallback(shown);
    return () => el.cancelVideoFrameCallback(handle);
  }, []);

  useEffect(() => {
    if (!visible) screen.current?.pause();
    const stop = api.onHidden(() => screen.current?.pause());
    return () => void stop.then((off) => off());
  }, [visible]);

  const jump = useCallback((seconds: number) => {
    const el = screen.current!;
    // A little behind the start of the picture, so rounding can't miss it.
    el.currentTime = Math.min(Math.max(0, seconds) + frame / 4, video.duration - frame / 4);
  }, [frame, video.duration]);

  const step = useCallback(
    (count: number) => {
      screen.current!.pause();
      jump(time + count * frame);
    },
    [jump, time, frame],
  );

  const toggle = useCallback(() => {
    const el = screen.current!;
    if (el.paused) void el.play().catch(() => {});
    else el.pause();
  }, []);

  useEffect(() => {
    if (!visible) return;
    const onKey = (e: globalThis.KeyboardEvent) => {
      const target = e.target as HTMLElement;
      if (e.ctrlKey || e.altKey || e.metaKey || target.closest("input, textarea, [role=slider], [role=dialog], [data-hit]")) return;
      // The space bar still presses the button that has the focus.
      const onButton = target.closest("button, a") !== null;
      if (e.key === "k" || (e.key === " " && !onButton)) toggle();
      else if (e.key === "ArrowLeft") step(-1);
      else if (e.key === "ArrowRight") step(1);
      else return;
      e.preventDefault();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [visible, toggle, step]);

  const keep = () => {
    if (moments.some((m) => Math.abs(m.at - time) < frame / 2)) return;
    const el = screen.current!;
    const picture = document.createElement("canvas");
    picture.height = 90;
    picture.width = Math.round((90 * video.width) / video.height);
    picture.getContext("2d")?.drawImage(el, 0, 0, picture.width, picture.height);
    setMoments([...moments, { at: time, picture }].sort((a, b) => a.at - b.at));
  };

  return (
    <>
      <div ref={stage} className="overflow-hidden rounded-xl bg-black">
        <video
          ref={screen}
          src={video.file}
          preload="auto"
          muted={muted}
          onClick={toggle}
          onPlay={() => setPlaying(true)}
          onPause={() => setPlaying(false)}
          onDoubleClick={() => void (document.fullscreenElement ? document.exitFullscreen() : screen.current!.requestFullscreen())}
          className="block w-full"
          style={{ aspectRatio: shape }}
        />
      </div>
      <Timeline video={video} time={time} moments={moments} onJump={jump} />
      <div className="flex items-center gap-1 px-2 pb-2">
        <IconButton label="Ein Bild zurück (←)" onClick={() => step(-1)}>
          <SkipBack className="size-4" />
        </IconButton>
        <IconButton label={playing ? "Anhalten (K)" : "Abspielen (K)"} tone="primary" onClick={toggle}>
          {playing ? <Pause className="size-4" /> : <Play className="size-4" />}
        </IconButton>
        <IconButton label="Ein Bild weiter (→)" onClick={() => step(1)}>
          <SkipForward className="size-4" />
        </IconButton>
        <p className="px-2 text-[13px] text-muted tabular-nums">
          <span className="font-medium text-text">{formatClock(time, true)}</span> / {formatClock(video.duration)}
        </p>
        <span className="flex-1" />
        <IconButton label="Dieses Bild merken" onClick={keep}>
          <Camera className="size-4" />
          Bild merken
        </IconButton>
        <IconButton label={muted ? "Ton einschalten" : "Ton ausschalten"} onClick={() => setMuted(!muted)}>
          {muted ? <VolumeX className="size-4" /> : <Volume2 className="size-4" />}
        </IconButton>
        <IconButton label="Vollbild" onClick={() => void screen.current!.requestFullscreen()}>
          <Maximize className="size-4" />
        </IconButton>
      </div>
      <Pictures video={video} moments={moments} onMoments={setMoments} onJump={jump} />
      <Subtitles url={url} time={time} onJump={jump} />
    </>
  );
}

/** The whole video as a strip of small pictures. Drag to look around. */
function Timeline({ video, time, moments, onJump }: { video: Preview; time: number; moments: Moment[]; onJump: (seconds: number) => void }) {
  const place = (seconds: number) => `${Math.min(100, (seconds / video.duration) * 100)}%`;

  const drag = (e: PointerEvent<HTMLDivElement>) => {
    if (e.type === "pointerdown") e.currentTarget.setPointerCapture(e.pointerId);
    else if (!e.currentTarget.hasPointerCapture(e.pointerId)) return;
    const { left, width } = e.currentTarget.getBoundingClientRect();
    onJump(((e.clientX - left) / width) * video.duration);
  };

  const onKey = (e: KeyboardEvent) => {
    const jumps: Record<string, number> = {
      ArrowLeft: time - 1 / video.fps,
      ArrowRight: time + 1 / video.fps,
      PageDown: time - 10,
      PageUp: time + 10,
      Home: 0,
      End: video.duration,
    };
    if (!(e.key in jumps)) return;
    e.preventDefault();
    onJump(jumps[e.key]);
  };

  return (
    <div
      role="slider"
      tabIndex={0}
      aria-label="Stelle im Video"
      aria-valuemin={0}
      aria-valuemax={Math.round(video.duration)}
      aria-valuenow={Math.round(time)}
      aria-valuetext={formatClock(time)}
      onPointerDown={drag}
      onPointerMove={drag}
      onKeyDown={onKey}
      className="relative my-2 h-14 cursor-ew-resize touch-none rounded-lg bg-surface-2 bg-[length:100%_100%]"
      style={{ backgroundImage: video.strip ? `url("${video.strip}")` : undefined }}
    >
      {moments.map((m) => (
        <span key={m.at} className="absolute -bottom-1 size-2 -translate-x-1/2 rounded-full bg-accent ring-2 ring-surface" style={{ left: place(m.at) }} />
      ))}
      <span className="pointer-events-none absolute -inset-y-1 w-[3px] -translate-x-1/2 rounded-full bg-white shadow-[0_0_0_1.5px_rgb(0_0_0/0.55)]" style={{ left: place(time) }} />
    </div>
  );
}
