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
- [x] Create `docs/learning/` when we write our first teaching note.

### Phase 0 Pass Test (Exit Criteria) — PASSED
- [x] `rustc --version` (`1.100.1`) and `cargo --version` (`1.100.1`) succeed with exit code `0`.
- [x] `cargo test` runs and passes (`0 passed; 0 failed`).
- [x] `fixtures/agy_usage_sample.json` exists and passes `jq -e '.status == "SUCCESS"'` (`true`).

---

## Phase 1 — Domain Model, Clock Abstraction & Antigravity Adapter

**Goal:** Design the clean internal types and parse Antigravity usage safely into normalized Rust structs—with zero networking or UI code yet.

- [x] Define normalized domain types in `src/domain/`:
  - `QuotaSnapshot`
  - `QuotaWindow` / `QuotaBucket` (5h / weekly, UTC reset timestamp, remaining %, optional)
  - `ActiveTask` & `TaskStatus` (title/id, model, tokens used, status)
  - `ProviderCapabilities`
  - Typed error enum (`ProviderError`: CLI not found, failed, timeout, I/O, invalid JSON, unexpected status)
- [x] Define `Clock` trait (`SystemClock` + test `FakeClock`) for deterministic time math.
- [x] Define `AgentProvider: Send + Sync` trait (`name`, `capabilities`, `fetch_quota`).
- [x] Implement `AntigravityProvider` parsing `agy usage --json` (handling missing optional fields gracefully).
- [x] Add countdown helper (`seconds_until_reset(bucket, clock)`).

### Phase 1 Pass Test (Exit Criteria) — PASSED
`cargo test` passes unit & golden-fixture tests covering all four scenarios (`5 passed; 0 failed`):
1. [x] **Personal plan fixture** (5h + weekly windows) parses accurately into `QuotaSnapshot`.
2. [x] **Workspace / missing-window fixture** (no 5h/weekly buckets) parses without panicking and degrades cleanly via `Option` / `ProviderCapabilities`.
3. [x] **Failure paths** (missing CLI binary and malformed JSON / bad status) return typed `Err(ProviderError::...)` values instead of crashing.
4. [x] **Deterministic time math** via `FakeClock` verifies reset countdowns (normal countdown, exact boundary, and past-due reset).

---

## Phase 2 — Background Daemon, Scheduler, Fault Isolation & Local IPC

**Goal:** Turn the adapter into a resilient local daemon (`agy-usage-d`) that serves a versioned JSON API on loopback.

- [x] Add `tokio` runtime and build `agy-usage-d` entry point (`src/main.rs`).
- [x] Implement adaptive polling scheduler (`src/scheduler.rs`): faster interval when tasks are active, slower when idle.
- [x] Add per-provider timeout and exponential backoff on consecutive failures.
- [x] Implement in-memory cache (`src/cache.rs`) with stale-while-revalidate semantics (`stale: bool`, `last_updated_utc`).
- [x] Implement local HTTP server (`src/ipc.rs`) bound strictly to `127.0.0.1`:
  - `GET /v1/health`
  - `GET /v1/status`
- [x] Implement graceful shutdown on `SIGINT` and `SIGTERM` (stop polling loop, drain/close server, exit cleanly).

### Phase 2 Pass Test (Exit Criteria) — PASSED
`cargo test --test daemon_ipc` passes all four checks (`3 passed; 0 failed`, plus `6/6` unit tests and clean `cargo clippy --all-targets`):
1. [x] `GET /v1/health` returns HTTP `200 OK`.
2. [x] `GET /v1/status` returns valid versioned JSON (`"schema_version": 1`) populated from a mock provider.
3. [x] A **hanging or failing mock provider** triggers timeout/backoff while `GET /v1/status` still responds immediately with previously cached data marked `stale: true`.
4. [x] Sending `SIGTERM` / `SIGINT` shuts the daemon down cleanly with exit code `0`.

---

## Phase 3 — GNOME Shell 42 Extension (Top Bar Indicator & Translucent Dropdown)

**Goal:** Build the first visible UI vertical slice using **legacy GJS (`imports.*`)** for GNOME Shell 42.9—no app-drawer window.

- [x] Create `gnome-extension/` with `metadata.json` (`"shell-version": ["42"]`), `extension.js`, `stylesheet.css`, `prefs.js`, and GSettings schema.
- [x] Build the compact top bar indicator (`✦ 72% · 2h`) using native panel button styling.
- [x] Build the translucent dropdown popover showing 5h & weekly progress bars, reset countdowns, and a live tasks section.
- [x] Add optional native blur toggle using `Shell.BlurEffect` (`Shell.BlurMode.BACKGROUND`) with fallback to plain alpha translucency.
- [x] Fetch `GET /v1/status` asynchronously via `Soup 2.4` (never block the GNOME Shell main thread) and render a clean offline state when `agy-usage-d` is unreachable.
- [x] Ensure `disable()` cleanly disconnects all signals, destroys actors, aborts Soup session, and removes timers.

