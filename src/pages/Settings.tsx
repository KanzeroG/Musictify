import { getVersion } from "@tauri-apps/api/app";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { Check, FolderOpen, FolderPlus, RefreshCw, Trash2 } from "lucide-react";
import { useEffect, useState, type ReactNode } from "react";
import { useDialogs } from "@/components/overlays";
import { Button, cx } from "@/components/ui";
import { checkForUpdate } from "@/features/updater";
import { useAsync } from "@/hooks/useAsync";
import { api, errorMessage } from "@/lib/api";
import { displayPath, formatBytes, formatRelative, plural } from "@/lib/format";
import { useLibrary } from "@/stores/library";
import { usePlayer } from "@/stores/player";
import { DEFAULT_ACCENT, toast, useUi } from "@/stores/ui";
import { CloudSection } from "./CloudSettings";
import { addMusicFolder } from "./collections";

const SECTIONS = [
  ["library", "Library"],
  ["playback", "Playback"],
  ["appearance", "Appearance"],
  ["general", "General"],
  ["storage", "Storage"],
  ["cloud", "Cloud"],
  ["privacy", "Privacy"],
  ["shortcuts", "Keyboard shortcuts"],
  ["about", "About"],
] as const;

const ACCENTS = ["#2ee6a6", "#1ed2f0", "#7c8cff", "#c77dff", "#ff6fae", "#ff8a4c", "#ffd23f", "#9be15d"];

export function SettingsPage({ section }: { section?: string }) {
  useEffect(() => {
    if (section) document.getElementById(`settings-${section}`)?.scrollIntoView({ block: "start" });
  }, [section]);

  return (
    <div className="mx-auto max-w-3xl px-8 pb-16 pt-8">
      <h1 className="text-4xl font-black tracking-tight">Settings</h1>
      <nav className="mt-4 flex flex-wrap gap-2" aria-label="Settings sections">
        {SECTIONS.map(([id, label]) => (
          <button key={id} type="button" className="rounded-full bg-surface-2 px-3 py-1 text-sm text-muted hover:bg-hover hover:text-fg" onClick={() => document.getElementById(`settings-${id}`)?.scrollIntoView({ behavior: "smooth" })}>
            {label}
          </button>
        ))}
      </nav>
      <LibrarySection />
      <PlaybackSection />
      <AppearanceSection />
      <GeneralSection />
      <StorageSection />
      <CloudSection Section={Section} Row={Row} Toggle={Toggle} />
      <PrivacySection />
      <ShortcutsSection />
      <AboutSection />
    </div>
  );
}

function Section({ id, title, children }: { id: string; title: string; children: ReactNode }) {
  return (
    <section id={`settings-${id}`} className="scroll-mt-4 border-b border-line py-8 last:border-0">
      <h2 className="mb-4 text-xl font-bold">{title}</h2>
      <div className="space-y-5">{children}</div>
    </section>
  );
}

function Row({ title, description, children }: { title: string; description?: ReactNode; children: ReactNode }) {
  return (
    <div className="flex items-center justify-between gap-6">
      <div className="min-w-0">
        <div className="text-sm text-fg">{title}</div>
        {description && <div className="mt-0.5 text-xs text-muted">{description}</div>}
      </div>
      <div className="shrink-0">{children}</div>
    </div>
  );
}

function Toggle({ checked, onChange, label }: { checked: boolean; onChange: (v: boolean) => void; label: string }) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={label}
      onClick={() => onChange(!checked)}
      className={cx("relative h-6 w-11 rounded-full transition-colors", checked ? "bg-accent" : "bg-subtle/60")}
    >
      <span className={cx("absolute left-0 top-1 h-4 w-4 rounded-full bg-white shadow transition-transform", checked ? "translate-x-6" : "translate-x-1")} />
    </button>
  );
}

