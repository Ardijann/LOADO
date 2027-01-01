import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  AiClient,
  Analysis,
  AppError,
  AppInfo,
  DownloadItem,
  DownloadRequest,
  Captions,
  Hit,
  MediaLink,
  PictureChoice,
  PictureKind,
  Preview,
  PreviewProgress,
  SavedPictures,
  Settings,
  SettingsPatch,
  UpdateResult,
} from "./types";

/** Normalizes anything a command rejects with into an AppError. */
export function toAppError(e: unknown): AppError {
  if (e && typeof e === "object" && "code" in e && typeof (e as AppError).code === "string") {
    return e as AppError;
  }
  return { code: "internal", detail: e instanceof Error ? e.message : String(e) };
}

async function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  try {
    return await invoke<T>(cmd, args);
  } catch (e) {
    throw toAppError(e);
  }
}

export const api = {
  analyzeUrl: (input: string) => call<Analysis>("analyze_url", { input }),
  /** Every link in a text, without duplicates. */
  findLinks: (text: string) => call<MediaLink[]>("find_links", { text }),
  search: (words: string) => call<Hit[]>("search", { words }),
  /** Null if the video has no subtitles. */
  captions: (url: string) => call<Captions | null>("captions", { url }),

  /** Null if the ticket was closed, or a higher one opened, before the video was ready. */
  openPreview: (ticket: number, url: string) => call<Preview | null>("open_preview", { ticket, url }),
  closePreview: (ticket: number) => call<void>("close_preview", { ticket }),
  savePictures: (choice: PictureChoice, kind: PictureKind) => call<SavedPictures>("save_pictures", { choice, kind }),
  showPictures: () => call<void>("show_pictures"),

  clipboardLink: () => call<MediaLink | null>("clipboard_link"),

  /** Resolves to null if the user cancelled the "save as" dialog. */
  startDownload: (request: DownloadRequest, saveAs = false) =>
    call<DownloadItem | null>("start_download", { request, saveAs }),
  /** Queues several downloads; those of a playlist go into a folder of that name. */
  startDownloads: (requests: DownloadRequest[], playlist: string | null = null) =>
    call<DownloadItem[]>("start_downloads", { requests, playlist }),
  retryDownload: (id: string) => call<void>("retry_download", { id }),
  cancelDownload: (id: string) => call<void>("cancel_download", { id }),
  removeDownload: (id: string) => call<void>("remove_download", { id }),
  clearHistory: () => call<void>("clear_history"),
  listDownloads: () => call<DownloadItem[]>("list_downloads"),
  openDownload: (id: string) => call<void>("open_download", { id }),
  revealDownload: (id: string) => call<void>("reveal_download", { id }),

  getSettings: () => call<Settings>("get_settings"),
  updateSettings: (patch: SettingsPatch) => call<Settings>("update_settings", { patch }),
  pickDownloadDir: () => call<Settings | null>("pick_download_dir"),
  resetDownloadDir: () => call<Settings>("reset_download_dir"),
  openDownloadDir: () => call<void>("open_download_dir"),

  appInfo: () => call<AppInfo>("app_info"),
  aiClients: () => call<AiClient[]>("ai_clients"),
  connectClient: (client: string) => call<AiClient[]>("connect_client", { client }),
  disconnectClient: (client: string) => call<AiClient[]>("disconnect_client", { client }),
  removeAiFolder: (folder: string) => call<Settings>("remove_ai_folder", { folder }),
  /** Copies the MCP entry or a note for an AI's instructions. */
  copyAiText: (text: "config" | "instructions") => call<void>("copy_ai_text", { text }),
  updateYtDlp: () => call<UpdateResult>("update_ytdlp"),
  /** A newer version of LOADO that was found already, looked for now, or installed. */
  newVersion: () => call<string | null>("new_version"),
  checkNewVersion: () => call<string | null>("check_new_version"),
  installNewVersion: () => call<void>("install_new_version"),
  quitApp: () => call<void>("quit_app"),

  onDownloadUpdate: (cb: (item: DownloadItem) => void): Promise<UnlistenFn> =>
    listen<DownloadItem>("download:update", (e) => cb(e.payload)),
  onPreviewProgress: (cb: (progress: PreviewProgress) => void) => listen<PreviewProgress>("preview:progress", ({ payload }) => cb(payload)),
  onNewVersion: (cb: (version: string | null) => void) => listen<string | null>("app:new-version", ({ payload }) => cb(payload)),
  /** The window was closed, but LOADO keeps running. */
  onHidden: (cb: () => void): Promise<UnlistenFn> => listen("app:hidden", cb),
  onConfirmClose: (cb: (activeCount: number) => void): Promise<UnlistenFn> =>
    listen<number>("app:confirm-close", (e) => cb(e.payload)),
};
