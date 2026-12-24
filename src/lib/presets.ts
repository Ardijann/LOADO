import { qualityLabel } from "./format";
import type { MediaInfo, Preset } from "./types";

export type Mode = "video" | "audio";

export interface FormatOption {
  /** Stable key, also used to remember the last choice ("best", "compatible", "720", "mp3"). */
  key: string;
  label: string;
  /** Short extra info shown in the chip, e.g. "4K". */
  badge?: string;
  hint: string;
  preset: Preset;
}

/** Below this, qualities are only offered if nothing better exists. */
const MIN_QUALITY = 360;

export function videoOptions(info: MediaInfo): FormatOption[] {
  const top = info.best?.quality ?? null;
  const topLabel = top ? qualityLabel(top) : undefined;
  const options: FormatOption[] = [
    {
      key: "best",
      label: "Beste",
      badge: topLabel,
      hint: "Höchste verfügbare Qualität. Je nach Video als MP4 oder MKV.",
      preset: { kind: "best" },
    },
  ];
  if (info.compatibleQuality) {
    options.push({
      key: "compatible",
      label: "Kompatibel",
      badge: qualityLabel(info.compatibleQuality),
      hint: "MP4 mit H.264 – läuft auf jedem Gerät und in jedem Schnittprogramm.",
      preset: { kind: "compatible" },
    });
  }
  // A quality equal to the compatible one would give the same file.
  const lower = info.qualities.filter((q) => (top == null || q < top) && q !== info.compatibleQuality);
  const offered = lower.filter((q) => q >= MIN_QUALITY);
  for (const q of offered.length > 0 ? offered : lower.slice(0, 1)) {
    options.push({
      key: String(q),
      label: qualityLabel(q),
      hint: `${qualityLabel(q)} – als MP4, wenn verfügbar. Kleinere Datei.`,
      preset: { kind: "quality", quality: q },
    });
  }
  return options;
}

export const AUDIO_OPTIONS: FormatOption[] = [
  {
    key: "mp3",
    label: "MP3",
    hint: "MP3 in bester Qualität, mit Cover und Titelinfos.",
    preset: { kind: "mp3" },
  },
  {
    key: "m4a",
    label: "M4A",
    badge: "Original",
    hint: "Originale Tonspur ohne Umwandlung – bester Klang, kleinere Datei.",
    preset: { kind: "m4a" },
  },
];

/** For several videos at once: choices every video can meet in some way. */
export const BATCH_OPTIONS: FormatOption[] = [
  { key: "best", label: "Beste", hint: "Höchste verfügbare Qualität. Je nach Video als MP4 oder MKV.", preset: { kind: "best" } },
  { key: "compatible", label: "Kompatibel", hint: "MP4 mit H.264 – läuft auf jedem Gerät.", preset: { kind: "compatible" } },
  { key: "1080", label: "1080p", hint: "1080p oder die nächstkleinere Qualität.", preset: { kind: "quality", quality: 1080 } },
  { key: "720", label: "720p", hint: "720p oder die nächstkleinere Qualität.", preset: { kind: "quality", quality: 720 } },
  ...AUDIO_OPTIONS.map((o) => ({ ...o, badge: undefined })),
];

/** Short label for a preset, e.g. in the download list. */
export function presetLabel(p: Preset): string {
  switch (p.kind) {
    case "best":
      return "Beste Qualität";
    case "compatible":
      return "MP4 kompatibel";
    case "quality":
      return qualityLabel(p.quality);
    case "mp3":
      return "MP3";
    case "m4a":
      return "M4A";
  }
}

export interface FormatChoice {
  mode: Mode;
  video: string;
  audio: string;
}

const STORAGE_KEY = "loado.format";
const DEFAULT_CHOICE: FormatChoice = { mode: "video", video: "best", audio: "mp3" };

export function loadChoice(): FormatChoice {
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    if (raw) return { ...DEFAULT_CHOICE, ...(JSON.parse(raw) as Partial<FormatChoice>) };
  } catch {
    /* storage unavailable */
  }
  return DEFAULT_CHOICE;
}

export function saveChoice(choice: FormatChoice): void {
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(choice));
  } catch {
    /* storage unavailable */
  }
}

/** The remembered option if this video offers it, otherwise the first. */
export function pick(options: FormatOption[], key: string): FormatOption {
  return options.find((o) => o.key === key) ?? options[0];
}
