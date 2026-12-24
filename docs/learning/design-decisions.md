# Design Decisions, Trade-offs & Known Limitations

## Key Design Decisions

| Decision | Why We Chose It | Trade-off |
| :--- | :--- | :--- |
| **Separate Rust daemon + thin GNOME UI** | Keeps business logic portable (Windows/Waybar/TUI later), prevents GNOME Shell freezes, and isolates crashes. | Two components to install/manage (handled by `scripts/install.sh`). |
| **Loopback HTTP (`127.0.0.1:47821`) over Unix sockets** | GNOME 42 `Soup 2.4` speaks HTTP natively; trivial to debug with `curl` and `jq`. | Slightly more overhead than a Unix domain socket (negligible for a 5s poll). |
| **Legacy GJS `imports.*` + `Soup 2.4`** | Matches verified host environment (`GNOME Shell 42.9` with `Soup 2.4`). | Must be ported to ESM + `Soup 3.0` if upgraded to GNOME 45+ later. |
| **Theme-neutral CSS + optional `Shell.BlurEffect`** | Inherits GNOME Tweaks shell themes automatically; works with or without *Blur my Shell*. | Background blur is slightly heavier on low-power GPUs (hence toggleable). |
| **Bundled SQLite (`rusqlite` `bundled`)** | Single static DB engine with zero OS package dependencies and versioned `schema_migrations`. | Longer initial release compile time (only on first build). |
| **Injectable `Clock` trait & pure parsers** | Tests freeze time (`FakeClock`) and read golden JSON fixtures (`include_str!`) — zero flakiness. | Extra trait parameter plumbing in domain helpers. |
| **Stale-while-revalidate cache** | UI never blanks out during transient CLI errors or timeouts; marks `stale: true` instead. | Users could briefly see slightly old percentages during an outage (clearly labeled `stale`). |
| **Independent Tokio task per provider** | One hanging/broken adapter cannot stall other adapters or the HTTP API (proven by `tests/daemon_ipc.rs`). | Slightly more concurrency primitives (`Arc`, `RwLock`, `watch`). |

## Known Limitations & Future Improvements

1. **No authentication on `127.0.0.1`:** Relies on loopback-only binding. Any local user process on the same machine can read `/v1/status` or `POST /v1/tasks`.
2. **GNOME Shell 42 Wayland discovery:** Newly symlinked extensions usually require one logout/login before `gnome-extensions enable agy-usage@nithin.local` finds them.
3. **Antigravity task tokens depend on hooks:** Without hooking `POST /v1/tasks`, `active_tasks` stays empty (`agy usage --json` reports quota, not active conversations).
4. **Desktop widget position is fixed lower-left:** Adjustable margins/drag-to-position could be added via GSettings later.
5. **Single `extra` JSON file provider:** Multiple extra providers could be configured via a TOML/JSON config file if needed.
6. **Live GNOME UI verification:** Automated tests verify Rust unit/integration suites, GSettings schema compilation, and GJS syntax; visual verification (theme switching in GNOME Tweaks, blur appearance, widget positioning above the dock) happens inside your live desktop session.
