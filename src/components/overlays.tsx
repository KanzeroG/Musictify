// Global overlays: context menu, toasts and modal dialogs.
import { ChevronRight } from "lucide-react";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { create } from "zustand";
import { api, errorMessage } from "@/lib/api";
import type { Playlist, Track, TrackEdit } from "@/lib/types";
import { useLibrary } from "@/stores/library";
import { toast, useUi, type MenuItem } from "@/stores/ui";
import { Button, cx, Dialog, TextField } from "./ui";

// ---- Context menu ------------------------------------------------------------------------

function MenuList({ items, x, y, onDone, level = 0 }: { items: MenuItem[]; x: number; y: number; onDone: () => void; level?: number }) {
  const ref = useRef<HTMLDivElement>(null);
  const [pos, setPos] = useState({ x, y });
  const [open, setOpen] = useState<number | null>(null);
  const [focus, setFocus] = useState(-1);

  // Keep the menu inside the window.
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    // Layout size, not getBoundingClientRect: the open animation scales the menu.
    const r = { width: el.offsetWidth, height: el.offsetHeight };
    let nx = x;
    let ny = y;
    if (nx + r.width > window.innerWidth - 8) nx = level > 0 ? x - r.width - (ref.current?.offsetWidth ?? 0) : window.innerWidth - r.width - 8;
    if (ny + r.height > window.innerHeight - 8) ny = Math.max(8, window.innerHeight - r.height - 8);
    setPos({ x: Math.max(8, nx), y: ny });
  }, [x, y, level]);

  useEffect(() => {
    if (level === 0) ref.current?.focus();
  }, [level]);

  const selectable = items.map((it, i) => (!it.separator && !it.disabled ? i : -1)).filter((i) => i >= 0);

  return (
    <div
      ref={ref}
      role="menu"
      tabIndex={-1}
      className="fixed z-[95] min-w-[220px] max-w-[320px] rounded-md bg-elevated p-1 text-sm shadow-xl shadow-black/50 outline-none menu-in"
      style={{ left: pos.x, top: pos.y, transformOrigin: level === 0 ? `${x - pos.x}px ${y - pos.y}px` : "0 0" }}
      onContextMenu={(e) => e.preventDefault()}
      onKeyDown={(e) => {
        if (e.key === "ArrowDown" || e.key === "ArrowUp") {
          e.preventDefault();
          const cur = selectable.indexOf(focus);
          const next = e.key === "ArrowDown" ? selectable[(cur + 1) % selectable.length] : selectable[(cur - 1 + selectable.length) % selectable.length];
          setFocus(next);
        } else if (e.key === "Enter" && focus >= 0) {
          const it = items[focus];
          if (it.submenu) setOpen(focus);
          else {
            it.onSelect?.();
            onDone();
          }
        } else if (e.key === "ArrowRight" && focus >= 0 && items[focus].submenu) {
          setOpen(focus);
        } else if (e.key === "Escape" || (e.key === "ArrowLeft" && level > 0)) {
          e.stopPropagation();
          onDone();
        }
      }}
    >
      {items.map((it, i) =>
        it.separator ? (
          <div key={i} className="my-1 h-px bg-line" role="separator" />
        ) : (
          <div key={i} className="relative" onMouseEnter={() => setOpen(it.submenu ? i : null)}>
            <button
              type="button"
              role="menuitem"
              disabled={it.disabled}
              className={cx(
                "flex w-full items-center gap-3 rounded-sm px-3 py-2.5 text-left transition-colors disabled:opacity-40",
                it.danger ? "text-danger" : "text-fg",
                focus === i || open === i ? "bg-hover" : "hover:bg-hover",
              )}
              onMouseEnter={() => setFocus(i)}
              onClick={() => {
                if (it.submenu) return setOpen(i);
                it.onSelect?.();
                onDone();
              }}
            >
              {it.icon && <it.icon size={16} className="shrink-0 text-muted" />}
              <span className="flex-1 truncate">{it.label}</span>
              {it.submenu && <ChevronRight size={16} className="text-muted" />}
            </button>
            {open === i && it.submenu && (
              <MenuList
                items={it.submenu}
                x={(ref.current?.getBoundingClientRect().right ?? 0) - 4}
                y={(ref.current?.children[i] as HTMLElement | undefined)?.getBoundingClientRect().top ?? 0}
                onDone={onDone}
                level={level + 1}
              />
            )}
          </div>
        ),
      )}
    </div>
  );
}

