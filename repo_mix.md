This file is a merged representation of the entire codebase, combined into a single document by Repomix.
The content has been processed where comments have been removed.

# File Summary

## Purpose
This file contains a packed representation of the entire repository's contents.
It is designed to be easily consumable by AI systems for analysis, code review,
or other automated processes.

## File Format
The content is organized as follows:
1. This summary section
2. Repository information
3. Directory structure
4. Repository files (if enabled)
5. Multiple file entries, each consisting of:
  a. A header with the file path (## File: path/to/file)
  b. The full contents of the file in a code block

## Usage Guidelines
- This file should be treated as read-only. Any changes should be made to the
  original repository files, not this packed version.
- When processing this file, use the file path to distinguish
  between different files in the repository.
- Be aware that this file may contain sensitive information. Handle it with
  the same level of security as you would the original repository.

## Notes
- Some files may have been excluded based on .gitignore rules and Repomix's configuration
- Binary files are not included in this packed representation. Please refer to the Repository Structure section for a complete list of file paths, including binary files
- Files matching patterns in .gitignore are excluded
- Files matching default ignore patterns are excluded
- Code comments have been removed from supported file types
- Files are sorted by Git change count (files with more changes are at the bottom)

# Directory Structure
````
fixtures/
  agy_usage_sample.json
src/
  domain/
    mod.rs
  providers/
    antigravity.rs
    mod.rs
  main.rs
.gitignore
Cargo.toml
PROJECT_CONTEXT.md
TODO.md
````

# Files

## File: fixtures/agy_usage_sample.json
````json
{
  "conversation_id": "",
  "status": "SUCCESS",
  "response": "Gemini Models\tWeekly Limit Remaining\t29%\t2026-12-23T14:10:31Z\nGemini Models\tFive Hour Limit Remaining\t99%\t2026-12-23T11:11:50Z\nClaude and GPT models\tWeekly Limit Remaining\t100%\t\nClaude and GPT models\tFive Hour Limit Remaining\t100%\t\n",
  "duration_seconds": 0,
  "num_turns": 0,
  "usage": {
    "input_tokens": 0,
    "output_tokens": 0,
    "thinking_tokens": 0,
    "cache_read_tokens": 0,
    "total_tokens": 0
  },
  "command": {
    "name": "usage",
    "data": {
      "description": "Within each group, models share a weekly limit and a 5-hour limit. Quota is consumed proportionally to the cost of the tokens. Thus, limits will last longer with shorter tasks or using more cost-effective models. The 5-hour limit smooths out aggregate demand to fairly distribute global capacity across all users, while your weekly limit is tied directly to your individual tier.",
      "groups": [
        {
          "name": "Gemini Models",
          "description": "Models within this group: Gemini Neon, Gemini Carbon, Gemini Helium, Gemini Hydrogen, Orchestrator (Neon), Orchestrator (Carbon)",
          "buckets": [
            {
              "id": "gemini-weekly",
              "name": "Weekly Limit Remaining",
              "description": "You have used some of your weekly limit, it will fully refresh in 7 hours, 38 minutes.",
              "window": "weekly",
              "remaining_fraction": 0.2923746705055237,
              "reset_time": "2026-12-23T14:10:31Z"
            },
            {
              "id": "gemini-5h",
              "name": "Five Hour Limit Remaining",
              "description": "You have used some of your 5-hour limit, it will fully refresh in 4 hours, 39 minutes.",
              "window": "5h",
              "remaining_fraction": 0.9865872859954834,
              "reset_time": "2026-12-23T11:11:50Z"
            }
          ]
        },
        {
          "name": "Claude and GPT models",
          "description": "Models within this group: Claude Opus 5.5, Claude Sonnet 5.5",
          "buckets": [
            {
              "id": "3p-weekly",
              "name": "Weekly Limit Remaining",
              "window": "weekly",
              "remaining_fraction": 1
            },
            {
              "id": "3p-5h",
              "name": "Five Hour Limit Remaining",
              "window": "5h",
              "remaining_fraction": 1
            }
          ]
        }
      ]
    }
  }
}
````

## File: src/domain/mod.rs
````rust
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::fmt;







#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderCapabilities {
    pub has_5h_window: bool,
    pub has_weekly_window: bool,
    pub has_live_tasks: bool,
}









#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QuotaBucket {







}

impl QuotaBucket {



