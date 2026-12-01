//! Blocking HTTP client for the user's Musictify Cloud API. Runs on background threads only.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use musictify_library::cloud::SyncChange;
use reqwest::blocking::{Client, RequestBuilder, Response};
use reqwest::{Method, StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

#[derive(Debug, thiserror::Error)]
pub enum CloudError {
    #[error("{message}")]
    Api { status: u16, code: String, message: String },
    #[error("network error: {0}")]
    Network(String),
    #[error("cancelled")]
    Cancelled,
    #[error("file error: {0}")]
    Io(#[from] std::io::Error),
    #[error("{0}")]
    Other(String),
}

impl CloudError {
    /// Worth retrying later (connectivity, server hiccups, rate limits).
    pub fn is_retryable(&self) -> bool {
        match self {
            Self::Network(_) => true,
            Self::Api { status, .. } => *status >= 500 && *status != 507 || *status == 429 || *status == 408,
            _ => false,
        }
    }
}

impl From<reqwest::Error> for CloudError {
    fn from(e: reqwest::Error) -> Self {
        Self::Network(e.to_string())
    }
}

pub type CloudResult<T> = Result<T, CloudError>;

fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

/// Normalise and validate a user-entered API URL.
pub fn normalize_url(input: &str) -> CloudResult<String> {
    let t = input.trim().trim_end_matches('/');
    let url = reqwest::Url::parse(t)
        .map_err(|_| CloudError::Other("Enter a full URL, e.g. https://musictify-api.example.workers.dev".into()))?;
    let local = matches!(url.host_str(), Some("localhost" | "127.0.0.1"));
    if url.scheme() != "https" && !(url.scheme() == "http" && local) {
        return Err(CloudError::Other("The Cloud API must use https://".into()));
    }
    Ok(t.to_string())
}

pub fn content_type_for(ext: &str) -> Option<&'static str> {
    Some(match ext {
        "mp3" => "audio/mpeg",
        "flac" => "audio/flac",
        "ogg" | "oga" => "audio/ogg",
        "opus" => "audio/opus",
        "m4a" | "mp4" => "audio/mp4",
        "aac" => "audio/aac",
        "wav" => "audio/wav",
        "aif" | "aiff" => "audio/aiff",
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "webp" => "image/webp",
        "gif" => "image/gif",
        _ => return None,
    })
}

pub fn sha256_file(path: &Path, cancel: &AtomicBool) -> CloudResult<String> {
    let mut f = File::open(path)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(CloudError::Cancelled);
        }
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PairResult {
    pub device_id: String,
    pub refresh_token: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TokenResponse {
    access_token: String,
    expires_at: i64,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct UploadStart {
    key: String,
    exists: bool,
    upload_id: Option<String>,
    part_size: Option<u64>,
    part_count: Option<u64>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Part {
    part_number: u64,
    etag: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PullPage {
    pub changes: Vec<SyncChange>,
    pub cursor: i64,
    pub more: bool,
}

pub struct ApiClient {
    base: String,
    refresh_token: String,
    http: Client,
    access: Mutex<Option<(String, i64)>>,
}

fn http_client(timeout: Duration) -> Client {
    Client::builder()
        .user_agent(concat!("Musictify/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(15))
        .timeout(timeout)
        .build()
        .expect("TLS backend available")
}

fn api_error(resp: Response) -> CloudError {
    let status = resp.status().as_u16();
    let body: Value = resp.json().unwrap_or(Value::Null);
    let code = body["error"]["code"].as_str().unwrap_or("http_error").to_string();
    let message = body["error"]["message"]
        .as_str()
        .map(str::to_owned)
        .unwrap_or_else(|| format!("Cloud API returned HTTP {status}"));
    CloudError::Api { status, code, message }
}

fn ok(resp: Response) -> CloudResult<Response> {
    if resp.status().is_success() {
        Ok(resp)
    } else {
        Err(api_error(resp))
    }
}

/// Check that a URL points at a Musictify Cloud API (no auth needed).
pub fn health(base: &str) -> CloudResult<Value> {
    let resp = ok(http_client(Duration::from_secs(20)).get(format!("{base}/v1/health")).send()?)?;
    let v: Value = resp.json()?;
    if v["service"] != "musictify-api" {
        return Err(CloudError::Other("That URL is not a Musictify Cloud API".into()));
    }
    Ok(v)
}

/// Pair this device using the owner passphrase. The passphrase is not stored anywhere.
pub fn pair(base: &str, passphrase: &str, device_name: &str) -> CloudResult<PairResult> {
    let platform = if cfg!(windows) {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else {
        "linux"
    };
    let resp = http_client(Duration::from_secs(30))
        .post(format!("{base}/v1/auth/pair"))
        .json(&json!({ "passphrase": passphrase, "deviceName": device_name, "platform": platform }))
        .send()?;
    Ok(ok(resp)?.json()?)
}

impl ApiClient {
    pub fn new(base: String, refresh_token: String) -> Self {
        // Generous timeout: an 8 MiB part on a slow uplink can take a while.
        Self { base, refresh_token, http: http_client(Duration::from_secs(300)), access: Mutex::new(None) }
    }

    pub fn base(&self) -> &str {
        &self.base
    }

    fn token(&self, force: bool) -> CloudResult<String> {
        let mut guard = self.access.lock().unwrap_or_else(|e| e.into_inner());
        if !force {
            if let Some((t, exp)) = guard.as_ref() {
                if *exp - now_ms() > 60_000 {
                    return Ok(t.clone());
                }
            }
        }
        let resp = self
            .http
            .post(format!("{}/v1/auth/refresh", self.base))
            .json(&json!({ "refreshToken": self.refresh_token }))
            .send()?;
        let t: TokenResponse = ok(resp)?.json()?;
        *guard = Some((t.access_token.clone(), t.expires_at));
        Ok(t.access_token)
    }

    /// Send an authenticated request, refreshing the access token once on expiry.
    fn send(&self, build: impl Fn(&Client, &str) -> RequestBuilder) -> CloudResult<Response> {
        let resp = build(&self.http, &self.token(false)?).send()?;
        if resp.status() == StatusCode::UNAUTHORIZED {
            let retry = build(&self.http, &self.token(true)?).send()?;
            return ok(retry);
        }
        ok(resp)
    }

    fn req(&self, method: Method, path: &str) -> impl Fn(&Client, &str) -> RequestBuilder + '_ {
        let url = format!("{}{}", self.base, path);
        move |c: &Client, t: &str| c.request(method.clone(), &url).bearer_auth(t)
    }

    pub fn info(&self) -> CloudResult<Value> {
        Ok(self.send(self.req(Method::GET, "/v1/info"))?.json()?)
    }

    pub fn devices(&self) -> CloudResult<Value> {
        Ok(self.send(self.req(Method::GET, "/v1/devices"))?.json()?)
    }

    pub fn revoke_device(&self, id: &str) -> CloudResult<()> {
        self.send(self.req(Method::DELETE, &format!("/v1/devices/{id}")))?;
        Ok(())
    }

    /// Upload a file (deduplicated by content hash). Returns the object key.
    pub fn upload(
        &self,
        path: &Path,
        kind: &str,
        content_type: &str,
        sha256: &str,
        progress: &dyn Fn(u64, u64),
        cancel: &AtomicBool,
    ) -> CloudResult<String> {
        let size = std::fs::metadata(path)?.len();
        let start: UploadStart = self
            .send(|c, t| {
                c.post(format!("{}/v1/uploads", self.base))
                    .bearer_auth(t)
                    .json(&json!({ "kind": kind, "sha256": sha256, "size": size, "contentType": content_type }))
            })?
            .json()?;
        if start.exists {
            progress(size, size);
            return Ok(start.key);
        }
        let (upload_id, part_size, part_count) = match (start.upload_id, start.part_size, start.part_count) {
            (Some(a), Some(b), Some(c)) => (a, b, c),
            _ => return Err(CloudError::Other("malformed upload response".into())),
        };
        let enc_id: String = upload_id
            .bytes()
            .map(|b| {
                if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
                    (b as char).to_string()
                } else {
                    format!("%{b:02X}")
                }
            })
            .collect();

        let result = (|| {
            let mut file = File::open(path)?;
            let mut parts = Vec::new();
            let mut sent = 0u64;
            for n in 1..=part_count {
                if cancel.load(Ordering::Relaxed) {
                    return Err(CloudError::Cancelled);
                }
                let len = part_size.min(size - (n - 1) * part_size);
                let mut buf = vec![0u8; len as usize];
                file.seek(SeekFrom::Start((n - 1) * part_size))?;
                file.read_exact(&mut buf)?;
                // Per-part retries keep a long upload alive across brief network drops.
                let mut attempt = 0;
                let part: Part = loop {
                    let body = buf.clone();
                    let r = self.send(|c, t| {
                        c.put(format!("{}/v1/uploads/{enc_id}/parts/{n}", self.base))
                            .bearer_auth(t)
                            .header("content-length", len)
                            .body(body.clone())
                    });
                    match r {
                        Ok(resp) => break resp.json()?,
                        Err(e) if e.is_retryable() && attempt < 3 => {
                            attempt += 1;
                            std::thread::sleep(Duration::from_secs(2u64.pow(attempt)));
                        }
                        Err(e) => return Err(e),
                    }
                };
                parts.push(part);
                sent += len;
                progress(sent, size);
            }
            self.send(|c, t| {
                c.post(format!("{}/v1/uploads/{enc_id}/complete", self.base))
                    .bearer_auth(t)
                    .json(&json!({ "parts": parts }))
            })?;
            Ok(start.key.clone())
        })();
        if result.is_err() {
            // Release the quota reservation; incomplete parts are also auto-aborted by R2.
            let _ = self.send(|c, t| c.delete(format!("{}/v1/uploads/{enc_id}", self.base)).bearer_auth(t));
        }
        result
    }

    /// Download an object to `dest`, resuming a previous partial download via Range.
    pub fn download(
        &self,
        key: &str,
        dest: &Path,
        progress: &dyn Fn(u64, u64),
        cancel: &AtomicBool,
    ) -> CloudResult<u64> {
        let part = PathBuf::from(format!("{}.part", dest.display()));
        let have = std::fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
        let mut resp = self.send(|c, t| {
            let r = c.get(format!("{}/v1/objects/{key}", self.base)).bearer_auth(t);
            if have > 0 {
                r.header("range", format!("bytes={have}-"))
            } else {
                r
            }
        })?;
        let resumed = resp.status() == StatusCode::PARTIAL_CONTENT;
        let total = if resumed {
            resp.headers()
                .get("content-range")
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.rsplit('/').next())
                .and_then(|s| s.parse().ok())
                .unwrap_or(0)
        } else {
            resp.content_length().unwrap_or(0)
        };
        let mut file =
            std::fs::OpenOptions::new().create(true).write(true).append(resumed).truncate(!resumed).open(&part)?;
        let mut done = if resumed { have } else { 0 };
        let mut buf = vec![0u8; 256 * 1024];
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err(CloudError::Cancelled);
            }
            let n = resp.read(&mut buf).map_err(|e| CloudError::Network(e.to_string()))?;
            if n == 0 {
                break;
            }
            file.write_all(&buf[..n])?;
            done += n as u64;
            progress(done, total);
        }
        file.sync_all()?;
        drop(file);
        if total > 0 && done != total {
            return Err(CloudError::Network(format!("download incomplete ({done} of {total} bytes)")));
        }
        std::fs::rename(&part, dest)?;
        Ok(done)
    }

    /// Small objects (artwork) into memory.
    pub fn fetch_bytes(&self, key: &str) -> CloudResult<(Vec<u8>, String)> {
        let resp = self.send(self.req(Method::GET, &format!("/v1/objects/{key}")))?;
        let mime = resp
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("application/octet-stream")
            .to_string();
        Ok((resp.bytes()?.to_vec(), mime))
    }

    pub fn push(&self, changes: &[SyncChange]) -> CloudResult<Value> {
        Ok(self
            .send(|c, t| {
                c.post(format!("{}/v1/sync/push", self.base)).bearer_auth(t).json(&json!({ "changes": changes }))
            })?
            .json()?)
    }

    pub fn pull(&self, since: i64) -> CloudResult<PullPage> {
        Ok(self.send(self.req(Method::GET, &format!("/v1/sync/pull?since={since}&limit=500")))?.json()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_validation() {
        assert_eq!(normalize_url(" https://x.workers.dev/ ").unwrap(), "https://x.workers.dev");
        assert!(normalize_url("http://x.workers.dev").is_err(), "plain http rejected");
        assert!(normalize_url("http://localhost:8787").is_ok(), "local dev allowed");
        assert!(normalize_url("not a url").is_err());
    }

    #[test]
    fn retryability() {
        let api = |status| CloudError::Api { status, code: String::new(), message: String::new() };
        assert!(api(503).is_retryable());
        assert!(api(429).is_retryable());
        assert!(!api(507).is_retryable(), "quota exceeded needs user action");
        assert!(!api(401).is_retryable());
        assert!(CloudError::Network("x".into()).is_retryable());
        assert!(!CloudError::Cancelled.is_retryable());
    }

    #[test]
    fn hashes_files() {
        let dir = std::env::temp_dir().join(format!("mt-sha-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("x");
        std::fs::write(&f, b"abc").unwrap();
        assert_eq!(
            sha256_file(&f, &AtomicBool::new(false)).unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
