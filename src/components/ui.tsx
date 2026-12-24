import { Scissors, Sparkles, type LucideIcon } from "lucide-react";
import type { ReactNode } from "react";
import type { Platform } from "../lib/types";
import { PlatformIcon } from "./PlatformIcon";

/** Pill-shaped single choice (e.g. Video/Audio, theme). */
export function Segmented<T extends string>({
  value,
  options,
  onChange,
  label,
}: {
  value: T;
  options: { value: T; label: string; icon?: LucideIcon; disabled?: boolean }[];
  onChange: (v: T) => void;
  label: string;
}) {
  return (
    <div role="radiogroup" aria-label={label} className="flex shrink-0 rounded-lg bg-surface-2 p-0.5">
      {options.map(({ value: v, label: l, icon: Icon, disabled }) => (
        <button
          key={v}
          type="button"
          role="radio"
          aria-checked={value === v}
          disabled={disabled}
          onClick={() => onChange(v)}
          className={`flex h-8 items-center gap-1.5 rounded-md px-3 text-sm font-medium transition-colors disabled:cursor-not-allowed disabled:opacity-40 ${
            value === v ? "bg-surface text-text shadow-[0_1px_2px_rgb(0_0_0/0.08)]" : "text-muted hover:text-text"
          }`}
        >
          {Icon && <Icon className="size-4" aria-hidden="true" />}
          {l}
        </button>
      ))}
    </div>
  );
}

export function Toggle({ checked, onChange, label }: { checked: boolean; onChange: (v: boolean) => void; label: string }) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={label}
      onClick={() => onChange(!checked)}
      className={`relative h-6 w-11 shrink-0 rounded-full transition-colors ${checked ? "bg-accent" : "bg-border"}`}
    >
      <span
        className={`absolute top-0.5 left-0.5 size-5 rounded-full bg-white shadow transition-transform ${
          checked ? "translate-x-5" : ""
        }`}
      />
    </button>
  );
}

export function IconButton({
  label,
  onClick,
  children,
  tone = "default",
  disabled,
}: {
  label: string;
  onClick: () => void;
  children: ReactNode;
  tone?: "default" | "primary";
  disabled?: boolean;
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      title={label}
      aria-label={label}
      disabled={disabled}
      className={`flex h-8 items-center gap-1.5 rounded-lg px-2.5 text-sm font-medium transition-colors disabled:pointer-events-none disabled:opacity-40 ${
        tone === "primary"
          ? "bg-accent-soft text-accent hover:bg-accent hover:text-accent-fg"
          : "text-muted hover:bg-surface-2 hover:text-text"
      }`}
    >
      {children}
    </button>
  );
}

export function Button({
  children,
  onClick,
  variant = "secondary",
  disabled,
  label,
}: {
  children: ReactNode;
  onClick: () => void;
  variant?: "primary" | "secondary" | "danger";
  disabled?: boolean;
  /** Accessible name when the visible text alone is ambiguous. */
  label?: string;
}) {
  const styles = {
    primary: "bg-accent text-accent-fg hover:bg-accent-hover",
    secondary: "border border-border bg-surface text-text hover:bg-surface-2",
    danger: "bg-danger text-white hover:opacity-90",
  }[variant];
  return (
    <button
      type="button"
      onClick={onClick}
      disabled={disabled}
      aria-label={label}
      className={`flex h-9 shrink-0 items-center justify-center gap-2 rounded-xl px-3.5 text-sm font-semibold transition-colors disabled:opacity-50 ${styles}`}
    >
      {children}
    </button>
  );
}

/** Marks downloads that an AI started. */
export function AiBadge({ client }: { client?: string }) {
  // Before version 2 only Claude could start downloads.
  const name = client ?? "Claude";
  return (
    <span
      title={`Gestartet über: ${name}`}
      className="inline-flex shrink-0 items-center gap-1 rounded-md bg-claude-soft px-1.5 py-px text-[11px] font-semibold text-claude"
    >
      <Sparkles className="size-3" aria-hidden="true" />
      {name}
    </span>
  );
}

/** Marks clips (only part of the video was downloaded). */
export function SectionBadge({ label }: { label: string }) {
  return (
    <span title="Nur dieser Teil des Videos" className="inline-flex shrink-0 items-center gap-1 rounded-md bg-surface-2 px-1.5 py-px text-[11px] font-semibold text-muted">
      <Scissors className="size-3" aria-hidden="true" />
      {label}
    </span>
  );
}

/** Video thumbnail with platform-icon fallback. */
export function Thumb({ src, platform, className = "w-24" }: { src: string | null; platform: Platform; className?: string }) {
  return (
    <div className={`relative aspect-video shrink-0 overflow-hidden rounded-lg bg-surface-2 ${className}`}>
      {src ? (
        <img src={src} alt="" referrerPolicy="no-referrer" className="size-full object-cover" draggable={false} />
      ) : (
        <div className="grid size-full place-items-center">
          <PlatformIcon platform={platform} className="size-6 opacity-60" />
        </div>
      )}
    </div>
  );
}
