// Mirrors the Rust types in src-tauri/src (serde camelCase).

export type Platform =
  | "youtube"
  | "tiktok"
  | "instagram"
  | "x"
  | "facebook"
  | "reddit"
  | "vimeo"
  | "twitch"
  | "soundcloud"
  | "other";

export interface BestVideo {
  /** Shorter frame side, e.g. 1080 for 1080p. */
  quality: number;
  fps: number | null;
  hdr: boolean;
}

export interface MediaInfo {
  id: string;
  url: string;
  platform: Platform;
  title: string;
  uploader: string | null;
  duration: number | null;
  thumbnail: string | null;
  viewCount: number | null;
  likeCount: number | null;
  uploadDate: string | null;
  width: number | null;
  height: number | null;
  qualities: number[];
  best: BestVideo | null;
  /** Highest quality available as H.264 (MP4, plays everywhere). */
  compatibleQuality: number | null;
  /** False for music and podcasts. */
  hasVideo: boolean;
  hasAudio: boolean;
  chapters: Chapter[];
}

/** A playlist, a channel, an album — or a post with several videos. */
export interface PlaylistInfo {
  url: string;
  platform: Platform;
  title: string;
  uploader: string | null;
  /** Videos on the platform; may be more than `entries`. */
  count: number;
  entries: PlaylistEntry[];
}

export interface PlaylistEntry {
  /** Position in the playlist, from 1. */
  index: number;
  url: string;
  title: string;
  uploader: string | null;
  duration: number | null;
  thumbnail: string | null;
  /** Position in the post, for videos without a page of their own. */
  item: number | null;
}

/** What a link leads to. */
export type Analysis = (({ kind: "video" } & MediaInfo) | ({ kind: "playlist" } & PlaylistInfo)) & {
  /** The playlist a video link belongs to. */
  playlistUrl: string | null;
  /** An earlier download of this video whose file still exists. */
  downloadedId: string | null;
};

export interface Chapter {
  start: number;
  end: number;
  title: string;
}

/** A time range in seconds ("Ausschnitt"). */
export interface Section {
  start: number;
  /** null: until the end of the video. */
  end: number | null;
}

/** A video found by its words (search.rs). */
export type Hit = {
  url: string;
  title: string;
  channel: string | null;
  duration: number | null;
  viewCount: number | null;
  live: boolean;
  thumbnail: string | null;
};

/** The words of a video (captions.rs). */
export type Captions = {
  language: string;
  automatic: boolean;
  /** `at` in seconds. */
  lines: { at: number; text: string }[];
};

/** The video in the player (preview.rs). */
export type Preview = {
  file: string;
  strip: string | null;
  width: number;
  height: number;
  fps: number;
  duration: number;
};

export type PreviewProgress = { step: "open" | "fetch" | "write"; fraction: number | null };

export type PictureKind = "png" | "jpg" | "webp";
/** Times in seconds, one after every so many seconds, or every single frame. */
export type PictureChoice = { moments: number[] } | { every: number } | "all";
export type SavedPictures = { count: number; folder: string; width: number; height: number };

export interface MediaLink {
  url: string;
  platform: Platform;
}

export interface AppInfo {
  version: string;
  ytDlp: string | null;
  toolsOk: boolean;
}

export interface UpdateResult {
  version: string | null;
  updated: boolean;
}

export interface AppError {
  code: string;
  detail: string | null;
}

export type Preset =
  | { kind: "best" }
  | { kind: "compatible" }
  | { kind: "quality"; quality: number }
  | { kind: "mp3" }
  | { kind: "m4a" };

export interface DownloadRequest {
  url: string;
  preset: Preset;
  /** Missing details are filled in when the download starts. */
  title?: string;
  uploader?: string | null;
  thumbnail?: string | null;
  section?: Section | null;
  /** See `PlaylistEntry.item`. */
  playlistItem?: number | null;
}

export type DownloadStatus = "queued" | "preparing" | "downloading" | "processing" | "done" | "failed" | "canceled";

export interface DownloadItem {
  id: string;
  url: string;
  platform: Platform;
  title: string;
  uploader: string | null;
  thumbnail: string | null;
  preset: Preset;
  status: DownloadStatus;
  progress: number | null;
  downloadedBytes: number | null;
  totalBytes: number | null;
  speed: number | null;
  eta: number | null;
  step: string | null;
  filePath: string | null;
  fileSize: number | null;
  fileMissing: boolean;
  error: AppError | null;
  createdAt: number;
  finishedAt: number | null;
  /** "ai" when an AI (or the terminal command) started the download. */
  source: "app" | "ai";
  /** Name of the AI program. */
  client?: string;
  playlistItem?: number;
  /** Only this part of the video was downloaded. */
  section: Section | null;
}

/** Not finished yet: waiting in the queue or running. */
export function isActive(status: DownloadStatus): boolean {
  return status === "queued" || status === "preparing" || status === "downloading" || status === "processing";
}

export type FileNamePattern = "title" | "titleChannel" | "channelTitle";
export type Theme = "system" | "light" | "dark";

export interface Settings {
  /** Custom folder, or null for the system Downloads folder. */
  downloadDir: string | null;
  fileName: FileNamePattern;
  theme: Theme;
  clipboardDetection: boolean;
  /** Whether AIs may use LOADO. */
  aiAccess: boolean;
  /** Folders AIs may save into besides the download folder. */
  aiFolders: string[];
  /** Closing the window keeps LOADO running next to the clock. */
  keepRunning: boolean;
  autostart: boolean;
  notifications: boolean;
  /** `loado` is available in terminals. */
  terminalCommand: boolean;
  /** Where downloads actually go right now. */
  effectiveDownloadDir: string | null;
}

export type SettingsPatch = Partial<
  Pick<
    Settings,
    "fileName" | "theme" | "clipboardDetection" | "aiAccess" | "keepRunning" | "autostart" | "notifications" | "terminalCommand"
  >
>;

/** An AI program LOADO can be connected to. */
export interface AiClient {
  id: string;
  label: string;
  installed: boolean;
  connected: boolean;
}
