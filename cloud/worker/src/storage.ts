// Storage backend abstraction. The API talks to this interface only, so other S3-compatible
// providers (Backblaze B2, Tencent COS, AWS S3, MinIO) can be added behind the same API
// (e.g. via signed S3 requests) without changing clients. R2 via the Workers binding is the
// first implementation: no storage credentials ever leave Cloudflare.

export interface StoredObject {
  size: number;
  contentType: string;
  etag: string;
  /** Byte range actually returned (for 206 responses). */
  range?: { offset: number; length: number };
  body: ReadableStream | null;
}

export interface PartResult {
  partNumber: number;
  etag: string;
}

export interface StorageBackend {
  head(key: string): Promise<{ size: number; contentType: string; etag: string } | null>;
  get(key: string, range?: Headers): Promise<StoredObject | null>;
  put(key: string, body: ReadableStream | ArrayBuffer, contentType: string, sha256?: string): Promise<{ size: number }>;
  createMultipart(key: string, contentType: string): Promise<string>;
  uploadPart(key: string, uploadId: string, partNumber: number, body: ReadableStream | ArrayBuffer): Promise<PartResult>;
  completeMultipart(key: string, uploadId: string, parts: PartResult[]): Promise<{ size: number }>;
  abortMultipart(key: string, uploadId: string): Promise<void>;
  delete(keys: string[]): Promise<void>;
}

export class R2Backend implements StorageBackend {
  constructor(private bucket: R2Bucket) {}

  async head(key: string) {
    const o = await this.bucket.head(key);
    return o ? { size: o.size, contentType: o.httpMetadata?.contentType ?? "application/octet-stream", etag: o.httpEtag } : null;
  }

  async get(key: string, range?: Headers): Promise<StoredObject | null> {
    const o = await this.bucket.get(key, range?.has("range") ? { range } : undefined);
    if (!o) return null;
    let r: StoredObject["range"];
    if (o.range && range?.has("range")) {
      const rr = o.range as { offset?: number; length?: number; suffix?: number };
      if (rr.suffix !== undefined) r = { offset: o.size - rr.suffix, length: rr.suffix };
      else r = { offset: rr.offset ?? 0, length: rr.length ?? o.size - (rr.offset ?? 0) };
    }
    return { size: o.size, contentType: o.httpMetadata?.contentType ?? "application/octet-stream", etag: o.httpEtag, range: r, body: o.body };
  }

  async put(key: string, body: ReadableStream | ArrayBuffer, contentType: string, sha256?: string) {
    const o = await this.bucket.put(key, body, { httpMetadata: { contentType }, sha256 });
    if (!o) throw new Error("put failed");
    return { size: o.size };
  }

  async createMultipart(key: string, contentType: string) {
    const u = await this.bucket.createMultipartUpload(key, { httpMetadata: { contentType } });
    return u.uploadId;
  }

  async uploadPart(key: string, uploadId: string, partNumber: number, body: ReadableStream | ArrayBuffer) {
    const p = await this.bucket.resumeMultipartUpload(key, uploadId).uploadPart(partNumber, body);
    return { partNumber: p.partNumber, etag: p.etag };
  }

  async completeMultipart(key: string, uploadId: string, parts: PartResult[]) {
    const o = await this.bucket.resumeMultipartUpload(key, uploadId).complete(parts);
    return { size: o.size };
  }

  async abortMultipart(key: string, uploadId: string) {
    await this.bucket.resumeMultipartUpload(key, uploadId).abort();
  }

  async delete(keys: string[]) {
    for (let i = 0; i < keys.length; i += 1000) await this.bucket.delete(keys.slice(i, i + 1000));
  }
}
