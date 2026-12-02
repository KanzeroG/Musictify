import { describe, expect, it } from "vitest";
import { S3Backend } from "../src/s3";

const cfg = { endpoint: "s3.us-west-004.backblazeb2.com", bucket: "my-bucket", accessKeyId: "id", secretAccessKey: "secret" };
const KEY = `audio/${"a".repeat(64)}.mp3`;

function backend(reply: (req: Request) => Response | Promise<Response>) {
  const seen: Request[] = [];
  const s3 = new S3Backend(cfg, async (req) => {
    seen.push(req);
    return reply(req);
  });
  return { s3, seen };
}

describe("S3 storage", () => {
  it("signs requests for the endpoint's region and reads ranges", async () => {
    const { s3, seen } = backend(() => new Response("abcd", { status: 206, headers: { "content-range": "bytes 10-13/100", "content-type": "audio/mpeg", etag: '"e"' } }));
    const o = await s3.get(KEY, new Headers({ range: "bytes=10-13" }));
    expect(o).toMatchObject({ size: 100, range: { offset: 10, length: 4 }, contentType: "audio/mpeg" });
    expect(seen[0].url).toBe(`https://s3.us-west-004.backblazeb2.com/my-bucket/${KEY}`);
    expect(seen[0].headers.get("authorization")).toContain("/us-west-004/s3/aws4_request");
    expect(seen[0].headers.get("range")).toBe("bytes=10-13");
    expect(seen[0].cache).toBe("no-store");
  });

  it("runs a multipart upload", async () => {
    const { s3, seen } = backend(async (req) => {
      const u = new URL(req.url);
      if (req.method === "POST" && u.searchParams.has("uploads")) return new Response("<R><UploadId>4_z&amp;1</UploadId></R>");
      if (req.method === "PUT") {
        expect(await req.text()).toBe("hello");
        return new Response(null, { headers: { etag: '"p1"' } });
      }
      if (req.method === "POST") {
        expect(await req.text()).toContain('<PartNumber>1</PartNumber><ETag>"p1"</ETag>');
        return new Response("<CompleteMultipartUploadResult/>");
      }
      return new Response(null, { headers: { "content-length": "5" } });
    });
    const id = await s3.createMultipart(KEY, "audio/mpeg");
    expect(id).toBe("4_z&1");
    const part = await s3.uploadPart(KEY, id, 1, new Response("hello").body!, 5);
    expect(new URL(seen[1].url).searchParams.get("uploadId")).toBe("4_z&1");
    expect(await s3.completeMultipart(KEY, id, [part])).toEqual({ size: 5 });
  });

  it("deletes the exact version and reports failures without leaking details", async () => {
    const { s3, seen } = backend((req) => new Response(null, { status: req.method === "DELETE" ? 204 : 200, headers: { "x-amz-version-id": "v1", "content-length": "1" } }));
    await s3.delete([KEY]);
    expect(new URL(seen[1].url).searchParams.get("versionId")).toBe("v1");

    const missing = backend(() => new Response(null, { status: 404 }));
    expect(await missing.s3.head(KEY)).toBeNull();
    const denied = backend(() => new Response("<Error><Code>InvalidAccessKeyId</Code><Message>key id</Message></Error>", { status: 403 }));
    await expect(denied.s3.get(KEY)).rejects.toMatchObject({ status: 502, message: "Storage get failed (403 InvalidAccessKeyId)" });
    const late = backend(() => new Response("<Error><Code>InternalError</Code></Error>"));
    await expect(late.s3.completeMultipart(KEY, "u", [])).rejects.toMatchObject({ status: 502 });
  });
});