    pub fn remaining_percent(&self) -> u8 {



        0
    }
}


#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QuotaGroup {
    pub name: String,
    pub description: Option<String>,
    pub buckets: Vec<QuotaBucket>,
}


#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QuotaSnapshot {
    pub provider: String,
    pub fetched_at: DateTime<Utc>,
    pub groups: Vec<QuotaGroup>,
}

impl QuotaSnapshot {




    pub fn primary_bucket(&self) -> Option<&QuotaBucket> {


        None
    }
}







#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProviderError {
    CliNotFound(String),
    CliFailed { exit_code: Option<i32>, stderr: String },
    InvalidJson(String),
    UnexpectedStatus(String),
}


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





pub fn seconds_until_reset(bucket: &QuotaBucket, clock: &dyn Clock) -> Option<u64> {
    let reset_time = bucket.reset_time?;
    let diff = reset_time.signed_duration_since(clock.now_utc()).num_seconds();
    if diff <= 0 {
        Some(0)
    } else {
        Some(diff as u64)
    }
}
````

## File: src/providers/antigravity.rs
````rust
use std::process::Command;

use chrono::{DateTime, Utc};
use serde::Deserialize;

use crate::domain::{
    Clock, ProviderCapabilities, ProviderError, QuotaBucket, QuotaGroup, QuotaSnapshot,
};
use crate::providers::AgentProvider;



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
                .map(|b| {


                    todo!("map RawBucket fields into QuotaBucket")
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
            has_live_tasks: false,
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





#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::seconds_until_reset;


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

        let fixture = include_str!("../../fixtures/agy_usage_sample.json");
        let now = "2026-12-23T10:11:50Z".parse::<DateTime<Utc>>().unwrap();

        let snapshot = parse_usage_json(fixture, now).expect("golden fixture should parse");
        assert_eq!(snapshot.provider, "antigravity");
        assert_eq!(snapshot.groups.len(), 2);


        let primary = snapshot
            .primary_bucket()
            .expect("fixture contains gemini-5h");
        assert_eq!(primary.id, "gemini-5h");
        assert_eq!(primary.remaining_percent(), 99);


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


        let clock = FakeClock { now };
        assert_eq!(seconds_until_reset(gemini_5h, &clock), Some(3600));




    }
}
````

## File: src/providers/mod.rs
````rust
use crate::domain::{Clock, ProviderCapabilities, ProviderError, QuotaSnapshot};

pub mod antigravity;


pub trait AgentProvider {

    fn name(&self) -> &'static str;


    fn capabilities(&self) -> ProviderCapabilities;





    fn fetch_quota(&self, clock: &dyn Clock) -> Result<QuotaSnapshot, ProviderError>;
}
````

## File: src/main.rs
````rust
mod domain;
mod providers;

fn main() {
    println!("agy-usage-d Phase 1 skeleton ready — run `cargo test` once TODOs are filled!");
}
````

## File: .gitignore
````
/target
````

## File: Cargo.toml
````toml
[package]
name = "agy-usage-d"
version = "0.1.0"
edition = "2024"

[dependencies]
````

## File: PROJECT_CONTEXT.md
````markdown
# Project Context — `agy_usage_widget`

> **Status:** Planning / Pre-code (no source files created yet).
> **Primary Goal:** Build a lightweight, theme-adaptive AI agent usage monitor while deliberately learning **Rust**, **systems design**, and **software engineering fundamentals**.

---

## 1. Project Idea & Problem Statement

When working with AI coding agents (starting with **Google Antigravity**, later expanding to other agents), quota limits and running background tasks are easy to lose track of unless you open the main app or run CLI commands repeatedly.

A separate app-drawer window defeats the purpose—if you have to switch windows, you might as well open Antigravity directly.

**Solution:** A minimal, always-accessible desktop surface powered by a decoupled local Rust daemon:
- **Start simple (Phase 3):** A compact **GNOME Top Bar indicator** (`✦ 72% · 2h`) beside existing CPU/RAM/network monitors, opening a **translucent dropdown popover** with quota bars, reset countdowns, and active tasks.
- **Scale up (Phase 5):** An optional, toggleable **pinned desktop corner widget** reading from the exact same daemon state stream.

---

## 2. Verified Target Environment

Verified on this machine during project setup:

