import { exports } from "cloudflare:workers";
import { describe, expect, it } from "vitest";

const BASE = "https://api.test";
const PASS = "correct horse battery";
const PART = 8 * 1024 * 1024;

const call = (path: string, init: RequestInit & { token?: string } = {}) => {
  const headers = new Headers(init.headers);
  if (init.token) headers.set("authorization", `Bearer ${init.token}`);
  return exports.default.fetch(new Request(`${BASE}${path}`, { ...init, headers }));
};

async function pairDevice(name = "Desktop") {
  const r = await call("/v1/auth/pair", { method: "POST", body: JSON.stringify({ passphrase: PASS, deviceName: name, platform: "windows" }) });
  expect(r.status).toBe(200);
  return (await r.json()) as { deviceId: string; refreshToken: string; accessToken: string };
}

async function sha256(bytes: Uint8Array) {
  const d = await crypto.subtle.digest("SHA-256", bytes);
  return [...new Uint8Array(d)].map((x) => x.toString(16).padStart(2, "0")).join("");
}

/** Upload bytes through the multipart API like the desktop client does. */
async function upload(token: string, bytes: Uint8Array, contentType = "audio/flac") {
  const hash = await sha256(bytes);
  const start = await call("/v1/uploads", { method: "POST", token, body: JSON.stringify({ kind: "audio", sha256: hash, size: bytes.length, contentType }) });
  const s = (await start.json()) as { key: string; exists: boolean; uploadId?: string; partCount?: number };
  if (s.exists) return { ...s, status: start.status };
  const parts = [];
  for (let i = 0; i < s.partCount!; i++) {
    const chunk = bytes.slice(i * PART, (i + 1) * PART);
    const r = await call(`/v1/uploads/${encodeURIComponent(s.uploadId!)}/parts/${i + 1}`, {
      method: "PUT",
      token,
      body: chunk,
      headers: { "content-length": String(chunk.length) },
    });
    expect(r.status).toBe(200);
    parts.push(await r.json());
  }
  const done = await call(`/v1/uploads/${encodeURIComponent(s.uploadId!)}/complete`, { method: "POST", token, body: JSON.stringify({ parts }) });
  expect(done.status).toBe(200);
  return { ...s, status: done.status };
}

function randomBytes(n: number) {
  const b = new Uint8Array(n);
  for (let i = 0; i < n; i += 65536) crypto.getRandomValues(b.subarray(i, Math.min(n, i + 65536)));
  return b;
}

describe("auth", () => {
  it("health is public, everything else needs a token", async () => {
    expect((await call("/v1/health")).status).toBe(200);
    expect((await call("/v1/info")).status).toBe(401);
    expect((await call("/v1/info", { token: "garbage.token" })).status).toBe(401);
  });

  it("pairs a device, refreshes tokens and revokes devices", async () => {
    const d = await pairDevice();
    const info = await call("/v1/info", { token: d.accessToken });
    expect(info.status).toBe(200);
    const body = (await info.json()) as { usage: { quotaBytes: number }; features: { remoteIngest: boolean } };
    expect(body.usage.quotaBytes).toBe(20 * 1024 * 1024);
    expect(body.features.remoteIngest).toBe(true);

    const r = await call("/v1/auth/refresh", { method: "POST", body: JSON.stringify({ refreshToken: d.refreshToken }) });
    expect(r.status).toBe(200);

    // A second device revokes the first: both its refresh and access tokens stop working.
    const other = await pairDevice("Phone");
    expect((await call(`/v1/devices/${d.deviceId}`, { method: "DELETE", token: other.accessToken })).status).toBe(204);
    expect((await call("/v1/info", { token: d.accessToken })).status).toBe(401);
    expect((await call("/v1/auth/refresh", { method: "POST", body: JSON.stringify({ refreshToken: d.refreshToken }) })).status).toBe(401);
  });

  it("rejects wrong passphrases and rate-limits brute force", async () => {
    const bad = () =>
      call("/v1/auth/pair", { method: "POST", headers: { "cf-connecting-ip": "203.0.113.9" }, body: JSON.stringify({ passphrase: "nope" }) });
    for (let i = 0; i < 10; i++) expect((await bad()).status).toBe(401);
    expect((await bad()).status).toBe(429);
  });
});

