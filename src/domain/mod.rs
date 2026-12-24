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
    // TODO (1): Add the 6 normalized fields for a quota bucket:
    //   - `pub id: String`                 (e.g. "gemini-5h")
    //   - `pub name: String`               (e.g. "Five Hour Limit Remaining")
    //   - `pub window: String`             (e.g. "5h" or "weekly")
    //   - `pub remaining_fraction: f64`    (0.0 ..= 1.0)
    //   - `pub reset_time: Option<DateTime<Utc>>`   // None when unused (like 100% 3p buckets!)
    //   - `pub description: Option<String>`         // Optional human text from CLI
    pub id: String, // example: gemini-5h
    pub name: String, // example: Five Hour Limit Remaining
    pub window: String, // example: 5h or weekly
    pub remaining_fraction: f64, // ex: 0.0 to 1.0, is float 64 bit
    pub reset_time: Option<DateTime<Utc>>, // ex: defaults to None when data not available. Else its Datetime
    pub description: Option<String>, // Human text from CLI (Optional)

}

impl QuotaBucket {
    /// Converts `remaining_fraction` (0.0..=1.0) into a whole percentage (0..=100).
    ///
    /// Example: `0.2925597` -> `29`, `0.987327` -> `99`, `1.0` -> `100`.
    pub fn remaining_percent(&self) -> u8 {
        // TODO (2a): Clamp `self.remaining_fraction` to 0.0..=1.0,
        // multiply by 100.0, `.round()`, and cast `as u8`.
        // Hint: `self.remaining_fraction.clamp(0.0, 1.0)`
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
        // TODO (2b): Search `self.groups` for a bucket whose `id == "gemini-5h"`.
        // Hint: `.iter().flat_map(|g| &g.buckets).find(|b| b.id == "gemini-5h")`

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

/// Computes seconds remaining until a bucket's `reset_time`.
///
/// Returns:
/// - `None` if the bucket has no `reset_time` (e.g., unused 100% bucket).
/// - `Some(0)` if `reset_time` is already at or before `now` (never negative).
/// - `Some(seconds)` otherwise.
pub fn seconds_until_reset(bucket: &QuotaBucket, clock: &dyn Clock) -> Option<u64> {
    let reset_time = bucket.reset_time?;
    let diff = reset_time.signed_duration_since(clock.now_utc()).num_seconds();
    if diff <= 0 {
        Some(0)
    } else {
        Some(diff as u64)
    }
}
