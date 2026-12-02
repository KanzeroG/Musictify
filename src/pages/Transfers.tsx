import { ArrowDownToLine, ArrowUpFromLine, CloudOff, RotateCcw, X } from "lucide-react";
import { Button, cx, EmptyState, IconButton } from "@/components/ui";
import { api } from "@/lib/api";
import { formatRelative } from "@/lib/format";
import type { Job } from "@/lib/types";
import { useCloud } from "@/stores/cloud";
import { useUi } from "@/stores/ui";

const LABEL: Record<Job["kind"], string> = { upload: "Upload", download: "Download for offline", cacheDownload: "Stream cache" };

export function TransfersPage() {
  const { status, jobs } = useCloud();
  const navigate = useUi((s) => s.navigate);

  if (status && !status.connected) {
    return (
      <EmptyState
        icon={<CloudOff size={48} />}
        title="Cloud Mode is off"
        description="Musictify is working in Local Mode. Connect your own Cloud API to upload and sync your library."
        action={<Button variant="primary" onClick={() => navigate({ name: "settings", section: "cloud" })}>Set up Cloud Mode</Button>}
      />
    );
  }
  const pending = jobs.filter((j) => j.status === "queued" || j.status === "running");
  const finished = jobs.some((j) => j.status === "done" || j.status === "cancelled");

  return (
    <div className="px-6 pb-10 pt-8">
      <div className="flex items-end justify-between">
        <div>
          <h1 className="text-4xl font-black tracking-tight">Transfers</h1>
          <p className="mt-2 text-sm text-muted">Uploads to and downloads from your cloud. Failed transfers retry automatically with increasing delays.</p>
        </div>
        <div className="flex shrink-0 gap-2">
          <Button variant="ghost" className="whitespace-nowrap" disabled={pending.length === 0} onClick={() => api.cloudCancelAllJobs()}>
            Cancel all
          </Button>
          <Button variant="ghost" className="whitespace-nowrap" disabled={!finished} onClick={() => api.cloudClearJobs()}>
            Clear finished
          </Button>
        </div>
      </div>
      {jobs.length === 0 ? (
        <EmptyState title="No transfers" description="Right-click songs and choose “Upload to cloud”, or upload your whole library from Settings → Cloud." />
      ) : (
        <ul className="mt-6 divide-y divide-line">
          {jobs.map((j) => (
            <li key={j.id} className="flex items-center gap-4 py-3">
              <span className="text-muted">{j.kind === "upload" ? <ArrowUpFromLine size={18} /> : <ArrowDownToLine size={18} />}</span>
              <div className="min-w-0 flex-1">
                <div className="truncate">{j.trackTitle ?? "Removed song"}</div>
                <div className={cx("truncate text-xs", j.status === "failed" ? "text-danger" : "text-muted")}>
                  {LABEL[j.kind]} · {statusText(j)}
                </div>
                {j.status === "running" && (
                  <div className="mt-1.5 h-1 overflow-hidden rounded-full bg-surface-2" role="progressbar" aria-valuenow={Math.round(j.progress * 100)}>
                    <div className="h-full rounded-full bg-accent transition-[width] duration-300" style={{ width: `${Math.round(j.progress * 100)}%` }} />
                  </div>
                )}
              </div>
              {(j.status === "failed" || j.status === "cancelled") && (
                <IconButton label="Retry" onClick={() => api.cloudRetryJob(j.id)}>
                  <RotateCcw size={16} />
                </IconButton>
              )}
              {(j.status === "queued" || j.status === "running") && (
                <IconButton label="Cancel" onClick={() => api.cloudCancelJob(j.id)}>
                  <X size={16} />
                </IconButton>
              )}
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

function statusText(j: Job) {
  switch (j.status) {
    case "running":
      return `${Math.round(j.progress * 100)}%`;
    case "queued":
      return j.attempts > 0 ? `Waiting to retry (attempt ${j.attempts + 1})${j.error ? ` — ${j.error}` : ""}` : "Queued";
    case "done":
      return `Done ${formatRelative(j.updatedAt)}`;
    case "failed":
      return `Failed: ${j.error ?? "unknown error"}`;
    case "cancelled":
      return "Cancelled";
  }
}
