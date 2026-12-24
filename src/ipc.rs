//! Local loopback HTTP+JSON IPC server (`127.0.0.1`).
//!
//! Routes:
//! - `GET    /v1/health`     -> liveness check
//! - `GET    /v1/status`     -> normalized quota snapshot + burn rates + active tasks
//! - `POST   /v1/tasks`      -> upsert a live task from an agent hook
//! - `DELETE /v1/tasks/{id}` -> remove a finished/cancelled task
//!
//! WHY HTTP+JSON on `127.0.0.1` instead of a custom binary protocol?
//! 1. GNOME Shell 42 GJS (`Soup 2.4`) speaks HTTP natively with zero C bindings.
//! 2. Debugging takes one command: `curl http://127.0.0.1:47821/v1/status | jq .`.
//! 3. Binding strictly to `127.0.0.1` (never `0.0.0.0`) ensures nothing on
//!    your Wi-Fi/LAN can reach this daemon.

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use tokio::net::TcpListener;
use tokio::sync::watch;

use crate::cache::{SCHEMA_VERSION, SharedState, StatusResponse};
use crate::domain::{ActiveTask, Clock, TaskStatus};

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

/// Request body for `POST /v1/tasks`.
#[derive(Debug, Deserialize)]
pub struct TaskUpsertRequest {
    pub id: String,
    #[serde(default = "default_provider")]
    pub provider: String,
    pub title: String,
    pub model: String,
    #[serde(default)]
    pub tokens_used: u64,
    #[serde(default = "default_task_status")]
    pub status: TaskStatus,
}

fn default_provider() -> String {
    "antigravity".to_string()
}

fn default_task_status() -> TaskStatus {
    TaskStatus::Running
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

async fn upsert_task_handler(
    State(app): State<AppState>,
    Json(req): Json<TaskUpsertRequest>,
) -> (StatusCode, Json<ActiveTask>) {
    let task = ActiveTask {
        id: req.id,
        provider: req.provider,
        title: req.title,
        model: req.model,
        tokens_used: req.tokens_used,
        status: req.status,
        updated_at: app.clock.now_utc(),
    };
    app.shared.upsert_task(task.clone()).await;
    (StatusCode::OK, Json(task))
}

async fn delete_task_handler(
    State(app): State<AppState>,
    Path(task_id): Path<String>,
) -> StatusCode {
    if app.shared.remove_task(&task_id).await {
        StatusCode::NO_CONTENT
    } else {
        StatusCode::NOT_FOUND
    }
}

/// Builds the Axum router (exposed so integration tests can mount it easily).
pub fn router(app_state: AppState) -> Router {
    Router::new()
        .route("/v1/health", get(health_handler))
        .route("/v1/status", get(status_handler))
        .route("/v1/tasks", post(upsert_task_handler))
        .route("/v1/tasks/{id}", delete(delete_task_handler))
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
