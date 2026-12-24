import { getCurrentWindow } from "@tauri-apps/api/window";
import { createContext, useCallback, useContext, useEffect, useMemo, useState, type ReactNode } from "react";
import { api } from "../lib/api";
import type { AppError, Settings, SettingsPatch, Theme } from "../lib/types";

interface SettingsApi {
  settings: Settings | null;
  /** Resolves to the error if the change wasn't possible. */
  update: (patch: SettingsPatch) => Promise<AppError | null>;
  removeAiFolder: (folder: string) => Promise<void>;
  /** Loads the settings again. */
  refresh: () => Promise<void>;
  pickDownloadDir: () => Promise<void>;
  resetDownloadDir: () => Promise<void>;
}

const Ctx = createContext<SettingsApi | null>(null);
const THEME_KEY = "loado.theme";

/** Applies the theme to the page and the native title bar. */
export function applyTheme(theme: Theme) {
  const root = document.documentElement;
  if (theme === "system") delete root.dataset.theme;
  else root.dataset.theme = theme;
  try {
    localStorage.setItem(THEME_KEY, theme);
  } catch {
    /* storage unavailable */
  }
  void getCurrentWindow()
    .setTheme(theme === "system" ? null : theme)
    .catch(() => {});
}

/** Theme from the last run, applied before the first render to avoid a flash. */
export function restoreTheme() {
  try {
    const t = localStorage.getItem(THEME_KEY);
    if (t === "light" || t === "dark") document.documentElement.dataset.theme = t;
  } catch {
    /* storage unavailable */
  }
}

export function SettingsProvider({ children }: { children: ReactNode }) {
  const [settings, setSettings] = useState<Settings | null>(null);

  const refresh = useCallback(async () => {
    setSettings(await api.getSettings());
  }, []);

  useEffect(() => {
    void refresh();
  }, [refresh]);

  useEffect(() => {
    if (settings) applyTheme(settings.theme);
  }, [settings?.theme]); // eslint-disable-line react-hooks/exhaustive-deps

  const update = useCallback(async (patch: SettingsPatch) => {
    setSettings((s) => (s ? { ...s, ...patch } : s));
    try {
      setSettings(await api.updateSettings(patch));
      return null;
    } catch (e) {
      setSettings(await api.getSettings());
      return e as AppError;
    }
  }, []);

  const removeAiFolder = useCallback(async (folder: string) => {
    setSettings(await api.removeAiFolder(folder));
  }, []);

  const pickDownloadDir = useCallback(async () => {
    const next = await api.pickDownloadDir();
    if (next) setSettings(next);
  }, []);

  const resetDownloadDir = useCallback(async () => {
    setSettings(await api.resetDownloadDir());
  }, []);

  const value = useMemo(
    () => ({ settings, update, refresh, removeAiFolder, pickDownloadDir, resetDownloadDir }),
    [settings, update, refresh, removeAiFolder, pickDownloadDir, resetDownloadDir],
  );
  return <Ctx.Provider value={value}>{children}</Ctx.Provider>;
}

export function useSettings(): SettingsApi {
  const ctx = useContext(Ctx);
  if (!ctx) throw new Error("useSettings outside SettingsProvider");
  return ctx;
}
