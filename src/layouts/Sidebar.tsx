import { useVirtualizer } from "@tanstack/react-virtual";
import { open as openDialog, save } from "@tauri-apps/plugin-dialog";
import {
  ArrowDownUp,
  BarChart3,
  Check,
  ChevronDown,
  ChevronRight,
  Clock3,
  Download,
  Folder,
  FolderPlus,
  Heart,
  Library,
  ListMusic,
  Music2,
  Pencil,
  Pin,
  Plus,
  Search,
  Trash2,
  Upload,
  X,
} from "lucide-react";
import { useMemo, useRef, useState } from "react";
import { useDialogs } from "@/components/overlays";
import { TRACK_DRAG_TYPE } from "@/components/TrackList";
import { Artwork, cx, IconButton, ResizeHandle, Tooltip } from "@/components/ui";
import { useAsync } from "@/hooks/useAsync";
import { api, errorMessage } from "@/lib/api";
import { plural } from "@/lib/format";
import type { AlbumSummary, ArtistSummary, Playlist } from "@/lib/types";
import { useCloud } from "@/stores/cloud";
import { useLibrary } from "@/stores/library";
import { usePlayer } from "@/stores/player";
import { toast, useUi, type MenuItem, type Route } from "@/stores/ui";

type Filter = "playlists" | "albums" | "artists" | null;
type Sort = "recent" | "alpha";

interface Row {
  key: string;
  title: string;
  subtitle: string;
  artworkId?: string | null;
  mosaic?: string[];
  round?: boolean;
  icon?: React.ReactNode;
  route: Route;
  playlist?: Playlist;
  folder?: { id: string; name: string; open: boolean; count: number };
  indent?: boolean;
  sortKey: number;
  getTrackIds?: () => Promise<string[]>;
  menu?: () => MenuItem[];
}

const MIN_W = 240;
const MAX_W = 480;
const COLLAPSED_W = 72;

