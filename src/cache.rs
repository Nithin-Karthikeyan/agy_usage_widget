//! Shared in-memory state cache with stale-while-revalidate semantics.
//!
//! WHY `Arc<RwLock<DaemonState>>`?
//! - `Arc` (Atomic Reference Counted pointer) lets multiple Tokio tasks
//!   (each provider loop + the HTTP server) share ownership of the same
//!   state safely across threads—similar to a thread-safe reference in Python,
//!   except Rust proves at compile time there are no data races.
//! - `RwLock` allows many concurrent *readers* (`GET /v1/status`) without
//!   blocking each other, while *writers* (a polling task saving fresh data)
//!   get exclusive access briefly.

use std::collections::HashMap;
use std::sync::Arc;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use tokio::sync::RwLock;

use crate::domain::{
    ActiveTask, ProviderCapabilities, QuotaSnapshot, TaskStatus, seconds_until_reset_at,
};

/// Bumped only if we make a breaking change to the `/v1/status` JSON contract.
pub const SCHEMA_VERSION: u32 = 1;

/// Burn-rate prediction for a single quota bucket (populated in Phase 4).
///
/// Defining this field in `v1` now keeps the `/v1/status` schema stable for
/// the GNOME extension while analytics are wired up.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BucketBurnRate {
    pub bucket_id: String,
    pub pct_per_hour: f64,
    pub seconds_to_exhaustion: Option<u64>,
    pub will_exhaust_before_reset: bool,
}

/// Per-provider state tracked by the daemon.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderState {
    pub provider: String,
    pub capabilities: ProviderCapabilities,
    /// Last successful snapshot—kept even after a failure so the UI never blanks out.
    pub snapshot: Option<QuotaSnapshot>,
    /// `true` if the most recent poll failed or timed out (stale-while-revalidate).
    pub stale: bool,
    pub consecutive_failures: u32,
    pub last_error: Option<String>,
    pub last_updated_utc: Option<DateTime<Utc>>,
    #[serde(default)]
    pub burn_rates: Vec<BucketBurnRate>,
}

/// Pre-computed summary for compact UI surfaces (like the GNOME top-bar pill).
///
/// Keeps UI clients thin: the daemon applies rule 1C (`gemini-5h` primary)
/// so the extension doesn't duplicate selection logic.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrimarySummary {
    pub provider: String,
    pub bucket_id: String,
    pub remaining_percent: u8,
    pub remaining_fraction: f64,
    pub reset_time: Option<DateTime<Utc>>,
    pub seconds_until_reset: Option<u64>,
    pub stale: bool,
}

/// Versioned response returned by `GET /v1/status`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StatusResponse {
    pub schema_version: u32,
    pub generated_at: DateTime<Utc>,
    pub uptime_seconds: u64,
    pub primary: Option<PrimarySummary>,
    pub providers: Vec<ProviderState>,
    pub active_tasks: Vec<ActiveTask>,
}

#[derive(Debug)]
struct DaemonState {
    started_at: DateTime<Utc>,
    providers: HashMap<String, ProviderState>,
    /// Insertion/display order so JSON responses are deterministic.
    provider_order: Vec<String>,
    /// Tasks pushed explicitly via `POST /v1/tasks`.
    manual_tasks: HashMap<String, ActiveTask>,
    /// Live sessions auto-discovered from local Antigravity transcripts.
    discovered_tasks: Vec<ActiveTask>,
}

/// Thread-safe handle to the daemon's live state.
#[derive(Clone)]
pub struct SharedState {
    inner: Arc<RwLock<DaemonState>>,
}

impl SharedState {
    pub fn new(started_at: DateTime<Utc>) -> Self {
        Self {
            inner: Arc::new(RwLock::new(DaemonState {
                started_at,
                providers: HashMap::new(),
                provider_order: Vec::new(),
                manual_tasks: HashMap::new(),
                discovered_tasks: Vec::new(),
            })),
        }
    }

    /// Registers a provider before its polling loop begins so it immediately
    /// appears in `/v1/status` even before the first fetch completes.
    pub async fn register_provider(&self, name: &str, capabilities: ProviderCapabilities) {
        let mut guard = self.inner.write().await;
        if !guard.providers.contains_key(name) {
            guard.provider_order.push(name.to_string());
        }
        guard.providers.insert(
            name.to_string(),
            ProviderState {
                provider: name.to_string(),
                capabilities,
                snapshot: None,
                stale: true,
                consecutive_failures: 0,
                last_error: None,
                last_updated_utc: None,
                burn_rates: Vec::new(),
            },
        );
    }

    /// Saves a fresh snapshot and resets failure/backoff tracking.
    pub async fn record_success(
        &self,
        snapshot: QuotaSnapshot,
        burn_rates: Vec<BucketBurnRate>,
    ) {
        let mut guard = self.inner.write().await;
        let name = snapshot.provider.clone();
        let fetched_at = snapshot.fetched_at;

        if let Some(entry) = guard.providers.get_mut(&name) {
            entry.snapshot = Some(snapshot);
            entry.stale = false;
            entry.consecutive_failures = 0;
            entry.last_error = None;
            entry.last_updated_utc = Some(fetched_at);
            entry.burn_rates = burn_rates;
        }
    }

