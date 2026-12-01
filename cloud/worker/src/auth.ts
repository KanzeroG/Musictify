// Device pairing and token handling.
//
// * Pairing: a device proves knowledge of OWNER_PASSPHRASE once and receives a long-lived
//   refresh token (stored server-side only as a hash, revocable per device).
// * Access tokens: short-lived (15 min) HMAC-signed tokens sent as `Authorization: Bearer`.
// * Stream URLs: short-lived signed URLs for players that cannot set headers.

import { b64url, b64urlDecode, Env, hmac, HttpError, now, randomId, readJson, safeEqual, sha256Hex } from "./util";

const ACCESS_TTL_MS = 15 * 60 * 1000;
export const STREAM_URL_TTL_MS = 60 * 60 * 1000;
const MAX_FAILURES = 10;
const FAILURE_WINDOW_MS = 15 * 60 * 1000;

export interface Device {
  id: string;
  name: string;
  platform: string;
}

function secret(env: Env): string {
  if (!env.TOKEN_SECRET || env.TOKEN_SECRET.length < 32) {
    throw new HttpError(503, "not_configured", "TOKEN_SECRET is not set (32+ characters required)");
  }
  return env.TOKEN_SECRET;
}

async function issueAccessToken(env: Env, deviceId: string) {
  const exp = now() + ACCESS_TTL_MS;
  const payload = b64url(new TextEncoder().encode(JSON.stringify({ d: deviceId, exp })));
  const sig = b64url(await hmac(secret(env), `access.${payload}`));
  return { accessToken: `${payload}.${sig}`, expiresAt: exp };
}

export async function pair(req: Request, env: Env): Promise<Response> {
  if (!env.OWNER_PASSPHRASE || env.OWNER_PASSPHRASE.length < 8) {
    throw new HttpError(503, "not_configured", "OWNER_PASSPHRASE is not set (8+ characters required)");
  }
  const ip = req.headers.get("cf-connecting-ip") ?? "unknown";
  const since = now() - FAILURE_WINDOW_MS;
  const failures = await env.DB.prepare("SELECT COUNT(*) AS n FROM auth_failures WHERE ip = ? AND at > ?").bind(ip, since).first<{ n: number }>();
  if ((failures?.n ?? 0) >= MAX_FAILURES) throw new HttpError(429, "rate_limited", "Too many failed attempts. Try again later.");

  const body = await readJson<{ passphrase?: string; deviceName?: string; platform?: string }>(req, 4096);
  if (!body.passphrase || !(await safeEqual(body.passphrase, env.OWNER_PASSPHRASE))) {
    await env.DB.batch([
      env.DB.prepare("INSERT INTO auth_failures (ip, at) VALUES (?, ?)").bind(ip, now()),
      env.DB.prepare("DELETE FROM auth_failures WHERE at < ?").bind(since),
    ]);
    throw new HttpError(401, "bad_passphrase", "Incorrect passphrase");
  }
  const name = (body.deviceName ?? "Device").slice(0, 80);
  const platform = (body.platform ?? "unknown").slice(0, 20);
  const deviceId = randomId(12);
  const refreshToken = `mtr_${randomId(32)}`;
  const t = now();
  await env.DB.prepare("INSERT INTO devices (id, name, platform, token_hash, created_at, last_seen_at) VALUES (?, ?, ?, ?, ?, ?)")
    .bind(deviceId, name, platform, await sha256Hex(refreshToken), t, t)
    .run();
  return Response.json({ deviceId, refreshToken, ...(await issueAccessToken(env, deviceId)) });
}

export async function refresh(req: Request, env: Env): Promise<Response> {
  const body = await readJson<{ refreshToken?: string }>(req, 4096);
  if (!body.refreshToken) throw new HttpError(400, "missing_token", "refreshToken is required");
  const dev = await env.DB.prepare("SELECT id FROM devices WHERE token_hash = ? AND revoked_at IS NULL")
    .bind(await sha256Hex(body.refreshToken))
    .first<{ id: string }>();
  if (!dev) throw new HttpError(401, "invalid_token", "Unknown or revoked device");
  await env.DB.prepare("UPDATE devices SET last_seen_at = ? WHERE id = ?").bind(now(), dev.id).run();
  return Response.json({ deviceId: dev.id, ...(await issueAccessToken(env, dev.id)) });
}

/** Authenticate a request; also rejects devices revoked after the token was issued. */
export async function authenticate(req: Request, env: Env): Promise<Device> {
  const h = req.headers.get("authorization") ?? "";
  const token = h.startsWith("Bearer ") ? h.slice(7) : "";
  const [payload, sig] = token.split(".");
  if (!payload || !sig) throw new HttpError(401, "unauthorized", "Missing access token");
  const expected = b64url(await hmac(secret(env), `access.${payload}`));
  if (!(await safeEqual(sig, expected))) throw new HttpError(401, "unauthorized", "Invalid access token");
  let claims: { d: string; exp: number };
  try {
    claims = JSON.parse(new TextDecoder().decode(b64urlDecode(payload)));
  } catch {
    throw new HttpError(401, "unauthorized", "Invalid access token");
  }
  if (claims.exp < now()) throw new HttpError(401, "token_expired", "Access token expired");
  const dev = await env.DB.prepare("SELECT id, name, platform FROM devices WHERE id = ? AND revoked_at IS NULL").bind(claims.d).first<Device>();
  if (!dev) throw new HttpError(401, "unauthorized", "Device revoked");
  return dev;
}

export async function signStreamUrl(env: Env, origin: string, key: string): Promise<{ url: string; expiresAt: number }> {
  const exp = now() + STREAM_URL_TTL_MS;
  const sig = b64url(await hmac(secret(env), `stream.${key}.${exp}`));
  return { url: `${origin}/v1/stream/${key}?exp=${exp}&sig=${sig}`, expiresAt: exp };
}

export async function verifyStreamUrl(env: Env, key: string, url: URL): Promise<void> {
  const exp = Number(url.searchParams.get("exp"));
  const sig = url.searchParams.get("sig") ?? "";
  if (!Number.isFinite(exp) || exp < now()) throw new HttpError(403, "expired", "Stream URL expired");
  const expected = b64url(await hmac(secret(env), `stream.${key}.${exp}`));
  if (!(await safeEqual(sig, expected))) throw new HttpError(403, "forbidden", "Invalid signature");
}
