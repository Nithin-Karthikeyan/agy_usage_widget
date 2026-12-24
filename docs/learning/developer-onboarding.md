# Developer Onboarding & Knowledge Check

## 1. Running Tests & Checks

```bash
# Run all Rust unit + integration tests
cargo test

# Lint Rust code
cargo clippy --all-targets

# Build optimized daemon binary
cargo build --release

# Validate GNOME extension schema & JS syntax
glib-compile-schemas --strict gnome-extension/schemas/
gjs -c "const f = imports.gi.Gio.File.new_for_path('gnome-extension/extension.js'); const [ok, b] = f.load_contents(null); new Function(imports.byteArray.toString(b)); print('OK');"
```

## 2. Installing & Running on This Laptop

```bash
./scripts/install.sh

# Start the background daemon
systemctl --user daemon-reload
systemctl --user enable --now agy-usage-d

# Check daemon health & live quota output
curl -sS http://127.0.0.1:47821/v1/health | jq .
curl -sS http://127.0.0.1:47821/v1/status | jq .

# Enable the GNOME Shell 42 extension
# (On Wayland, log out & log back in once first if GNOME doesn't list it yet)
gnome-extensions enable agy-usage@nithin.local
gnome-extensions prefs agy-usage@nithin.local
```

## 3. Debugging

- **Daemon logs:** `journalctl --user -u agy-usage-d -f`
- **GNOME extension logs:** `journalctl -f /usr/bin/gnome-shell | grep -i agy`
- **Test a live task update:**
  ```bash
  curl -X POST http://127.0.0.1:47821/v1/tasks \
    -H 'Content-Type: application/json' \
    -d '{"id":"demo","title":"Test task","model":"Gemini Neon","tokens_used":12500,"status":"running"}'
  curl -X DELETE http://127.0.0.1:47821/v1/tasks/demo
  ```

## 4. Adding a 3rd AI Agent Provider

1. Create `src/providers/my_agent.rs`.
2. Implement `AgentProvider` (`name`, `capabilities`, `fetch_quota`).
3. Add `pub mod my_agent;` in `src/providers/mod.rs`.
4. Register it in `src/main.rs` by pushing another `spawn_provider_loop_with_store(...)` call.
5. No changes needed in `cache.rs`, `ipc.rs`, `store.rs`, `analytics.rs`, or `gnome-extension/`!

---

## 5. Interactive Knowledge Check (don't peek at answers — ask me to grade yours!)

1. **Architecture:** If `agy usage --json` hangs for 30 seconds, why does `GET /v1/status` still respond in milliseconds? Name the two Rust/Tokio mechanisms in `src/scheduler.rs` responsible for this.
2. **Rust Ownership & Async:** Why does `SharedState::status_response` accept `now: DateTime<Utc>` instead of `&dyn Clock`?
3. **Edge Cases:** In `src/analytics.rs`, what would happen if we computed burn rate as `(first.remaining_fraction - last.remaining_fraction) / total_hours` across a 5-hour quota reset?
4. **Testing:** How does `tests/daemon_ipc.rs` avoid flaky tests caused by real wall-clock time or network outages?
5. **Lifecycle / Debugging:** If disabling and re-enabling the GNOME extension caused duplicate HTTP requests every second, which method in `gnome-extension/extension.js` would have a bug, and what resource did it forget to clean up?
