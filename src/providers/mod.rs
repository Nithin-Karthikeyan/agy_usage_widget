//! Adapter layer: common interface implemented by every AI agent provider.
//!
//! Think of a Rust `trait` like a Python Abstract Base Class (ABC) or a
//! C++ pure virtual class. Any agent (Antigravity, Claude Code, Codex, ...)
//! plugs into our scheduler by implementing `AgentProvider`.

use crate::domain::{Clock, ProviderCapabilities, ProviderError, QuotaSnapshot};

pub mod antigravity;
pub mod json_file;

/// Contract every AI agent adapter must fulfill.
///
/// WHY `: Send + Sync`?
/// In Phase 2 our scheduler runs each provider inside its own async task on
/// Tokio's multi-threaded runtime. `Send + Sync` is Rust's compile-time
/// guarantee that a provider can be safely moved/shared across threads.
pub trait AgentProvider: Send + Sync {
    /// Short stable identifier used in JSON output and SQLite rows (e.g. `"antigravity"`).
    fn name(&self) -> &'static str;

    /// Declares which metrics this provider supports.
    fn capabilities(&self) -> ProviderCapabilities;

    /// Fetches the latest normalized quota snapshot using the injected clock.
    ///
    /// Notice the return type `Result<QuotaSnapshot, ProviderError>`:
    /// callers *must* handle both `Ok(snapshot)` and `Err(error)`.
    fn fetch_quota(&self, clock: &dyn Clock) -> Result<QuotaSnapshot, ProviderError>;
}
