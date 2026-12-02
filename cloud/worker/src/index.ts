// Musictify Cloud API — routes. Every route except /v1/health, /v1/auth/* and signed
// /v1/stream/* URLs requires a device access token.

import { authenticate, pair, refresh, verifyStreamUrl } from "./auth";
import { cancelJob, claimJob, createJob, listJobs, remoteIngestEnabled, updateJob } from "./ingest";
import { abortUpload, completeUpload, createUpload, orphans, PART_SIZE, streamObject, streamUrl, uploadPart, usage } from "./media";
import { S3Backend } from "./s3";
import { R2Backend, type StorageBackend } from "./storage";
import { pull, push } from "./sync";
import { Env, errorResponse, HttpError, json } from "./util";

// Note: the main module must only export handlers; workerd treats named exports as entrypoints.
const API_VERSION = 1;

function storage(env: Env): StorageBackend {
  if (env.S3_ENDPOINT) {
    if (!env.S3_BUCKET || !env.S3_ACCESS_KEY_ID || !env.S3_SECRET_ACCESS_KEY) {
      throw new HttpError(503, "not_configured", "S3_BUCKET, S3_ACCESS_KEY_ID and S3_SECRET_ACCESS_KEY must be set");
    }
    return new S3Backend({
      endpoint: env.S3_ENDPOINT,
      bucket: env.S3_BUCKET,
      region: env.S3_REGION,
      accessKeyId: env.S3_ACCESS_KEY_ID,
      secretAccessKey: env.S3_SECRET_ACCESS_KEY,
    });
  }
  if (!env.MEDIA) throw new HttpError(503, "not_configured", "No storage is configured");
  return new R2Backend(env.MEDIA);
}

async function route(req: Request, env: Env): Promise<Response> {
  const url = new URL(req.url);
  const p = url.pathname.replace(/\/+$/, "");
  const m = req.method;

  // ---- public ----
  if (p === "/v1/health" && m === "GET") return json({ ok: true, service: "musictify-api", apiVersion: API_VERSION });
  if (p === "/v1/auth/pair" && m === "POST") return pair(req, env);
  if (p === "/v1/auth/refresh" && m === "POST") return refresh(req, env);
  if (p.startsWith("/v1/stream/") && (m === "GET" || m === "HEAD")) {
    const key = decodeURIComponent(p.slice("/v1/stream/".length));
    await verifyStreamUrl(env, key, url);
    return streamObject(req, storage(env), key);
  }
  // Compute-service endpoints authenticate with their own token.
  if (p === "/v1/ingest/claim" && m === "POST") return claimJob(req, env);
  const jobUpdate = /^\/v1\/ingest\/jobs\/([a-f0-9]+)\/report$/.exec(p);
  if (jobUpdate && m === "POST") return updateJob(req, env, jobUpdate[1]);

  // ---- device-authenticated ----
  const dev = await authenticate(req, env);

  if (p === "/v1/info" && m === "GET") {
    return json({ apiVersion: API_VERSION, device: dev, usage: await usage(env), partSize: PART_SIZE, features: { remoteIngest: remoteIngestEnabled(env) } });
  }
  if (p === "/v1/usage" && m === "GET") return json(await usage(env));

  if (p === "/v1/devices" && m === "GET") {
    const r = await env.DB.prepare("SELECT id, name, platform, created_at, last_seen_at, revoked_at FROM devices ORDER BY created_at").all();
    return json({ devices: r.results.map((d) => ({ ...d, current: d.id === dev.id })) });
  }
  const devMatch = /^\/v1\/devices\/([a-f0-9]+)$/.exec(p);
  if (devMatch && m === "DELETE") {
    await env.DB.prepare("UPDATE devices SET revoked_at = ? WHERE id = ? AND revoked_at IS NULL").bind(Date.now(), devMatch[1]).run();
    return new Response(null, { status: 204 });
  }

  if (p === "/v1/uploads" && m === "POST") return createUpload(req, env, storage(env), dev);
  const part = /^\/v1\/uploads\/([^/]+)\/parts\/(\d+)$/.exec(p);
  if (part && m === "PUT") return uploadPart(req, env, storage(env), decodeURIComponent(part[1]), Number(part[2]));
  const up = /^\/v1\/uploads\/([^/]+)(\/complete)?$/.exec(p);
  if (up && up[2] && m === "POST") return completeUpload(req, env, storage(env), dev, decodeURIComponent(up[1]));
  if (up && !up[2] && m === "DELETE") return abortUpload(env, storage(env), decodeURIComponent(up[1]));

  if (p.startsWith("/v1/objects/")) {
    const rest = decodeURIComponent(p.slice("/v1/objects/".length));
    if (rest.endsWith("/url") && m === "GET") return streamUrl(req, env, rest.slice(0, -4));
    if (m === "GET" || m === "HEAD") return streamObject(req, storage(env), rest);
  }

  if (p === "/v1/sync/push" && m === "POST") return push(req, env, dev);
  if (p === "/v1/sync/pull" && m === "GET") return pull(url, env);

  if (p === "/v1/maintenance/orphans" && m === "POST") return orphans(env, storage(env), url.searchParams.get("apply") === "true");

  if (p === "/v1/ingest/jobs" && m === "POST") return createJob(req, env, dev);
  if (p === "/v1/ingest/jobs" && m === "GET") return listJobs(env);
  const job = /^\/v1\/ingest\/jobs\/([a-f0-9]+)$/.exec(p);
  if (job && m === "DELETE") return cancelJob(env, job[1]);

  throw new HttpError(404, "not_found", "No such endpoint");
}

export default {
  async fetch(req: Request, env: Env): Promise<Response> {
    try {
      return await route(req, env);
    } catch (e) {
      return errorResponse(e);
    }
  },
} satisfies ExportedHandler<Env>;