    /// Marks a provider as stale without discarding its last good snapshot.
    pub async fn record_failure(&self, provider: &str, error: String) {
        let mut guard = self.inner.write().await;
        if let Some(entry) = guard.providers.get_mut(provider) {
            entry.stale = true;
            entry.consecutive_failures = entry.consecutive_failures.saturating_add(1);
            entry.last_error = Some(error);
        }
    }

    /// Returns `true` if any tracked task (manual or auto-discovered) is running.
    /// Used by the scheduler to switch into faster active polling.
    pub async fn has_running_tasks(&self) -> bool {
        let guard = self.inner.read().await;
        guard
            .manual_tasks
            .values()
            .chain(guard.discovered_tasks.iter())
            .any(|task| task.status == TaskStatus::Running)
    }

    /// Inserts or updates a task reported via hook/adapter (`POST /v1/tasks`).
    pub async fn upsert_task(&self, task: ActiveTask) {
        let mut guard = self.inner.write().await;
        guard.manual_tasks.insert(task.id.clone(), task);
    }

    /// Replaces the auto-discovered live tasks list without touching manual tasks.
    pub async fn set_discovered_tasks(&self, tasks: Vec<ActiveTask>) {
        let mut guard = self.inner.write().await;
        guard.discovered_tasks = tasks;
    }

    /// Removes a manually registered task by ID; returns `true` if it existed.
    pub async fn remove_task(&self, task_id: &str) -> bool {
        let mut guard = self.inner.write().await;
        guard.manual_tasks.remove(task_id).is_some()
    }

    /// Drops completed/cancelled manual tasks older than `max_age_secs` so memory
    /// stays bounded over long daemon uptimes.
    pub async fn prune_inactive_tasks(&self, now: DateTime<Utc>, max_age_secs: i64) {
        let mut guard = self.inner.write().await;
        guard.manual_tasks.retain(|_, task| {
            if task.status == TaskStatus::Running {
                return true;
            }
            now.signed_duration_since(task.updated_at).num_seconds() <= max_age_secs
        });
    }

    /// Builds the uptime in whole seconds relative to `now`.
    pub async fn uptime_seconds(&self, now: DateTime<Utc>) -> u64 {
        let guard = self.inner.read().await;
        now.signed_duration_since(guard.started_at)
            .num_seconds()
            .max(0) as u64
    }

    /// Builds a point-in-time `StatusResponse` for `GET /v1/status`.
    ///
    /// Takes `now: DateTime<Utc>` instead of `&dyn Clock` so the async future
    /// holds no non-`Send` reference across `.await` (required by Axum/Tokio).
    pub async fn status_response(&self, now: DateTime<Utc>) -> StatusResponse {
        let guard = self.inner.read().await;

        let uptime_seconds = now
            .signed_duration_since(guard.started_at)
            .num_seconds()
            .max(0) as u64;

        let providers: Vec<ProviderState> = guard
            .provider_order
            .iter()
            .filter_map(|name| guard.providers.get(name).cloned())
            .collect();

        // Pick primary summary: prefer `antigravity` / `gemini-5h` (user choice 1C),
        // and fall back to the first provider that exposes a `primary_bucket()`.
        let primary = providers
            .iter()
            .find(|p| p.provider == "antigravity")
            .and_then(|p| build_primary_summary(p, now))
            .or_else(|| providers.iter().find_map(|p| build_primary_summary(p, now)));

        let mut active_tasks: Vec<ActiveTask> = guard
            .manual_tasks
            .values()
            .cloned()
            .chain(guard.discovered_tasks.iter().cloned())
            .collect();
        // Show running tasks first, then most recently updated.
        active_tasks.sort_by(|a, b| {
            let a_running = a.status == TaskStatus::Running;
            let b_running = b.status == TaskStatus::Running;
            b_running
                .cmp(&a_running)
                .then_with(|| b.updated_at.cmp(&a.updated_at))
        });

        StatusResponse {
            schema_version: SCHEMA_VERSION,
            generated_at: now,
            uptime_seconds,
            primary,
            providers,
            active_tasks,
        }
    }
}

fn build_primary_summary(
    provider_state: &ProviderState,
    now: DateTime<Utc>,
) -> Option<PrimarySummary> {
    let snapshot = provider_state.snapshot.as_ref()?;
    let bucket = snapshot.primary_bucket()?;
    Some(PrimarySummary {
        provider: provider_state.provider.clone(),
        bucket_id: bucket.id.clone(),
        remaining_percent: bucket.remaining_percent(),
        remaining_fraction: bucket.remaining_fraction,
        reset_time: bucket.reset_time,
        seconds_until_reset: seconds_until_reset_at(bucket, now),
        stale: provider_state.stale,
    })
}
