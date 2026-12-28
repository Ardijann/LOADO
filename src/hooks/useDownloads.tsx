import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { api } from "../lib/api";
import { type DownloadItem, type DownloadRequest, isActive } from "../lib/types";

interface DownloadsApi {
  /** All known downloads (this session and the saved history), newest first. */
  items: DownloadItem[];
  /** Ids shown in the download list on the main page. */
  sessionIds: ReadonlySet<string>;
  /** Queues a download; null if the user cancelled "save as". */
  start: (req: DownloadRequest, saveAs?: boolean) => Promise<DownloadItem | null>;
  /** Queues several downloads, optionally into a folder named after a playlist. */
  startMany: (reqs: DownloadRequest[], playlist?: string) => Promise<void>;
  retry: (id: string) => Promise<void>;
  cancel: (id: string) => Promise<void>;
  /** Takes an item off the main list; finished ones stay in the history. */
  dismiss: (id: string) => Promise<void>;
  /** Empties the main list, except for what is running or has failed. */
  tidy: () => void;
  /** Deletes an entry for good (history included). */
  remove: (id: string) => Promise<void>;
  clearHistory: () => Promise<void>;
}

const Ctx = createContext<DownloadsApi | null>(null);

/** Replaces an item by id, or adds it at the top. */
function upsert(list: DownloadItem[], item: DownloadItem): DownloadItem[] {
  const i = list.findIndex((x) => x.id === item.id);
  if (i === -1) return [item, ...list];
  const next = list.slice();
  next[i] = item;
  return next;
}

/** Adds an item only if no (possibly newer) event for it arrived already. */
function addIfMissing(list: DownloadItem[], item: DownloadItem): DownloadItem[] {
  return list.some((x) => x.id === item.id) ? list : [item, ...list];
}

function withId(set: ReadonlySet<string>, id: string): Set<string> {
  const next = new Set(set);
  next.add(id);
  return next;
}

function withoutId(set: ReadonlySet<string>, id: string): Set<string> {
  const next = new Set(set);
  next.delete(id);
  return next;
}

const unfinished = (list: DownloadItem[]) => list.filter((i) => isActive(i.status) || i.status === "failed").map((i) => i.id);

export function DownloadsProvider({ children }: { children: ReactNode }) {
  const [items, setItems] = useState<DownloadItem[]>([]);
  const [sessionIds, setSessionIds] = useState<ReadonlySet<string>>(new Set());
  const latest = useRef(items);
  latest.current = items;

  useEffect(() => {
    let alive = true;
    // Subscribe first, then load the list, so no update is missed. Anything
    // that changes while the app runs belongs to this session.
    const unlisten = api.onDownloadUpdate((item) => {
      setItems((prev) => upsert(prev, item));
      setSessionIds((prev) => (prev.has(item.id) ? prev : withId(prev, item.id)));
    });
    void api.listDownloads().then((list) => {
      if (!alive) return;
      setItems((prev) => list.reduceRight((acc, item) => addIfMissing(acc, item), prev));
      // Downloads that continue after a restart, and failed ones to try again.
      setSessionIds((prev) => new Set([...prev, ...unfinished(list)]));
    });
    return () => {
      alive = false;
      void unlisten.then((fn) => fn());
    };
  }, []);

  const start = useCallback(async (req: DownloadRequest, saveAs = false) => {
    const item = await api.startDownload(req, saveAs);
    if (item) {
      setItems((prev) => addIfMissing(prev, item));
      setSessionIds((prev) => withId(prev, item.id));
    }
    return item;
  }, []);

  const startMany = useCallback(async (reqs: DownloadRequest[], playlist?: string) => {
    const added = await api.startDownloads(reqs, playlist ?? null);
    setItems((prev) => added.reduceRight((acc, item) => addIfMissing(acc, item), prev));
    setSessionIds((prev) => new Set([...prev, ...added.map((i) => i.id)]));
  }, []);

  const retry = useCallback(async (id: string) => {
    setSessionIds((prev) => withId(prev, id));
    await api.retryDownload(id);
  }, []);

  const cancel = useCallback(async (id: string) => {
    await api.cancelDownload(id);
  }, []);

  const remove = useCallback(async (id: string) => {
    await api.removeDownload(id);
    setItems((prev) => prev.filter((x) => x.id !== id));
    setSessionIds((prev) => withoutId(prev, id));
  }, []);

  const dismiss = useCallback(
    async (id: string) => {
      const item = items.find((x) => x.id === id);
      if (item?.status === "done") {
        setSessionIds((prev) => withoutId(prev, id));
      } else {
        await remove(id);
      }
    },
    [items, remove],
  );

  const tidy = useCallback(() => setSessionIds(new Set(unfinished(latest.current))), []);

  const clearHistory = useCallback(async () => {
    await api.clearHistory();
    setItems((prev) => prev.filter((x) => x.status !== "done"));
  }, []);

  const value = useMemo(
    () => ({ items, sessionIds, start, startMany, retry, cancel, dismiss, tidy, remove, clearHistory }),
    [items, sessionIds, start, startMany, retry, cancel, dismiss, tidy, remove, clearHistory],
  );
  return <Ctx.Provider value={value}>{children}</Ctx.Provider>;
}

export function useDownloads(): DownloadsApi {
  const ctx = useContext(Ctx);
  if (!ctx) throw new Error("useDownloads outside DownloadsProvider");
  return ctx;
}
