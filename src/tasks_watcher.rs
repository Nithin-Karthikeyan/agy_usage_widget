//! Live Antigravity task auto-discovery from local conversation transcripts.
//!
//! WHY read `~/.gemini/antigravity/brain/<id>/.system_generated/logs/transcript.jsonl`?
//! - `agy usage --json` only returns account quota buckets, not active tasks.
//! - Without manual hooks calling `POST /v1/tasks`, the Active Tasks section
//!   would always show `0`.
//! - Every running local Antigravity conversation appends structured JSONL
//!   events (timestamps, model name, token counts, status) to its own
//!   `transcript.jsonl`. Reading it read-only gives instant live visibility
//!   with zero CSRF tokens or UI scraping.

use std::fs;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use serde::Deserialize;

use crate::domain::{ActiveTask, TaskStatus};

#[derive(Debug, Deserialize)]
struct TranscriptLine {
    #[serde(rename = "type")]
    entry_type: Option<String>,
    status: Option<String>,
    created_at: Option<DateTime<Utc>>,
    content: Option<String>,
    model: Option<String>,
    input_tokens: Option<u64>,
    cache_read_tokens: Option<u64>,
    output_tokens: Option<u64>,
}

/// Resolves the Antigravity brain directory (`AGY_BRAIN_DIR` or `~/.gemini/antigravity/brain`).
pub fn resolve_brain_dir() -> Option<PathBuf> {
    if let Ok(explicit) = std::env::var("AGY_BRAIN_DIR") {
        let path = PathBuf::from(explicit);
        return path.exists().then_some(path);
    }

    let home = std::env::var("HOME").ok()?;
    let path = PathBuf::from(home).join(".gemini/antigravity/brain");
    path.exists().then_some(path)
}

/// Formats internal model IDs (e.g. `gemini-4-neon-medium`) for display
/// (e.g. `Gemini 4 Neon (Medium)`).
pub fn format_model_name(raw: &str) -> String {
    let parts: Vec<&str> = raw.split('-').filter(|p| !p.is_empty()).collect();
    if parts.is_empty() {
        return raw.to_string();
    }

    let effort_suffix = match parts.last().copied() {
        Some("low") => Some("Low"),
        Some("medium") => Some("Medium"),
        Some("high") => Some("High"),
        Some("xhigh") => Some("XHigh"),
        _ => None,
    };

    let base_parts = if effort_suffix.is_some() && parts.len() > 1 {
        &parts[..parts.len() - 1]
    } else {
        &parts[..]
    };

    let base = base_parts
        .iter()
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ");

    match effort_suffix {
        Some(effort) => format!("{base} ({effort})"),
        None => base,
    }
}

/// Extracts a concise single-line title from a raw `USER_INPUT` content string.
fn extract_title(raw: &str) -> Option<String> {
    let inner = if let Some(start) = raw.find("<USER_REQUEST>") {
        let after = &raw[start + "<USER_REQUEST>".len()..];
        match after.find("</USER_REQUEST>") {
            Some(end) => &after[..end],
            None => after,
        }
    } else {
        raw
    };

    let collapsed = inner
        .replace("/goal", " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");

    if collapsed.is_empty() {
        return None;
    }

    const MAX_CHARS: usize = 42;
    let char_count = collapsed.chars().count();
    if char_count <= MAX_CHARS {
        Some(collapsed)
    } else {
        let clipped: String = collapsed.chars().take(MAX_CHARS - 1).collect();
        Some(format!("{clipped}…"))
    }
}

/// Pure parser: converts one conversation's `transcript.jsonl` into an `ActiveTask`.
///
/// Malformed lines are skipped safely so a partially written final line while
/// an agent is streaming never breaks discovery.
pub fn parse_transcript_jsonl(
    conv_id: &str,
    raw: &str,
    file_mtime: DateTime<Utc>,
    now: DateTime<Utc>,
    active_window_secs: i64,
) -> Option<ActiveTask> {
    let mut title: Option<String> = None;
    let mut latest_model: Option<String> = None;
    let mut latest_context_tokens: u64 = 0;
    let mut last_updated: Option<DateTime<Utc>> = None;
    let mut last_status: Option<String> = None;
    let mut saw_any_valid = false;

    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(entry) = serde_json::from_str::<TranscriptLine>(trimmed) else {
            continue;
        };
        saw_any_valid = true;

        if title.is_none()
            && entry.entry_type.as_deref() == Some("USER_INPUT")
            && let Some(content) = entry.content.as_deref()
        {
            title = extract_title(content);
        }

        if let Some(model) = entry.model {
            latest_model = Some(model);
        }

        // Match Antigravity's Context Window meter: the LATEST turn's
        // input + cache_read + output tokens (not the cumulative sum across turns).
        let turn_tokens = entry
            .input_tokens
            .unwrap_or(0)
            .saturating_add(entry.cache_read_tokens.unwrap_or(0))
            .saturating_add(entry.output_tokens.unwrap_or(0));
        if turn_tokens > 0 {
            latest_context_tokens = turn_tokens;
        }

        if let Some(ts) = entry.created_at {
            last_updated = Some(match last_updated {
                Some(prev) if prev > ts => prev,
                _ => ts,
            });
        }

        if entry.status.is_some() {
            last_status = entry.status;
        }
    }

    if !saw_any_valid {
        return None;
    }

    let updated_at = match last_updated {
        Some(ts) if ts > file_mtime => ts,
        _ => file_mtime,
    };

    let age_secs = now.signed_duration_since(updated_at).num_seconds();
    let explicitly_running = matches!(
        last_status.as_deref(),
        Some("RUNNING") | Some("PENDING") | Some("IN_PROGRESS")
    );
    let status = if explicitly_running || age_secs <= active_window_secs {
        TaskStatus::Running
    } else {
        TaskStatus::Completed
    };

    let fallback_id: String = conv_id.chars().take(8).collect();
    let display_title = title.unwrap_or_else(|| format!("Session {fallback_id}"));
    let display_model = latest_model
        .as_deref()
        .map(format_model_name)
        .unwrap_or_else(|| "Antigravity".to_string());

    Some(ActiveTask {
        id: format!("agy-{fallback_id}"),
        provider: "antigravity".to_string(),
        title: display_title,
        model: display_model,
        tokens_used: latest_context_tokens,
        status,
        updated_at,
    })
}

