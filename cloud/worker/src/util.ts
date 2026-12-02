export interface Env {
  DB: D1Database;
  /** R2 storage. Unset when an S3-compatible service is configured instead. */
  MEDIA?: R2Bucket;
  S3_ENDPOINT?: string;
  S3_BUCKET?: string;
  S3_REGION?: string;
  S3_ACCESS_KEY_ID?: string;
  S3_SECRET_ACCESS_KEY?: string;
  QUOTA_BYTES?: string;
  OWNER_PASSPHRASE?: string;
  TOKEN_SECRET?: string;
  INGEST_WORKER_TOKEN?: string;
}

export class HttpError extends Error {
  constructor(
    public status: number,
    public code: string,
    message: string,
  ) {
    super(message);
  }
}

export function json(data: unknown, status = 200, headers: HeadersInit = {}): Response {
  return new Response(JSON.stringify(data), {
    status,
    headers: { "content-type": "application/json; charset=utf-8", "cache-control": "no-store", ...headers },
  });
}

export function errorResponse(e: unknown): Response {
  if (e instanceof HttpError) return json({ error: { code: e.code, message: e.message } }, e.status);
  console.error(e);
  return json({ error: { code: "internal", message: "Internal error" } }, 500);
}

export async function readJson<T>(req: Request, maxBytes = 1_000_000): Promise<T> {
  const len = Number(req.headers.get("content-length") ?? "0");
  if (len > maxBytes) throw new HttpError(413, "too_large", "Request body too large");
  const text = await req.text();
  if (text.length > maxBytes) throw new HttpError(413, "too_large", "Request body too large");
  try {
    return JSON.parse(text) as T;
  } catch {
    throw new HttpError(400, "bad_json", "Body must be valid JSON");
  }
}

export const now = () => Date.now();

export function randomId(bytes = 16): string {
  const b = new Uint8Array(bytes);
  crypto.getRandomValues(b);
  return [...b].map((x) => x.toString(16).padStart(2, "0")).join("");
}

export function b64url(bytes: ArrayBuffer | Uint8Array): string {
  const arr = bytes instanceof Uint8Array ? bytes : new Uint8Array(bytes);
  let s = "";
  for (const c of arr) s += String.fromCharCode(c);
  return btoa(s).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}

export function b64urlDecode(s: string): Uint8Array {
  const pad = s.replace(/-/g, "+").replace(/_/g, "/") + "===".slice((s.length + 3) % 4);
  const bin = atob(pad);
  return Uint8Array.from(bin, (c) => c.charCodeAt(0));
}

export async function sha256Hex(text: string): Promise<string> {
  const d = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(text));
  return [...new Uint8Array(d)].map((x) => x.toString(16).padStart(2, "0")).join("");
}

const keyCache = new Map<string, Promise<CryptoKey>>();

export function hmacKey(secret: string): Promise<CryptoKey> {
  let k = keyCache.get(secret);
  if (!k) {
    k = crypto.subtle.importKey("raw", new TextEncoder().encode(secret), { name: "HMAC", hash: "SHA-256" }, false, ["sign", "verify"]);
    keyCache.set(secret, k);
  }
  return k;
}

export async function hmac(secret: string, data: string): Promise<Uint8Array> {
  const sig = await crypto.subtle.sign("HMAC", await hmacKey(secret), new TextEncoder().encode(data));
  return new Uint8Array(sig);
}

/** Constant-time string comparison (via HMAC so lengths don't leak either). */
export async function safeEqual(a: string, b: string): Promise<boolean> {
  const k = "musictify-compare";
  const [x, y] = await Promise.all([hmac(k, a), hmac(k, b)]);
  return crypto.subtle.timingSafeEqual(x, y);
}

export function quotaBytes(env: Env): number {
  const q = Number(env.QUOTA_BYTES ?? "10737418240");
  return Number.isFinite(q) && q > 0 ? q : 10737418240;
}

/** Content-addressed object key. */
export const OBJECT_KEY = /^(audio|artwork)\/[a-f0-9]{64}\.[a-z0-9]{1,5}$/;
