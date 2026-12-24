//! Generic second AI agent adapter backed by a local JSON file.
//!
//! WHY include a file-based provider?
//! Any other tool (Claude Code, Codex, a cron script, or a custom API poller)
//! can drop normalized quota groups into `~/.config/agy-usage/extra_provider.json`
//! and immediately appear alongside Antigravity — proving our `AgentProvider`
//! trait works for multiple independent agents with zero UI changes.

use std::path::PathBuf;

use chrono::{DateTime, Utc};
use serde::Deserialize;

use crate::domain::{Clock, ProviderCapabilities, ProviderError, QuotaGroup, QuotaSnapshot};
use crate::providers::AgentProvider;

#[derive(Debug, Deserialize)]
struct ExtraProviderFile {
    provider: String,
    #[serde(default)]
    capabilities: Option<ProviderCapabilities>,
    groups: Vec<QuotaGroup>,
}

/// Reads quota snapshots from a local JSON file on disk.
pub struct JsonFileProvider {
    pub provider_name: &'static str,
    pub path: PathBuf,
}

impl JsonFileProvider {
    pub fn new(provider_name: &'static str, path: PathBuf) -> Self {
        Self { provider_name, path }
    }
}

/// Pure JSON parser separated from file I/O for instant unit testing.
pub fn parse_extra_provider_json(
    raw: &str,
    fallback_name: &str,
    fetched_at: DateTime<Utc>,
) -> Result<QuotaSnapshot, ProviderError> {
    let parsed: ExtraProviderFile =
        serde_json::from_str(raw).map_err(|err| ProviderError::InvalidJson(err.to_string()))?;

    let provider = if parsed.provider.trim().is_empty() {
        fallback_name.to_string()
    } else {
        parsed.provider
    };

    Ok(QuotaSnapshot {
        provider,
        fetched_at,
        groups: parsed.groups,
    })
}

impl AgentProvider for JsonFileProvider {
    fn name(&self) -> &'static str {
        self.provider_name
    }

    fn capabilities(&self) -> ProviderCapabilities {
        // Optional capabilities can be inferred from the file; default conservatively.
        if let Ok(raw) = std::fs::read_to_string(&self.path)
            && let Ok(parsed) = serde_json::from_str::<ExtraProviderFile>(&raw)
            && let Some(caps) = parsed.capabilities
        {
            return caps;
        }
        ProviderCapabilities {
            has_5h_window: true,
            has_weekly_window: true,
            has_live_tasks: false,
        }
    }

    fn fetch_quota(&self, clock: &dyn Clock) -> Result<QuotaSnapshot, ProviderError> {
        let raw = std::fs::read_to_string(&self.path)
            .map_err(|err| ProviderError::Io(format!("{}: {err}", self.path.display())))?;
        parse_extra_provider_json(&raw, self.provider_name, clock.now_utc())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_extra_provider_sample_fixture() {
        let fixture = include_str!("../../fixtures/extra_provider_sample.json");
        let now = "2026-12-23T10:00:00Z".parse::<DateTime<Utc>>().unwrap();
        let snapshot = parse_extra_provider_json(fixture, "extra", now).unwrap();

        assert_eq!(snapshot.provider, "extra");
        assert_eq!(snapshot.groups.len(), 1);
        assert_eq!(snapshot.groups[0].buckets[0].remaining_percent(), 82);
    }

    #[test]
    fn missing_file_returns_typed_io_error() {
        let provider = JsonFileProvider::new("extra", PathBuf::from("/nonexistent/extra.json"));
        let err = provider
            .fetch_quota(&crate::domain::SystemClock)
            .unwrap_err();
        assert!(matches!(err, ProviderError::Io(_)));
    }
}
