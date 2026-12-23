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
