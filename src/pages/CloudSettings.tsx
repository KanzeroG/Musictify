// Settings → Cloud: a step-by-step wizard when disconnected, status and controls when connected.
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { Check, Cloud, HardDrive, Loader2, RefreshCw, Smartphone, Laptop, Trash2 } from "lucide-react";
import { useEffect, useState } from "react";
import { useDialogs } from "@/components/overlays";
import { Button, cx, TextField } from "@/components/ui";
import { useAsync } from "@/hooks/useAsync";
import { api, errorMessage } from "@/lib/api";
import { formatBytes, formatRelative } from "@/lib/format";
import { activeJobs, useCloud } from "@/stores/cloud";
import { toast, useUi } from "@/stores/ui";

const CACHE_OPTIONS = [512, 1024, 2048, 5120, 10240].map((mb) => mb * 1024 * 1024);

export function CloudSection({ Section, Row, Toggle }: { Section: React.FC<{ id: string; title: string; children: React.ReactNode }>; Row: React.FC<{ title: string; description?: React.ReactNode; children: React.ReactNode }>; Toggle: React.FC<{ checked: boolean; onChange: (v: boolean) => void; label: string }> }) {
  const status = useCloud((s) => s.status);
  return (
    <Section id="cloud" title="Cloud">
      {status?.connected ? <Connected Row={Row} Toggle={Toggle} /> : <Wizard />}
    </Section>
  );
}