export function Sidebar() {
  const { sidebarWidth, sidebarCollapsed, setSidebarWidth, setSidebarCollapsed, navigate } = useUi();
  const [filter, setFilter] = useState<Filter>(null);
  const [sort, setSort] = useState<Sort>("recent");
  const [query, setQuery] = useState("");
  const [searchOpen, setSearchOpen] = useState(false);
  const [openFolders, setOpenFolders] = useState<Set<string>>(new Set());
  const startW = useRef(sidebarWidth);

  const playlists = useLibrary((s) => s.playlists);
  const folders = useLibrary((s) => s.playlistFolders);
  const counts = useLibrary((s) => s.counts);
  const version = useLibrary((s) => s.version);
  const favVersion = useLibrary((s) => s.favoritesVersion);
  const cloudConnected = useCloud((s) => !!s.status?.connected || (s.status?.offlineBytes ?? 0) > 0);

  const albums = useAsync(() => (filter === "albums" ? api.albums() : Promise.resolve<AlbumSummary[]>([])), [filter, version, favVersion]);
  const artists = useAsync(() => (filter === "artists" ? api.artists() : Promise.resolve<ArtistSummary[]>([])), [filter, version, favVersion]);
  const likedAlbums = useAsync(() => (filter === null ? api.likedAlbums() : Promise.resolve<AlbumSummary[]>([])), [filter, version, favVersion]);
  const likedArtists = useAsync(() => (filter === null ? api.likedArtists() : Promise.resolve<ArtistSummary[]>([])), [filter, version, favVersion]);

  const rows = useMemo<Row[]>(() => {
    const out: Row[] = [];
    const q = query.trim().toLowerCase();
    const match = (s: string) => !q || s.toLowerCase().includes(q);

    const playlistRow = (p: Playlist, indent = false): Row => ({
      key: `p-${p.id}`,
      title: p.name,
      subtitle: `Playlist • ${plural(p.trackCount, "song")}`,
      artworkId: p.artworkId,
      mosaic: p.mosaic,
      icon: <ListMusic size={22} />,
      route: { name: "playlist", id: p.id },
      playlist: p,
      indent,
      sortKey: p.updatedAt,
      getTrackIds: () => api.tracks({ source: { kind: "playlist", id: p.id } }).then((t) => t.map((x) => x.id)),
      menu: () => playlistMenu(p, folders),
    });

    if (filter === null || filter === "playlists") {
      if (filter === null && match("Liked Songs"))
        out.push({
          key: "liked",
          title: "Liked Songs",
          subtitle: `Playlist • ${plural(counts?.liked ?? 0, "song")}`,
          icon: <Heart size={22} fill="currentColor" />,
          route: { name: "liked" },
          sortKey: Number.MAX_SAFE_INTEGER,
          getTrackIds: () => api.tracks({ source: { kind: "liked" } }).then((t) => t.map((x) => x.id)),
        });
      if (filter === null && match("Recently Played"))
        out.push({
          key: "recent",
          title: "Recently Played",
          subtitle: "Your listening history",
          icon: <Clock3 size={22} />,
          route: { name: "recent" },
          sortKey: Number.MAX_SAFE_INTEGER - 1,
        });
      if (filter === null && cloudConnected && match("Downloads"))
        out.push({
          key: "downloads",
          title: "Downloads",
          subtitle: "Cloud songs saved on this PC",
          icon: <Download size={22} />,
          route: { name: "downloads" },
          sortKey: Number.MAX_SAFE_INTEGER - 2,
        });
      if (filter === null && match("Listening stats"))
        out.push({
          key: "stats",
          title: "Listening stats",
          subtitle: "Your top songs, artists and genres",
          icon: <BarChart3 size={22} />,
          route: { name: "stats" },
          sortKey: Number.MAX_SAFE_INTEGER - 3,
        });
      if (filter === null && match("All Songs"))
        out.push({
          key: "songs",
          title: "All Songs",
          subtitle: `Local files • ${plural(counts?.tracks ?? 0, "song")}`,
          icon: <Music2 size={22} />,
          route: { name: "library", tab: "songs" },
          sortKey: Number.MAX_SAFE_INTEGER - 2,
        });

      const inFolder = new Set(folders.map((f) => f.id));
      const sortedFolders = [...folders].sort((a, b) => a.name.localeCompare(b.name));
      if (!q) {
        for (const f of sortedFolders) {
          const children = playlists.filter((p) => p.folderId === f.id);
          const isOpen = openFolders.has(f.id);
          out.push({
            key: `f-${f.id}`,
            title: f.name,
            subtitle: `Folder • ${plural(children.length, "playlist")}`,
            icon: <Folder size={22} />,
            route: { name: "library", tab: "playlists" },
            folder: { id: f.id, name: f.name, open: isOpen, count: children.length },
            sortKey: Math.max(0, ...children.map((c) => c.updatedAt)),
            menu: () => folderMenu(f.id, f.name),
          });
          if (isOpen) children.forEach((p) => out.push(playlistRow(p, true)));
        }
      }
      for (const p of playlists) {
        if ((!q && p.folderId && inFolder.has(p.folderId)) || !match(p.name)) continue;
        out.push(playlistRow(p));
      }
    }

    const albumRow = (a: AlbumSummary): Row => ({
      key: `al-${a.id}`,
      title: a.title,
      subtitle: `Album • ${a.artistName}`,
      artworkId: a.artworkId,
      route: { name: "album", id: a.id },
      sortKey: a.addedAt,
      getTrackIds: () => api.tracks({ source: { kind: "album", id: a.id } }).then((t) => t.map((x) => x.id)),
    });
    const artistRow = (a: ArtistSummary): Row => ({
      key: `ar-${a.id}`,
      title: a.name,
      subtitle: "Artist",
      artworkId: a.artworkId,
      round: true,
      route: { name: "artist", id: a.id },
      sortKey: 0,
      getTrackIds: () => api.tracks({ source: { kind: "artist", id: a.id } }).then((t) => t.map((x) => x.id)),
    });

    if (filter === "albums") (albums.data ?? []).filter((a) => match(a.title) || match(a.artistName)).forEach((a) => out.push(albumRow(a)));
    if (filter === "artists") (artists.data ?? []).filter((a) => match(a.name)).forEach((a) => out.push(artistRow(a)));
    if (filter === null) {
      (likedAlbums.data ?? []).filter((a) => match(a.title)).forEach((a) => out.push(albumRow(a)));
      (likedArtists.data ?? []).filter((a) => match(a.name)).forEach((a) => out.push(artistRow(a)));
    }

    // Pinned rows (Liked Songs, Recently Played, All Songs) and folder children keep their place.
    if (sort === "alpha") {
      const pinned = out.filter((r) => r.sortKey >= Number.MAX_SAFE_INTEGER - 3);
      const rest = out.filter((r) => r.sortKey < Number.MAX_SAFE_INTEGER - 2 && !r.indent && !r.folder);
      const foldersRows = out.filter((r) => r.folder || r.indent);
      rest.sort((a, b) => a.title.localeCompare(b.title));
      return [...pinned, ...foldersRows, ...rest];
    }
    return out;
  }, [filter, query, playlists, folders, openFolders, counts, albums.data, artists.data, likedAlbums.data, likedArtists.data, sort, cloudConnected]);

  const width = sidebarCollapsed ? COLLAPSED_W : sidebarWidth;

  return (
    <nav
      aria-label="Your Library"
      className="relative flex h-full shrink-0 flex-col overflow-hidden rounded-[var(--radius-panel)] bg-surface"
      style={{ width }}
    >
      <ResizeHandle
        side="right"
        label="Resize library sidebar"
        onResize={(dx, done) => {
          if (sidebarCollapsed) {
            if (done && dx > 40) setSidebarCollapsed(false);
            return;
          }
          const w = startW.current + dx;
          if (w < MIN_W - 80) {
            if (done) {
              setSidebarCollapsed(true);
              startW.current = sidebarWidth;
            }
            return;
          }
          const clamped = Math.max(MIN_W, Math.min(MAX_W, w));
          if (done) {
            setSidebarWidth(clamped);
            startW.current = clamped;
          } else useUi.setState({ sidebarWidth: clamped });
        }}
      />

      <div className={cx("flex items-center px-4 pt-3", sidebarCollapsed ? "flex-col gap-3" : "justify-between")}>
        <Tooltip label={sidebarCollapsed ? "Expand Your Library" : "Collapse Your Library"}>
          <button
            type="button"
            onClick={() => setSidebarCollapsed(!sidebarCollapsed)}
            className="flex h-10 items-center gap-3 rounded-md font-bold text-muted transition-colors hover:text-fg"
            aria-label={sidebarCollapsed ? "Expand Your Library" : "Collapse Your Library"}
          >
            <Library size={24} />
            {!sidebarCollapsed && <span>Your Library</span>}
          </button>
        </Tooltip>
        <CreateMenu />
      </div>

      {!sidebarCollapsed && (
        <>
          <div className="flex gap-2 overflow-x-auto px-4 py-3" role="toolbar" aria-label="Filter">
            {filter && (
              <button type="button" aria-label="Clear filter" className="flex h-8 w-8 shrink-0 items-center justify-center rounded-full bg-surface-2 text-muted hover:text-fg" onClick={() => setFilter(null)}>
                <X size={16} />
              </button>
            )}
            {(["playlists", "albums", "artists"] as const).map((f) =>
              filter && filter !== f ? null : (
                <button
                  key={f}
                  type="button"
                  aria-pressed={filter === f}
                  onClick={() => setFilter(filter === f ? null : f)}
                  className={cx(
                    "h-8 shrink-0 rounded-full px-3 text-sm capitalize transition-colors",
                    filter === f ? "bg-fg text-canvas" : "bg-surface-2 text-fg hover:bg-hover",
                  )}
                >
                  {f}
                </button>
              ),
            )}
          </div>
          <div className="flex items-center justify-between px-4 pb-1">
            {searchOpen ? (
              <label className="flex h-8 w-44 items-center gap-2 rounded bg-surface-2 px-2">
                <Search size={14} className="text-muted" />
                <input
                  autoFocus
                  value={query}
                  onChange={(e) => setQuery(e.target.value)}
                  onBlur={() => !query && setSearchOpen(false)}
                  onKeyDown={(e) => e.key === "Escape" && (setQuery(""), setSearchOpen(false))}
                  placeholder="Search in Your Library"
                  aria-label="Search in Your Library"
                  className="w-full bg-transparent text-xs outline-none placeholder:text-muted"
                />
              </label>
            ) : (
              <IconButton label="Search in Your Library" size="sm" onClick={() => setSearchOpen(true)}>
                <Search size={16} />
              </IconButton>
            )}
            <button
              type="button"
              className="flex items-center gap-1.5 text-sm text-muted hover:text-fg"
              onClick={(e) =>
                useUi.getState().openMenu({
                  x: e.clientX,
                  y: e.clientY,
                  items: [
                    { label: "Recents", icon: sort === "recent" ? Check : undefined, onSelect: () => setSort("recent") },
                    { label: "Alphabetical", icon: sort === "alpha" ? Check : undefined, onSelect: () => setSort("alpha") },
                  ],
                })
              }
            >
              {sort === "recent" ? "Recents" : "Alphabetical"}
              <ArrowDownUp size={14} />
            </button>
          </div>
        </>
      )}

      <LibraryRows
        rows={rows}
        collapsed={sidebarCollapsed}
        onToggleFolder={(id) =>
          setOpenFolders((s) => {
            const n = new Set(s);
            if (n.has(id)) n.delete(id);
            else n.add(id);
            return n;
          })
        }
        onOpen={(r) => navigate(r.route)}
      />
    </nav>
  );
}

