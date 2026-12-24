//! Entry point for `agy-usage-d` (the Antigravity usage background daemon).
//!
//! Wires together:
//! 1. SQLite snapshot store (`store::Store`)
//! 2. Shared state cache (`cache::SharedState`)
//! 3. Provider scheduler loop (`scheduler::spawn_provider_loop_with_store`)
//! 4. Localhost HTTP server (`ipc::serve`)
//! 5. Graceful shutdown on `SIGINT` (Ctrl+C) and `SIGTERM` (systemd stop)

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::net::TcpListener;
use tokio::sync::watch;

use agy_usage_d::cache::SharedState;
use agy_usage_d::domain::{Clock, SystemClock};
use agy_usage_d::ipc::{AppState, serve};
use agy_usage_d::providers::AgentProvider;
use agy_usage_d::providers::antigravity::AntigravityProvider;
use agy_usage_d::providers::json_file::JsonFileProvider;
use agy_usage_d::scheduler::{SchedulerConfig, spawn_provider_loop_with_store};
use agy_usage_d::store::{SharedStore, Store};
use agy_usage_d::tasks_watcher::{discover_brain_tasks, resolve_brain_dir};

/// Default loopback address. Overridable via `AGY_USAGE_BIND`.
const DEFAULT_BIND_ADDR: &str = "127.0.0.1:47821";

/// Resolves the `agy` binary path.
///
/// WHY check `~/.local/bin/agy` explicitly?
/// When `systemd --user` starts a daemon, `~/.local/bin` is often NOT in the
/// default `PATH`, even though it works fine inside your interactive shell.
fn resolve_agy_binary() -> String {
    if let Ok(explicit) = std::env::var("AGY_BIN") {
        return explicit;
    }

    if let Ok(home) = std::env::var("HOME") {
        let local_bin = PathBuf::from(home).join(".local/bin/agy");
        if local_bin.exists() {
            return local_bin.to_string_lossy().into_owned();
        }
    }

    "agy".to_string()
}

/// Resolves the SQLite database path following the Linux XDG Base Directory spec.
fn resolve_db_path() -> PathBuf {
    if let Ok(explicit) = std::env::var("AGY_USAGE_DB") {
        return PathBuf::from(explicit);
    }

    if let Ok(xdg_data) = std::env::var("XDG_DATA_HOME") {
        return PathBuf::from(xdg_data).join("agy-usage/history.db");
    }

    if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home).join(".local/share/agy-usage/history.db");
    }

    PathBuf::from("history.db")
}

/// Resolves the optional second JSON-file provider path.
fn resolve_extra_provider_path() -> Option<PathBuf> {
    if let Ok(explicit) = std::env::var("AGY_EXTRA_PROVIDER_FILE") {
        let p = PathBuf::from(explicit);
        return p.exists().then_some(p);
    }

    if let Ok(xdg_config) = std::env::var("XDG_CONFIG_HOME") {
        let p = PathBuf::from(xdg_config).join("agy-usage/extra_provider.json");
        if p.exists() {
            return Some(p);
        }
    }

    if let Ok(home) = std::env::var("HOME") {
        let p = PathBuf::from(home).join(".config/agy-usage/extra_provider.json");
        if p.exists() {
            return Some(p);
        }
    }

    None
}

/// Waits for `Ctrl+C` (`SIGINT`) or `SIGTERM` (on Unix/Linux).
async fn wait_for_shutdown_signal() {
    let ctrl_c = async {
        tokio::signal::ctrl_c()
            .await
            .expect("failed to install Ctrl+C handler");
    };

    #[cfg(unix)]
    let terminate = async {
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("failed to install SIGTERM handler")
            .recv()
            .await;
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {}
        _ = terminate => {}
    }
}

#[tokio::main]
async fn main() {
    let bind_raw = std::env::var("AGY_USAGE_BIND").unwrap_or_else(|_| DEFAULT_BIND_ADDR.into());
    let addr: SocketAddr = bind_raw
        .parse()
        .unwrap_or_else(|e| panic!("invalid AGY_USAGE_BIND '{bind_raw}': {e}"));

    if !addr.ip().is_loopback() {
        eprintln!(
            "WARNING: AGY_USAGE_BIND ({addr}) is not loopback; prefer 127.0.0.1 for local security."
        );
    }

    let db_path = resolve_db_path();
    let store: Option<SharedStore> = match Store::open(&db_path) {
        Ok(s) => {
            eprintln!("agy-usage-d using SQLite history at {}", db_path.display());
            Some(Arc::new(Mutex::new(s)))
        }
        Err(err) => {
            eprintln!(
                "warning: could not open SQLite DB at {} ({err}); continuing in-memory only",
                db_path.display()
            );
            None
        }
    };

    let listener = TcpListener::bind(addr)
        .await
        .unwrap_or_else(|e| panic!("failed to bind {addr}: {e}"));

    let clock: Arc<dyn Clock + Send + Sync> = Arc::new(SystemClock);
    let shared = SharedState::new(clock.now_utc());
    let (shutdown_tx, shutdown_rx) = watch::channel(false);

    let agy_provider: Arc<dyn AgentProvider> = Arc::new(AntigravityProvider {
        binary_path: resolve_agy_binary(),
    });

    let mut scheduler_handles = vec![spawn_provider_loop_with_store(
        agy_provider,
        shared.clone(),
        Arc::clone(&clock),
        SchedulerConfig::default(),
        store.clone(),
        shutdown_rx.clone(),
    )];

    if let Some(extra_path) = resolve_extra_provider_path() {
        eprintln!(
            "agy-usage-d enabling extra JSON provider from {}",
            extra_path.display()
        );
        let extra_provider: Arc<dyn AgentProvider> =
            Arc::new(JsonFileProvider::new("extra", extra_path));
        scheduler_handles.push(spawn_provider_loop_with_store(
            extra_provider,
            shared.clone(),
            Arc::clone(&clock),
            SchedulerConfig::default(),
            store,
            shutdown_rx.clone(),
        ));
    }

    if let Some(brain_dir) = resolve_brain_dir() {
        eprintln!(
            "agy-usage-d watching live tasks in {}",
            brain_dir.display()
        );
        let shared_tasks = shared.clone();
        let clock_tasks = Arc::clone(&clock);
        let mut shutdown_tasks = shutdown_rx.clone();
        scheduler_handles.push(tokio::spawn(async move {
            loop {
                if *shutdown_tasks.borrow() {
                    break;
                }
                let dir = brain_dir.clone();
                let now = clock_tasks.now_utc();
                if let Ok(tasks) =
                    tokio::task::spawn_blocking(move || discover_brain_tasks(&dir, now, 180)).await
                {
                    shared_tasks.set_discovered_tasks(tasks).await;
                }
                tokio::select! {
                    _ = tokio::time::sleep(Duration::from_secs(5)) => {}
                    changed = shutdown_tasks.changed() => {
                        if changed.is_err() || *shutdown_tasks.borrow() {
                            break;
                        }
                    }
                }
            }
        }));
    }

    let app_state = AppState { shared, clock };
    let server_handle = tokio::spawn(serve(listener, app_state, shutdown_rx));

    eprintln!("agy-usage-d listening on http://{addr}");

    wait_for_shutdown_signal().await;
    eprintln!("agy-usage-d shutting down cleanly...");
    let _ = shutdown_tx.send(true);

    let _ = server_handle.await;
    for handle in scheduler_handles {
        let _ = handle.await;
    }
}
