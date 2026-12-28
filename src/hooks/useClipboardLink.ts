import { getCurrentWindow } from "@tauri-apps/api/window";
import { useCallback, useEffect, useState } from "react";
import { api } from "../lib/api";
import type { MediaLink } from "../lib/types";

/** Outlives the page, which starts afresh when the window is closed. */
const seen = new Set<string>();

/**
 * Offers a supported link found in the clipboard. Checks on start and every
 * time the window gains focus (i.e. right after the user copied a link in the
 * browser and switched over). Links the user already used or dismissed are
 * not offered again.
 */
export function useClipboardLink(enabled: boolean) {
  const [link, setLink] = useState<MediaLink | null>(null);

  const check = useCallback(async () => {
    if (!enabled) {
      setLink(null);
      return;
    }
    try {
      const found = await api.clipboardLink();
      setLink(found && !seen.has(found.url) ? found : null);
    } catch {
      setLink(null);
    }
  }, [enabled]);

  useEffect(() => {
    void check();
    const unlisten = getCurrentWindow().onFocusChanged(({ payload: focused }) => {
      if (focused) void check();
    });
    return () => {
      void unlisten.then((fn) => fn());
    };
  }, [check]);

  /** Marks a link as handled so it is not suggested again. */
  const markSeen = useCallback((url: string) => {
    seen.add(url.trim());
    setLink((current) => (current && current.url === url.trim() ? null : current));
  }, []);

  /** Hides the current suggestion; it only comes back if a new link is copied. */
  const dismiss = useCallback(() => {
    setLink((current) => {
      if (current) seen.add(current.url);
      return null;
    });
  }, []);

  return { link, markSeen, dismiss };
}
