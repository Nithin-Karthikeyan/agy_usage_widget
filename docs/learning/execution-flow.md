# Execution & Data Flow — `agy_usage_widget`

This trace follows **one real quota poll** from `agy usage --json` all the way to the GNOME top-bar pill (`✦ 99% · 1h`), plus a live task hook update.

```mermaid
sequenceDiagram
    participant CLI as agy usage --json
    participant SCH as scheduler.rs
    participant AGY as AntigravityProvider
    participant DB as store.rs (SQLite)
    participant AN as analytics.rs
    participant CACHE as cache.rs (SharedState)
    participant IPC as ipc.rs (Axum)
    participant EXT as extension.js (Soup 2.4)

    SCH->>AGY: spawn_blocking(fetch_quota) [with timeout]
    AGY->>CLI: Command::new(binary_path).args(["usage", "--json"])
    CLI-->>AGY: JSON stdout
    AGY->>AGY: parse_usage_json() -> QuotaSnapshot
    AGY-->>SCH: Ok(snapshot)
    SCH->>DB: record_snapshot(&snapshot)
    SCH->>DB: recent_bucket_points(6h window)
    DB-->>SCH: Vec<BucketPoint>
    SCH->>AN: compute_burn_rate(points, reset_time, now)
    AN-->>SCH: Vec<BucketBurnRate>
    SCH->>CACHE: record_success(snapshot, burn_rates)
    EXT->>IPC: GET /v1/status (async queue_message)
    IPC->>CACHE: status_response(now)
    CACHE-->>IPC: StatusResponse (schema_version: 1)
    IPC-->>EXT: 200 OK JSON
    EXT->>EXT: update top-bar pill & dropdown
```

## Step-by-Step Walkthrough

### 1. Startup (`src/main.rs`)
1. Reads `AGY_USAGE_BIND` (defaults to `127.0.0.1:47821`) and binds a `TcpListener`.
2. Opens SQLite via `Store::open(&db_path)` (XDG path `~/.local/share/agy-usage/history.db`, or `AGY_USAGE_DB`). If opening fails, it logs a warning and continues **in-memory only**.
3. Creates `SharedState::new(clock.now_utc())` and a `tokio::sync::watch` channel `(shutdown_tx, shutdown_rx)` initialized to `false`.
4. Spawns `AntigravityProvider` via `spawn_provider_loop_with_store(...)`. If `~/.config/agy-usage/extra_provider.json` (or `AGY_EXTRA_PROVIDER_FILE`) exists, spawns `JsonFileProvider` in its own independent task.
5. Starts `ipc::serve(...)` and awaits `wait_for_shutdown_signal()` (`SIGINT` or `SIGTERM`).

### 2. Fetching & Isolating Errors (`src/scheduler.rs` + `src/providers/antigravity.rs`)
- `fetch_quota` spawns a blocking OS subprocess (`Command::new`), so the scheduler wraps it in `tokio::task::spawn_blocking(...)`. That keeps Tokio's async worker threads free to answer `GET /v1/status` instantaneously.
- `tokio::time::timeout(config.provider_timeout, blocking_handle)` enforces a hard wall-clock limit (default `10s`).
- On `Ok(snapshot)`: `consecutive_failures` resets to `0`, the snapshot is persisted to SQLite, burn rates are computed, and `SharedState::record_success` marks `stale = false`.
- On `Err(...)` or timeout: `consecutive_failures` increments, `SharedState::record_failure` marks `stale = true`, **keeping the last good `snapshot` in memory** (stale-while-revalidate).
- `compute_next_delay(...)` picks `10s` (running tasks), `30s` (idle), or exponential backoff (`2s -> 4s -> 8s ...` capped at `120s`).

### 3. Persisting & Analyzing (`src/store.rs` + `src/analytics.rs`)
- `Store::record_snapshot` writes one row per bucket inside a SQLite transaction using parameterized `?1..` placeholders.
- `Store::recent_bucket_points` queries the last 6 hours using `idx_quota_provider_bucket_time`.
- `compute_burn_rate` walks consecutive pairs (`points.windows(2)`), **resetting accumulators on any upward jump** (which indicates a quota window rollover), and computes `pct_per_hour`, `seconds_to_exhaustion`, and `will_exhaust_before_reset`.
- `Store::prune_older_than` deletes rows older than 30 days so the DB stays compact.

### 4. Serving `GET /v1/status` (`src/ipc.rs` + `src/cache.rs`)
- `status_handler` grabs `now = app.clock.now_utc()` *before* `.await` (so no `&dyn Clock` reference crosses an async suspension point).
- `SharedState::status_response(now)` takes a shared read lock (`RwLock::read`), builds `StatusResponse { schema_version: 1, primary, providers, active_tasks }`, and sorts running tasks first.
- `primary` always selects `antigravity` → `gemini-5h` (`QuotaSnapshot::primary_bucket`), matching your preference.

### 5. Live Task Discovery & Hook Ingestion (`src/tasks_watcher.rs` + `src/ipc.rs`)
- Every `5s`, `tasks_watcher::discover_brain_tasks` scans `~/.gemini/antigravity/brain/<id>/.system_generated/logs/transcript.jsonl` read-only (no CSRF token needed), extracts title/model/tokens/recency, and updates `SharedState::set_discovered_tasks`.
- External hooks can also call `POST /v1/tasks` with `{ id, title, model, tokens_used, status }`. Those live in `manual_tasks` so auto-discovery never overwrites them.
- `SharedState::status_response` merges both `manual_tasks` and `discovered_tasks` (running tasks first).
- `DELETE /v1/tasks/{id}` removes a manually registered task (`204 No Content` if found, `404 Not Found` otherwise).

### 6. Rendering in GNOME Shell 42 (`gnome-extension/extension.js`)
- Every `poll-interval-seconds` (default `5s`), `Extension._fetchStatus()` queues an **async** `Soup 2.4` GET request to `/v1/status`.
- If the daemon is stopped, HTTP fails and the UI shows `✦ offline` without throwing errors. When the daemon starts again, the next tick recovers automatically.
- `Extension._syncSurfaces()` reacts immediately to GSettings changes (`show-panel-indicator`, `show-desktop-widget`, `enable-blur`).
- `Extension.disable()` destroys timers, aborts `Soup.Session`, disconnects GSettings signals, and destroys all actors.
