//! Local loopback HTTP+JSON IPC server (`127.0.0.1`).
//!
//! WHY HTTP+JSON on `127.0.0.1` instead of a custom binary protocol?
//! 1. GNOME Shell 42 GJS (`Soup 2.4`) speaks HTTP natively with zero C bindings.
//! 2. Debugging takes one command: `curl http://127.0.0.1:47821/v1/status | jq .`.
//! 3. Binding strictly to `127.0.0.1` (never `0.0.0.0`) ensures nothing on
//!    your Wi-Fi/LAN can reach this daemon.

use std::sync::Arc;

use axum::extract::State;
use axum::routing::get;
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use tokio::net::TcpListener;
use tokio::sync::watch;

use crate::cache::{SCHEMA_VERSION, SharedState, StatusResponse};
use crate::domain::Clock;

/// Dependencies injected into every Axum route handler.
#[derive(Clone)]
pub struct AppState {
    pub shared: SharedState,
    pub clock: Arc<dyn Clock + Send + Sync>,
}

/// Response body for `GET /v1/health`.
#[derive(Debug, Serialize, Deserialize)]
pub struct HealthResponse {
    pub status: &'static str,
    pub schema_version: u32,
    pub uptime_seconds: u64,
}

async fn health_handler(State(app): State<AppState>) -> Json<HealthResponse> {
    let uptime_seconds = app.shared.uptime_seconds(app.clock.now_utc()).await;
    Json(HealthResponse {
        status: "ok",
        schema_version: SCHEMA_VERSION,
        uptime_seconds,
    })
}

async fn status_handler(State(app): State<AppState>) -> Json<StatusResponse> {
    let now = app.clock.now_utc();
    Json(app.shared.status_response(now).await)
}

/// Builds the Axum router (exposed so integration tests can mount it easily).
pub fn router(app_state: AppState) -> Router {
    Router::new()
        .route("/v1/health", get(health_handler))
        .route("/v1/status", get(status_handler))
        .with_state(app_state)
}

/// Runs the HTTP server until `shutdown_rx` receives `true`.
pub async fn serve(
    listener: TcpListener,
    app_state: AppState,
    mut shutdown_rx: watch::Receiver<bool>,
) -> std::io::Result<()> {
    let app = router(app_state);
    axum::serve(listener, app)
        .with_graceful_shutdown(async move {
            while !*shutdown_rx.borrow() {
                if shutdown_rx.changed().await.is_err() {
                    break;
                }
            }
        })
        .await
}
