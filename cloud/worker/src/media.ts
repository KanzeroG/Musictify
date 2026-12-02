// Uploads (quota-checked, deduplicated, resumable multipart) and Range streaming.

import { Device, signStreamUrl } from "./auth";
import type { StorageBackend } from "./storage";
import { Env, HttpError, json, now, OBJECT_KEY, quotaBytes, readJson } from "./util";

/** Parts must be >= 5 MiB (except the last) and fit in one Worker request. */
export const PART_SIZE = 8 * 1024 * 1024;
const ALLOWED_TYPES: Record<string, string[]> = {
  audio: ["audio/mpeg", "audio/flac", "audio/ogg", "audio/opus", "audio/mp4", "audio/aac", "audio/wav", "audio/x-wav", "audio/aiff", "audio/x-aiff"],
  artwork: ["image/jpeg", "image/png", "image/webp", "image/gif"],
};
const EXT: Record<string, string> = {
  "audio/mpeg": "mp3",
  "audio/flac": "flac",
  "audio/ogg": "ogg",
  "audio/opus": "opus",
  "audio/mp4": "m4a",
  "audio/aac": "aac",
  "audio/wav": "wav",
  "audio/x-wav": "wav",
  "audio/aiff": "aiff",
  "audio/x-aiff": "aiff",
  "image/jpeg": "jpg",
  "image/png": "png",
  "image/webp": "webp",
  "image/gif": "gif",
};
const MAX_SIZE = { audio: 2 * 1024 ** 3, artwork: 20 * 1024 ** 2 };

export async function usage(env: Env) {
  const row = await env.DB.prepare(
    "SELECT (SELECT COALESCE(SUM(size), 0) FROM objects) AS stored, (SELECT COALESCE(SUM(size), 0) FROM uploads) AS reserved, (SELECT COUNT(*) FROM objects) AS count",
  ).first<{ stored: number; reserved: number; count: number }>();
  return { usedBytes: row?.stored ?? 0, reservedBytes: row?.reserved ?? 0, objectCount: row?.count ?? 0, quotaBytes: quotaBytes(env) };
}

interface CreateUpload {
  kind: "audio" | "artwork";
  sha256: string;
  size: number;
  contentType: string;
}

/**
 * Start an upload. If an object with the same content hash exists it is reused (dedupe across
 * devices) and no upload is needed. Otherwise the size is reserved against the quota.
 */
export async function createUpload(req: Request, env: Env, store: StorageBackend, dev: Device): Promise<Response> {
  const b = await readJson<CreateUpload>(req, 4096);
  if (b.kind !== "audio" && b.kind !== "artwork") throw new HttpError(400, "bad_kind", "kind must be audio or artwork");
  if (!/^[a-f0-9]{64}$/.test(b.sha256 ?? "")) throw new HttpError(400, "bad_hash", "sha256 must be 64 lowercase hex characters");
  if (!Number.isInteger(b.size) || b.size <= 0 || b.size > MAX_SIZE[b.kind]) throw new HttpError(400, "bad_size", "Invalid size");
  if (!ALLOWED_TYPES[b.kind].includes(b.contentType)) throw new HttpError(415, "bad_type", `Unsupported content type ${b.contentType}`);
  const key = `${b.kind}/${b.sha256}.${EXT[b.contentType]}`;

  const existing = await env.DB.prepare("SELECT size FROM objects WHERE key = ?").bind(key).first();
  if (existing) return json({ key, exists: true });

  const u = await usage(env);
  if (u.usedBytes + u.reservedBytes + b.size > u.quotaBytes) {
    throw new HttpError(507, "quota_exceeded", `Storage quota exceeded (${u.usedBytes + u.reservedBytes} of ${u.quotaBytes} bytes used)`);
  }
  const uploadId = await store.createMultipart(key, b.contentType);
  await env.DB.prepare("INSERT INTO uploads (upload_id, key, kind, size, sha256, content_type, device_id, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?)")
    .bind(uploadId, key, b.kind, b.size, b.sha256, b.contentType, dev.id, now())
    .run();
  return json({ key, exists: false, uploadId, partSize: PART_SIZE, partCount: Math.max(1, Math.ceil(b.size / PART_SIZE)) }, 201);
}

async function getUpload(env: Env, uploadId: string) {
  const u = await env.DB.prepare("SELECT * FROM uploads WHERE upload_id = ?").bind(uploadId).first<{
    upload_id: string;
    key: string;
    kind: string;
    size: number;
    sha256: string;
    content_type: string;
  }>();
  if (!u) throw new HttpError(404, "no_upload", "Unknown or expired upload");
  return u;
}

export async function uploadPart(req: Request, env: Env, store: StorageBackend, uploadId: string, partNumber: number): Promise<Response> {
  const u = await getUpload(env, uploadId);
  const partCount = Math.max(1, Math.ceil(u.size / PART_SIZE));
  if (!Number.isInteger(partNumber) || partNumber < 1 || partNumber > partCount) throw new HttpError(400, "bad_part", "Invalid part number");
  const expected = partNumber < partCount ? PART_SIZE : u.size - PART_SIZE * (partCount - 1);
  const len = Number(req.headers.get("content-length"));
  if (len !== expected) throw new HttpError(400, "bad_part_size", `Part ${partNumber} must be ${expected} bytes`);
  if (!req.body) throw new HttpError(400, "no_body", "Missing body");
  const part = await store.uploadPart(u.key, uploadId, partNumber, req.body, expected);
  return json(part);
}

