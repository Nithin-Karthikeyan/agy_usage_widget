//! Antigravity CLI adapter (`agy usage --json`).
//!
//! WHY keep `Raw*` structs private to this file?
//! They mirror the exact external JSON shape of `agy usage --json`.
//! If Antigravity ever renames a field, we only fix the mapping in this
//! single file — the rest of the daemon and GNOME UI stay untouched.

use std::process::Command;

use chrono::{DateTime, Utc};
use serde::Deserialize;

use crate::domain::{
    Clock, ProviderCapabilities, ProviderError, QuotaBucket, QuotaGroup, QuotaSnapshot,
};
use crate::providers::AgentProvider;

// --- Private structs mirroring `agy usage --json` ---

#[derive(Debug, Deserialize)]
struct RawUsageResponse {
    status: String,
    command: RawCommand,
}

#[derive(Debug, Deserialize)]
struct RawCommand {
    data: RawUsageData,
}

#[derive(Debug, Deserialize)]
struct RawUsageData {
    groups: Vec<RawGroup>,
}

#[derive(Debug, Deserialize)]
struct RawGroup {
    name: String,
    description: Option<String>,
    buckets: Vec<RawBucket>,
}

#[derive(Debug, Deserialize)]
struct RawBucket {
    id: String,
    name: String,
    #[serde(default)]
    description: Option<String>,
    window: String,
    remaining_fraction: f64,
    #[serde(default)]
    reset_time: Option<DateTime<Utc>>,
}

/// Pure function: parses raw JSON text from `agy usage --json` into our
/// normalized `QuotaSnapshot`.
///
/// WHY separate parsing from running `Command::new("agy")`?
/// Because pure functions are trivially testable with saved fixture files!
/// No subprocess, no internet, instant tests.
pub fn parse_usage_json(raw: &str, fetched_at: DateTime<Utc>) -> Result<QuotaSnapshot, ProviderError> {
    let parsed: RawUsageResponse = serde_json::from_str(raw)
        .map_err(|err| ProviderError::InvalidJson(err.to_string()))?;

    if parsed.status != "SUCCESS" {
        return Err(ProviderError::UnexpectedStatus(parsed.status));
    }

    let groups = parsed
        .command
        .data
        .groups
        .into_iter()
        .map(|g| {
            let buckets = g
                .buckets
                .into_iter()
                .map(|b| QuotaBucket {
                    id: b.id,
                    name: b.name,
                    window: b.window,
                    remaining_fraction: b.remaining_fraction,
                    reset_time: b.reset_time,
                    description: b.description,
                })
                .collect();

            QuotaGroup {
                name: g.name,
                description: g.description,
                buckets,
            }
        })
        .collect();

    Ok(QuotaSnapshot {
        provider: "antigravity".to_string(),
        fetched_at,
        groups,
    })
}

/// Production adapter that invokes the `agy` CLI binary.
pub struct AntigravityProvider {
    pub binary_path: String,
}

impl Default for AntigravityProvider {
    fn default() -> Self {
        Self {
            binary_path: "agy".to_string(),
        }
    }
}

impl AgentProvider for AntigravityProvider {
    fn name(&self) -> &'static str {
        "antigravity"
    }

    fn capabilities(&self) -> ProviderCapabilities {
        ProviderCapabilities {
            has_5h_window: true,
            has_weekly_window: true,
            has_live_tasks: false, // wired up in Phase 4
        }
    }

    fn fetch_quota(&self, clock: &dyn Clock) -> Result<QuotaSnapshot, ProviderError> {
        let output = Command::new(&self.binary_path)
            .args(["usage", "--json"])
            .output()
            .map_err(|_| ProviderError::CliNotFound(self.binary_path.clone()))?;

        if !output.status.success() {
            return Err(ProviderError::CliFailed {
                exit_code: output.status.code(),
                stderr: String::from_utf8_lossy(&output.stderr).trim().to_string(),
            });
        }

        let stdout = String::from_utf8_lossy(&output.stdout);
        parse_usage_json(&stdout, clock.now_utc())
    }
}