| Component | Verified Status | Implementation Implication |
| :--- | :--- | :--- |
| **Workspace** | `/home/nithin/agy_usage_widget` (empty) | Clean greenfield repo. |
| **Desktop Environment** | **GNOME Shell 42.9** (Wayland & Xorg) | Must use **legacy GJS `imports.*` syntax** (NOT GNOME 45+ ESM `import ... from 'resource://...'`). Wayland restricts clients from global `(x, y)` self-positioning, so native GNOME Shell integration is the clean path. |
| **Antigravity CLI** | `/home/nithin/.local/bin/agy` | Daemon can delegate auth to the CLI (`agy usage --json`) instead of storing OAuth tokens. |
| **Rust Toolchain** | `rustc` / `cargo` **not installed yet** | Phase 0 will install Rust via `rustup`. |
| **Future Portability** | Windows / macOS / Waybar / TUI | Because the daemon exposes a local HTTP+JSON API, non-GNOME UIs can be built later as thin clients with zero duplicated logic. |

---

## 3. Core Features

1. **Top Bar Indicator (Phase 3)**
   - Compact glanceable pill (e.g., `✦ 72% · 2h`) aligned with existing system monitors.
   - Graceful offline indicator if the daemon is stopped.
2. **Translucent Dropdown Popover (Phase 3)**
   - Translucent glass background out of the box via GNOME Shell CSS (`rgba(...)`).
   - Optional toggle for native GPU background blur (`Shell.BlurEffect` with `Shell.BlurMode.BACKGROUND`)—works with or without *Blur my Shell*, falling back cleanly to alpha translucency.
3. **Quota Remaining & Reset Timers (Phase 1–3)**
   - 5-hour rolling window and weekly limit progress bars + countdown timers.
   - Graceful handling of plan differences (e.g., Personal Pro/Ultra with 5h + weekly resets vs. Workspace shared-quota tiers without consumer reset buckets vs. BYOK API-key accounts).
4. **Running Tasks List (Phase 4)**
   - Shows currently active agent tasks with **model name** and **token usage**.
   - Powered by Antigravity hooks / local state (never brittle UI scraping).
5. **Burn-Rate & Exhaustion Prediction (Phase 4)**
   - Historical snapshots persisted in SQLite.
   - Predicts whether current usage pace will hit the cap before the window resets.
6. **Automatic Theme Adaptation (Phase 3)**
   - Inherits GNOME Shell CSS classes (`panel-button`, `popup-menu-content`, system fonts/radii), so switching shell themes in **GNOME Tweaks** (e.g., Gruvbox → Nord) updates the UI automatically.
7. **Modular Preferences (Phase 5)**
   - GSettings toggles for `show_panel_indicator`, `show_desktop_widget`, blur mode, and poll interval.
8. **Multi-Agent Extensibility (Phase 5)**
   - Second AI agent adapter plugged into the same `AgentProvider` trait to validate the architecture.

---

## 4. Tech Stack & Rationale

| Layer | Choice | Why This Choice |
| :--- | :--- | :--- |
| **Background Daemon** | **Rust** (`agy-usage-d`) | Memory safety without a garbage collector, tiny idle RAM (~2–5 MB), explicit error handling (`Result<T, E>` / `Option<T>`), strong domain modeling with `enum`s, and a strong stepping stone toward future cross-platform tools (e.g., Tauri). |
| **Serialization** | `serde` + `serde_json` | Standard, type-safe JSON parsing and versioned API serialization. |
| **Persistence** | **SQLite** (`rusqlite`) | Embedded, zero-ops local database for time-series usage snapshots and burn-rate calculations. |
| **Concurrency / Runtime** | `tokio` (added in Phase 2 when needed) | Async timers, per-provider timeouts, concurrent polling, signal handling (`SIGINT`/`SIGTERM`), and local HTTP serving. |
| **Local IPC** | `127.0.0.1` HTTP + JSON (`/v1/health`, `/v1/status`) | Language-agnostic, trivially inspectable with `curl`, and natively consumable by GNOME Shell 42 GJS (`Soup`). Unix domain sockets remain a possible future optimization. |
| **GNOME UI** | **GNOME Shell 42 Extension (GJS)** | Legacy `imports.*` GJS API matching GNOME 42.9; zero app-drawer clutter, native top bar integration, automatic GNOME Tweaks theming, works on both Wayland and Xorg. |

---

## 5. Architecture & Systems Design Methodologies

### High-Level Architecture (Planned)

