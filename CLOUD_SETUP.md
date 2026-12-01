# Cloud setup (optional)

Musictify works fully without any cloud. Cloud Mode lets your library live in **your own** Cloudflare
account so other devices (including the future Android app) can stream it without your PC being on.
Nothing here is run or paid for by the Musictify project.

> **Desktop status:** the Cloud API below is implemented and tested. The desktop app's Cloud Mode
> screens are in progress (see ROADMAP.md); until then you can deploy and verify the API.

## Costs

Cloudflare's free tiers cover typical personal libraries, but check current pricing before you deploy:
R2 (storage, operations; no egress fees), D1, and Workers each have free allowances. The API enforces a
storage quota (`QUOTA_BYTES`, default 10 GiB) so you don't exceed what you planned. Monitor usage in the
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

In Musictify: **Settings → Cloud → Connect**, enter the API URL and your passphrase. The device receives
its own token (stored in Windows Credential Manager); the passphrase is not stored. Manage or revoke
devices from **Settings → Cloud → Devices**.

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
