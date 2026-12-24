# Architecture Overview — `agy_usage_widget`

> Written following the `codebase-teacher` guide. Every file, struct, and function referenced here exists in this repository.

## 1. The Problem This Solves

Tracking AI coding agent quotas (5-hour rolling window, weekly cap, reset timers, and running tasks) shouldn't require opening the main Antigravity app or repeatedly running `agy usage --json` in a terminal.

Instead of a clunky separate app-drawer window, this project splits into **two independent pieces**:
1. **`agy-usage-d`** — a tiny Rust background daemon that collects, caches, persists, and analyzes quota data and serves it over loopback HTTP (`127.0.0.1:47821`).
2. **`gnome-extension/`** — a thin legacy GJS GNOME Shell 42 extension that renders a top-bar pill, a translucent dropdown, and an optional pinned desktop corner widget.

## 2. Architecture Diagram

```mermaid
flowchart LR
    subgraph External["External Sources"]
        AGY["/home/nithin/.local/bin/agy\n(usage --json)"]
        EXTRA["~/.config/agy-usage/\nextra_provider.json"]
        HOOKS["Antigravity Hooks\n(curl POST /v1/tasks)"]
    end

    subgraph Daemon["agy-usage-d (Rust)"]
        P1["AntigravityProvider\nsrc/providers/antigravity.rs"]
        P2["JsonFileProvider\nsrc/providers/json_file.rs"]
        SCHED["Scheduler\nsrc/scheduler.rs\n(timeouts + backoff)"]
        STORE["Store (SQLite)\nsrc/store.rs"]
        CALC["Analytics\nsrc/analytics.rs\n(burn rate)"]
        CACHE["SharedState\nsrc/cache.rs\n(Arc<RwLock>)"]
        IPC["Axum HTTP IPC\nsrc/ipc.rs\n(127.0.0.1:47821)"]
    end

    subgraph UI["GNOME Shell 42 Extension (GJS / Soup 2.4)"]
        BAR["AgyIndicator\n(Top bar pill + dropdown)"]
        WIDGET["DesktopWidget\n(Optional corner card)"]
        PREFS["prefs.js\n(GTK 4 GSettings UI)"]
    end

    AGY --> P1
    EXTRA --> P2
    P1 --> SCHED
    P2 --> SCHED
    SCHED --> STORE
    STORE --> CALC
    CALC --> CACHE
    SCHED --> CACHE
    HOOKS -->|"POST / DELETE"| IPC
    IPC <--> CACHE
    IPC -->|"GET /v1/status"| BAR
    IPC -->|"GET /v1/status"| WIDGET
    PREFS -.->|"GSettings"| BAR
    PREFS -.->|"GSettings"| WIDGET
```

## 3. Tech Stack & Why Each Tool Exists

| Layer | Technology | Why |
| :--- | :--- | :--- |
| Daemon language | **Rust** (edition `2024`) | Tiny idle RAM, zero GC pauses, explicit `Result`/`Option` error handling, safe concurrency (`Send + Sync`). |
| JSON parsing | `serde` + `serde_json` | Compile-time generated JSON ↔ struct mapping with strict type safety. |
| Timestamps | `chrono` (`serde` feature) | Parses RFC 3339 UTC strings (`"2026-12-23T14:10:31Z"`) safely without manual date math. |
| Concurrency | `tokio` | Async runtime for concurrent polling loops, timeouts, HTTP serving, and `SIGINT`/`SIGTERM`. |
| Local HTTP API | `axum` | Minimal, type-safe HTTP routing bound strictly to `127.0.0.1`. |
| History DB | `rusqlite` (`bundled`) | Embedded SQLite compiled directly into the binary — zero external DB install needed. |
| Desktop UI | **GNOME Shell 42 GJS (`imports.*`) + `Soup 2.4`** | Matches GNOME Shell 42.9 on this machine; inherits GNOME Tweaks themes natively and works on both Wayland & Xorg. |

## 4. Directory Map

```text
agy_usage_widget/
├── Cargo.toml                  # Crate manifest & dependencies
├── fixtures/                   # Saved JSON fixtures for deterministic tests
│   ├── agy_usage_sample.json
│   └── extra_provider_sample.json
├── src/
│   ├── lib.rs                  # Library root (exposes modules to tests/)
│   ├── main.rs                 # Binary entry point: wires store, providers, IPC, signals
│   ├── domain/mod.rs           # Normalized structs, ProviderError, ActiveTask, Clock trait
│   ├── providers/
│   │   ├── mod.rs              # AgentProvider: Send + Sync trait (adapter contract)
│   │   ├── antigravity.rs      # Parses `agy usage --json`
│   │   └── json_file.rs        # Second adapter reading a local JSON file
│   ├── cache.rs                # SharedState (Arc<RwLock<_>>) + StatusResponse schema v1
│   ├── scheduler.rs            # Per-provider async loop, adaptive poll, timeout, backoff
│   ├── store.rs                # Bundled SQLite store, migrations, retention pruning
│   ├── analytics.rs            # Pure burn-rate & exhaustion prediction math
│   ├── tasks_watcher.rs        # Auto-discovers live Antigravity tasks from transcript.jsonl
│   └── ipc.rs                  # Axum HTTP server (/v1/health, /v1/status, /v1/tasks)
├── tests/
│   └── daemon_ipc.rs           # Integration tests (stale cache, timeout, SIGTERM, isolation)
├── gnome-extension/            # GNOME Shell 42 legacy GJS extension
│   ├── metadata.json
│   ├── extension.js            # AgyIndicator + DesktopWidget + Soup 2.4 polling
│   ├── prefs.js                # GTK 4 preferences window
│   ├── stylesheet.css          # Theme-neutral spacing, bars, translucent glass
│   └── schemas/                # GSettings XML + compiled gschemas.compiled
├── packaging/
│   └── agy-usage-d.service     # systemd --user unit
├── scripts/
│   └── install.sh              # Release build + schema compile + symlink + systemd copy
└── docs/
    ├── hooks-example.json      # Example curl hooks for POST/DELETE /v1/tasks
    └── learning/               # These codebase-teacher guides
```

## 5. Recommended Reading Order

If you want to read the codebase from simplest to most interesting:
1. `src/domain/mod.rs` — core data types, `Option`, `Result`, `Clock` trait.
2. `src/providers/mod.rs` and `src/providers/antigravity.rs` — adapter pattern + pure JSON parser + golden fixture tests.
3. `src/providers/json_file.rs` — see how tiny a second adapter is.
4. `src/analytics.rs` — pure burn-rate math and rollover edge case.
5. `src/store.rs` — SQLite tables, migrations, parameterized queries, indexing.
6. `src/cache.rs` — `Arc<RwLock<_>>`, stale-while-revalidate, `StatusResponse`.
7. `src/scheduler.rs` — Tokio tasks, `spawn_blocking`, `timeout`, exponential backoff, `tokio::select!`.
8. `src/ipc.rs` and `src/main.rs` — HTTP handlers and graceful shutdown wiring.
9. `gnome-extension/extension.js` — thin GJS client using `Soup 2.4` and `Shell.BlurEffect`.