export function ContextMenuHost() {
  const menu = useUi((s) => s.menu);
  const close = useUi((s) => s.closeMenu);
  useEffect(() => {
    if (!menu) return;
    const onDown = (e: MouseEvent) => {
      if (!(e.target as HTMLElement).closest("[role=menu]")) close();
    };
    const onBlur = () => close();
    window.addEventListener("mousedown", onDown);
    window.addEventListener("blur", onBlur);
    window.addEventListener("resize", onBlur);
    return () => {
      window.removeEventListener("mousedown", onDown);
      window.removeEventListener("blur", onBlur);
      window.removeEventListener("resize", onBlur);
    };
  }, [menu, close]);
  if (!menu) return null;
  return createPortal(<MenuList items={menu.items} x={menu.x} y={menu.y} onDone={close} />, document.body);
}

// ---- Toasts ------------------------------------------------------------------------------

export function Toasts() {
  const toasts = useUi((s) => s.toasts);
  return (
    <div className="pointer-events-none fixed bottom-28 left-1/2 z-[99] flex -translate-x-1/2 flex-col items-center gap-2" aria-live="polite">
      {toasts.map((t) => (
        <div
          key={t.id}
          role={t.kind === "error" ? "alert" : "status"}
          className={cx(
            "max-w-lg rounded-lg px-4 py-2.5 text-sm font-medium shadow-xl shadow-black/40",
            t.leaving ? "toast-out" : "toast-in",
            t.kind === "error" ? "bg-danger text-black" : t.kind === "warning" ? "bg-warning text-black" : "bg-[#3d91f4] text-white",
          )}
        >
          {t.message}
        </div>
      ))}
    </div>
  );
}

// ---- Dialogs -----------------------------------------------------------------------------

type DialogState =
  | { kind: "createPlaylist"; trackIds?: string[]; folderId?: string | null }
  | { kind: "editPlaylist"; playlist: Playlist }
  | { kind: "editTrack"; track: Track }
  | { kind: "createFolder" }
  | { kind: "renameFolder"; id: string; name: string }
  | { kind: "confirm"; title: string; message: string; confirmLabel: string; danger?: boolean; onConfirm: () => void | Promise<void> };

export const useDialogs = create<{ dialog: DialogState | null; open: (d: DialogState) => void; close: () => void }>((set) => ({
  dialog: null,
  open: (dialog) => set({ dialog }),
  close: () => set({ dialog: null }),
}));

export function DialogHost() {
  const { dialog, close } = useDialogs();
  if (!dialog) return null;
  switch (dialog.kind) {
    case "createPlaylist":
      return <PlaylistDialog onClose={close} trackIds={dialog.trackIds} folderId={dialog.folderId} />;
    case "editPlaylist":
      return <PlaylistDialog onClose={close} playlist={dialog.playlist} />;
    case "editTrack":
      return <EditTrackDialog track={dialog.track} onClose={close} />;
    case "createFolder":
      return <FolderDialog onClose={close} />;
    case "renameFolder":
      return <FolderDialog onClose={close} id={dialog.id} initial={dialog.name} />;
    case "confirm":
      return <ConfirmDialog {...dialog} onClose={close} />;
  }
}

function PlaylistDialog({
  onClose,
  playlist,
  trackIds,
  folderId,
}: {
  onClose: () => void;
  playlist?: Playlist;
  trackIds?: string[];
  folderId?: string | null;
}) {
  const [name, setName] = useState(playlist?.name ?? `My Playlist #${useLibrary.getState().playlists.length + 1}`);
  const [description, setDescription] = useState(playlist?.description ?? "");
  const [busy, setBusy] = useState(false);
  const navigate = useUi((s) => s.navigate);

  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    setBusy(true);
    try {
      if (playlist) {
        await api.updatePlaylist(playlist.id, { name, description });
      } else {
        const p = await api.createPlaylist(name, { description, trackIds, folderId });
        navigate({ name: "playlist", id: p.id });
        toast(trackIds?.length ? `Created “${p.name}” with ${trackIds.length} songs` : `Created “${p.name}”`);
      }
      onClose();
    } catch (err) {
      toast(errorMessage(err), "error");
    } finally {
      setBusy(false);
    }
  };

  return (
    <Dialog title={playlist ? "Edit details" : "Create playlist"} onClose={onClose}>
      <form onSubmit={submit} className="space-y-4">
        <TextField label="Name" value={name} onChange={setName} />
        <TextField label="Description" value={description} onChange={setDescription} placeholder="Add an optional description" multiline />
        <div className="flex justify-end gap-2 pt-2">
          <Button variant="ghost" onClick={onClose}>
            Cancel
          </Button>
          <Button variant="primary" type="submit" disabled={busy || !name.trim()}>
            Save
          </Button>
        </div>
      </form>
    </Dialog>
  );
}

