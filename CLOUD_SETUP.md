# Cloud setup (optional)

Musictify works fully without any cloud. Cloud Mode lets your library live in **your own** Cloudflare
account so other devices (including the future Android app) can stream it without your PC being on.
Nothing here is run or paid for by the Musictify project.

## Costs

Cloudflare's free tiers cover typical personal libraries, but check current pricing before you deploy:
R2 (storage, operations; no egress fees), D1, and Workers each have free allowances. The API enforces a
storage quota (`QUOTA_BYTES`, default 9 GB) so you don't exceed what you planned. Monitor usage in the
Cloudflare dashboard (R2 → your bucket → Metrics) and via `GET /v1/usage`.

## 1. Prerequisites

- A Cloudflare account (free).
- Node.js 22+ and pnpm. All commands run from `cloud/worker`.

```bash
cd cloud/worker
```

```bash
pnpm install
```

```bash
pnpm exec wrangler login
```

## 2. Create the database and bucket

```bash
pnpm exec wrangler d1 create musictify
```

Copy the printed `database_id` into `wrangler.toml` (`[[d1_databases]]`). Then:

```bash
pnpm exec wrangler r2 bucket create musictify-media
```

```bash
pnpm run db:migrate:remote
```

## 3. Set secrets

Choose a long passphrase (used once per device to pair it) and a random signing key:

```bash
pnpm exec wrangler secret put OWNER_PASSPHRASE
```

```bash
openssl rand -base64 48 | pnpm exec wrangler secret put TOKEN_SECRET
```

Optional — only if you will run a remote ingestion service:

```bash
openssl rand -base64 48 | pnpm exec wrangler secret put INGEST_WORKER_TOKEN
```

Secrets never go into `wrangler.toml`, the repository or the desktop app.

## 4. Deploy

```bash
pnpm run deploy
```

Wrangler prints your API URL, e.g. `https://musictify-api.<your-subdomain>.workers.dev`.

## 5. Verify

```bash
curl https://musictify-api.<your-subdomain>.workers.dev/v1/health
```

Expected: `{"ok":true,"service":"musictify-api","apiVersion":1}`.

## 6. Connect Musictify

In Musictify: **Settings → Cloud**, enter the API URL, click **Test connection**, then your passphrase and a device name, and **Connect**. The device receives
its own token (stored in Windows Credential Manager); the passphrase is not stored. Manage or revoke
devices from **Settings → Cloud → Devices**.

## Using Cloud Mode

- **Upload:** *Settings → Cloud → Upload all*, enable *Upload new imports automatically*, or right-click songs → *Upload to cloud*. Progress, retries and cancellation are in **Transfers** (click the cloud indicator in the title bar). Your local files are never moved or deleted.
- **Other devices:** connect them to the same API URL; the library, playlists, likes and play history sync automatically every few minutes (or *Sync now*). Songs that exist only in the cloud show a cloud icon and stream when played.
- **Offline:** right-click → *Download for offline*. Downloads are listed under **Downloads** and are never removed automatically. Streamed songs go into a separate cache with a size limit (oldest-played removed first).
- **Deleting:** *Remove from library* only affects this device. *Delete from cloud* removes the audio for all devices (unreferenced objects are cleaned up after a 24-hour grace period via `POST /v1/maintenance/orphans?apply=true`).

## Backblaze B2 instead of R2

The API can keep audio in any S3-compatible service; D1 and the Worker stay on Cloudflare. Create a
**private** B2 bucket, set its lifecycle to *Keep only the last version of the file*, and create an
application key limited to that bucket with read and write access. Skip the R2 commands above and use
a separate config file in every command:

```bash
cp wrangler.b2.example.toml wrangler.b2.toml
```

Fill in `S3_ENDPOINT`, `S3_BUCKET` and the D1 `database_id`, then:

```bash
pnpm exec wrangler d1 migrations apply musictify --remote -c wrangler.b2.toml
pnpm exec wrangler secret put S3_ACCESS_KEY_ID -c wrangler.b2.toml
pnpm exec wrangler secret put S3_SECRET_ACCESS_KEY -c wrangler.b2.toml
pnpm exec wrangler secret put OWNER_PASSPHRASE -c wrangler.b2.toml
pnpm exec wrangler secret put TOKEN_SECRET -c wrangler.b2.toml
pnpm exec wrangler deploy -c wrangler.b2.toml
```

`POST /v1/maintenance/orphans?apply=true` deletes at most 20 objects per call with this storage; repeat
it while `remaining` is above zero.

## Local development

```bash
cp .dev.vars.example .dev.vars
```

```bash
pnpm run db:migrate:local
```

```bash
pnpm dev
```

Tests run the Worker in the real `workerd` runtime with local D1/R2:

```bash
pnpm test
```

## API summary

| Method & path | Auth | Purpose |
| --- | --- | --- |
| `GET /v1/health` | none | Liveness check |
| `POST /v1/auth/pair` · `POST /v1/auth/refresh` | passphrase / refresh token | Pair a device · get a 15-min access token |
| `GET /v1/info` · `GET /v1/usage` | bearer | API version, features, storage usage & quota |
| `GET /v1/devices` · `DELETE /v1/devices/:id` | bearer | List / revoke devices |
| `POST /v1/uploads` → `PUT …/parts/:n` → `POST …/complete` · `DELETE /v1/uploads/:id` | bearer | Deduplicated multipart upload (8 MiB parts) |
| `GET /v1/objects/:key` (Range) · `GET /v1/objects/:key/url` | bearer | Stream · get a 1-hour signed URL |
| `GET /v1/stream/:key?exp&sig` | signature | Stream via signed URL |
| `POST /v1/sync/push` · `GET /v1/sync/pull?since=` | bearer | Library sync |
| `POST /v1/maintenance/orphans[?apply=true]` | bearer | Find/delete unreferenced objects (24 h grace) |
| `POST/GET /v1/ingest/jobs`, `DELETE /v1/ingest/jobs/:id` | bearer | Queue remote ingestion jobs |
| `POST /v1/ingest/claim`, `POST /v1/ingest/jobs/:id/report` | ingest token | For a separate compute service |
