// Remote ingestion job queue (contract only). Cloudflare Workers cannot run FFmpeg or
// long-running downloads, so this API just stores jobs. A separate compute service that the
// user runs (container, VM, ...) authenticates with INGEST_WORKER_TOKEN, claims jobs,
// processes them, uploads results through the normal upload API and reports status here.
// When INGEST_WORKER_TOKEN is unset the remote-ingestion endpoints are disabled.

import type { Device } from "./auth";
import { Env, HttpError, json, now, randomId, readJson, safeEqual } from "./util";

const STATUSES = ["queued", "claimed", "running", "done", "failed", "cancelled"] as const;

export function remoteIngestEnabled(env: Env) {
  return !!env.INGEST_WORKER_TOKEN && env.INGEST_WORKER_TOKEN.length >= 32;
}

function requireEnabled(env: Env) {
  if (!remoteIngestEnabled(env)) throw new HttpError(404, "disabled", "Remote ingestion is not configured on this server");
}

export async function createJob(req: Request, env: Env, dev: Device): Promise<Response> {
  requireEnabled(env);
  const b = await readJson<{ source: { type: string; url?: string }; options?: Record<string, unknown> }>(req, 16_384);
  if (b.source?.type !== "url" || typeof b.source.url !== "string") throw new HttpError(400, "bad_source", "source must be { type: 'url', url }");
  let u: URL;
  try {
    u = new URL(b.source.url);
  } catch {
    throw new HttpError(400, "bad_url", "Invalid URL");
  }
  if (u.protocol !== "https:") throw new HttpError(400, "bad_url", "Only https:// sources are accepted");
  const id = randomId(12);
  const t = now();
  await env.DB.prepare("INSERT INTO ingest_jobs (id, source, options, status, created_by, created_at, updated_at) VALUES (?, ?, ?, 'queued', ?, ?, ?)")
    .bind(id, JSON.stringify({ type: "url", url: u.toString() }), JSON.stringify(b.options ?? {}), dev.id, t, t)
    .run();
  return json({ id, status: "queued" }, 201);
}

export async function listJobs(env: Env): Promise<Response> {
  requireEnabled(env);
  const r = await env.DB.prepare("SELECT * FROM ingest_jobs ORDER BY created_at DESC LIMIT 200").all();
  return json({ jobs: r.results.map(row) });
}

export async function cancelJob(env: Env, id: string): Promise<Response> {
  requireEnabled(env);
  const r = await env.DB.prepare("UPDATE ingest_jobs SET status = 'cancelled', updated_at = ? WHERE id = ? AND status IN ('queued', 'claimed', 'running')").bind(now(), id).run();
  if (!r.meta.changes) throw new HttpError(409, "not_cancellable", "Job is not running");
  return json({ id, status: "cancelled" });
}

// ---- compute-service side ----

async function authWorker(req: Request, env: Env) {
  requireEnabled(env);
  const h = req.headers.get("authorization") ?? "";
  if (!(await safeEqual(h, `Bearer ${env.INGEST_WORKER_TOKEN}`))) throw new HttpError(401, "unauthorized", "Invalid ingest worker token");
}

/** Atomically claim the oldest queued job. */
export async function claimJob(req: Request, env: Env): Promise<Response> {
  await authWorker(req, env);
  const worker = (req.headers.get("x-ingest-worker") ?? "worker").slice(0, 80);
  const job = await env.DB.prepare(
    `UPDATE ingest_jobs SET status = 'claimed', claimed_by = ?, updated_at = ?
     WHERE id = (SELECT id FROM ingest_jobs WHERE status = 'queued' ORDER BY created_at LIMIT 1) RETURNING *`,
  )
    .bind(worker, now())
    .first();
  return job ? json({ job: row(job) }) : new Response(null, { status: 204 });
}

export async function updateJob(req: Request, env: Env, id: string): Promise<Response> {
  await authWorker(req, env);
  const b = await readJson<{ status?: string; progress?: number; result?: unknown; error?: string }>(req, 65_536);
  if (b.status && !(STATUSES as readonly string[]).includes(b.status)) throw new HttpError(400, "bad_status", "Invalid status");
  const r = await env.DB.prepare(
    `UPDATE ingest_jobs SET status = COALESCE(?, status), progress = COALESCE(?, progress), result = COALESCE(?, result),
       error = COALESCE(?, error), updated_at = ? WHERE id = ? AND status != 'cancelled'`,
  )
    .bind(b.status ?? null, b.progress ?? null, b.result === undefined ? null : JSON.stringify(b.result), b.error ?? null, now(), id)
    .run();
  if (!r.meta.changes) throw new HttpError(409, "gone", "Job not found or cancelled");
  return json({ id });
}

function row(r: Record<string, unknown>) {
  return {
    id: r.id,
    source: JSON.parse(String(r.source)),
    options: JSON.parse(String(r.options ?? "{}")),
    status: r.status,
    progress: r.progress,
    result: r.result ? JSON.parse(String(r.result)) : null,
    error: r.error,
    createdBy: r.created_by,
    createdAt: r.created_at,
    updatedAt: r.updated_at,
  };
}
