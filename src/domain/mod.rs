//! Domain layer: our app's own clean, normalized data types.
//!
//! WHY separate `domain` from `providers/antigravity.rs`?
//! Because `agy usage --json` might change its JSON format tomorrow, and
//! later we'll add a second AI agent (Claude/Codex/etc.) with a totally
//! different format. Everything outside `providers/` only ever speaks
//! these domain types.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::fmt;

/// What features a given AI agent supports.
///
/// WHY capability flags?
/// Personal Antigravity accounts have 5h + weekly windows, while Workspace
/// shared-quota plans do not. Instead of crashing or guessing, each provider
/// declares what it supports so the UI degrades cleanly.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderCapabilities {
    pub has_5h_window: bool,
    pub has_weekly_window: bool,
    pub has_live_tasks: bool,
}

/// A single quota bucket (for example, `gemini-5h` or `gemini-weekly`).
///
/// In Python you'd write a `@dataclass`. In Rust we use a `struct`.
/// `#[derive(...)]` tells the compiler to auto-generate helpful traits:
/// - `Debug`     -> printable with `{:?}`
/// - `Clone`     -> explicit `.clone()` copy
/// - `PartialEq` -> usable with `assert_eq!` in tests
/// - `Serialize` / `Deserialize` -> JSON conversion via `serde`
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QuotaBucket {
    pub id: String,                          // e.g. "gemini-5h"
    pub name: String,                        // e.g. "Five Hour Limit Remaining"
    pub window: String,                      // e.g. "5h" or "weekly"
    pub remaining_fraction: f64,             // 0.0..=1.0
    pub reset_time: Option<DateTime<Utc>>,   // None when unused (like 100% 3p buckets)
    pub description: Option<String>,         // Optional human text from CLI
}

impl QuotaBucket {
    /// Converts `remaining_fraction` (0.0..=1.0) into a whole percentage (0..=100).
    ///
    /// Example: `0.2925597` -> `29`, `0.987327` -> `99`, `1.0` -> `100`.
    pub fn remaining_percent(&self) -> u8 {
        // Clamp first so malformed values like `-0.1` or `1.5` never overflow `u8`.
        (self.remaining_fraction.clamp(0.0, 1.0) * 100.0).round() as u8
    }
}

/// A group of models sharing the same quota pool (e.g. "Gemini Models").
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QuotaGroup {
    pub name: String,
    pub description: Option<String>,
    pub buckets: Vec<QuotaBucket>,
}

/// Normalized snapshot returned by any `AgentProvider`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QuotaSnapshot {
    pub provider: String,
    pub fetched_at: DateTime<Utc>,
    pub groups: Vec<QuotaGroup>,
}

impl QuotaSnapshot {
    /// Picks the single bucket to show in the compact GNOME top-bar pill.
    ///
    /// Your design choice (1C): **always show `gemini-5h` first**, and fall
    /// back gracefully to `None` if a plan/account doesn't expose it.
    pub fn primary_bucket(&self) -> Option<&QuotaBucket> {
        for group in &self.groups {
            for bucket in &group.buckets {
                if bucket.id == "gemini-5h" {
                    return Some(bucket);
                }
            }
        }
        None
    }
}

/// Lifecycle state of an AI agent task pushed to the daemon.
///
/// Using an enum with `#[serde(rename_all = "snake_case")]` ensures the JSON
/// API stays clean (`"running"`, `"completed"`, `"cancelled"`) and invalid
/// states are rejected right at deserialization time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskStatus {
    Running,
    Completed,
    Cancelled,
}

/// A live or recently finished task reported by an AI agent hook/adapter.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActiveTask {
    pub id: String,
    pub provider: String,
    pub title: String,
    pub model: String,
    #[serde(default)]
    pub tokens_used: u64,
    pub status: TaskStatus,
    pub updated_at: DateTime<Utc>,
}

/// Typed errors for provider operations.
///
/// WHY an `enum` instead of throwing string exceptions?
/// In Rust, errors are normal return values (`Result<T, ProviderError>`).
/// Callers can `match` every failure mode explicitly and the compiler
/// prevents silently ignoring one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProviderError {
    CliNotFound(String),
    CliFailed { exit_code: Option<i32>, stderr: String },
    InvalidJson(String),
    UnexpectedStatus(String),
    Timeout { seconds: u64 },
    Io(String),
}

// Implementing `Display` lets us format `ProviderError` nicely with `{}` in logs.
impl fmt::Display for ProviderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ProviderError::CliNotFound(cmd) => write!(f, "CLI binary not found: {cmd}"),
            ProviderError::CliFailed { exit_code, stderr } => {
                write!(f, "CLI failed (code {exit_code:?}): {stderr}")
            }
            ProviderError::InvalidJson(msg) => write!(f, "invalid JSON payload: {msg}"),
            ProviderError::UnexpectedStatus(status) => {
                write!(f, "unexpected CLI status: {status}")
            }
            ProviderError::Timeout { seconds } => {
                write!(f, "provider timed out after {seconds}s")
            }
            ProviderError::Io(msg) => write!(f, "I/O error: {msg}"),
        }
    }
}

impl std::error::Error for ProviderError {}

/// Time source abstraction (similar to a Python ABC / C++ interface).
///
/// WHY inject a `Clock` instead of calling `Utc::now()` everywhere?
/// Because in tests you want to freeze time with `FakeClock` and verify
/// exact reset countdowns and rollovers instantly — no `sleep()` needed!
pub trait Clock {
    fn now_utc(&self) -> DateTime<Utc>;
}

/// Production clock that reads the real OS system clock.
pub struct SystemClock;

impl Clock for SystemClock {
    fn now_utc(&self) -> DateTime<Utc> {
        Utc::now()
    }
}

/// Computes seconds remaining until a bucket's `reset_time` using an explicit UTC instant.
pub fn seconds_until_reset_at(bucket: &QuotaBucket, now: DateTime<Utc>) -> Option<u64> {
    let reset_time = bucket.reset_time?;
    let diff = reset_time.signed_duration_since(now).num_seconds();
    if diff <= 0 {
        Some(0)
    } else {
        Some(diff as u64)
    }
}

/// Computes seconds remaining until a bucket's `reset_time` using an injected `Clock`.
///
/// Returns:
/// - `None` if the bucket has no `reset_time` (e.g., unused 100% bucket).
/// - `Some(0)` if `reset_time` is already at or before `now` (never negative).
/// - `Some(seconds)` otherwise.
pub fn seconds_until_reset(bucket: &QuotaBucket, clock: &dyn Clock) -> Option<u64> {
    seconds_until_reset_at(bucket, clock.now_utc())
}