function Wizard() {
  const [step, setStep] = useState<1 | 2>(1);
  const [url, setUrl] = useState("");
  const [passphrase, setPassphrase] = useState("");
  const [device, setDevice] = useState("My PC");
  const [busy, setBusy] = useState(false);
  const [checked, setChecked] = useState(false);
  const status = useCloud((s) => s.status);

  const test = async () => {
    setBusy(true);
    try {
      await api.cloudTestUrl(url);
      setChecked(true);
      setStep(2);
    } catch (e) {
      toast(errorMessage(e), "error");
    } finally {
      setBusy(false);
    }
  };
  const connect = async () => {
    setBusy(true);
    try {
      await api.cloudConnect(url, passphrase, device);
      setPassphrase("");
      await useCloud.getState().refreshStatus();
      toast("Connected. Your library will sync in the background.");
    } catch (e) {
      toast(errorMessage(e), "error");
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="space-y-5">
      <div className="flex items-start gap-3 rounded-lg bg-surface-2 p-4 text-sm">
        <HardDrive size={18} className="mt-0.5 shrink-0 text-accent" />
        <div className="text-muted">
          <span className="font-semibold text-fg">You're in Local Mode.</span> Everything works offline on this PC. Cloud Mode is optional: it keeps your library in{" "}
          <span className="text-fg">your own</span> Cloudflare account (R2 storage + D1 database + a small Worker API) so other devices can play it even when this PC is off. Musictify has no
          central server and never sees your files or credentials.
        </div>
      </div>
      {status?.secureStorageError && <p className="text-sm text-warning">Secure credential storage is unavailable: {status.secureStorageError}</p>}

      <ol className="space-y-4">
        <Step n={1} done={checked} title="Deploy your Cloud API">
          <p className="text-sm text-muted">
            Follow <span className="font-semibold text-fg">CLOUD_SETUP.md</span> in the Musictify repository: create an R2 bucket and a D1 database, set a passphrase, and deploy the Worker with
            Wrangler (about 10 minutes, free tier). Check Cloudflare's current pricing before deploying.
          </p>
          <div className="mt-3 flex gap-2">
            <div className="flex-1">
              <TextField label="API URL" value={url} onChange={(v) => { setUrl(v); setChecked(false); setStep(1); }} placeholder="https://musictify-api.your-name.workers.dev" />
            </div>
            <Button className="mt-5" disabled={!url.trim() || busy} onClick={test}>
              {busy && step === 1 ? <Loader2 size={14} className="animate-spin" /> : checked ? <Check size={14} /> : null} Test connection
            </Button>
          </div>
        </Step>
        <Step n={2} done={false} title="Pair this device" disabled={step < 2}>
          <div className="grid grid-cols-2 gap-3">
            <TextField label="Owner passphrase" type="password" value={passphrase} onChange={setPassphrase} />
            <TextField label="Device name" value={device} onChange={setDevice} />
          </div>
          <p className="mt-2 text-xs text-subtle">The passphrase is used once and not stored. This device receives its own token, kept in Windows Credential Manager, which you can revoke at any time.</p>
          <Button variant="primary" className="mt-3" disabled={step < 2 || !passphrase || busy} onClick={connect}>
            {busy && step === 2 && <Loader2 size={14} className="animate-spin" />} Connect
          </Button>
        </Step>
      </ol>
    </div>
  );
}

function Step({ n, title, done, disabled, children }: { n: number; title: string; done: boolean; disabled?: boolean; children: React.ReactNode }) {
  return (
    <li className={cx("flex gap-4", disabled && "pointer-events-none opacity-50")}>
      <span className={cx("flex h-7 w-7 shrink-0 items-center justify-center rounded-full text-sm font-bold", done ? "bg-accent text-on-accent" : "bg-surface-2 text-fg")}>{done ? <Check size={14} /> : n}</span>
      <div className="min-w-0 flex-1">
        <h3 className="mb-1 font-semibold">{title}</h3>
        {children}
      </div>
    </li>
  );
}

function Connected({ Row, Toggle }: { Row: React.FC<{ title: string; description?: React.ReactNode; children: React.ReactNode }>; Toggle: React.FC<{ checked: boolean; onChange: (v: boolean) => void; label: string }> }) {
  const { status, jobs, syncing, syncNow, refreshStatus } = useCloud();
  const info = useAsync(() => api.cloudInfo(), [status?.lastSyncAt]);
  const devices = useAsync(() => api.cloudDevices(), []);
  const dialogs = useDialogs();
  const navigate = useUi((s) => s.navigate);
  const [ffmpeg, setFfmpeg] = useState(status?.settings.ffmpegPath ?? "");
  useEffect(() => setFfmpeg(status?.settings.ffmpegPath ?? ""), [status?.settings.ffmpegPath]);
  if (!status) return null;
  const s = status.settings;
  const update = async (patch: Parameters<typeof api.cloudUpdateSettings>[0]) => {
    try {
      await api.cloudUpdateSettings(patch);
      await refreshStatus();
    } catch (e) {
      toast(errorMessage(e), "error");
    }
  };
  const usage = info.data?.usage;
  const pct = usage ? Math.min(100, ((usage.usedBytes + usage.reservedBytes) / usage.quotaBytes) * 100) : 0;
  const active = activeJobs(jobs).length;

  return (
    <div className="space-y-5">
      <div className="flex items-center gap-3 rounded-lg bg-surface-2 p-4">
        <Cloud size={20} className="text-accent" />
        <div className="min-w-0 flex-1">
          <div className="truncate text-sm font-semibold selectable">{status.url}</div>
          <div className="text-xs text-muted">{status.lastSyncAt ? `Last synced ${formatRelative(status.lastSyncAt)}` : "Not synced yet"}{active ? ` · ${active} transfer${active === 1 ? "" : "s"} in progress` : ""}</div>
        </div>
        <Button variant="ghost" disabled={syncing} onClick={syncNow}>
          <RefreshCw size={14} className={syncing ? "animate-spin" : ""} /> Sync now
        </Button>
      </div>

      {usage && (
        <div>
          <div className="mb-1 flex justify-between text-sm">
            <span>Cloud storage</span>
            <span className="text-muted tabular">
              {formatBytes(usage.usedBytes)} of {formatBytes(usage.quotaBytes)} · {usage.objectCount} files
            </span>
          </div>
          <div className="h-2 overflow-hidden rounded-full bg-surface-2" role="progressbar" aria-valuenow={Math.round(pct)}>
            <div className={cx("h-full rounded-full", pct > 90 ? "bg-danger" : "bg-accent")} style={{ width: `${pct}%` }} />
          </div>
        </div>
      )}
      {info.error && <p className="text-sm text-warning">Can't reach your Cloud API right now ({info.error}). Downloaded songs still play offline.</p>}

      <Row title="Upload library" description="Upload every local song that isn't in your cloud yet. Your local files are never moved or deleted.">
        <Button
          onClick={() =>
            dialogs.open({
              kind: "confirm",
              title: "Upload your whole library?",
              message: "Every local song that isn't in your cloud yet will be uploaded. You can stop it from Transfers.",
              confirmLabel: "Upload all",
              onConfirm: async () => {
                const n = await api.cloudUploadMissing();
                toast(n ? `Queued ${n} uploads` : "Everything is already uploaded");
                if (n) navigate({ name: "transfers" });
              },
            })
          }
        >
          Upload all
        </Button>
      </Row>
      <Row title="Get the library from the cloud again" description="Adds every song in your cloud to this device, for example after deleting local files. Nothing is deleted.">
        <Button
          onClick={async () => {
            try {
              const [, pulled] = await api.cloudResync();
              toast(`Library refreshed from the cloud (${pulled} changes)`);
            } catch (e) {
              toast(errorMessage(e), "error");
            }
          }}
        >
          Refresh library
        </Button>
      </Row>
      <Row title="Upload new imports automatically">
        <Toggle label="Auto upload" checked={s.autoUpload} onChange={(v) => update({ autoUpload: v })} />
      </Row>
      <Row title="Convert WAV/AIFF to FLAC before upload" description="Lossless, saves ~40–60% space. Requires FFmpeg. Lossy files are never re-encoded.">
        <Toggle label="Convert lossless" checked={s.convertLossless} onChange={(v) => update({ convertLossless: v })} />
      </Row>
      {s.convertLossless && (
        <Row title="FFmpeg location" description="Leave empty to use ffmpeg from PATH.">
          <div className="flex gap-2">
            <input value={ffmpeg} onChange={(e) => setFfmpeg(e.target.value)} onBlur={() => update({ ffmpegPath: ffmpeg.trim() || null })} placeholder="ffmpeg" aria-label="FFmpeg path" className="w-56 rounded bg-surface-2 px-3 py-2 text-sm outline-none ring-1 ring-line focus:ring-fg" />
            <Button variant="ghost" onClick={async () => { const p = await openDialog({ multiple: false }); if (typeof p === "string") { setFfmpeg(p); update({ ffmpegPath: p }); } }}>Browse…</Button>
          </div>
        </Row>
      )}
      <Row title="Streaming cache" description={`Songs streamed from the cloud are cached for instant replay (${formatBytes(status.cacheBytes)} used). Offline downloads (${formatBytes(status.offlineBytes)}) are never removed automatically.`}>
        <select aria-label="Cache limit" value={s.cacheLimitBytes} onChange={(e) => update({ cacheLimitBytes: Number(e.target.value) })} className="rounded bg-surface-2 px-3 py-2 text-sm outline-none ring-1 ring-line focus:ring-fg">
          {CACHE_OPTIONS.map((b) => (
            <option key={b} value={b}>
              {formatBytes(b)}
            </option>
          ))}
        </select>
      </Row>

      <div>
        <h3 className="mb-2 text-sm font-semibold">Devices</h3>
        <ul className="space-y-1">
          {devices.data?.devices.filter((d) => !d.revoked_at).map((d) => (
            <li key={d.id} className="flex items-center gap-3 rounded-md px-2 py-2 hover:bg-hover">
              {d.platform === "android" || d.platform === "ios" ? <Smartphone size={16} className="text-muted" /> : <Laptop size={16} className="text-muted" />}
              <span className="flex-1 text-sm">
                {d.name} {d.current && <span className="text-xs text-accent">(this device)</span>}
              </span>
              <span className="text-xs text-muted">active {formatRelative(d.last_seen_at)}</span>
              {!d.current && (
                <Button variant="ghost" className="!h-7" onClick={() => dialogs.open({ kind: "confirm", title: "Revoke device?", message: `“${d.name}” will lose access to your cloud library immediately.`, confirmLabel: "Revoke", danger: true, onConfirm: async () => { await api.cloudRevokeDevice(d.id); devices.reload(); } })}>
                  Revoke
                </Button>
              )}
            </li>
          ))}
        </ul>
      </div>

      <Row title="Disconnect this device" description="Removes this device's token from Windows Credential Manager. Your cloud library and downloads are kept.">
        <Button variant="ghost" onClick={() => dialogs.open({ kind: "confirm", title: "Disconnect from cloud?", message: "This PC goes back to Local Mode. Nothing in your cloud is deleted.", confirmLabel: "Disconnect", danger: true, onConfirm: async () => { await api.cloudDisconnect(); await refreshStatus(); } })}>
          <Trash2 size={14} /> Disconnect
        </Button>
      </Row>
    </div>
  );
}
