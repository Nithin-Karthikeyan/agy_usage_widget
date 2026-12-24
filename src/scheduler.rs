//! Adaptive polling scheduler with timeouts, exponential backoff, and fault isolation.
//!
//! WHY one Tokio task per provider?
//! If Provider B hangs or fails repeatedly, its task enters timeout/backoff
//! independently while Provider A keeps refreshing on schedule.

use std::sync::Arc;
use std::time::Duration;

use chrono::Duration as ChronoDuration;
use tokio::sync::watch;
use tokio::task::JoinHandle;

use crate::analytics::compute_burn_rate;
use crate::cache::{BucketBurnRate, SharedState};
use crate::domain::{Clock, ProviderError, QuotaSnapshot};
use crate::providers::AgentProvider;
use crate::store::SharedStore;

/// Timing policy for background polling.
#[derive(Debug, Clone)]
pub struct SchedulerConfig {
    /// Poll interval when at least one agent task is `Running`.
    pub active_poll_interval: Duration,
    /// Poll interval when no tasks are running.
    pub idle_poll_interval: Duration,
    /// Maximum wall-clock time allowed for a single `fetch_quota` call.
    pub provider_timeout: Duration,
    /// Initial retry delay after the first failure.
    pub base_backoff: Duration,
    /// Upper bound on exponential backoff delay.
    pub max_backoff: Duration,
}

impl Default for SchedulerConfig {
    fn default() -> Self {
        Self {
            active_poll_interval: Duration::from_secs(10),
            idle_poll_interval: Duration::from_secs(30),
            provider_timeout: Duration::from_secs(10),
            base_backoff: Duration::from_secs(2),
            max_backoff: Duration::from_secs(120),
        }
    }
}

/// Pure function computing how long to wait before the next poll attempt.
///
/// - `consecutive_failures == 0`: adaptive interval (`active` vs `idle`).
/// - `consecutive_failures >= 1`: exponential backoff `base * 2^(n-1)`, capped
///   at `max_backoff` so we never hammer a broken CLI or wait forever.
pub fn compute_next_delay(
    config: &SchedulerConfig,
    consecutive_failures: u32,
    has_running_tasks: bool,
) -> Duration {
    if consecutive_failures == 0 {
        return if has_running_tasks {
            config.active_poll_interval
        } else {
            config.idle_poll_interval
        };
    }

    let shift = (consecutive_failures - 1).min(16);
    let multiplier = 1u32 << shift;
    config
        .base_backoff
        .saturating_mul(multiplier)
        .min(config.max_backoff)
}

/// Records a snapshot in SQLite, computes burn rates, and prunes old rows.
fn persist_and_analyze(store: &SharedStore, snapshot: &QuotaSnapshot) -> Vec<BucketBurnRate> {
    let Ok(guard) = store.lock() else {
        return Vec::new();
    };

    if let Err(err) = guard.record_snapshot(snapshot) {
        eprintln!("warning: failed to persist snapshot: {err}");
        return Vec::new();
    }

    let since = snapshot.fetched_at - ChronoDuration::hours(6);
    let mut burn_rates = Vec::new();
    for group in &snapshot.groups {
        for bucket in &group.buckets {
            if let Ok(points) =
                guard.recent_bucket_points(&snapshot.provider, &bucket.id, since)
                && let Some(br) = compute_burn_rate(
                    &bucket.id,
                    &points,
                    bucket.reset_time,
                    snapshot.fetched_at,
                )
            {
                burn_rates.push(br);
            }
        }
    }

    // Keep 30 days of history so the SQLite file stays small.
    let cutoff = snapshot.fetched_at - ChronoDuration::days(30);
    let _ = guard.prune_older_than(cutoff);

    burn_rates
}

/// Spawns an independent background loop for a single `AgentProvider`.
///
/// `shutdown_rx` is a watch channel: when `main()` sends `true`, every
/// provider loop wakes out of `tokio::select!` immediately and exits cleanly.
pub fn spawn_provider_loop(
    provider: Arc<dyn AgentProvider>,
    state: SharedState,
    clock: Arc<dyn Clock + Send + Sync>,
    config: SchedulerConfig,
    shutdown_rx: watch::Receiver<bool>,
) -> JoinHandle<()> {
    spawn_provider_loop_with_store(provider, state, clock, config, None, shutdown_rx)
}

