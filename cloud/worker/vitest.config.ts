import path from "node:path";
import { cloudflareTest, readD1Migrations } from "@cloudflare/vitest-plugin";
import { defineConfig } from "vitest/config";

export default defineConfig({
  plugins: [
    cloudflareTest(async () => ({
      wrangler: { configPath: "./wrangler.toml" },
      miniflare: {
        bindings: {
          TEST_MIGRATIONS: await readD1Migrations(path.join(import.meta.dirname, "migrations")),
          OWNER_PASSPHRASE: "correct horse battery",
          TOKEN_SECRET: "test-secret-that-is-at-least-32-bytes-long!!",
          INGEST_WORKER_TOKEN: "ingest-token-that-is-at-least-32-bytes-long",
          QUOTA_BYTES: String(20 * 1024 * 1024),
        },
      },
    })),
  ],
  test: { setupFiles: ["./test/setup.ts"] },
});