describe("media", () => {
  it("uploads multipart, dedupes by content hash and streams byte ranges", async () => {
    const { accessToken: t } = await pairDevice();
    const bytes = randomBytes(PART + 12345); // two parts
    const up = await upload(t, bytes);
    expect(up.key).toMatch(/^audio\/[a-f0-9]{64}\.flac$/);

    // Same content again: no upload needed.
    const again = await upload(t, bytes);
    expect(again.exists).toBe(true);

    const full = await call(`/v1/objects/${up.key}`, { token: t });
    expect(full.status).toBe(200);
    expect(full.headers.get("accept-ranges")).toBe("bytes");
    expect(new Uint8Array(await full.arrayBuffer())).toEqual(bytes);

    const ranged = await call(`/v1/objects/${up.key}`, { token: t, headers: { range: "bytes=100-199" } });
    expect(ranged.status).toBe(206);
    expect(ranged.headers.get("content-range")).toBe(`bytes 100-199/${bytes.length}`);
    expect(new Uint8Array(await ranged.arrayBuffer())).toEqual(bytes.slice(100, 200));

    const suffix = await call(`/v1/objects/${up.key}`, { token: t, headers: { range: "bytes=-10" } });
    expect(suffix.status).toBe(206);
    expect(new Uint8Array(await suffix.arrayBuffer())).toEqual(bytes.slice(-10));

    const unsatisfiable = await call(`/v1/objects/${up.key}`, { token: t, headers: { range: `bytes=${bytes.length + 5}-` } });
    expect(unsatisfiable.status).toBe(416);

    // Signed stream URL works without a token, and fails once tampered with.
    const { url } = (await (await call(`/v1/objects/${up.key}/url`, { token: t })).json()) as { url: string };
    const path = url.replace(BASE, "");
    const viaUrl = await call(path, { headers: { range: "bytes=0-3" } });
    expect(viaUrl.status).toBe(206);
    expect((await call(path.replace(/sig=./, "sig=X"))).status).toBe(403);

    const usage = (await (await call("/v1/usage", { token: t })).json()) as { usedBytes: number; objectCount: number };
    expect(usage.objectCount).toBeGreaterThanOrEqual(1);
  });

  it("enforces the storage quota and validates parts", async () => {
    const { accessToken: t } = await pairDevice();
    const tooBig = await call("/v1/uploads", {
      method: "POST",
      token: t,
      body: JSON.stringify({ kind: "audio", sha256: "a".repeat(64), size: 50 * 1024 * 1024, contentType: "audio/mpeg" }),
    });
    expect(tooBig.status).toBe(507);

    const start = await call("/v1/uploads", { method: "POST", token: t, body: JSON.stringify({ kind: "audio", sha256: "b".repeat(64), size: 1000, contentType: "audio/mpeg" }) });
    const s = (await start.json()) as { uploadId: string };
    const wrongSize = await call(`/v1/uploads/${encodeURIComponent(s.uploadId)}/parts/1`, { method: "PUT", token: t, body: new Uint8Array(10), headers: { "content-length": "10" } });
    expect(wrongSize.status).toBe(400);
    expect((await call(`/v1/uploads/${encodeURIComponent(s.uploadId)}`, { method: "DELETE", token: t })).status).toBe(204);

    const badType = await call("/v1/uploads", { method: "POST", token: t, body: JSON.stringify({ kind: "audio", sha256: "c".repeat(64), size: 10, contentType: "text/html" }) });
    expect(badType.status).toBe(415);
    // Encoded traversal reaches the handler and is rejected by the key validator.
    expect((await call("/v1/objects/audio%2F..%2F..%2Fsecret", { token: t })).status).toBe(400);
  });
});