/// Same as `spawn_provider_loop`, optionally persisting history into SQLite
/// and computing burn-rate predictions after every successful poll.
pub fn spawn_provider_loop_with_store(
    provider: Arc<dyn AgentProvider>,
    state: SharedState,
    clock: Arc<dyn Clock + Send + Sync>,
    config: SchedulerConfig,
    store: Option<SharedStore>,
    mut shutdown_rx: watch::Receiver<bool>,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        let name = provider.name();
        state.register_provider(name, provider.capabilities()).await;

        let mut consecutive_failures: u32 = 0;

        loop {
            if *shutdown_rx.borrow() {
                break;
            }

            // Run the potentially blocking subprocess/file I/O on Tokio's
            // blocking thread pool so we never stall async HTTP requests.
            let provider_clone = Arc::clone(&provider);
            let clock_clone = Arc::clone(&clock);
            let store_clone = store.clone();
            let blocking_handle = tokio::task::spawn_blocking(move || {
                let snapshot = provider_clone.fetch_quota(clock_clone.as_ref())?;
                let burn_rates = match store_clone.as_ref() {
                    Some(s) => persist_and_analyze(s, &snapshot),
                    None => Vec::new(),
                };
                Ok::<_, ProviderError>((snapshot, burn_rates))
            });

            let result = tokio::time::timeout(config.provider_timeout, blocking_handle).await;

            match result {
                Ok(Ok(Ok((snapshot, burn_rates)))) => {
                    consecutive_failures = 0;
                    state.record_success(snapshot, burn_rates).await;
                }
                Ok(Ok(Err(err))) => {
                    consecutive_failures = consecutive_failures.saturating_add(1);
                    state.record_failure(name, err.to_string()).await;
                }
                Ok(Err(join_err)) => {
                    consecutive_failures = consecutive_failures.saturating_add(1);
                    state
                        .record_failure(name, format!("provider task panicked: {join_err}"))
                        .await;
                }
                Err(_elapsed) => {
                    consecutive_failures = consecutive_failures.saturating_add(1);
                    let err = ProviderError::Timeout {
                        seconds: config.provider_timeout.as_secs(),
                    };
                    state.record_failure(name, err.to_string()).await;
                }
            }

            // Periodically forget finished/cancelled tasks older than 1 hour.
            state.prune_inactive_tasks(clock.now_utc(), 3600).await;

            let has_running = state.has_running_tasks().await;
            let delay = compute_next_delay(&config, consecutive_failures, has_running);

            // Race the sleep timer against the shutdown signal.
            tokio::select! {
                _ = tokio::time::sleep(delay) => {}
                changed = shutdown_rx.changed() => {
                    if changed.is_err() || *shutdown_rx.borrow() {
                        break;
                    }
                }
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computes_adaptive_interval_and_exponential_backoff() {
        let cfg = SchedulerConfig {
            active_poll_interval: Duration::from_secs(5),
            idle_poll_interval: Duration::from_secs(30),
            provider_timeout: Duration::from_secs(10),
            base_backoff: Duration::from_secs(2),
            max_backoff: Duration::from_secs(20),
        };

        assert_eq!(compute_next_delay(&cfg, 0, true), Duration::from_secs(5));
        assert_eq!(compute_next_delay(&cfg, 0, false), Duration::from_secs(30));

        // Exponential backoff: 2s -> 4s -> 8s -> 16s -> capped at 20s.
        assert_eq!(compute_next_delay(&cfg, 1, false), Duration::from_secs(2));
        assert_eq!(compute_next_delay(&cfg, 2, false), Duration::from_secs(4));
        assert_eq!(compute_next_delay(&cfg, 3, true), Duration::from_secs(8));
        assert_eq!(compute_next_delay(&cfg, 4, true), Duration::from_secs(16));
        assert_eq!(compute_next_delay(&cfg, 5, true), Duration::from_secs(20));
        assert_eq!(compute_next_delay(&cfg, 50, true), Duration::from_secs(20));
    }
}
