import { describe, expect, it, test } from "vitest";
import {
  fileName,
  formatBytes,
  formatCount,
  formatClock,
  formatDate,
  formatDuration,
  formatPercent,
  formatSpeed,
  formatSection,
  formatWhen,
  qualityLabel,
  shortUrl,
} from "./format";

describe("formatDuration", () => {
  it("formats minutes and hours", () => {
    expect(formatDuration(19)).toBe("0:19");
    expect(formatDuration(75)).toBe("1:15");
    expect(formatDuration(635)).toBe("10:35");
    expect(formatDuration(3723)).toBe("1:02:03");
  });
  it("hides missing or invalid durations", () => {
    expect(formatDuration(null)).toBeNull();
    expect(formatDuration(0)).toBeNull();
    expect(formatDuration(Number.NaN)).toBeNull();
  });
});

describe("formatCount", () => {
  it("uses German compact notation", () => {
    // Intl puts a non-breaking space before the unit, which keeps it on one line.
    expect(formatCount(1_234_567)).toBe("1,2 Mio.");
    expect(formatCount(950)).toBe("950");
    expect(formatCount(null)).toBeNull();
  });
});

describe("formatDate", () => {
  it("formats ISO dates in German", () => {
    expect(formatDate("2014-11-10")).toBe("10. Nov. 2014");
    expect(formatDate("nope")).toBeNull();
    expect(formatDate(null)).toBeNull();
  });
});

describe("formatSection", () => {
  it("formats clip ranges", () => {
    expect(formatSection({ start: 80, end: 125 })).toBe("1:20–2:05");
    expect(formatSection({ start: 0, end: 30 })).toBe("0:00–0:30");
    expect(formatSection({ start: 80, end: null })).toBe("ab 1:20");
    expect(formatSection({ start: 3600, end: 3723 })).toBe("1:00:00–1:02:03");
    expect(formatSection(null)).toBeNull();
  });
});

describe("formatWhen", () => {
  const now = new Date(2026, 10, 11, 18, 0);
  it("uses today / yesterday / date", () => {
    expect(formatWhen(new Date(2026, 10, 11, 16, 2).getTime(), now)).toBe("Heute, 16:02");
    expect(formatWhen(new Date(2026, 10, 10, 9, 12).getTime(), now)).toBe("Gestern, 09:12");
    expect(formatWhen(new Date(2026, 10, 3, 12, 0).getTime(), now)).toBe("3. Nov. 2026");
    expect(formatWhen(null, now)).toBeNull();
  });
});

describe("qualityLabel", () => {
  it("labels common qualities", () => {
    expect(qualityLabel(4320)).toBe("8K");
    expect(qualityLabel(2160)).toBe("4K");
    expect(qualityLabel(1440)).toBe("1440p");
    expect(qualityLabel(720)).toBe("720p");
  });
});

describe("formatBytes / formatSpeed / formatPercent", () => {
  it("formats sizes in German", () => {
    expect(formatBytes(0)).toBe("0 B");
    expect(formatBytes(999)).toBe("999 B");
    expect(formatBytes(1_536_000)).toBe("1,5 MB");
    expect(formatBytes(743_212_891)).toBe("743 MB");
    expect(formatBytes(2_100_000_000)).toBe("2,1 GB");
    expect(formatBytes(null)).toBeNull();
    expect(formatSpeed(5_200_000)).toBe("5,2 MB/s");
  });
  it("floors percentages and clamps", () => {
    expect(formatPercent(0.4299)).toBe("42 %");
    expect(formatPercent(1.2)).toBe("100 %");
    expect(formatPercent(null)).toBeNull();
  });
  it("extracts file names", () => {
    expect(fileName("C:\\Users\\me\\Downloads\\Me at the zoo.mkv")).toBe("Me at the zoo.mkv");
    expect(fileName("/home/me/a.mp3")).toBe("a.mp3");
    expect(fileName(null)).toBeNull();
  });
});

describe("shortUrl", () => {
  it("strips scheme and www and truncates", () => {
    expect(shortUrl("https://www.youtube.com/watch?v=abc")).toBe("youtube.com/watch?v=abc");
    expect(shortUrl("https://www.tiktok.com/@user/video/1234567890123456789", 20)).toBe("tiktok.com/@user/vi…");
  });
});

test("formatClock", () => {
  expect([0, 9.99, 75.4, 3725].map((s) => formatClock(s))).toEqual(["0:00", "0:09", "1:15", "1:02:05"]);
  expect([0, 75.4, 3600.05, NaN].map((s) => formatClock(s, true))).toEqual(["0:00,00", "1:15,40", "1:00:00,05", "0:00,00"]);
});