// --- Phase 1 Pass Tests (`cargo test`) ---
// Think of `#[cfg(test)]` like pytest files bundled right next to the code.
// Rust strips this entire module out of production builds.

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::seconds_until_reset;

    /// Deterministic test clock that always returns one fixed UTC instant.
    struct FakeClock {
        now: DateTime<Utc>,
    }

    impl Clock for FakeClock {
        fn now_utc(&self) -> DateTime<Utc> {
            self.now
        }
    }

    #[test]
    fn parses_real_golden_fixture() {
        // `include_str!` embeds the JSON file right into the test binary at compile time.
        let fixture = include_str!("../../fixtures/agy_usage_sample.json");
        let now = "2026-12-23T10:11:50Z".parse::<DateTime<Utc>>().unwrap();

        let snapshot = parse_usage_json(fixture, now).expect("golden fixture should parse");
        assert_eq!(snapshot.provider, "antigravity");
        assert_eq!(snapshot.groups.len(), 2);

        // Verify your choice 1C: top bar picks `gemini-5h`.
        let primary = snapshot
            .primary_bucket()
            .expect("fixture contains gemini-5h");
        assert_eq!(primary.id, "gemini-5h");
        assert_eq!(primary.remaining_percent(), 99);

        // Unused 3p bucket has no `reset_time` -> must deserialize as `None`, not panic.
        let third_party_weekly = &snapshot.groups[1].buckets[0];
        assert!(third_party_weekly.reset_time.is_none());
        assert_eq!(third_party_weekly.remaining_percent(), 100);
    }

    #[test]
    fn degrades_gracefully_when_windows_are_missing() {
        let workspace_like = r#"{
            "status": "SUCCESS",
            "command": { "data": { "groups": [] } }
        }"#;
        let now = "2026-12-23T10:00:00Z".parse::<DateTime<Utc>>().unwrap();

        let snapshot = parse_usage_json(workspace_like, now).unwrap();
        assert!(snapshot.groups.is_empty());
        assert!(snapshot.primary_bucket().is_none());
    }

    #[test]
    fn rejects_malformed_json_and_bad_status() {
        let now = "2026-12-23T10:00:00Z".parse::<DateTime<Utc>>().unwrap();

        let err = parse_usage_json("{ not json", now).unwrap_err();
        assert!(matches!(err, ProviderError::InvalidJson(_)));

        let bad_status = r#"{
            "status": "ERROR",
            "command": { "data": { "groups": [] } }
        }"#;
        let err = parse_usage_json(bad_status, now).unwrap_err();
        assert_eq!(err, ProviderError::UnexpectedStatus("ERROR".to_string()));
    }

    #[test]
    fn computes_countdown_deterministically_with_fake_clock() {
        let fixture = include_str!("../../fixtures/agy_usage_sample.json");
        let now = "2026-12-23T10:11:50Z".parse::<DateTime<Utc>>().unwrap();
        let snapshot = parse_usage_json(fixture, now).unwrap();
        let gemini_5h = snapshot.primary_bucket().unwrap();

        // In the fixture, gemini-5h resets at 2026-12-23T11:11:50Z (exactly 1 hour after `now`).
        let clock = FakeClock { now };
        assert_eq!(seconds_until_reset(gemini_5h, &clock), Some(3600));

        // Exact boundary: clock == reset_time -> must clamp to Some(0).
        let at_reset = "2026-12-23T11:11:50Z".parse::<DateTime<Utc>>().unwrap();
        assert_eq!(
            seconds_until_reset(gemini_5h, &FakeClock { now: at_reset }),
            Some(0)
        );

        // Past due: clock > reset_time -> must still return Some(0), never negative.
        let past_reset = "2026-12-23T12:00:00Z".parse::<DateTime<Utc>>().unwrap();
        assert_eq!(
            seconds_until_reset(gemini_5h, &FakeClock { now: past_reset }),
            Some(0)
        );
    }

    #[test]
    fn missing_binary_returns_cli_not_found() {
        let provider = AntigravityProvider {
            binary_path: "/nonexistent/path/to/agy".to_string(),
        };
        let clock = FakeClock {
            now: "2026-12-23T10:00:00Z".parse::<DateTime<Utc>>().unwrap(),
        };
        let err = provider.fetch_quota(&clock).unwrap_err();
        assert!(matches!(err, ProviderError::CliNotFound(_)));
    }
}
