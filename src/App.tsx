import { getCurrentWebview } from "@tauri-apps/api/webview";
import { listen } from "@tauri-apps/api/event";
import { Upload } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { ContextMenuHost, DialogHost, Toasts } from "@/components/overlays";
import { ScrollContext } from "@/components/TrackList";
import { FullscreenPlayer } from "@/layouts/FullscreenPlayer";
import { PlayerBar } from "@/layouts/PlayerBar";
import { RightPanel } from "@/layouts/RightPanel";
import { Sidebar } from "@/layouts/Sidebar";
import { TitleBar } from "@/layouts/TitleBar";
import { checkForUpdate } from "@/features/updater";
import { api, errorMessage } from "@/lib/api";
import { ArtistPage } from "@/pages/Artist";
import { AlbumPage, DownloadsPage, LikedPage, MixPage, PlaylistPage, RecentPage } from "@/pages/collections";
import { HomePage } from "@/pages/Home";
import { LibraryPage } from "@/pages/Library";
import { LyricsPage } from "@/pages/Lyrics";
import { SearchPage } from "@/pages/Search";
import { SettingsPage } from "@/pages/Settings";
import { StatsPage } from "@/pages/Stats";
import { TransfersPage } from "@/pages/Transfers";
import { usePlayer } from "@/stores/player";
import { toast, useUi, type Route } from "@/stores/ui";

function Page({ route }: { route: Route }) {
  switch (route.name) {
    case "home":
      return <HomePage />;
    case "search":
      return <SearchPage query={route.query ?? ""} />;
    case "library":
      return <LibraryPage tab={route.tab} />;
    case "liked":
      return <LikedPage />;
    case "recent":
      return <RecentPage />;
    case "album":
      return <AlbumPage id={route.id} />;
    case "artist":
      return <ArtistPage id={route.id} />;
    case "playlist":
      return <PlaylistPage id={route.id} />;
    case "mix":
      return <MixPage id={route.id} />;
    case "stats":
      return <StatsPage />;
    case "lyrics":
      return <LyricsPage />;
    case "transfers":
      return <TransfersPage />;
    case "downloads":
      return <DownloadsPage />;
    case "settings":
      return <SettingsPage section={route.section} />;
  }
}

function useGlobalShortcuts() {
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const target = e.target as HTMLElement;
      const typing = target.matches("input, textarea, select, [contenteditable=true]");
      const p = usePlayer.getState();
      const ui = useUi.getState();
      const ctrl = e.ctrlKey || e.metaKey;
      if (e.key === " " && !typing && !target.matches("button, [role=menuitem]")) {
        e.preventDefault();
        p.toggle();
      } else if (ctrl && e.key === "ArrowRight" && !typing) {
        e.preventDefault();
        p.next();
      } else if (ctrl && e.key === "ArrowLeft" && !typing) {
        e.preventDefault();
        p.previous();
      } else if (ctrl && (e.key === "ArrowUp" || e.key === "ArrowDown")) {
        e.preventDefault();
        const v = p.state?.volume ?? 0.7;
        p.setVolume(Math.max(0, Math.min(1, v + (e.key === "ArrowUp" ? 0.1 : -0.1))));
      } else if (ctrl && e.key.toLowerCase() === "s" && !typing) {
        e.preventDefault();
        p.toggleShuffle();
      } else if (ctrl && e.key.toLowerCase() === "r" && !typing) {
        e.preventDefault();
        p.cycleRepeat();
      } else if (e.altKey && e.key === "ArrowLeft") {
        e.preventDefault();
        ui.back();
      } else if (e.altKey && e.key === "ArrowRight") {
        e.preventDefault();
        ui.forward();
      }
    };
    // Mouse back/forward buttons.
    const onMouse = (e: MouseEvent) => {
      if (e.button === 3) useUi.getState().back();
      if (e.button === 4) useUi.getState().forward();
    };
    window.addEventListener("keydown", onKey);
    window.addEventListener("mouseup", onMouse);
    return () => {
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("mouseup", onMouse);
    };
  }, []);
}

/** Import files dropped from the OS (Explorer) onto the window. */
function useFileDrop() {
  const [over, setOver] = useState(false);
  useEffect(() => {
    const importPaths = (paths: string[]) => {
      if (!paths.length) return;
      api
        .importPaths(paths)
        .then(() => toast(`Importing ${paths.length === 1 ? "1 item" : `${paths.length} items`}…`))
        .catch((e) => toast(errorMessage(e), "error"));
    };
    const un = getCurrentWebview().onDragDropEvent((e) => {
      if (e.payload.type === "enter" || e.payload.type === "over") setOver(true);
      else if (e.payload.type === "leave") setOver(false);
      else if (e.payload.type === "drop") {
        setOver(false);
        importPaths(e.payload.paths);
      }
    });
    // Files passed to a second app instance ("Open with Musictify").
    const un2 = listen<string[]>("app://open-files", (e) => importPaths(e.payload));
    return () => {
      un.then((f) => f());
      un2.then((f) => f());
    };
  }, []);
  return over;
}

export function App() {
  const route = useUi((s) => s.route);
  const index = useUi((s) => s.index);
  const sidebarWidth = useUi((s) => (s.sidebarCollapsed ? 72 : s.sidebarWidth));
  const { accentColor, theme, reduceMotion } = useUi();
  const scrollRef = useRef<HTMLDivElement>(null);
  const dropping = useFileDrop();
  useGlobalShortcuts();

  // Quiet update check shortly after start; development builds have nothing to update to.
  useEffect(() => {
    if (!import.meta.env.PROD) return;
    const id = window.setTimeout(() => checkForUpdate(false), 8000);
    return () => window.clearTimeout(id);
  }, []);

  useEffect(() => {
    const root = document.documentElement;
    root.dataset.theme = theme;
    root.dataset.reduceMotion = String(reduceMotion);
    root.style.setProperty("--mt-accent", accentColor);
    root.style.setProperty("--mt-accent-hover", `color-mix(in srgb, ${accentColor} 80%, white)`);
  }, [accentColor, theme, reduceMotion]);

  // New page → scroll to top (history entries are distinct by index).
  useEffect(() => {
    scrollRef.current?.scrollTo({ top: 0 });
  }, [index, route]);

  return (
    <div className="flex h-full flex-col bg-canvas" style={{ "--sidebar-w": `${sidebarWidth}px` } as React.CSSProperties} onContextMenu={(e) => e.preventDefault()}>
      <TitleBar />
      <div className="relative flex min-h-0 flex-1 gap-2 px-2">
        <Sidebar />
        <main className="relative min-w-0 flex-1 overflow-hidden rounded-[var(--radius-panel)] bg-surface">
          <ScrollContext.Provider value={scrollRef}>
            <div ref={scrollRef} className="scroll-area h-full">
              <div key={index} className="page-in min-h-full">
                <Page route={route} />
              </div>
            </div>
          </ScrollContext.Provider>
        </main>
        <RightPanel />
      </div>
      <PlayerBar />
      <FullscreenPlayer />
      <ContextMenuHost />
      <DialogHost />
      <Toasts />
      {dropping && (
        <div className="pointer-events-none fixed inset-2 z-[70] flex items-center justify-center rounded-xl border-2 border-dashed border-accent bg-black/70 fade-only">
          <div className="text-center">
            <Upload size={48} className="mx-auto mb-3 text-accent" />
            <div className="text-2xl font-bold">Drop to add to your library</div>
            <div className="mt-1 text-sm text-muted">Files and folders are referenced in place, not copied.</div>
          </div>
        </div>
      )}
    </div>
  );
}
