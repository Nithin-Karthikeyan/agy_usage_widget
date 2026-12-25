# AI Usage Monitor (`agy_usage_widget`)

A lightweight, theme-adaptive desktop monitor for **Google Antigravity** (and extensible to other AI coding agents).

It runs as a tiny local **Rust daemon** (`agy-usage-d`) paired with a thin **GNOME Shell 42 extension**—so you can glance at remaining quotas, reset timers, and live running tasks right from your top bar or an optional pinned desktop corner widget, with zero app-drawer clutter.

> **Coming soon:** Direct one-click installation from the **GNOME Extensions Store** (`extensions.gnome.org`). Until then, install from source using the steps below.

---

## Features

- **Top bar indicator + translucent dropdown** — compact pill (e.g., `✦ 98% · 4h`) next to your existing system monitors, expanding into quota bars for all model groups (`Gemini Models`, `Claude and GPT models`).
- **Optional pinned desktop widget** — toggleable translucent card anchored cleanly in the lower-left desktop corner.
- **Automatic GNOME theme inheritance** — adapts to your GNOME Tweaks shell theme (Gruvbox, Nord, etc.) with an optional native `Shell.BlurEffect` toggle.
- **Live active tasks & context tokens** — automatically discovers active local Antigravity conversations (read-only `transcript.jsonl` watcher) showing model name and current context window token count, plus optional `POST /v1/tasks` hook ingestion.
- **SQLite history & burn-rate prediction** — embedded bundled SQLite database with 30-day retention pruning and window-rollover-safe burn-rate math.
- **Resilient multi-agent architecture** — independent Tokio task per provider with timeouts, exponential backoff, stale-while-revalidate caching, and a pluggable `AgentProvider` trait (`JsonFileProvider` included for adding a second agent).

---

## Prerequisites (Ubuntu / Linux)

- **GNOME Shell 42** with **Soup 2.4** (`libsoup2.4`) — Wayland or Xorg
- **Rust toolchain** (`rustc` + `cargo` via `rustup`)
- **Build & CLI tools:** `build-essential`, `curl`, `jq`, `libglib2.0-bin` (`glib-compile-schemas`)
- **Antigravity CLI** (`agy`) already signed in (the daemon delegates auth to `agy usage --json`)

```bash
sudo apt update && sudo apt install -y build-essential curl jq libglib2.0-bin
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
source "$HOME/.cargo/env"
```

---

## Setup & Installation

### 1. Clone the repository

```bash
git clone git@github.com:Nithin-Karthikeyan/agy_usage_widget.git
cd agy_usage_widget
```

### 2. Run the install script

This builds the release daemon (`target/release/agy-usage-d`), compiles the GSettings schema, symlinks `gnome-extension/` into `~/.local/share/gnome-shell/extensions/agy-usage@nithin.local`, and installs the `systemd --user` service unit:

```bash
./scripts/install.sh
```

### 3. Start the daemon

```bash
systemctl --user daemon-reload
systemctl --user enable --now agy-usage-d
```

Verify it is running:

```bash
curl -sS http://127.0.0.1:47821/v1/health | jq .
curl -sS http://127.0.0.1:47821/v1/status | jq .
```

### 4. Enable the GNOME Shell extension

```bash
gnome-extensions enable agy-usage@nithin.local
gnome-extensions prefs agy-usage@nithin.local
```

> **Note:** On **Wayland**, log out and back in once after installing so GNOME Shell discovers the newly symlinked extension. On **Xorg**, press `Alt+F2`, type `r`, and press `Enter`.

---

## Configuration

Use `gnome-extensions prefs agy-usage@nithin.local` to toggle:
- **Top Bar Indicator** (`show-panel-indicator`)
- **Pinned Desktop Widget** (`show-desktop-widget`)
- **Native Background Blur** (`enable-blur`, falls back cleanly to alpha translucency)
- **Daemon URL** (`http://127.0.0.1:47821`)
- **Refresh Interval (seconds)**

Optional daemon environment variables:
| Variable | Default | Purpose |
| :--- | :--- | :--- |
| `AGY_USAGE_BIND` | `127.0.0.1:47821` | Loopback address/port for HTTP IPC |
| `AGY_BIN` | `~/.local/bin/agy` or `agy` | Path to the `agy` binary |
| `AGY_USAGE_DB` | `~/.local/share/agy-usage/history.db` | SQLite history database path |
| `AGY_BRAIN_DIR` | `~/.gemini/antigravity/brain` | Directory watched for live tasks |
| `AGY_EXTRA_PROVIDER_FILE` | `~/.config/agy-usage/extra_provider.json` | Optional second JSON-file provider |

---

## Development & Learning Docs

```bash
cargo test
cargo clippy --all-targets
```

Architecture walkthroughs, execution traces, design trade-offs, and knowledge-check questions live under [docs/learning/](docs/learning/).

---

## License

Licensed under the [MIT License](LICENSE) — © 2026 **Nithin K**. You are free to use, modify, and distribute this software as long as the original copyright and license notice are kept intact.