function FolderDialog({ onClose, id, initial }: { onClose: () => void; id?: string; initial?: string }) {
  const [name, setName] = useState(initial ?? "New folder");
  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    try {
      if (id) await api.renamePlaylistFolder(id, name);
      else await api.createPlaylistFolder(name);
      onClose();
    } catch (err) {
      toast(errorMessage(err), "error");
    }
  };
  return (
    <Dialog title={id ? "Rename folder" : "Create folder"} onClose={onClose} width={400}>
      <form onSubmit={submit} className="space-y-4">
        <TextField label="Folder name" value={name} onChange={setName} />
        <div className="flex justify-end gap-2">
          <Button variant="ghost" onClick={onClose}>
            Cancel
          </Button>
          <Button variant="primary" type="submit" disabled={!name.trim()}>
            Save
          </Button>
        </div>
      </form>
    </Dialog>
  );
}

function EditTrackDialog({ track, onClose }: { track: Track; onClose: () => void }) {
  const [f, setF] = useState({
    title: track.title,
    artist: track.artistName,
    album: track.albumTitle ?? "",
    trackNo: track.trackNo?.toString() ?? "",
    year: track.year?.toString() ?? "",
    genre: track.genre ?? "",
  });
  const set = (k: keyof typeof f) => (v: string) => setF((p) => ({ ...p, [k]: v }));
  const num = (v: string) => (v.trim() && Number.isFinite(Number(v)) ? Math.trunc(Number(v)) : undefined);

  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    const edit: TrackEdit = {
      title: f.title,
      artist: f.artist,
      album: f.album,
      genre: f.genre,
      trackNo: num(f.trackNo),
      year: num(f.year),
    };
    try {
      await api.updateTrack(track.id, edit);
      toast("Metadata saved");
      onClose();
    } catch (err) {
      toast(errorMessage(err), "error");
    }
  };

  return (
    <Dialog title="Edit song info" onClose={onClose} width={520}>
      <form onSubmit={submit} className="grid grid-cols-2 gap-4">
        <div className="col-span-2">
          <TextField label="Title" value={f.title} onChange={set("title")} />
        </div>
        <TextField label="Artist" value={f.artist} onChange={set("artist")} />
        <TextField label="Album" value={f.album} onChange={set("album")} />
        <TextField label="Track number" value={f.trackNo} onChange={set("trackNo")} type="number" />
        <TextField label="Year" value={f.year} onChange={set("year")} type="number" />
        <div className="col-span-2">
          <TextField label="Genre" value={f.genre} onChange={set("genre")} />
        </div>
        <p className="col-span-2 text-xs text-subtle">
          Separate several artists with “;”. Changes are stored in your Musictify library and kept when the folder is rescanned. The audio file itself is not modified.
        </p>
        <div className="col-span-2 flex justify-end gap-2">
          <Button variant="ghost" onClick={onClose}>
            Cancel
          </Button>
          <Button variant="primary" type="submit">
            Save
          </Button>
        </div>
      </form>
    </Dialog>
  );
}

function ConfirmDialog({
  title,
  message,
  confirmLabel,
  danger,
  onConfirm,
  onClose,
}: {
  title: string;
  message: string;
  confirmLabel: string;
  danger?: boolean;
  onConfirm: () => void | Promise<void>;
  onClose: () => void;
}) {
  return (
    <Dialog title={title} onClose={onClose} width={440}>
      <p className="text-sm text-muted">{message}</p>
      <div className="mt-6 flex justify-end gap-2">
        <Button variant="ghost" onClick={onClose}>
          Cancel
        </Button>
        <Button
          variant={danger ? "danger" : "primary"}
          onClick={async () => {
            await onConfirm();
            onClose();
          }}
        >
          {confirmLabel}
        </Button>
      </div>
    </Dialog>
  );
}
