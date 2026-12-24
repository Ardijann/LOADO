import { convertFileSrc } from "@tauri-apps/api/core";
import { useEffect, useState } from "react";
import { api } from "../lib/api";
import type { AppError, Preview, PreviewProgress } from "../lib/types";

export type PlayerState =
  | { is: "loading" }
  | { is: "failed"; error: AppError }
  | { is: "ready"; video: Preview };

let last = 0;
/** Always growing, also after the page was reloaded. */
const nextTicket = () => (last = Math.max(last + 1, Date.now()));

/** Loads a video for the player and closes it again when the page moves on. */
export function usePreview(url: string) {
  const [attempt, setAttempt] = useState(0);
  const [state, setState] = useState<PlayerState>({ is: "loading" });

  useEffect(() => {
    let current = true;
    const ticket = nextTicket();
    setState({ is: "loading" });
    api.openPreview(ticket, url).then(
      (video) => {
        if (current && video) {
          const strip = video.strip && convertFileSrc(video.strip);
          setState({ is: "ready", video: { ...video, file: convertFileSrc(video.file), strip } });
        }
      },
      (error: AppError) => current && setState({ is: "failed", error }),
    );
    return () => {
      current = false;
      void api.closePreview(ticket);
    };
  }, [url, attempt]);

  return { state, retry: () => setAttempt((n) => n + 1) };
}

/** What the core is doing with the open video right now. */
export function usePreviewProgress(): PreviewProgress | null {
  const [progress, setProgress] = useState<PreviewProgress | null>(null);
  useEffect(() => {
    const stop = api.onPreviewProgress(setProgress);
    return () => void stop.then((off) => off());
  }, []);
  return progress;
}
