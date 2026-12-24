import { AlertCircle } from "lucide-react";
import { useEffect, useState } from "react";
import { CloseConfirm } from "./components/CloseConfirm";
import { Sidebar, type View } from "./components/Sidebar";
import { DownloadsProvider, useDownloads } from "./hooks/useDownloads";
import { SettingsProvider, useSettings } from "./hooks/useSettings";
import { api } from "./lib/api";
import { type AppInfo, isActive } from "./lib/types";
import { DownloadView } from "./views/DownloadView";
import { HistoryView } from "./views/HistoryView";
import { SettingsView } from "./views/SettingsView";

function Shell() {
  const [view, setView] = useState<View>("download");
  const [info, setInfo] = useState<AppInfo | null>(null);
  const { items } = useDownloads();
  const { settings, refresh } = useSettings();

  useEffect(() => {
    api
      .appInfo()
      .then(setInfo)
      .catch(() => setInfo(null));
  }, []);

  // LOADO keeps running when its window is closed; a playing preview must not.
  useEffect(() => {
    const unlisten = api.onHidden(() => document.querySelectorAll("video").forEach((v) => v.pause()));
    return () => {
      void unlisten.then((fn) => fn());
    };
  }, []);

  // AIs can add allowed folders at any time; show the current list.
  useEffect(() => {
    if (view === "settings") void refresh();
  }, [view, refresh]);

  const active = items.filter((i) => isActive(i.status)).length;

  return (
    <div className="flex h-full">
      <Sidebar view={view} onChange={setView} activeDownloads={active} version={info?.version ?? null} />
      <main className="min-w-0 flex-1 overflow-y-auto">
        {info && !info.toolsOk && (
          <div role="alert" className="flex items-center gap-2.5 bg-danger-soft px-10 py-3 text-sm text-danger">
            <AlertCircle className="size-4 shrink-0" aria-hidden="true" />
            Ein Bestandteil von LOADO fehlt. Bitte installiere LOADO neu.
          </div>
        )}
        {/* Kept mounted so the current preview survives switching pages. */}
        <div hidden={view !== "download"}>
          <DownloadView
            visible={view === "download"}
            downloadDir={settings?.effectiveDownloadDir ?? null}
            clipboardDetection={settings?.clipboardDetection ?? false}
          />
        </div>
        {view === "history" && <HistoryView />}
        {view === "settings" && <SettingsView info={info} onInfo={setInfo} />}
      </main>
      <CloseConfirm />
    </div>
  );
}

export default function App() {
  return (
    <SettingsProvider>
      <DownloadsProvider>
        <Shell />
      </DownloadsProvider>
    </SettingsProvider>
  );
}
