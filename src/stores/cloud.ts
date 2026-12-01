import { listen } from "@tauri-apps/api/event";
import { create } from "zustand";
import { api } from "@/lib/api";
import type { CloudEvent, CloudStatus, Job } from "@/lib/types";
import { toast } from "./ui";

interface CloudStore {
  status: CloudStatus | null;
  jobs: Job[];
  syncing: boolean;
  refreshStatus: () => Promise<void>;
  refreshJobs: () => Promise<void>;
  syncNow: () => Promise<void>;
}

export const useCloud = create<CloudStore>((set, get) => ({
  status: null,
  jobs: [],
  syncing: false,
  refreshStatus: async () => set({ status: await api.cloudStatus() }),
  refreshJobs: async () => set({ jobs: await api.cloudJobs() }),
  syncNow: async () => {
    if (get().syncing) return;
    set({ syncing: true });
    try {
      const [pushed, pulled] = await api.cloudSyncNow();
      toast(pushed || pulled ? `Synced — ${pushed} sent, ${pulled} received` : "Already up to date");
    } catch (e) {
      toast(String(e), "error");
    } finally {
      set({ syncing: false });
    }
  },
}));

/** Active (queued or running) jobs. */
export function activeJobs(jobs: Job[]) {
  return jobs.filter((j) => j.status === "queued" || j.status === "running");
}

let started = false;
let jobsTimer: number | undefined;

export async function startCloudEvents() {
  if (started) return;
  started = true;
  const s = useCloud;
  // Coalesce bursts of job events into one refresh.
  const scheduleJobs = () => {
    window.clearTimeout(jobsTimer);
    jobsTimer = window.setTimeout(() => s.getState().refreshJobs(), 150);
  };
  await listen<CloudEvent>("cloud://event", ({ payload }) => {
    switch (payload.type) {
      case "jobsChanged":
        scheduleJobs();
        break;
      case "jobProgress":
        s.setState((st) => ({ jobs: st.jobs.map((j) => (j.id === payload.id ? { ...j, progress: payload.progress, status: "running" } : j)) }));
        break;
      case "statusChanged":
        s.getState().refreshStatus();
        break;
      case "syncFinished":
        s.getState().refreshStatus();
        if (payload.error) toast(`Cloud sync failed: ${payload.error}`, "warning");
        break;
      case "libraryChanged":
        break;
    }
  });
  await Promise.all([s.getState().refreshStatus(), s.getState().refreshJobs()]);
}