function LibraryRows({ rows, collapsed, onToggleFolder, onOpen }: { rows: Row[]; collapsed: boolean; onToggleFolder: (id: string) => void; onOpen: (r: Row) => void }) {
  const scrollRef = useRef<HTMLDivElement>(null);
  const route = useUi((s) => s.route);
  const [dropKey, setDropKey] = useState<string | null>(null);
  const v = useVirtualizer({ count: rows.length, getScrollElement: () => scrollRef.current, estimateSize: () => 64, overscan: 8 });

  const isActive = (r: Row) => JSON.stringify(r.route) === JSON.stringify(route) && !r.folder;

  return (
    <div ref={scrollRef} className="scroll-area flex-1 px-2 pb-2">
      <div className="relative" style={{ height: v.getTotalSize() }}>
        {v.getVirtualItems().map((vi) => {
          const r = rows[vi.index];
          const droppable = !!r.playlist;
          const row = (
            <div
              key={r.key}
              role="link"
              tabIndex={0}
              className={cx(
                "group absolute left-0 flex w-full items-center gap-3 rounded-md p-2 transition-colors",
                isActive(r) ? "bg-active" : "hover:bg-hover",
                dropKey === r.key && "ring-2 ring-accent",
                r.indent && !collapsed && "pl-6",
                collapsed && "justify-center",
              )}
              style={{ top: vi.start, height: 64 }}
              onClick={() => (r.folder ? onToggleFolder(r.folder.id) : onOpen(r))}
              onKeyDown={(e) => e.key === "Enter" && (r.folder ? onToggleFolder(r.folder.id) : onOpen(r))}
              onDoubleClick={async () => {
                if (r.getTrackIds) usePlayer.getState().playTracks(await r.getTrackIds(), 0);
              }}
              onContextMenu={(e) => {
                const items = r.menu?.();
                if (!items) return;
                e.preventDefault();
                useUi.getState().openMenu({ x: e.clientX, y: e.clientY, items });
              }}
              onDragOver={(e) => {
                if (!droppable || !e.dataTransfer.types.includes(TRACK_DRAG_TYPE)) return;
                e.preventDefault();
                e.dataTransfer.dropEffect = "copy";
                setDropKey(r.key);
              }}
              onDragLeave={() => setDropKey((k) => (k === r.key ? null : k))}
              onDrop={async (e) => {
                setDropKey(null);
                if (!r.playlist) return;
                e.preventDefault();
                try {
                  const { ids } = JSON.parse(e.dataTransfer.getData(TRACK_DRAG_TYPE)) as { ids: string[] };
                  const n = await api.addToPlaylist(r.playlist.id, ids, true);
                  toast(n === 0 ? `Already in “${r.playlist.name}”` : `Added ${plural(n, "song")} to “${r.playlist.name}”`);
                } catch (err) {
                  toast(errorMessage(err), "error");
                }
              }}
            >
              <div className="relative">
                <Artwork id={r.artworkId} mosaic={r.mosaic} icon={r.icon} className={cx("h-12 w-12", r.key === "liked" && "!bg-gradient-to-br from-[#4b2ee0] to-[#9bd3c2] text-white")} rounded={r.round ? "rounded-full" : "rounded"} />
              </div>
              {!collapsed && (
                <div className="min-w-0 flex-1">
                  <div className={cx("truncate", isActive(r) ? "text-accent" : "text-fg")}>{r.title}</div>
                  <div className="flex items-center gap-1 truncate text-sm text-muted">
                    {r.sortKey >= Number.MAX_SAFE_INTEGER - 3 && <Pin size={12} className="shrink-0 rotate-45 text-accent" fill="currentColor" />}
                    {r.subtitle}
                  </div>
                </div>
              )}
              {!collapsed && r.folder && (r.folder.open ? <ChevronDown size={16} className="text-muted" /> : <ChevronRight size={16} className="text-muted" />)}
            </div>
          );
          return collapsed ? (
            <Tooltip key={r.key} label={r.title}>
              {row}
            </Tooltip>
          ) : (
            row
          );
        })}
      </div>
    </div>
  );
}