describe("sync", () => {
  it("pushes, pulls and resolves conflicts last-writer-wins", async () => {
    const a = await pairDevice("A");
    const b = await pairDevice("B");
    const push = (t: string, changes: unknown[]) => call("/v1/sync/push", { method: "POST", token: t, body: JSON.stringify({ changes }) });

    expect((await push(a.accessToken, [{ kind: "playlist", id: "p1", data: { name: "Road" }, updatedAt: 1000 }])).status).toBe(200);
    // B has an older edit: rejected as stale.
    const stale = (await (await push(b.accessToken, [{ kind: "playlist", id: "p1", data: { name: "Old" }, updatedAt: 900 }])).json()) as { applied: number };
    expect(stale.applied).toBe(0);
    // B has a newer edit: wins.
    await push(b.accessToken, [{ kind: "playlist", id: "p1", data: { name: "Road Trip" }, updatedAt: 2000 }, { kind: "favorite", id: "track:t1", data: {}, updatedAt: 2000 }]);
    // Deletion tombstone.
    await push(a.accessToken, [{ kind: "favorite", id: "track:t1", deleted: true, updatedAt: 3000 }]);

    const page = (await (await call("/v1/sync/pull?since=0", { token: a.accessToken })).json()) as {
      changes: { kind: string; id: string; data: { name?: string } | null; deleted: boolean; seq: number }[];
      cursor: number;
    };
    const pl = page.changes.find((c) => c.id === "p1")!;
    expect(pl.data!.name).toBe("Road Trip");
    expect(page.changes.find((c) => c.id === "track:t1")!.deleted).toBe(true);

    const next = (await (await call(`/v1/sync/pull?since=${page.cursor}`, { token: a.accessToken })).json()) as { changes: unknown[] };
    expect(next.changes).toHaveLength(0);

    expect((await push(a.accessToken, [{ kind: "bogus", id: "x", data: {}, updatedAt: 1 }])).status).toBe(400);
  });

  it("keeps referenced objects during orphan cleanup", async () => {
    const { accessToken: t } = await pairDevice();
    const kept = await upload(t, randomBytes(1000));
    await call("/v1/sync/push", { method: "POST", token: t, body: JSON.stringify({ changes: [{ kind: "track", id: "t1", data: { audioKey: kept.key }, updatedAt: 1 }] }) });
    const r = (await (await call("/v1/maintenance/orphans", { method: "POST", token: t })).json()) as { orphans: number; deleted: boolean };
    // Fresh uploads are inside the grace period, so nothing is an orphan yet.
    expect(r).toMatchObject({ orphans: 0, deleted: false });
  });
});

describe("remote ingestion contract", () => {
  it("queues jobs for devices and lets the compute service claim and report", async () => {
    const { accessToken: t } = await pairDevice();
    const created = await call("/v1/ingest/jobs", { method: "POST", token: t, body: JSON.stringify({ source: { type: "url", url: "https://example.org/a.flac" } }) });
    expect(created.status).toBe(201);
    const { id } = (await created.json()) as { id: string };
    expect((await call("/v1/ingest/jobs", { method: "POST", token: t, body: JSON.stringify({ source: { type: "url", url: "file:///etc/passwd" } }) })).status).toBe(400);

    expect((await call("/v1/ingest/claim", { method: "POST" })).status).toBe(401);
    const worker = { authorization: "Bearer ingest-token-that-is-at-least-32-bytes-long" };
    const claim = (await (await call("/v1/ingest/claim", { method: "POST", headers: worker })).json()) as { job: { id: string; status: string } };
    expect(claim.job).toMatchObject({ id, status: "claimed" });
    expect((await call(`/v1/ingest/jobs/${id}/report`, { method: "POST", headers: worker, body: JSON.stringify({ status: "done", progress: 1 }) })).status).toBe(200);
    const list = (await (await call("/v1/ingest/jobs", { token: t })).json()) as { jobs: { id: string; status: string }[] };
    expect(list.jobs.find((j) => j.id === id)!.status).toBe("done");
  });
});
