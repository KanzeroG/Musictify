// The track context menu, shared by every track list, the player bar and Now Playing.
import {
  ArrowDownCircle,
  CloudOff,
  CloudUpload,
  Disc3,
  FileText,
  FolderOpen,
  Heart,
  HeartOff,
  ListEnd,
  ListPlus,
  ListStart,
  Pencil,
  Play,
  Plus,
  Trash2,
  UserRound,
  X,
} from "lucide-react";
import { open } from "@tauri-apps/plugin-dialog";
import { useDialogs } from "@/components/overlays";
import { api, errorMessage } from "@/lib/api";
import type { Track } from "@/lib/types";
import { useCloud } from "@/stores/cloud";
import { useLibrary } from "@/stores/library";
import { usePlayer } from "@/stores/player";
import { toast, useUi, type MenuItem } from "@/stores/ui";

export interface TrackMenuContext {
  /** Tracks the menu applies to (the selection, or the single right-clicked track). */
  tracks: Track[];
  /** All tracks of the list, for "Play" to start the right context. */
  context?: string[];
  /** When the list is a playlist, enables "Remove from this playlist". */
  playlist?: { id: string; positions: number[] };
}

export function addToPlaylistItems(trackIds: string[]): MenuItem[] {
  const { playlists } = useLibrary.getState();
  const items: MenuItem[] = [
    { label: "New playlist", icon: Plus, onSelect: () => useDialogs.getState().open({ kind: "createPlaylist", trackIds }) },
  ];
  if (playlists.length) items.push({ label: "", separator: true });
  for (const p of playlists.slice(0, 40)) {
    items.push({
      label: p.name,
      onSelect: async () => {
        try {
          const n = await api.addToPlaylist(p.id, trackIds, true);
          toast(n === 0 ? `Already in “${p.name}”` : `Added to “${p.name}”`);
        } catch (e) {
          toast(errorMessage(e), "error");
        }
      },
    });
  }
  return items;
}

