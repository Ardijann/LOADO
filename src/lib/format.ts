const LOCALE = "de-DE";

/** 75 → "1:15", 3723 → "1:02:03" */
export function formatDuration(seconds: number | null | undefined): string | null {
  if (seconds == null || !Number.isFinite(seconds) || seconds <= 0) return null;
  const total = Math.round(seconds);
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = total % 60;
  const ss = String(s).padStart(2, "0");
  return h > 0 ? `${h}:${String(m).padStart(2, "0")}:${ss}` : `${m}:${ss}`;
}

const compact = new Intl.NumberFormat(LOCALE, { notation: "compact", maximumFractionDigits: 1 });

/** 1234567 → "1,2 Mio." */
export function formatCount(n: number | null | undefined): string | null {
  if (n == null || !Number.isFinite(n)) return null;
  return compact.format(n);
}

const dateFmt = new Intl.DateTimeFormat(LOCALE, { day: "numeric", month: "short", year: "numeric" });

/** "2014-11-10" → "10. Nov. 2014" */
export function formatDate(iso: string | null | undefined): string | null {
  if (!iso || !/^\d{4}-\d{2}-\d{2}$/.test(iso)) return null;
  const [y, m, d] = iso.split("-").map(Number);
  return dateFmt.format(new Date(y, m - 1, d));
}

const timeFmt = new Intl.DateTimeFormat(LOCALE, { hour: "2-digit", minute: "2-digit" });

/** Timestamp → "Heute, 16:02" / "Gestern, 09:12" / "3. Nov. 2026" */
export function formatWhen(ms: number | null | undefined, now: Date = new Date()): string | null {
  if (ms == null || !Number.isFinite(ms)) return null;
  const d = new Date(ms);
  const startOfToday = new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime();
  if (ms >= startOfToday) return `Heute, ${timeFmt.format(d)}`;
  if (ms >= startOfToday - 86_400_000) return `Gestern, ${timeFmt.format(d)}`;
  return dateFmt.format(d);
}

/** { start: 80, end: 125 } → "1:20–2:05" */
export function formatSection(section: { start: number; end: number | null } | null | undefined): string | null {
  if (!section) return null;
  const clock = (s: number) => formatDuration(Math.max(s, 0.001)) ?? "0:00";
  const start = section.start < 0.5 ? "0:00" : clock(section.start);
  return section.end == null ? `ab ${start}` : `${start}–${clock(section.end)}`;
}

/** 2160 → "4K", 1080 → "1080p" */
export function qualityLabel(q: number): string {
  if (q >= 4320) return "8K";
  if (q >= 2160) return "4K";
  return `${q}p`;
}

const UNITS = ["B", "KB", "MB", "GB", "TB"];

/** 1536000 → "1,5 MB" */
export function formatBytes(bytes: number | null | undefined): string | null {
  if (bytes == null || !Number.isFinite(bytes) || bytes < 0) return null;
  let v = bytes;
  let u = 0;
  while (v >= 1000 && u < UNITS.length - 1) {
    v /= 1000;
    u++;
  }
  const digits = u === 0 || v >= 100 ? 0 : 1;
  return `${v.toLocaleString(LOCALE, { maximumFractionDigits: digits, minimumFractionDigits: digits })} ${UNITS[u]}`;
}

/** 5_200_000 → "5,2 MB/s" */
export function formatSpeed(bytesPerSecond: number | null | undefined): string | null {
  const b = formatBytes(bytesPerSecond);
  return b ? `${b}/s` : null;
}

/** 0.4237 → "42 %" */
export function formatPercent(fraction: number | null | undefined): string | null {
  if (fraction == null || !Number.isFinite(fraction)) return null;
  return `${Math.floor(Math.min(1, Math.max(0, fraction)) * 100)} %`;
}

/** File name from a Windows or POSIX path. */
export function fileName(path: string | null | undefined): string | null {
  if (!path) return null;
  return path.split(/[\\/]/).pop() || null;
}

/** Shortened link for compact display: "youtube.com/watch?v=abc…" */
export function shortUrl(url: string, max = 48): string {
  const s = url.replace(/^https?:\/\//, "").replace(/^www\./, "");
  return s.length > max ? `${s.slice(0, max - 1)}…` : s;
}

/** A place in a video: 75.4 → "1:15", with `exact` "1:15,40". */
export function formatClock(seconds: number, exact = false): string {
  const hundredths = Math.max(0, Math.floor(seconds * 100 + 0.001)) || 0;
  const pad = (n: number) => `${n}`.padStart(2, "0");
  const minutes = Math.floor(hundredths / 6000);
  const start = minutes < 60 ? `${minutes}` : `${Math.floor(minutes / 60)}:${pad(minutes % 60)}`;
  const end = pad(Math.floor(hundredths / 100) % 60);
  return exact ? `${start}:${end},${pad(hundredths % 100)}` : `${start}:${end}`;
}