```mermaid
flowchart LR
    subgraph Providers["Agent Adapters (Rust traits)"]
        AGY["AntigravityProvider\n(agy usage --json + hooks)"]
        OTHER["Future Provider\n(Claude / Codex / API)"]
    end

    subgraph Daemon["agy-usage-d (Rust)"]
        SCHED["Scheduler\n(adaptive poll + backoff)"]
        CACHE["In-Memory Cache\n(stale-while-revalidate)"]
        STORE["SQLite Store\n(snapshots + burn rate)"]
        IPC["Local HTTP IPC\n127.0.0.1 /v1/status"]
    end

    subgraph UI["GNOME Shell 42 Extension (GJS)"]
        BAR["Top Bar Indicator\n(Phase 3)"]
        MENU["Translucent Dropdown\n(Phase 3)"]
        WIDGET["Pinned Desktop Widget\n(Phase 5, toggleable)"]
    end

    AGY --> SCHED
    OTHER -.-> SCHED
    SCHED --> CACHE
    SCHED --> STORE
    STORE --> IPC
    CACHE --> IPC
    IPC --> BAR
    IPC --> MENU
    IPC -.-> WIDGET
```

### Key Engineering Principles

1. **Collector–Presenter Separation:** The UI never spawns `agy`, parses CLI output, or computes burn rates. It only renders the normalized `/v1/status` payload.
2. **Adapter / Provider Pattern:** Every AI agent implements a shared `AgentProvider` trait with explicit `ProviderCapabilities` (e.g., `has_5h_window`, `has_weekly_window`, `has_live_tokens`). Missing capabilities degrade cleanly in the UI.
3. **Resilience & Fault Isolation:**
   - **Adaptive polling:** Poll faster when tasks are running, slower when idle.
   - **Per-provider timeouts:** A hung subprocess never stalls other providers or the HTTP server.
   - **Exponential backoff:** Repeated failures back off cleanly instead of hammering the CLI.
   - **Stale-while-revalidate cache:** `/v1/status` returns cached data immediately with a `stale: true` flag if a refresh fails.
4. **Time Discipline:** Store and compute all timestamps in **UTC**; format into local time only at the UI edge.
5. **Testability by Design:**
   - Inject a `Clock` trait (`SystemClock` in production, `FakeClock` in tests) so countdown/rollover tests are instant and deterministic.
   - Use sanitized **golden JSON fixtures** to catch upstream CLI schema changes immediately.
   - Use mock providers to test concurrency, timeouts, and fault isolation without network calls or live CLI runs.
6. **Teaching & Collaboration Workflow (`/codebase-teacher`):**
   - Never generate large black-box changes silently.
   - Write clear comments explaining **why** a design choice was made (not just *what* the syntax does).
   - After each phase passes its exit test, run a `/codebase-teacher` walkthrough (execution trace + design trade-offs + short knowledge-check questions).
   - Maintain persistent learning notes under `docs/learning/` as modules are built.

---

## 6. Planned Directory Structure

> *Planned — not yet created. Created incrementally phase by phase.*

```text
agy_usage_widget/
├── PROJECT_CONTEXT.md          # This file (created)
├── TODO.md                     # Phased roadmap & mandatory pass tests (created)
├── Cargo.toml                  # Rust crate manifest (Phase 0)
├── fixtures/                   # Sanitized JSON samples for golden tests (Phase 0–1)
│   └── agy_usage_sample.json
├── src/
│   ├── main.rs                 # Daemon entry point (Phase 2)
│   ├── domain/                 # Normalized models, errors, Clock trait (Phase 1)
│   ├── providers/              # AgentProvider trait & adapters (Phase 1, 5)
│   │   ├── mod.rs
│   │   └── antigravity.rs
│   ├── scheduler.rs            # Adaptive polling, timeouts, backoff (Phase 2)
│   ├── cache.rs                # Stale-while-revalidate state cache (Phase 2)
│   ├── store.rs                # SQLite snapshot persistence & burn rate (Phase 4)
│   └── ipc.rs                  # 127.0.0.1 HTTP /v1/health & /v1/status (Phase 2)
├── tests/
│   └── daemon_ipc.rs           # Integration tests (Phase 2+)
├── gnome-extension/            # GNOME Shell 42 legacy GJS extension (Phase 3, 5)
│   ├── metadata.json
│   ├── extension.js
│   ├── stylesheet.css
│   ├── prefs.js
│   └── schemas/
└── docs/
    └── learning/               # Persistent notes written via /codebase-teacher
```
````