export function trackMenu({ tracks, context, playlist }: TrackMenuContext): MenuItem[] {
  const ids = tracks.map((t) => t.id);
  const single = tracks.length === 1 ? tracks[0] : null;
  const { navigate } = useUi.getState();
  const player = usePlayer.getState();
  const allLiked = tracks.every((t) => t.liked);

  const items: MenuItem[] = [
    {
      label: single ? "Play" : `Play ${tracks.length} songs`,
      icon: Play,
      disabled: tracks.every((t) => !t.playable),
      onSelect: () => {
        if (single && context) player.playTracks(context, Math.max(0, context.indexOf(single.id)));
        else player.playTracks(ids, 0);
      },
    },
    { label: "Play next", icon: ListStart, onSelect: () => player.enqueue(ids, true) },
    { label: "Add to queue", icon: ListEnd, onSelect: () => player.enqueue(ids, false) },
    { label: "", separator: true },
    { label: "Add to playlist", icon: ListPlus, submenu: addToPlaylistItems(ids) },
  ];
  if (playlist) {
    items.push({
      label: "Remove from this playlist",
      icon: X,
      onSelect: async () => {
        try {
          await api.removeFromPlaylist(playlist.id, playlist.positions);
        } catch (e) {
          toast(errorMessage(e), "error");
        }
      },
    });
  }
  items.push({
    label: allLiked ? "Remove from Liked Songs" : "Save to Liked Songs",
    icon: allLiked ? HeartOff : Heart,
    onSelect: async () => {
      for (const t of tracks) {
        if (t.liked === allLiked) await useLibrary.getState().toggleLike(t);
      }
    },
  });
  items.push({ label: "", separator: true });
  if (single) {
    const goTo = (id: string) => () => navigate({ name: "artist", id });
    items.push(
      single.artists.length > 1
        ? { label: "Go to artist", icon: UserRound, submenu: single.artists.map((a) => ({ label: a.name, onSelect: goTo(a.id) })) }
        : { label: "Go to artist", icon: UserRound, onSelect: goTo(single.artistId) },
    );
    if (single.albumId) {
      const albumId = single.albumId;
      items.push({ label: "Go to album", icon: Disc3, onSelect: () => navigate({ name: "album", id: albumId }) });
    }
    items.push({ label: "Edit song info", icon: Pencil, onSelect: () => useDialogs.getState().open({ kind: "editTrack", track: single }) });
    items.push({
      label: "Import lyrics…",
      icon: FileText,
      onSelect: async () => {
        const path = await open({ multiple: false, filters: [{ name: "Lyrics", extensions: ["lrc", "txt"] }] });
        if (typeof path !== "string") return;
        try {
          const l = await api.importLyrics(single.id, path);
          toast(l ? (l.synced.length ? "Synced lyrics imported" : "Lyrics imported") : "No lyrics found in that file", l ? "info" : "warning");
          useLibrary.setState((s) => ({ version: s.version + 1 }));
        } catch (e) {
          toast(errorMessage(e), "error");
        }
      },
    });
    items.push({
      label: "Show in file explorer",
      icon: FolderOpen,
      onSelect: () => api.revealTrack(single.id).catch((e) => toast(errorMessage(e), "error")),
    });
  }
  if (useCloud.getState().status?.connected) {
    items.push({ label: "", separator: true });
    const uploadable = tracks.filter((t) => !t.inCloud && t.localFile && !t.path.startsWith("cloud://"));
    const downloadable = tracks.filter((t) => t.inCloud && t.download !== "offline");
    const downloaded = tracks.filter((t) => t.download);
    if (uploadable.length)
      items.push({
        label: uploadable.length === 1 ? "Upload to cloud" : `Upload ${uploadable.length} songs to cloud`,
        icon: CloudUpload,
        onSelect: async () => toast(`Queued ${await api.cloudUpload(uploadable.map((t) => t.id))} uploads`),
      });
    if (downloadable.length)
      items.push({
        label: downloadable.length === 1 ? "Download for offline" : `Download ${downloadable.length} songs`,
        icon: ArrowDownCircle,
        onSelect: async () => toast(`Downloading ${await api.cloudDownload(downloadable.map((t) => t.id))} songs`),
      });
    if (downloaded.length)
      items.push({
        label: downloaded.length === 1 ? "Remove download" : `Remove ${downloaded.length} downloads`,
        icon: X,
        onSelect: async () => {
          for (const t of downloaded) await api.cloudRemoveDownload(t.id);
          toast("Download removed");
        },
      });
    const inCloud = tracks.filter((t) => t.inCloud);
    if (inCloud.length)
      items.push({
        label: inCloud.length === 1 ? "Delete from cloud" : `Delete ${inCloud.length} songs from cloud`,
        icon: CloudOff,
        danger: true,
        onSelect: () =>
          useDialogs.getState().open({
            kind: "confirm",
            title: "Delete from your cloud?",
            message: `The audio will be removed from your cloud storage for all of your devices. Local files on this PC are kept.`,
            confirmLabel: "Delete from cloud",
            danger: true,
            onConfirm: async () => {
              for (const t of inCloud) await api.cloudDelete(t.id);
              toast("Deleted from cloud");
            },
          }),
      });
  }
  items.push({ label: "", separator: true });
  items.push({
    label: single ? "Remove from library" : `Remove ${tracks.length} songs from library`,
    icon: Trash2,
    danger: true,
    onSelect: () =>
      useDialogs.getState().open({
        kind: "confirm",
        title: "Remove from library?",
        message: `${single ? `“${single.title}”` : `${tracks.length} songs`} will be removed from your Musictify library and won't be re-added by folder scans. The audio files stay on your disk — nothing is deleted.`,
        confirmLabel: "Remove",
        danger: true,
        onConfirm: async () => {
          try {
            const n = await api.removeTracks(ids);
            toast(`Removed ${n === 1 ? "1 song" : `${n} songs`} from library`);
          } catch (e) {
            toast(errorMessage(e), "error");
          }
        },
      }),
  });
  return items;
}