export async function completeUpload(req: Request, env: Env, store: StorageBackend, dev: Device, uploadId: string): Promise<Response> {
  const u = await getUpload(env, uploadId);
  const b = await readJson<{ parts: { partNumber: number; etag: string }[] }>(req, 1_000_000);
  if (!Array.isArray(b.parts) || b.parts.length === 0) throw new HttpError(400, "no_parts", "parts is required");
  const parts = [...b.parts].sort((a, c) => a.partNumber - c.partNumber);
  const obj = await store.completeMultipart(u.key, uploadId, parts);
  if (obj.size !== u.size) {
    // Never keep an object whose size differs from what was declared (and reserved).
    await store.delete([u.key]);
    await env.DB.prepare("DELETE FROM uploads WHERE upload_id = ?").bind(uploadId).run();
    throw new HttpError(400, "size_mismatch", `Uploaded ${obj.size} bytes, declared ${u.size}`);
  }
  await env.DB.batch([
    env.DB.prepare("INSERT OR IGNORE INTO objects (key, kind, size, sha256, content_type, created_at, created_by) VALUES (?, ?, ?, ?, ?, ?, ?)").bind(
      u.key,
      u.kind,
      u.size,
      u.sha256,
      u.content_type,
      now(),
      dev.id,
    ),
    env.DB.prepare("DELETE FROM uploads WHERE upload_id = ?").bind(uploadId),
  ]);
  return json({ key: u.key, size: u.size });
}

export async function abortUpload(env: Env, store: StorageBackend, uploadId: string): Promise<Response> {
  const u = await getUpload(env, uploadId);
  await store.abortMultipart(u.key, uploadId).catch(() => {});
  await env.DB.prepare("DELETE FROM uploads WHERE upload_id = ?").bind(uploadId).run();
  return new Response(null, { status: 204 });
}

/** Stream an object with HTTP Range support (206 / 416). */
export async function streamObject(req: Request, store: StorageBackend, key: string): Promise<Response> {
  if (!OBJECT_KEY.test(key)) throw new HttpError(400, "bad_key", "Invalid object key");
  const head = await store.head(key);
  if (!head) throw new HttpError(404, "not_found", "Object not found");
  const base: Record<string, string> = {
    "accept-ranges": "bytes",
    "content-type": head.contentType,
    etag: head.etag,
    // Content-addressed keys never change, so private caching is safe.
    "cache-control": "private, max-age=31536000, immutable",
  };

  const rangeHeader = req.headers.get("range");
  if (rangeHeader) {
    const m = /^bytes=(\d*)-(\d*)$/.exec(rangeHeader.trim());
    const start = m?.[1] ? Number(m[1]) : undefined;
    const end = m?.[2] ? Number(m[2]) : undefined;
    const invalid = !m || (start === undefined && end === undefined) || (start !== undefined && start >= head.size) || (start !== undefined && end !== undefined && end < start);
    if (invalid) return new Response(null, { status: 416, headers: { ...base, "content-range": `bytes */${head.size}` } });
  }
  if (req.method === "HEAD") return new Response(null, { headers: { ...base, "content-length": String(head.size) } });

  const o = await store.get(key, rangeHeader ? new Headers({ range: rangeHeader }) : undefined);
  if (!o) throw new HttpError(404, "not_found", "Object not found");
  if (o.range) {
    const { offset, length } = o.range;
    return new Response(o.body, {
      status: 206,
      headers: { ...base, "content-length": String(length), "content-range": `bytes ${offset}-${offset + length - 1}/${o.size}` },
    });
  }
  return new Response(o.body, { headers: { ...base, "content-length": String(o.size) } });
}

export async function streamUrl(req: Request, env: Env, key: string): Promise<Response> {
  if (!OBJECT_KEY.test(key)) throw new HttpError(400, "bad_key", "Invalid object key");
  const exists = await env.DB.prepare("SELECT 1 FROM objects WHERE key = ?").bind(key).first();
  if (!exists) throw new HttpError(404, "not_found", "Object not found");
  return json(await signStreamUrl(env, new URL(req.url).origin, key));
}

/**
 * Delete objects no longer referenced by any live track and older than a grace period
 * (protects uploads whose metadata hasn't been synced yet). Dry run unless `apply`.
 */
export async function orphans(env: Env, store: StorageBackend, apply: boolean): Promise<Response> {
  const graceMs = 24 * 60 * 60 * 1000;
  const rows = await env.DB.prepare(
    `SELECT key, size FROM objects WHERE created_at < ?1 AND key NOT IN (
       SELECT json_extract(data, '$.audioKey') FROM entities WHERE kind = 'track' AND deleted = 0 AND json_extract(data, '$.audioKey') IS NOT NULL
       UNION SELECT json_extract(data, '$.artworkKey') FROM entities WHERE kind = 'track' AND deleted = 0 AND json_extract(data, '$.artworkKey') IS NOT NULL
       UNION SELECT json_extract(data, '$.artworkKey') FROM entities WHERE kind = 'playlist' AND deleted = 0 AND json_extract(data, '$.artworkKey') IS NOT NULL)`,
  )
    .bind(now() - graceMs)
    .all<{ key: string; size: number }>();
  const found = rows.results.length;
  // Applying may be limited per call; the caller repeats while `remaining` is above zero.
  const batch = apply ? rows.results.slice(0, store.maxDeletes ?? found) : rows.results;
  const keys = batch.map((r) => r.key);
  const bytes = batch.reduce((a, r) => a + r.size, 0);
  if (apply && keys.length) {
    await store.delete(keys);
    const stmts = keys.map((k) => env.DB.prepare("DELETE FROM objects WHERE key = ?").bind(k));
    for (let i = 0; i < stmts.length; i += 100) await env.DB.batch(stmts.slice(i, i + 100));
  }
  return json({ orphans: keys.length, bytes, deleted: apply, remaining: found - keys.length });
}