## File: TODO.md
````markdown
# TODO & Phase Gate Roadmap — `agy_usage_widget`

> **Rule:** A phase is **not complete** until its **Phase Pass Test (Exit Criteria)** passes and we finish the `/codebase-teacher` walkthrough for that phase.

---

## Phase 0 — Environment, Toolchain & Data Discovery

**Goal:** Install Rust, scaffold the Cargo project, inspect real Antigravity CLI output, and confirm GNOME Shell 42 extension tooling before designing structs.

- [x] Install Rust toolchain via `rustup` (`rustc`, `cargo`, `rustfmt`, `clippy`).
- [x] Initialize Cargo project (`cargo init`) in `/home/nithin/agy_usage_widget` with clear module stubs and comments.
- [x] Run `/home/nithin/.local/bin/agy usage --json` (and inspect stderr/exit code behavior) to capture the real JSON schema.
- [x] Save a sanitized copy (no personal emails/tokens) to `fixtures/agy_usage_sample.json`.
- [x] Confirm GNOME Shell 42 GJS `Soup` version (Soup 2.4 vs 3.0) and user extensions directory (`~/.local/share/gnome-shell/extensions/`). — *Confirmed: Soup 2.4.*
- [ ] Create `docs/learning/` when we write our first teaching note.

### Phase 0 Pass Test (Exit Criteria) — PASSED
- [x] `rustc --version` (`1.100.1`) and `cargo --version` (`1.100.1`) succeed with exit code `0`.
- [x] `cargo test` runs and passes (`0 passed; 0 failed`).
- [x] `fixtures/agy_usage_sample.json` exists and passes `jq -e '.status == "SUCCESS"'` (`true`).

---

## Phase 1 — Domain Model, Clock Abstraction & Antigravity Adapter

**Goal:** Design the clean internal types and parse Antigravity usage safely into normalized Rust structs—with zero networking or UI code yet.

- [ ] Define normalized domain types in `src/domain/`:
  - `QuotaSnapshot`
  - `QuotaWindow` (5h / weekly, UTC reset timestamp, remaining %, optional)
  - `ActiveTask` (title/id, model, tokens used, status)
  - `ProviderCapabilities`
  - Typed error enum (e.g., `ProviderError`: CLI failed, timeout, invalid JSON, unsupported plan)
- [ ] Define `Clock` trait (`SystemClock` + test `FakeClock`) for deterministic time math.
- [ ] Define `AgentProvider` trait (`name`, `capabilities`, `fetch_quota`).
- [ ] Implement `AntigravityProvider` parsing `agy usage --json` (handling missing optional fields gracefully).
- [ ] Add countdown helper (`seconds_until_reset(window, clock)`).

### Phase 1 Pass Test (Exit Criteria)
`cargo test` passes unit & golden-fixture tests covering all four scenarios:
1. **Personal plan fixture** (5h + weekly windows) parses accurately into `QuotaSnapshot`.
2. **Workspace / missing-window fixture** (no 5h/weekly buckets) parses without panicking and degrades cleanly via `Option` / `ProviderCapabilities`.
3. **Failure paths** (CLI non-zero exit code and malformed JSON) return typed `Err(ProviderError::...)` values instead of crashing.
4. **Deterministic time math** via `FakeClock` verifies reset countdowns (normal countdown, exact boundary, and past-due reset).

---

## Phase 2 — Background Daemon, Scheduler, Fault Isolation & Local IPC

**Goal:** Turn the adapter into a resilient local daemon (`agy-usage-d`) that serves a versioned JSON API on loopback.

- [ ] Add `tokio` runtime and build `agy-usage-d` entry point (`src/main.rs`).
- [ ] Implement adaptive polling scheduler (`src/scheduler.rs`): faster interval when tasks are active, slower when idle.
- [ ] Add per-provider timeout and exponential backoff on consecutive failures.
- [ ] Implement in-memory cache (`src/cache.rs`) with stale-while-revalidate semantics (`stale: bool`, `last_updated_utc`).
- [ ] Implement local HTTP server (`src/ipc.rs`) bound strictly to `127.0.0.1`:
  - `GET /v1/health`
  - `GET /v1/status`