/// Scans `brain_dir` and returns all currently running Antigravity sessions,
/// sorted most recently updated first.
pub fn discover_brain_tasks(
    brain_dir: &Path,
    now: DateTime<Utc>,
    active_window_secs: i64,
) -> Vec<ActiveTask> {
    let Ok(entries) = fs::read_dir(brain_dir) else {
        return Vec::new();
    };

    let mut tasks = Vec::new();
    for entry in entries.flatten() {
        let dir_path = entry.path();
        if !dir_path.is_dir() {
            continue;
        }
        let conv_id = entry.file_name().to_string_lossy().into_owned();
        let transcript_path = dir_path.join(".system_generated/logs/transcript.jsonl");
        let Ok(meta) = fs::metadata(&transcript_path) else {
            continue;
        };
        let file_mtime = meta
            .modified()
            .ok()
            .map(DateTime::<Utc>::from)
            .unwrap_or(now);

        // Quick skip: if the file hasn't been touched in > 24h, don't read it.
        if now.signed_duration_since(file_mtime).num_seconds() > 86_400 {
            continue;
        }

        let Ok(raw) = fs::read_to_string(&transcript_path) else {
            continue;
        };

        if let Some(task) =
            parse_transcript_jsonl(&conv_id, &raw, file_mtime, now, active_window_secs)
            && task.status == TaskStatus::Running
        {
            tasks.push(task);
        }
    }

    tasks.sort_by_key(|a| std::cmp::Reverse(a.updated_at));
    tasks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_active_transcript_and_formats_model_and_tokens() {
        let sample = r#"{"type":"USER_INPUT","status":"DONE","created_at":"2026-12-25T02:00:00Z","content":"<USER_REQUEST>\n/goal Fix desktop widget UI and tasks\n</USER_REQUEST>"}
{"type":"PLANNER_RESPONSE","status":"DONE","created_at":"2026-12-25T02:01:00Z","model":"gemini-4-neon-medium","input_tokens":1200,"cache_read_tokens":50000,"output_tokens":300}
{"type":"PLANNER_RESPONSE","status":"DONE","created_at":"2026-12-25T02:02:00Z","model":"gemini-4-neon-medium","input_tokens":2367,"cache_read_tokens":220398,"output_tokens":367}
{not valid json yet"#;

        let mtime = "2026-12-25T02:02:05Z".parse::<DateTime<Utc>>().unwrap();
        let now = "2026-12-25T02:02:30Z".parse::<DateTime<Utc>>().unwrap();

        let task = parse_transcript_jsonl("268b8403-7917-46a0", sample, mtime, now, 180)
            .expect("should parse active task");
        assert_eq!(task.id, "agy-268b8403");
        assert_eq!(task.title, "Fix desktop widget UI and tasks");
        assert_eq!(task.model, "Gemini 4 Neon (Medium)");
        // Uses latest turn context window (2367 + 220398 + 367), not cumulative sum.
        assert_eq!(task.tokens_used, 223_132);
        assert_eq!(task.status, TaskStatus::Running);
    }

    #[test]
    fn marks_old_idle_transcript_as_completed() {
        let sample = r#"{"type":"USER_INPUT","status":"DONE","created_at":"2026-12-20T02:00:00Z","content":"Old task"}
{"type":"PLANNER_RESPONSE","status":"DONE","created_at":"2026-12-20T02:01:00Z","model":"gemini-helium-medium","input_tokens":100,"output_tokens":50}"#;

        let mtime = "2026-12-20T02:01:00Z".parse::<DateTime<Utc>>().unwrap();
        let now = "2026-12-25T02:02:30Z".parse::<DateTime<Utc>>().unwrap();

        let task = parse_transcript_jsonl("abcdef12-0000", sample, mtime, now, 180).unwrap();
        assert_eq!(task.model, "Gemini Helium (Medium)");
        assert_eq!(task.status, TaskStatus::Completed);
    }

    #[test]
    fn skips_empty_or_malformed_only_transcript() {
        let now = "2026-12-25T02:02:30Z".parse::<DateTime<Utc>>().unwrap();
        assert!(parse_transcript_jsonl("id", "{broken\n\n", now, now, 180).is_none());
    }
}