function LibrarySection() {
  const version = useLibrary((s) => s.version);
  const scan = useLibrary((s) => s.scan);
  const folders = useAsync(() => api.folders(), [version]);
  const dialogs = useDialogs();
  return (
    <Section id="library" title="Library">
      <p className="text-sm text-muted">
        Musictify indexes music folders in place. Files are never moved, copied or uploaded. Folders are rescanned on demand; only changed files are re-read.
      </p>
      <div className="space-y-2">
        {folders.data?.map((f) => (
          <div key={f.id} className="flex items-center gap-3 rounded-md bg-surface-2 px-4 py-3">
            <FolderOpen size={18} className="shrink-0 text-muted" />
            <div className="min-w-0 flex-1">
              <div className="truncate text-sm selectable" title={displayPath(f.path)}>
                {displayPath(f.path)}
              </div>
              <div className="text-xs text-muted">
                {plural(f.trackCount, "song")} · {f.lastScanAt ? `scanned ${formatRelative(f.lastScanAt)}` : "not scanned yet"}
              </div>
            </div>
            <Button variant="ghost" disabled={!!scan} onClick={() => api.rescanFolder(f.id).catch((e) => toast(errorMessage(e), "error"))}>
              <RefreshCw size={14} /> Rescan
            </Button>
            <Button
              variant="ghost"
              aria-label={`Remove ${displayPath(f.path)}`}
              onClick={() =>
                dialogs.open({
                  kind: "confirm",
                  title: "Remove folder?",
                  message: `Songs from “${displayPath(f.path)}” will be removed from your library. Your files are not deleted.`,
                  confirmLabel: "Remove",
                  danger: true,
                  onConfirm: () => api.removeFolder(f.id),
                })
              }
            >
              <Trash2 size={14} />
            </Button>
          </div>
        ))}
        {folders.data?.length === 0 && <p className="text-sm text-subtle">No music folders yet.</p>}
      </div>
      <div className="flex flex-wrap gap-2">
        <Button variant="primary" onClick={addMusicFolder}>
          <FolderPlus size={16} /> Add folder
        </Button>
        <Button
          onClick={async () => {
            const files = await openDialog({ multiple: true, filters: [{ name: "Audio", extensions: ["mp3", "flac", "ogg", "oga", "opus", "m4a", "mp4", "aac", "wav", "aif", "aiff"] }] });
            if (Array.isArray(files) && files.length) api.importPaths(files).catch((e) => toast(errorMessage(e), "error"));
          }}
        >
          Import files…
        </Button>
        <Button variant="ghost" disabled={!!scan || !folders.data?.length} onClick={() => api.rescanAll().catch((e) => toast(errorMessage(e), "error"))}>
          Rescan all
        </Button>
        {scan && (
          <Button variant="ghost" onClick={() => api.cancelScan()}>
            Cancel scan ({scan.processed}/{scan.total})
          </Button>
        )}
      </div>
      <p className="text-xs text-subtle">
        Supported for playback: MP3, FLAC, OGG Vorbis, M4A/AAC, WAV, AIFF. Opus files are indexed but marked unsupported until an Opus decoder is integrated.
      </p>
    </Section>
  );
}

function PlaybackSection() {
  const devices = useAsync(() => api.audioDevices(), []);
  const current = usePlayer((s) => s.state?.outputDevice ?? null);
  const speed = usePlayer((s) => s.state?.speed ?? 1);
  return (
    <Section id="playback" title="Playback">
      <Row title="Audio output" description="If the selected device disconnects, playback pauses and falls back to the system default.">
        <select
          aria-label="Audio output device"
          value={current ?? ""}
          onChange={(e) => api.setAudioDevice(e.target.value || null).catch((err) => toast(errorMessage(err), "error"))}
          className="max-w-64 rounded bg-surface-2 px-3 py-2 text-sm outline-none ring-1 ring-line focus:ring-fg"
        >
          <option value="">System default</option>
          {devices.data?.map((d) => (
            <option key={d.id} value={d.id}>
              {d.name}
            </option>
          ))}
        </select>
      </Row>
      <Row title="Playback speed" description="Changes tempo and pitch together.">
        <select
          aria-label="Playback speed"
          value={speed}
          onChange={(e) => api.command({ type: "speed", value: Number(e.target.value) })}
          className="rounded bg-surface-2 px-3 py-2 text-sm outline-none ring-1 ring-line focus:ring-fg"
        >
          {[0.5, 0.75, 1, 1.25, 1.5, 2].map((v) => (
            <option key={v} value={v}>
              {v}×
            </option>
          ))}
        </select>
      </Row>
      <Row title="Gapless playback" description="The next song is pre-buffered so albums play without gaps. Always on.">
        <Check size={18} className="text-accent" aria-label="Enabled" />
      </Row>
    </Section>
  );
}

function AppearanceSection() {
  const { accentColor, dynamicColors, reduceMotion, theme, setAppearance } = useUi();
  return (
    <Section id="appearance" title="Appearance">
      <Row title="Theme">
        <div className="flex gap-1 rounded-full bg-surface-2 p-1">
          {(["dark", "light"] as const).map((t) => (
            <button key={t} type="button" aria-pressed={theme === t} onClick={() => setAppearance({ theme: t })} className={cx("rounded-full px-3 py-1 text-sm capitalize", theme === t ? "bg-fg text-canvas" : "text-muted hover:text-fg")}>
              {t}
            </button>
          ))}
        </div>
      </Row>
      <Row title="Accent color">
        <div className="flex items-center gap-2">
          {ACCENTS.map((c) => (
            <button key={c} type="button" aria-label={`Accent ${c}`} aria-pressed={accentColor === c} onClick={() => setAppearance({ accentColor: c })} className={cx("h-6 w-6 rounded-full ring-offset-2 ring-offset-surface", accentColor === c && "ring-2 ring-fg")} style={{ background: c }} />
          ))}
          <label className="relative h-6 w-6 overflow-hidden rounded-full ring-1 ring-line" title="Custom color">
            <input type="color" value={accentColor} onChange={(e) => setAppearance({ accentColor: e.target.value })} className="absolute -inset-2 h-10 w-10 cursor-pointer" aria-label="Custom accent color" />
          </label>
          {accentColor !== DEFAULT_ACCENT && (
            <Button variant="ghost" className="!h-7 !px-2 text-xs" onClick={() => setAppearance({ accentColor: DEFAULT_ACCENT })}>
              Reset
            </Button>
          )}
        </div>
      </Row>
      <Row title="Colors from artwork" description="Tint headers and the lyrics view with the album cover's colors.">
        <Toggle label="Colors from artwork" checked={dynamicColors} onChange={(v) => setAppearance({ dynamicColors: v })} />
      </Row>
      <Row title="Reduce motion" description="Turn off animations. Your system setting is also respected.">
        <Toggle label="Reduce motion" checked={reduceMotion} onChange={(v) => setAppearance({ reduceMotion: v })} />
      </Row>
    </Section>
  );
}

