import { getCurrentWindow } from "@tauri-apps/api/window";
import { ChevronLeft, ChevronRight, Cloud, CloudOff, HardDrive, Home, Loader2, Minus, Search, Settings, Square, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { cx, IconButton, Tooltip } from "@/components/ui";
import { api } from "@/lib/api";
import { activeJobs, useCloud } from "@/stores/cloud";
import { useLibrary } from "@/stores/library";
import { useUi } from "@/stores/ui";

const appWindow = getCurrentWindow();

export function TitleBar() {
  const { route, navigate, back, forward, index, history } = useUi();
  const scan = useLibrary((s) => s.scan);
  const [query, setQuery] = useState(route.name === "search" ? (route.query ?? "") : "");
  const inputRef = useRef<HTMLInputElement>(null);
  const [maximized, setMaximized] = useState(false);

  useEffect(() => {
    if (route.name === "search") setQuery(route.query ?? "");
  }, [route]);

  useEffect(() => {
    appWindow.isMaximized().then(setMaximized).catch(() => {});
    const un = appWindow.onResized(() => appWindow.isMaximized().then(setMaximized).catch(() => {}));
    return () => {
      un.then((f) => f());
    };
  }, []);

  // Ctrl+K / Ctrl+L focuses search, like browsers and desktop players.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && (e.key.toLowerCase() === "k" || e.key.toLowerCase() === "l")) {
        e.preventDefault();
        inputRef.current?.focus();
        inputRef.current?.select();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  const onSearch = (q: string) => {
    setQuery(q);
    navigate({ name: "search", query: q }, { replace: route.name === "search" });
  };

  return (
    <header data-tauri-drag-region className="flex h-16 shrink-0 items-center gap-2 pl-4" onDoubleClick={(e) => {
      if (e.target === e.currentTarget) appWindow.toggleMaximize();
    }}>
      <div data-tauri-drag-region className="flex w-[calc(var(--sidebar-w)-8px)] min-w-[56px] items-center gap-2">
        <img src="/musictify.webp" alt="Musictify" width={28} height={28} className="pointer-events-none" draggable={false} />
        <span data-tauri-drag-region className="hidden text-[15px] font-bold tracking-tight lg:inline">
          Musictify
        </span>
        <div className="ml-auto flex items-center gap-1">
          <IconButton label="Go back" tooltipSide="bottom" disabled={index === 0} onClick={back} className="bg-surface">
            <ChevronLeft size={20} />
          </IconButton>
          <IconButton label="Go forward" tooltipSide="bottom" disabled={index >= history.length - 1} onClick={forward} className="bg-surface">
            <ChevronRight size={20} />
          </IconButton>
        </div>
      </div>

      <div data-tauri-drag-region className="flex flex-1 items-center justify-center gap-2">
        <Tooltip label="Home" side="bottom">
          <button
            type="button"
            aria-label="Home"
            onClick={() => navigate({ name: "home" })}
            className={cx(
              "flex h-12 w-12 items-center justify-center rounded-full bg-surface-2 transition-transform hover:scale-105",
              route.name === "home" ? "text-fg" : "text-muted hover:text-fg",
            )}
          >
            <Home size={22} fill={route.name === "home" ? "currentColor" : "none"} />
          </button>
        </Tooltip>
        <label className="group flex h-12 w-full max-w-[480px] items-center gap-3 rounded-full bg-surface-2 px-3 ring-fg/80 transition-colors focus-within:ring-2 hover:bg-hover">
          <Search size={22} className="shrink-0 text-muted group-focus-within:text-fg" />
          <input
            ref={inputRef}
            value={query}
            onChange={(e) => onSearch(e.target.value)}
            onFocus={() => route.name !== "search" && navigate({ name: "search", query })}
            placeholder="What do you want to play?"
            aria-label="Search"
            className="w-full bg-transparent text-[15px] text-fg outline-none placeholder:text-muted"
            spellCheck={false}
          />
          {query && (
            <button type="button" aria-label="Clear search" className="text-muted hover:text-fg" onClick={() => onSearch("")}>
              <X size={20} />
            </button>
          )}
        </label>
      </div>

      <div className="flex items-center gap-1 pr-1">
        {scan && (
          <Tooltip label={`Scanning library… ${scan.processed}/${scan.total}`} side="bottom">
            <button type="button" aria-label="Cancel scan" onClick={() => api.cancelScan()} className="flex items-center gap-2 rounded-full px-3 py-1.5 text-xs text-muted hover:bg-hover hover:text-fg">
              <Loader2 size={14} className="animate-spin" />
              <span className="tabular">{scan.total ? Math.round((scan.processed / scan.total) * 100) : 0}%</span>
            </button>
          </Tooltip>
        )}
        <CloudIndicator />
        <IconButton label="Settings" tooltipSide="bottom" onClick={() => navigate({ name: "settings" })} active={route.name === "settings"}>
          <Settings size={18} />
        </IconButton>
      </div>

      <div className="flex h-full items-stretch">
        <WindowButton label="Minimize" onClick={() => appWindow.minimize()}>
          <Minus size={16} />
        </WindowButton>
        <WindowButton label={maximized ? "Restore" : "Maximize"} onClick={() => appWindow.toggleMaximize()}>
          {maximized ? <RestoreIcon /> : <Square size={13} />}
        </WindowButton>
        <WindowButton label="Close" danger onClick={() => appWindow.close()}>
          <X size={18} />
        </WindowButton>
      </div>
    </header>
  );
}

function WindowButton({ label, onClick, children, danger }: { label: string; onClick: () => void; children: React.ReactNode; danger?: boolean }) {
  return (
    <button
      type="button"
      aria-label={label}
      title={label}
      onClick={onClick}
      className={cx("flex w-12 items-center justify-center text-muted transition-colors hover:text-fg", danger ? "hover:bg-[#c42b1c] hover:text-white" : "hover:bg-hover")}
    >
      {children}
    </button>
  );
}

function RestoreIcon() {
  return (
    <svg width="13" height="13" viewBox="0 0 13 13" fill="none" stroke="currentColor" strokeWidth="1.2" aria-hidden>
      <rect x="1" y="3.5" width="8.5" height="8.5" rx="1" />
      <path d="M3.5 3.5V2a1 1 0 0 1 1-1H11a1 1 0 0 1 1 1v6.5a1 1 0 0 1-1 1H9.5" />
    </svg>
  );
}

/** Local / Cloud mode indicator with transfer activity. */
function CloudIndicator() {
  const status = useCloud((s) => s.status);
  const active = useCloud((s) => activeJobs(s.jobs).length);
  const syncing = useCloud((s) => s.syncing);
  const navigate = useUi((s) => s.navigate);
  const connected = !!status?.connected;
  const label = !status
    ? "Loading…"
    : !connected
      ? status.url
        ? "Cloud configured but this device has no token — reconnect in Settings → Cloud."
        : "Local Mode — your library is stored only on this device. Click to set up Cloud Mode."
      : active
        ? `Cloud Mode — ${active} transfer${active === 1 ? "" : "s"} in progress`
        : `Cloud Mode — ${status.lastSyncAt ? `synced ${new Date(status.lastSyncAt).toLocaleTimeString()}` : "connected"}`;
  const Icon = !connected ? (status?.url ? CloudOff : HardDrive) : active || syncing ? Loader2 : Cloud;
  return (
    <Tooltip label={label} side="bottom">
      <button
        type="button"
        aria-label={label}
        onClick={() => navigate(connected ? { name: "transfers" } : { name: "settings", section: "cloud" })}
        className={cx("flex h-8 items-center gap-1.5 rounded-full px-2.5 text-xs font-medium hover:bg-hover", connected ? "text-accent" : "text-muted hover:text-fg")}
      >
        <Icon size={15} className={active || syncing ? "animate-spin" : ""} />
        <span className="hidden xl:inline">{connected ? (active ? `${active}` : "Cloud") : "Local"}</span>
      </button>
    </Tooltip>
  );
}