- [ ] Implement graceful shutdown on `SIGINT` and `SIGTERM` (stop polling loop, drain/close server, exit cleanly).

### Phase 2 Pass Test (Exit Criteria)
`cargo test --test daemon_ipc` passes all four checks:
1. `GET /v1/health` returns HTTP `200 OK`.
2. `GET /v1/status` returns valid versioned JSON (`"schema_version": 1`) populated from a mock provider.
3. A **hanging or failing mock provider** triggers timeout/backoff while `GET /v1/status` still responds immediately with previously cached data marked `stale: true`.
4. Sending `SIGTERM` / `SIGINT` shuts the daemon down cleanly with exit code `0`.

---

## Phase 3 — GNOME Shell 42 Extension (Top Bar Indicator & Translucent Dropdown)

**Goal:** Build the first visible UI vertical slice using **legacy GJS (`imports.*`)** for GNOME Shell 42.9—no app-drawer window.

- [ ] Create `gnome-extension/` with `metadata.json` (`"shell-version": ["42"]`), `extension.js`, `stylesheet.css`, `prefs.js`, and GSettings schema.
- [ ] Build the compact top bar indicator (`✦ 72% · 2h`) using native panel button styling.
- [ ] Build the translucent dropdown popover showing 5h & weekly progress bars, reset countdowns, and a placeholder/live tasks section.
- [ ] Add optional native blur toggle using `Shell.BlurEffect` (`Shell.BlurMode.BACKGROUND`) with fallback to plain alpha translucency.
- [ ] Fetch `GET /v1/status` asynchronously (never block the GNOME Shell main thread) and render a clean offline state when `agy-usage-d` is unreachable.
- [ ] Ensure `disable()` cleanly disconnects all signals, destroys actors, and removes timers.

### Phase 3 Pass Test (Exit Criteria)
1. Extension enables, disables, and re-enables cleanly on **GNOME Shell 42.9** with zero errors in `journalctl` and no leaked timers/actors.
2. Stopping `agy-usage-d` transitions the UI to a clean offline state; restarting the daemon recovers automatically **without reloading GNOME Shell**.
3. Switching the shell theme in **GNOME Tweaks** (e.g., Gruvbox → another theme) visibly updates the dropdown colors/styling with zero hardcoded color edits.

---

## Phase 4 — SQLite History, Burn-Rate Prediction & Live Task Tracking

**Goal:** Persist usage snapshots, predict quota exhaustion before reset, and wire up real running-task visibility.

- [ ] Add `rusqlite` and implement snapshot persistence (`src/store.rs`) with a versioned schema/migration table.
- [ ] Implement burn-rate math (`usage % / hour` or `tokens / min`) and projected time-to-exhaustion vs. time-to-reset.
- [ ] Add retention pruning (avoid unbounded SQLite growth).
- [ ] Integrate Antigravity live task tracking (hooks / local state—no UI scraping) and expose `active_tasks` in `/v1/status`.
- [ ] Display burn-rate hint and active tasks (model + tokens) inside the GNOME dropdown.

### Phase 4 Pass Test (Exit Criteria)
- `cargo test` passes:
  - In-memory SQLite schema creation, insert, query, and retention pruning round-trip tests.
  - Burn-rate prediction unit tests covering: (a) normal pace, (b) projected cap-out before reset, and (c) rollover across a window reset boundary.
- End-to-end check confirms an active task update appears in both `GET /v1/status` and the GNOME dropdown.

---

## Phase 5 — Toggleable Desktop Widget & Second AI Agent Adapter

**Goal:** Prove the architecture scales cleanly on **both** the UI side (second view) and the backend side (second provider).

- [ ] Add GSettings toggles: `show_panel_indicator` and `show_desktop_widget`.
- [ ] Build the pinned desktop corner widget inside the GNOME extension, fed by the same `/v1/status` stream.
- [ ] Add a second `AgentProvider` implementation (e.g., Claude Code / Codex / API-key provider) sharing the exact same trait & scheduler.
- [ ] Run both providers concurrently with independent timeouts/backoff.

### Phase 5 Pass Test (Exit Criteria)
1. Toggling `show_panel_indicator` and `show_desktop_widget` in preferences immediately shows/hides each UI surface with zero errors in `journalctl`.
2. `cargo test` verifies two providers run concurrently in the scheduler with independent fault isolation (provider B failing does **not** degrade provider A's data in `/v1/status`).
````