function GeneralSection() {
  const [closeToTray, setCloseToTray] = useState(false);
  useEffect(() => {
    api.settings().then((s) => setCloseToTray(s["app.closeToTray"] === true));
  }, []);
  return (
    <Section id="general" title="General">
      <Row title="Close button minimizes to tray" description="Keep music playing in the background when the window is closed. Quit from the tray icon.">
        <Toggle
          label="Close to tray"
          checked={closeToTray}
          onChange={(v) => {
            setCloseToTray(v);
            api.setSetting("app.closeToTray", v);
          }}
        />
      </Row>
    </Section>
  );
}

function StorageSection() {
  const paths = useAsync(() => api.paths(), []);
  const counts = useLibrary((s) => s.counts);
  return (
    <Section id="storage" title="Storage">
      <Row title="Library data" description={<span className="selectable">{paths.data?.root}</span>}>
        <span className="text-sm text-muted">{counts ? `${formatBytes(counts.totalBytes)} of music indexed` : ""}</span>
      </Row>
      <p className="text-xs text-subtle">
        The library database, artwork cache and imported lyrics live in this folder. Set the <code>MUSICTIFY_DATA_DIR</code> environment variable to use a different location (for example a portable install).
      </p>
    </Section>
  );
}

function PrivacySection() {
  const dialogs = useDialogs();
  return (
    <Section id="privacy" title="Privacy">
      <p className="text-sm text-muted">
        Musictify has no accounts, no telemetry, no analytics and no ads. In Local Mode it makes no network requests at all. In Cloud Mode it talks only to the Cloud API you deployed in your own account.
      </p>
      <Row title="Listening history" description="Used for Recently Played, stats and mixes.">
        <Button
          variant="ghost"
          onClick={() =>
            dialogs.open({
              kind: "confirm",
              title: "Clear listening history?",
              message: "Play counts, Recently Played, stats and mixes will be reset. This can't be undone.",
              confirmLabel: "Clear history",
              danger: true,
              onConfirm: async () => {
                await api.clearHistory();
                toast("Listening history cleared");
              },
            })
          }
        >
          Clear history
        </Button>
      </Row>
    </Section>
  );
}

const SHORTCUTS: [string, string][] = [
  ["Space", "Play / pause"],
  ["Ctrl + →", "Next track"],
  ["Ctrl + ←", "Previous track"],
  ["Ctrl + ↑ / ↓", "Volume up / down"],
  ["Ctrl + S", "Toggle shuffle"],
  ["Ctrl + R", "Cycle repeat"],
  ["Ctrl + K", "Search"],
  ["Alt + ← / →", "Back / forward"],
  ["Ctrl + A", "Select all in a track list"],
  ["Media keys", "Play/pause, next, previous (via the OS media controls)"],
];

function ShortcutsSection() {
  return (
    <Section id="shortcuts" title="Keyboard shortcuts">
      <dl className="grid grid-cols-[180px_1fr] gap-y-2 text-sm">
        {SHORTCUTS.map(([k, v]) => (
          <div key={k} className="contents">
            <dt>
              <kbd className="rounded bg-surface-2 px-2 py-0.5 text-xs font-semibold">{k}</kbd>
            </dt>
            <dd className="text-muted">{v}</dd>
          </div>
        ))}
      </dl>
    </Section>
  );
}

function AboutSection() {
  const version = useAsync(() => getVersion(), []);
  return (
    <Section id="about" title="About Musictify">
      <div className="flex items-center gap-4">
        <img src="/musictify.webp" alt="" width={56} height={56} />
        <div>
          <div className="text-lg font-bold">Musictify {version.data ?? ""}</div>
          <div className="text-sm text-muted">Your Music. Your Cloud. Your Rules.</div>
        </div>
        <Button variant="secondary" className="ml-auto" onClick={() => checkForUpdate(true)}>
          Check for updates
        </Button>
      </div>
      <p className="text-sm text-muted">
        Free and open-source software under the MIT License. Built with Tauri, Rust, React, rodio and Symphonia. See THIRD_PARTY_NOTICES.md for dependency licenses.
      </p>
    </Section>
  );
}
