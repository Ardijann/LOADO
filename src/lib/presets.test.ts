import { describe, expect, it } from "vitest";
import { pick, presetLabel, videoOptions } from "./presets";
import type { MediaInfo } from "./types";

function info(over: Partial<MediaInfo>): MediaInfo {
  return {
    id: "x",
    url: "https://youtube.com/watch?v=x",
    platform: "youtube",
    title: "T",
    uploader: null,
    duration: null,
    thumbnail: null,
    viewCount: null,
    likeCount: null,
    uploadDate: null,
    width: null,
    height: null,
    qualities: [],
    best: null,
    compatibleQuality: null,
    hasVideo: true,
    hasAudio: true,
    chapters: [],
    ...over,
  };
}

describe("videoOptions", () => {
  it("offers best, compatible and lower qualities down to 360p", () => {
    const opts = videoOptions(
      info({
        qualities: [2160, 1440, 1080, 720, 480, 360, 240, 144],
        best: { quality: 2160, fps: 60, hdr: false },
        compatibleQuality: 1080,
      }),
    );
    expect(opts.map((o) => `${o.key}:${o.badge ?? ""}`)).toEqual([
      "best:4K",
      "compatible:1080p",
      "1440:",
      "720:",
      "480:",
      "360:",
    ]);
    expect(opts[3].preset).toEqual({ kind: "quality", quality: 720 });
  });

  it("hides compatible when there is no H.264 version", () => {
    const opts = videoOptions(info({ qualities: [1080], best: { quality: 1080, fps: 30, hdr: false } }));
    expect(opts.map((o) => o.key)).toEqual(["best"]);
  });

  it("keeps one low quality if nothing reaches 360p", () => {
    const opts = videoOptions(
      info({ qualities: [240, 144], best: { quality: 240, fps: 15, hdr: false }, compatibleQuality: 240 }),
    );
    expect(opts.map((o) => o.key)).toEqual(["best", "compatible", "144"]);
  });

  it("skips a quality that equals the compatible one", () => {
    const opts = videoOptions(
      info({ qualities: [576], best: { quality: 576, fps: null, hdr: false }, compatibleQuality: 576 }),
    );
    expect(opts.map((o) => o.key)).toEqual(["best", "compatible"]);
  });
});

describe("pick / presetLabel", () => {
  it("falls back to the first option", () => {
    const opts = videoOptions(info({ qualities: [720], best: { quality: 720, fps: 30, hdr: false } }));
    expect(pick(opts, "1080").key).toBe("best");
  });
  it("labels presets", () => {
    expect(presetLabel({ kind: "quality", quality: 2160 })).toBe("4K");
    expect(presetLabel({ kind: "mp3" })).toBe("MP3");
  });
});
