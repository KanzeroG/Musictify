//! Musictify Cloud Mode (desktop side).
//!
//! * [`client`] — blocking client for the user's self-hosted Cloud API.
//! * [`service`] — connection lifecycle, persistent background jobs (upload, offline download,
//!   cache prefetch) with retry/cancel, LRU cache, and periodic sync.
//! * [`secrets`] — device tokens in the OS credential store.
//!
//! Ingestion (hashing, optional FFmpeg conversion) runs here on the desktop; the Cloud API
//! never executes it.

pub mod client;
pub mod secrets;
pub mod service;

pub use client::{CloudError, CloudResult};
pub use secrets::{KeyringStore, MemoryStore, SecretStore};
pub use service::{CloudEvent, CloudPaths, CloudService, CloudSettings, CloudStatus};
