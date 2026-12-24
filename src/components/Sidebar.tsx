import { ArrowDownToLine, History, Settings, type LucideIcon } from "lucide-react";

export type View = "download" | "history" | "settings";

const ITEMS: { id: View; label: string; icon: LucideIcon }[] = [
  { id: "download", label: "Download", icon: ArrowDownToLine },
  { id: "history", label: "Verlauf", icon: History },
  { id: "settings", label: "Einstellungen", icon: Settings },
];

export function Logo() {
  return (
    <div className="grid size-8 place-items-center rounded-[10px] bg-gradient-to-br from-accent to-[#9b6bff] text-white shadow-sm">
      <ArrowDownToLine className="size-[18px]" strokeWidth={2.5} />
    </div>
  );
}

export function Sidebar({
  view,
  onChange,
  activeDownloads,
  version,
}: {
  view: View;
  onChange: (v: View) => void;
  activeDownloads: number;
  version: string | null;
}) {
  return (
    <aside className="flex w-[216px] shrink-0 flex-col border-r border-border bg-sidebar px-3 pt-5 pb-4">
      <div className="flex items-center gap-2.5 px-2 pb-7">
        <Logo />
        <span className="font-display text-[17px] font-bold tracking-tight">LOADO</span>
      </div>

      <nav className="flex flex-col gap-0.5" aria-label="Hauptnavigation">
        {ITEMS.map(({ id, label, icon: Icon }) => {
          const active = id === view;
          const badge = id === "download" && activeDownloads > 0 ? activeDownloads : null;
          return (
            <button
              key={id}
              onClick={() => onChange(id)}
              aria-current={active ? "page" : undefined}
              className={`flex h-9 items-center gap-3 rounded-lg px-2.5 text-left text-sm transition-colors ${
                active
                  ? "bg-surface font-medium text-text shadow-[0_1px_2px_rgb(0_0_0/0.06)]"
                  : "text-muted hover:bg-surface/60 hover:text-text"
              }`}
            >
              <Icon className="size-[18px]" strokeWidth={active ? 2.2 : 1.8} />
              <span className="flex-1">{label}</span>
              {badge && (
                <span
                  className="min-w-5 rounded-full bg-accent px-1.5 text-center text-[11px] leading-5 font-semibold text-accent-fg tabular-nums"
                  aria-label={`${badge} aktive Downloads`}
                >
                  {badge}
                </span>
              )}
            </button>
          );
        })}
      </nav>

      <div className="mt-auto px-2.5 text-[11px] text-faint">{version ? `Version ${version}` : null}</div>
    </aside>
  );
}
