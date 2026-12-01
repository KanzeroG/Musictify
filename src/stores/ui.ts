import { create } from "zustand";
import { api } from "@/lib/api";

export type Route =
  | { name: "home" }
  | { name: "search"; query?: string }
  | { name: "library"; tab?: LibraryTab }
  | { name: "liked" }
  | { name: "recent" }
  | { name: "album"; id: string }
  | { name: "artist"; id: string }
  | { name: "playlist"; id: string }
  | { name: "mix"; id: string }
  | { name: "stats" }
  | { name: "lyrics" }
  | { name: "transfers" }
  | { name: "downloads" }
  | { name: "settings"; section?: string };

export type LibraryTab = "songs" | "albums" | "artists" | "playlists";

export type ToastKind = "info" | "error" | "warning";
export interface Toast {
  /** Set briefly before removal so the toast can animate out. */
  leaving?: boolean;
  id: number;
  message: string;
  kind: ToastKind;
}

export interface MenuItem {
  label: string;
  icon?: React.ComponentType<{ size?: number; className?: string }>;
  onSelect?: () => void;
  danger?: boolean;
  disabled?: boolean;
  submenu?: MenuItem[];
  separator?: boolean;
}

export interface ContextMenuState {
  x: number;
  y: number;
  items: MenuItem[];
}

export type RightPanel = "nowPlaying" | "queue";

interface UiStore {
  history: Route[];
  index: number;
  route: Route;
  navigate: (r: Route, opts?: { replace?: boolean }) => void;
  back: () => void;
  forward: () => void;

  sidebarWidth: number;
  sidebarCollapsed: boolean;
  rightPanel: RightPanel | null;
  rightPanelWidth: number;
  fullscreenPlayer: boolean;
  setSidebarWidth: (w: number) => void;
  setSidebarCollapsed: (c: boolean) => void;
  toggleRightPanel: (p: RightPanel) => void;
  setRightPanelWidth: (w: number) => void;
  setFullscreenPlayer: (v: boolean) => void;

  accentColor: string;
  dynamicColors: boolean;
  reduceMotion: boolean;
  theme: "dark" | "light";
  setAppearance: (p: Partial<Pick<UiStore, "accentColor" | "dynamicColors" | "reduceMotion" | "theme">>) => void;

  toasts: Toast[];
  menu: ContextMenuState | null;
  openMenu: (m: ContextMenuState) => void;
  closeMenu: () => void;
}

export const DEFAULT_ACCENT = "#2ee6a6";

const persist = (key: string, value: unknown) => {
  api.setSetting(key, value).catch(() => {});
};

const sameRoute = (a: Route, b: Route) => JSON.stringify(a) === JSON.stringify(b);

export const useUi = create<UiStore>((set, get) => ({
  history: [{ name: "home" }],
  index: 0,
  route: { name: "home" },
  navigate: (r, opts) => {
    const { history, index, route } = get();
    if (sameRoute(r, route)) return;
    if (opts?.replace) {
      const h = history.slice();
      h[index] = r;
      set({ history: h, route: r });
      return;
    }
    const h = history.slice(0, index + 1);
    h.push(r);
    // Keep history bounded.
    const trimmed = h.slice(-100);
    set({ history: trimmed, index: trimmed.length - 1, route: r });
  },
  back: () => {
    const { history, index } = get();
    if (index > 0) set({ index: index - 1, route: history[index - 1] });
  },
  forward: () => {
    const { history, index } = get();
    if (index < history.length - 1) set({ index: index + 1, route: history[index + 1] });
  },

  sidebarWidth: 300,
  sidebarCollapsed: false,
  rightPanel: "nowPlaying",
  rightPanelWidth: 320,
  fullscreenPlayer: false,
  setSidebarWidth: (w) => {
    set({ sidebarWidth: w });
    persist("ui.sidebarWidth", w);
  },
  setSidebarCollapsed: (c) => {
    set({ sidebarCollapsed: c });
    persist("ui.sidebarCollapsed", c);
  },
  toggleRightPanel: (p) => {
    const next = get().rightPanel === p ? null : p;
    set({ rightPanel: next });
    persist("ui.nowPlayingVisible", next);
  },
  setRightPanelWidth: (w) => {
    set({ rightPanelWidth: w });
    persist("ui.nowPlayingWidth", w);
  },
  setFullscreenPlayer: (v) => set({ fullscreenPlayer: v }),

  accentColor: DEFAULT_ACCENT,
  dynamicColors: true,
  reduceMotion: false,
  theme: "dark",
  setAppearance: (p) => {
    set(p);
    if (p.accentColor !== undefined) persist("app.accentColor", p.accentColor);
    if (p.dynamicColors !== undefined) persist("app.dynamicColors", p.dynamicColors);
    if (p.reduceMotion !== undefined) persist("app.reduceMotion", p.reduceMotion);
    if (p.theme !== undefined) persist("app.theme", p.theme);
  },

  toasts: [],
  menu: null,
  openMenu: (m) => set({ menu: m }),
  closeMenu: () => set({ menu: null }),
}));

let toastId = 0;

export function toast(message: string, kind: ToastKind = "info") {
  // Never stack identical messages (e.g. repeated errors).
  if (useUi.getState().toasts.some((t) => t.message === message && !t.leaving)) return;
  const id = ++toastId;
  useUi.setState((s) => ({ toasts: [...s.toasts.slice(-2), { id, message, kind }] }));
  const visibleMs = kind === "error" ? 6000 : 3200;
  setTimeout(() => useUi.setState((s) => ({ toasts: s.toasts.map((t) => (t.id === id ? { ...t, leaving: true } : t)) })), visibleMs);
  setTimeout(() => useUi.setState((s) => ({ toasts: s.toasts.filter((t) => t.id !== id) })), visibleMs + 160);
}

/** Load persisted UI preferences. */
export async function loadUiSettings() {
  try {
    const s = await api.settings();
    const patch: Partial<UiStore> = {};
    if (typeof s["ui.sidebarWidth"] === "number") patch.sidebarWidth = s["ui.sidebarWidth"];
    if (typeof s["ui.sidebarCollapsed"] === "boolean") patch.sidebarCollapsed = s["ui.sidebarCollapsed"];
    if ("ui.nowPlayingVisible" in s) {
      const v = s["ui.nowPlayingVisible"];
      patch.rightPanel = v === "queue" || v === "nowPlaying" ? v : null;
    }
    if (typeof s["ui.nowPlayingWidth"] === "number") patch.rightPanelWidth = s["ui.nowPlayingWidth"];
    if (typeof s["app.accentColor"] === "string") patch.accentColor = s["app.accentColor"];
    if (typeof s["app.dynamicColors"] === "boolean") patch.dynamicColors = s["app.dynamicColors"];
    if (typeof s["app.reduceMotion"] === "boolean") patch.reduceMotion = s["app.reduceMotion"];
    if (s["app.theme"] === "light" || s["app.theme"] === "dark") patch.theme = s["app.theme"];
    useUi.setState(patch);
  } catch {
    // Defaults are fine.
  }
}
