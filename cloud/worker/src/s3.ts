// S3-compatible storage (Backblaze B2, MinIO, AWS S3, ...) reached with signed requests.
// Credentials stay in Worker secrets; clients only ever talk to this API.

import { AwsClient } from "aws4fetch";
import type { PartResult, StorageBackend, StoredObject } from "./storage";
import { HttpError } from "./util";

export interface S3Config {
  /** Host or URL, e.g. `s3.us-west-004.backblazeb2.com`. */
  endpoint: string;
  bucket: string;
  accessKeyId: string;
  secretAccessKey: string;
  /** Defaults to the region in the endpoint (`s3.<region>.…`), or `us-east-1`. */
  region?: string;
}

const tag = (xml: string, name: string) => new RegExp(`<${name}>([^<]*)</${name}>`).exec(xml)?.[1];
const unescapeXml = (s: string) => s.replace(/&quot;/g, '"').replace(/&lt;/g, "<").replace(/&gt;/g, ">").replace(/&amp;/g, "&");
const escapeXml = (s: string) => s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");

export class S3Backend implements StorageBackend {
  // Each delete needs two requests and the Workers Free plan allows 50 per invocation.
  readonly maxDeletes = 20;
  private base: string;
  private aws: AwsClient;

  constructor(
    cfg: S3Config,
    private send: (req: Request) => Promise<Response> = (req) => fetch(req),
  ) {
    const url = new URL(cfg.endpoint.includes("://") ? cfg.endpoint : `https://${cfg.endpoint}`);
    this.base = `${url.origin}/${cfg.bucket}`;
    const region = cfg.region || (/^s3\.([a-z0-9-]+)\./.exec(url.hostname)?.[1] ?? "us-east-1");
    this.aws = new AwsClient({ accessKeyId: cfg.accessKeyId, secretAccessKey: cfg.secretAccessKey, region, service: "s3" });
  }

  private async request(method: string, path: string, init: { headers?: Record<string, string>; body?: BodyInit } = {}) {
    // Signed but not sent by AwsClient.fetch: its retries cannot replay a streamed body.
    const signed = await this.aws.sign(`${this.base}/${path}`, { method, ...init });
    // Without no-store, Cloudflare's cache turns HEAD into GET for media extensions, which breaks
    // the signature, and may drop Range.
    return this.send(new Request(signed, { cache: "no-store" }));
  }

  private async fail(op: string, r: Response): Promise<never> {
    const code = tag(await r.text(), "Code") ?? "unknown";
    console.error(`storage ${op} failed: ${r.status} ${code}`);
    throw new HttpError(502, "storage_error", `Storage ${op} failed (${r.status} ${code})`);
  }

  async head(key: string) {
    const r = await this.request("HEAD", key);
    if (r.status === 404) return null;
    if (!r.ok) return this.fail("head", r);
    return {
      size: Number(r.headers.get("content-length")),
      contentType: r.headers.get("content-type") ?? "application/octet-stream",
      etag: r.headers.get("etag") ?? "",
      versionId: r.headers.get("x-amz-version-id"),
    };
  }

  async get(key: string, range?: Headers): Promise<StoredObject | null> {
    const wanted = range?.get("range");
    const r = await this.request("GET", key, wanted ? { headers: { range: wanted } } : {});
    if (r.status === 404) return null;
    if (!r.ok) return this.fail("get", r);
    const common = { contentType: r.headers.get("content-type") ?? "application/octet-stream", etag: r.headers.get("etag") ?? "", body: r.body };
    const m = /^bytes (\d+)-(\d+)\/(\d+)$/.exec(r.headers.get("content-range") ?? "");
    if (r.status === 206 && m) {
      const offset = Number(m[1]);
      return { ...common, size: Number(m[3]), range: { offset, length: Number(m[2]) - offset + 1 } };
    }
    return { ...common, size: Number(r.headers.get("content-length")) };
  }

  async createMultipart(key: string, contentType: string) {
    const r = await this.request("POST", `${key}?uploads`, { headers: { "content-type": contentType } });
    if (!r.ok) return this.fail("create upload", r);
    const id = tag(await r.text(), "UploadId");
    if (!id) throw new HttpError(502, "storage_error", "Storage returned no upload id");
    return unescapeXml(id);
  }

  async uploadPart(key: string, uploadId: string, partNumber: number, body: ReadableStream, size: number): Promise<PartResult> {
    // S3 needs a Content-Length, which a plain stream does not provide.
    const fixed = new FixedLengthStream(size);
    const piped = body.pipeTo(fixed.writable).catch(() => {});
    const r = await this.request("PUT", `${key}?partNumber=${partNumber}&uploadId=${encodeURIComponent(uploadId)}`, { body: fixed.readable });
    if (!r.ok) return this.fail("upload part", r);
    await piped;
    await r.body?.cancel();
    const etag = r.headers.get("etag");
    if (!etag) throw new HttpError(502, "storage_error", "Storage returned no etag");
    return { partNumber, etag };
  }

  async completeMultipart(key: string, uploadId: string, parts: PartResult[]) {
    const xml = parts.map((p) => `<Part><PartNumber>${Number(p.partNumber)}</PartNumber><ETag>${escapeXml(String(p.etag))}</ETag></Part>`).join("");
    const r = await this.request("POST", `${key}?uploadId=${encodeURIComponent(uploadId)}`, {
      headers: { "content-type": "application/xml" },
      body: `<CompleteMultipartUpload>${xml}</CompleteMultipartUpload>`,
    });
    if (!r.ok) return this.fail("complete upload", r);
    // S3 may report a failure in the body of a 200 response.
    const text = await r.text();
    if (text.includes("<Error>")) throw new HttpError(502, "storage_error", `Storage complete upload failed (${tag(text, "Code") ?? "unknown"})`);
    const h = await this.head(key);
    if (!h) throw new HttpError(502, "storage_error", "Uploaded object is missing");
    return { size: h.size };
  }

  async abortMultipart(key: string, uploadId: string) {
    const r = await this.request("DELETE", `${key}?uploadId=${encodeURIComponent(uploadId)}`);
    if (!r.ok && r.status !== 404) return this.fail("abort upload", r);
    await r.body?.cancel();
  }

  async delete(keys: string[]) {
    for (const key of keys) {
      // Deleting without a version only hides the file on B2, which keeps billing for it.
      const version = (await this.head(key))?.versionId;
      const r = await this.request("DELETE", version ? `${key}?versionId=${encodeURIComponent(version)}` : key);
      if (!r.ok && r.status !== 404) return this.fail("delete", r);
      await r.body?.cancel();
    }
  }
}