### Phase 3 Pass Test (Exit Criteria)
Static verification passed (`glib-compile-schemas --strict`, `jq` metadata validation, `gjs` syntax checks for `extension.js` and `prefs.js`). Live desktop checks to run after login/reload:
1. [ ] Enable, disable, and re-enable cleanly on **GNOME Shell 42.9** with zero errors in `journalctl` and no leaked timers/actors.
2. [ ] Stop `agy-usage-d` to confirm offline state; restart to confirm automatic recovery **without reloading GNOME Shell**.
3. [ ] Switch shell themes in **GNOME Tweaks** to confirm dropdown inherits theme colors automatically.

---

## Phase 4 — SQLite History, Burn-Rate Prediction & Live Task Tracking

**Goal:** Persist usage snapshots, predict quota exhaustion before reset, and wire up real running-task visibility.

- [x] Add `rusqlite` (`bundled`) and implement snapshot persistence (`src/store.rs`) with a versioned `schema_migrations` table.
- [x] Implement burn-rate math (`src/analytics.rs`: `pct_per_hour`) and projected time-to-exhaustion vs. time-to-reset.
- [x] Add retention pruning (`prune_older_than`, 30-day default in scheduler) to avoid unbounded SQLite growth.
- [x] Wire live task ingestion (`POST /v1/tasks` & `DELETE /v1/tasks/{id}`) + sample `docs/hooks-example.json` + automatic read-only `transcript.jsonl` task discovery (`src/tasks_watcher.rs`) and expose merged `active_tasks` in `/v1/status`.
- [x] Fix GNOME 42 UI issues: dynamic edge-to-edge progress bar fill (`notify::allocation`), explicit light foreground text + panel theme-luminance sync on `DesktopWidget`, direct `menu.box` layout (no `:insensitive` dimming on dropdown), and `1.2M tok` formatting.
- [x] Display burn-rate hint and active tasks (model + tokens) inside the GNOME dropdown.

### Phase 4 Pass Test (Exit Criteria) — PASSED
- [x] `cargo test` passes (`10/10` unit tests, `3/3` integration tests, zero clippy warnings):
  - In-memory SQLite schema creation, insert, query, and retention pruning round-trip tests.
  - Burn-rate prediction unit tests covering: (a) normal pace, (b) projected cap-out before reset, and (c) rollover across a window reset boundary.
- [x] Integration test confirms `POST /v1/tasks` -> `GET /v1/status` -> `DELETE /v1/tasks/{id}` round-trip works end-to-end.

---

## Phase 5 — Toggleable Desktop Widget & Second AI Agent Adapter

**Goal:** Prove the architecture scales cleanly on **both** the UI side (second view) and the backend side (second provider).

- [x] Add GSettings toggles: `show-panel-indicator` and `show-desktop-widget`.
- [x] Build the pinned desktop corner widget inside `gnome-extension/extension.js`, fed by the same `/v1/status` stream.
- [x] Add a second `AgentProvider` implementation (`src/providers/json_file.rs` + `fixtures/extra_provider_sample.json`) sharing the exact same trait & scheduler.
- [x] Run both providers concurrently with independent timeouts/backoff.
- [x] Build release binary (`cargo build --release`), add `packaging/agy-usage-d.service` & `scripts/install.sh`, symlink extension to `~/.local/share/gnome-shell/extensions/agy-usage@nithin.local`, and copy systemd user unit to `~/.config/systemd/user/agy-usage-d.service`.

### Phase 5 Pass Test (Exit Criteria)
- [x] `cargo test` verifies two providers run concurrently in the scheduler with independent fault isolation (`two_providers_run_concurrently_with_independent_fault_isolation` — `12/12` unit, `4/4` integration, clean `cargo clippy --all-targets`).
- [x] Live release smoke test verified `/v1/health`, `POST`/`DELETE /v1/tasks`, `/v1/status`, and clean `SIGTERM` exit code `0`.
- [ ] Interactive desktop check (after login/reload if on Wayland): toggle `show-panel-indicator` and `show-desktop-widget` in `gnome-extensions prefs agy-usage@nithin.local` and verify zero errors in `journalctl`.

---

## Phase 6 — `/codebase-teacher` Learning Documentation

- [x] `docs/learning/architecture.md` — overview, Mermaid diagram, tech stack rationale, directory map, reading order.
- [x] `docs/learning/execution-flow.md` — end-to-end trace with Mermaid sequence diagram.
- [x] `docs/learning/design-decisions.md` — trade-offs and known limitations.
- [x] `docs/learning/developer-onboarding.md` — commands, debugging, adding a 3rd provider, and 5 interactive knowledge-check questions.
