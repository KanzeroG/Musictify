# Security policy

## Reporting a vulnerability

Please **do not open a public issue**. Use GitHub's *Report a vulnerability* (private security advisory)
on this repository. We aim to acknowledge reports within 7 days.

## Supported versions

Musictify is pre-release; only the latest `main` branch receives fixes.

## Design summary

- No telemetry; the desktop app makes no network requests in Local Mode.
- The webview cannot pass arbitrary file paths to the player; IPC inputs are validated in Rust.
- Tauri capabilities are restricted to window controls and dialogs; strict CSP.
- Cloud API: per-device revocable tokens (hashed at rest), short-lived signed access tokens and stream URLs,
  rate-limited pairing, storage quotas, content-type and size validation. Storage credentials never leave
  Cloudflare. Secrets are configured with `wrangler secret`, never committed.
- Device credentials are stored in the OS credential store (Windows Credential Manager).

Details: [ARCHITECTURE.md](ARCHITECTURE.md#cloud-api-security-model).
