import { Globe } from "lucide-react";
import type { ReactNode } from "react";
import type { Platform } from "../lib/types";

export const PLATFORM_NAMES: Record<Platform, string> = {
  youtube: "YouTube",
  tiktok: "TikTok",
  instagram: "Instagram",
  x: "X",
  facebook: "Facebook",
  reddit: "Reddit",
  vimeo: "Vimeo",
  twitch: "Twitch",
  soundcloud: "SoundCloud",
  other: "Andere Seite",
};

/** Simple marks in the platforms' colors. */
const MARKS: Record<Exclude<Platform, "other">, ReactNode> = {
  youtube: (
    <>
      <rect x="1.5" y="4.5" width="21" height="15" rx="4.5" fill="#FF0033" />
      <path d="M10 8.9v6.2l5.4-3.1z" fill="#fff" />
    </>
  ),
  tiktok: (
    <path
      d="M15.2 2.5c.4 2.5 2 4.1 4.8 4.4v3.2a8 8 0 0 1-4.7-1.5v6.6a6 6 0 1 1-6-6c.4 0 .7 0 1 .1v3.3a2.8 2.8 0 1 0 1.8 2.6V2.5z"
      fill="currentColor"
    />
  ),
  instagram: (
    <>
      <rect x="2" y="2" width="20" height="20" rx="6" fill="#E1306C" />
      <rect x="5.5" y="5.5" width="13" height="13" rx="4" fill="none" stroke="#fff" strokeWidth="1.7" />
      <circle cx="12" cy="12" r="3" fill="none" stroke="#fff" strokeWidth="1.7" />
      <circle cx="15.8" cy="8.2" r="1" fill="#fff" />
    </>
  ),
  x: <path d="M4 3.5h4.6l4 5.6 4.9-5.6H20l-6.2 7.2L20.5 20.500h-4.600l-4.4-6.1-5.3 6.100H3.700l6.6-7.700z" fill="currentColor" />,
  facebook: (
    <>
      <circle cx="12" cy="12" r="10.5" fill="#0866FF" />
      <path d="M13.4 22v-7.600h2.500l.5-3h-3V9.500c0-.9.4-1.6 1.7-1.600h1.400V5.300c-.7-.1-1.5-.2-2.2-.2-2.3 0-3.8 1.4-3.8 3.900v2.400H7.900v3h2.600V22z" fill="#fff" />
    </>
  ),
  reddit: (
    <>
      <circle cx="12" cy="12" r="10.5" fill="#FF4500" />
      <ellipse cx="12" cy="13.2" rx="6.2" ry="4.4" fill="#fff" />
      <circle cx="9.7" cy="12.6" r="1.1" fill="#FF4500" />
      <circle cx="14.3" cy="12.6" r="1.1" fill="#FF4500" />
    </>
  ),
  vimeo: (
    <>
      <rect x="2" y="2" width="20" height="20" rx="5" fill="#17A7DB" />
      <path d="m6 9.3 2-1.700c1.2-1 2.2-.7 2.7 1 .6 2.3.9 4.7 1.5 4.7.6 0 1.9-2.3 1.9-3.3 0-.8-.5-1-1.2-.7.7-2 2-3 3.4-2.9 1.3.1 1.7 1 1.5 2.5-.4 2.7-4.1 8-6.2 8-1.9 0-2.3-3.3-2.9-5.6-.3-1.2-.7-1.7-1.9-1z" fill="#fff" />
    </>
  ),
  twitch: (
    <>
      <path d="M4.5 2 2.5 6v13h4.700v3h2.700l3-3h3.700l5-5V2z" fill="#9146FF" />
      <path d="M5.7 4h13.800v9l-3 3h-4l-2.8 2.700V16H5.700z" fill="#fff" />
      <path d="M11 7.500h1.700v4.700H11zm4.3 0H17v4.700h-1.700z" fill="#9146FF" />
    </>
  ),
  soundcloud: (
    <>
      <rect x="2" y="2" width="20" height="20" rx="5" fill="#FF5500" />
      <path d="M5.5 12v4M7.7 10.500V16M9.9 9v7" stroke="#fff" strokeWidth="1.3" strokeLinecap="round" />
      <path d="M11.9 16V8.300c3-1 5 .7 5.3 2.9 1.5-.2 2.5.9 2.5 2.3 0 1.5-1 2.5-2.4 2.500z" fill="#fff" />
    </>
  ),
};

export function PlatformIcon({ platform, className = "size-4" }: { platform: Platform; className?: string }) {
  if (platform === "other") return <Globe className={className} aria-hidden="true" />;
  return (
    <svg viewBox="0 0 24 24" className={className} aria-hidden="true">
      {MARKS[platform]}
    </svg>
  );
}

/** The platform's name; for other sites their address. */
export function PlatformBadge({ platform, url }: { platform: Platform; url?: string }) {
  const site = platform === "other" && url ? url.replace(/^https?:\/\/(www\.)?/, "").split("/")[0] : null;
  return (
    <span className="inline-flex shrink-0 items-center gap-1.5 rounded-full bg-surface-2 py-0.5 pr-2.5 pl-1.5 text-xs font-medium text-text">
      <PlatformIcon platform={platform} className="size-3.5" />
      {site ?? PLATFORM_NAMES[platform]}
    </span>
  );
}