function CreateMenu() {
  return (
    <IconButton
      label="Create playlist or folder"
      onClick={(e) =>
        useUi.getState().openMenu({
          x: e.clientX,
          y: e.clientY + 12,
          items: [
            { label: "Playlist", icon: ListMusic, onSelect: () => useDialogs.getState().open({ kind: "createPlaylist" }) },
            { label: "Folder", icon: FolderPlus, onSelect: () => useDialogs.getState().open({ kind: "createFolder" }) },
            { label: "", separator: true },
            { label: "Import M3U playlist…", icon: Upload, onSelect: importM3u },
          ],
        })
      }
    >
      <Plus size={20} />
    </IconButton>
  );
}

export async function importM3u() {
  const path = await openDialog({ multiple: false, filters: [{ name: "Playlist", extensions: ["m3u", "m3u8"] }] });
  if (typeof path !== "string") return;
  try {
    const r = await api.importM3u(path);
    useUi.getState().navigate({ name: "playlist", id: r.playlist.id });
    toast(r.missing ? `Imported ${plural(r.added, "song")}; ${r.missing} entries could not be found` : `Imported ${plural(r.added, "song")}`, r.missing ? "warning" : "info");
  } catch (e) {
    toast(errorMessage(e), "error");
  }
}

export function playlistMenu(p: Playlist, folders: { id: string; name: string }[]): MenuItem[] {
  const dialogs = useDialogs.getState();
  return [
    { label: "Edit details", icon: Pencil, onSelect: () => dialogs.open({ kind: "editPlaylist", playlist: p }) },
    {
      label: "Move to folder",
      icon: Folder,
      submenu: [
        { label: "No folder", disabled: !p.folderId, onSelect: () => api.updatePlaylist(p.id, { folderId: null }) },
        ...folders.map((f) => ({ label: f.name, disabled: p.folderId === f.id, onSelect: () => api.updatePlaylist(p.id, { folderId: f.id }) })),
      ],
    },
    {
      label: "Export as M3U8…",
      icon: Download,
      onSelect: async () => {
        const path = await save({ defaultPath: `${p.name}.m3u8`, filters: [{ name: "Playlist", extensions: ["m3u8"] }] });
        if (!path) return;
        try {
          await api.exportPlaylistM3u(p.id, path);
          toast("Playlist exported");
        } catch (e) {
          toast(errorMessage(e), "error");
        }
      },
    },
    { label: "", separator: true },
    {
      label: "Delete",
      icon: Trash2,
      danger: true,
      onSelect: () =>
        dialogs.open({
          kind: "confirm",
          title: "Delete playlist?",
          message: `This will delete “${p.name}”. Songs stay in your library.`,
          confirmLabel: "Delete",
          danger: true,
          onConfirm: async () => {
            await api.deletePlaylist(p.id);
            if (JSON.stringify(useUi.getState().route) === JSON.stringify({ name: "playlist", id: p.id })) useUi.getState().navigate({ name: "home" });
          },
        }),
    },
  ];
}

function folderMenu(id: string, name: string): MenuItem[] {
  const dialogs = useDialogs.getState();
  return [
    { label: "Rename", icon: Pencil, onSelect: () => dialogs.open({ kind: "renameFolder", id, name }) },
    { label: "Create playlist in folder", icon: Plus, onSelect: () => dialogs.open({ kind: "createPlaylist", folderId: id }) },
    {
      label: "Delete folder",
      icon: Trash2,
      danger: true,
      onSelect: () =>
        dialogs.open({
          kind: "confirm",
          title: "Delete folder?",
          message: `“${name}” will be deleted. Playlists inside it are kept and moved to the top level.`,
          confirmLabel: "Delete",
          danger: true,
          onConfirm: () => api.deletePlaylistFolder(id),
        }),
    },
  ];
}
