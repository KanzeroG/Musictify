// Cross-device library sync: entities are JSON documents with last-writer-wins resolution
// (higher updatedAt wins; ties broken by device id so every replica converges identically).

import type { Device } from "./auth";
import { Env, HttpError, json, readJson } from "./util";

export const SYNC_KINDS = ["track", "playlist", "playlist_folder", "favorite", "play", "setting"] as const;
const MAX_CHANGES = 500;
const MAX_DOC_BYTES = 64 * 1024;

interface Change {
  kind: string;
  id: string;
  data?: unknown;
  updatedAt: number;
  deleted?: boolean;
}

export async function push(req: Request, env: Env, dev: Device): Promise<Response> {
  const body = await readJson<{ changes: Change[] }>(req, 8_000_000);
  if (!Array.isArray(body.changes)) throw new HttpError(400, "bad_changes", "changes must be an array");
  if (body.changes.length > MAX_CHANGES) throw new HttpError(413, "too_many", `At most ${MAX_CHANGES} changes per request`);
  if (body.changes.length === 0) return json({ applied: 0, cursor: await cursor(env) });

  for (const c of body.changes) {
    if (!(SYNC_KINDS as readonly string[]).includes(c.kind)) throw new HttpError(400, "bad_kind", `Unknown kind ${c.kind}`);
    if (typeof c.id !== "string" || c.id.length < 1 || c.id.length > 200) throw new HttpError(400, "bad_id", "Invalid id");
    if (!Number.isInteger(c.updatedAt) || c.updatedAt <= 0) throw new HttpError(400, "bad_time", "updatedAt must be epoch ms");
    if (!c.deleted && (c.data === undefined || JSON.stringify(c.data).length > MAX_DOC_BYTES)) throw new HttpError(400, "bad_data", `Invalid data for ${c.kind}/${c.id}`);
  }

  // Reserve a contiguous block of sequence numbers, then upsert every change in one transaction.
  const reserve = await env.DB.prepare("UPDATE counters SET value = value + ? WHERE name = 'seq' RETURNING value").bind(body.changes.length).first<{ value: number }>();
  const base = (reserve?.value ?? body.changes.length) - body.changes.length;
  const stmts = body.changes.map((c, i) =>
    env.DB.prepare(
      `INSERT INTO entities (kind, id, data, updated_at, deleted, device_id, seq) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
       ON CONFLICT(kind, id) DO UPDATE SET data = excluded.data, updated_at = excluded.updated_at, deleted = excluded.deleted,
         device_id = excluded.device_id, seq = excluded.seq
       WHERE excluded.updated_at > entities.updated_at
          OR (excluded.updated_at = entities.updated_at AND excluded.device_id > entities.device_id)`,
    ).bind(c.kind, c.id, c.deleted ? null : JSON.stringify(c.data), c.updatedAt, c.deleted ? 1 : 0, dev.id, base + i + 1),
  );
  const results = await env.DB.batch(stmts);
  const applied = results.reduce((n, r) => n + (r.meta.changes ?? 0), 0);
  return json({ applied, rejectedAsStale: body.changes.length - applied, cursor: await cursor(env) });
}

async function cursor(env: Env): Promise<number> {
  const r = await env.DB.prepare("SELECT value FROM counters WHERE name = 'seq'").first<{ value: number }>();
  return r?.value ?? 0;
}

export async function pull(url: URL, env: Env): Promise<Response> {
  const since = Math.max(0, Number(url.searchParams.get("since") ?? "0") || 0);
  const limit = Math.min(1000, Math.max(1, Number(url.searchParams.get("limit") ?? "500") || 500));
  const rows = await env.DB.prepare("SELECT kind, id, data, updated_at, deleted, device_id, seq FROM entities WHERE seq > ? ORDER BY seq LIMIT ?")
    .bind(since, limit + 1)
    .all<{ kind: string; id: string; data: string | null; updated_at: number; deleted: number; device_id: string; seq: number }>();
  const more = rows.results.length > limit;
  const page = rows.results.slice(0, limit);
  return json({
    changes: page.map((r) => ({
      kind: r.kind,
      id: r.id,
      data: r.data ? JSON.parse(r.data) : null,
      updatedAt: r.updated_at,
      deleted: r.deleted === 1,
      deviceId: r.device_id,
      seq: r.seq,
    })),
    cursor: page.length ? page[page.length - 1].seq : since,
    more,
  });
}
