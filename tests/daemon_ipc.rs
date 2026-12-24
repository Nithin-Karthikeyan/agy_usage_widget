//! Integration tests for Phase 2 (`agy-usage-d` scheduler + cache + HTTP IPC).
//!
//! Each test uses an ephemeral loopback port (`127.0.0.1:0`) so tests can run
//! in parallel without port conflicts and without needing `agy` or internet.

use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use chrono::{DateTime, Utc};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;

use agy_usage_d::cache::{SharedState, StatusResponse};
use agy_usage_d::domain::{Clock, ProviderCapabilities, ProviderError, QuotaSnapshot};
use agy_usage_d::ipc::{AppState, serve};
use agy_usage_d::providers::AgentProvider;
use agy_usage_d::providers::antigravity::parse_usage_json;
use agy_usage_d::scheduler::{SchedulerConfig, spawn_provider_loop};

struct FixedClock(DateTime<Utc>);

impl Clock for FixedClock {
    fn now_utc(&self) -> DateTime<Utc> {
        self.0
    }
}

/// Minimal HTTP/1.1 GET helper returning `(status_line, body)` without adding
/// an HTTP client crate solely for tests.
async fn try_http_get(
    addr: std::net::SocketAddr,
    path: &str,
) -> std::io::Result<(String, String)> {
    let mut stream = TcpStream::connect(addr).await?;
    let req = format!("GET {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n");
    stream.write_all(req.as_bytes()).await?;

    let mut raw = String::new();
    stream.read_to_string(&mut raw).await?;

    let (head, body) = raw
        .split_once("\r\n\r\n")
        .ok_or_else(|| std::io::Error::other("invalid HTTP response"))?;
    let status_line = head.lines().next().unwrap_or("").to_string();
    Ok((status_line, body.to_string()))
}

async fn http_get(addr: std::net::SocketAddr, path: &str) -> (String, String) {
    try_http_get(addr, path).await.unwrap()
}

/// Mock provider that succeeds initially and then fails on subsequent calls
/// when `should_fail` is flipped to `true`.
struct FlakyMockProvider {
    should_fail: Arc<AtomicBool>,
    fixture: &'static str,
}

impl AgentProvider for FlakyMockProvider {
    fn name(&self) -> &'static str {
        "antigravity"
    }

    fn capabilities(&self) -> ProviderCapabilities {
        ProviderCapabilities {
            has_5h_window: true,
            has_weekly_window: true,
            has_live_tasks: false,
        }
    }

    fn fetch_quota(&self, clock: &dyn Clock) -> Result<QuotaSnapshot, ProviderError> {
        if self.should_fail.load(Ordering::SeqCst) {
            return Err(ProviderError::CliFailed {
                exit_code: Some(1),
                stderr: "simulated outage".to_string(),
            });
        }
        parse_usage_json(self.fixture, clock.now_utc())
    }
}

#[tokio::test]
async fn health_and_status_serve_versioned_json_and_handle_stale_cache() {
    let fixture = include_str!("../fixtures/agy_usage_sample.json");
    let fixed_now = "2026-12-23T10:11:50Z".parse::<DateTime<Utc>>().unwrap();
    let clock: Arc<dyn Clock + Send + Sync> = Arc::new(FixedClock(fixed_now));
    let shared = SharedState::new(fixed_now);
    let should_fail = Arc::new(AtomicBool::new(false));

    let provider: Arc<dyn AgentProvider> = Arc::new(FlakyMockProvider {
        should_fail: Arc::clone(&should_fail),
        fixture,
    });

    let cfg = SchedulerConfig {
        active_poll_interval: Duration::from_millis(40),
        idle_poll_interval: Duration::from_millis(40),
        provider_timeout: Duration::from_millis(200),
        base_backoff: Duration::from_millis(40),
        max_backoff: Duration::from_millis(100),
    };

    let (shutdown_tx, shutdown_rx) = watch::channel(false);
    let sched_handle = spawn_provider_loop(
        provider,
        shared.clone(),
        Arc::clone(&clock),
        cfg,
        shutdown_rx.clone(),
    );

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let srv_handle = tokio::spawn(serve(
        listener,
        AppState {
            shared: shared.clone(),
            clock: Arc::clone(&clock),
        },
        shutdown_rx,
    ));

    // Wait briefly for the first successful poll.
    tokio::time::sleep(Duration::from_millis(80)).await;

    // 1. /v1/health returns 200 OK.
    let (health_status, health_body) = http_get(addr, "/v1/health").await;
    assert!(health_status.starts_with("HTTP/1.1 200"));
    assert!(health_body.contains("\"status\":\"ok\""));

    // 2. /v1/status returns schema_version 1 with fresh fixture data.
    let (status_line, body) = http_get(addr, "/v1/status").await;
    assert!(status_line.starts_with("HTTP/1.1 200"));
    let parsed: StatusResponse = serde_json::from_str(&body).unwrap();
    assert_eq!(parsed.schema_version, 1);
    let primary = parsed.primary.expect("primary gemini-5h present");
    assert_eq!(primary.bucket_id, "gemini-5h");
    assert_eq!(primary.remaining_percent, 99);
    assert!(!primary.stale);

    // 3. Flip provider to fail -> cached data MUST remain available with stale=true.
    should_fail.store(true, Ordering::SeqCst);
    tokio::time::sleep(Duration::from_millis(120)).await;

    let (_, stale_body) = http_get(addr, "/v1/status").await;
    let stale_parsed: StatusResponse = serde_json::from_str(&stale_body).unwrap();
    let stale_primary = stale_parsed.primary.expect("cached primary still served");
    assert_eq!(stale_primary.remaining_percent, 99);
    assert!(stale_primary.stale);
    assert!(stale_parsed.providers[0].consecutive_failures >= 1);
    assert!(stale_parsed.providers[0].last_error.is_some());

    // Verify POST /v1/tasks -> GET /v1/status -> DELETE /v1/tasks/{id}.
    let post_body = r#"{"id":"t1","title":"Refactor auth","model":"Gemini Neon","tokens_used":42100,"status":"running"}"#;
    let mut stream = TcpStream::connect(addr).await.unwrap();
    let req = format!(
        "POST /v1/tasks HTTP/1.1\r\nHost: {addr}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{post_body}",
        post_body.len()
    );
    stream.write_all(req.as_bytes()).await.unwrap();
    let mut post_resp = String::new();
    stream.read_to_string(&mut post_resp).await.unwrap();
    assert!(post_resp.starts_with("HTTP/1.1 200"));

    let (_, tasks_body) = http_get(addr, "/v1/status").await;
    let tasks_parsed: StatusResponse = serde_json::from_str(&tasks_body).unwrap();
    assert_eq!(tasks_parsed.active_tasks.len(), 1);
    assert_eq!(tasks_parsed.active_tasks[0].title, "Refactor auth");
    assert_eq!(tasks_parsed.active_tasks[0].tokens_used, 42100);

    let mut del_stream = TcpStream::connect(addr).await.unwrap();
    let del_req = format!("DELETE /v1/tasks/t1 HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n");
    del_stream.write_all(del_req.as_bytes()).await.unwrap();
    let mut del_resp = String::new();
    del_stream.read_to_string(&mut del_resp).await.unwrap();
    assert!(del_resp.starts_with("HTTP/1.1 204"));

    let _ = shutdown_tx.send(true);
    let _ = srv_handle.await;
    let _ = sched_handle.await;
}

/// Hanging mock provider verifies that `provider_timeout` prevents a stuck
/// subprocess from stalling the HTTP server.
struct HangingMockProvider;

impl AgentProvider for HangingMockProvider {
    fn name(&self) -> &'static str {
        "hanging"
    }

    fn capabilities(&self) -> ProviderCapabilities {
        ProviderCapabilities {
            has_5h_window: false,
            has_weekly_window: false,
            has_live_tasks: false,
        }
    }

    fn fetch_quota(&self, _clock: &dyn Clock) -> Result<QuotaSnapshot, ProviderError> {
        std::thread::sleep(Duration::from_secs(5));
        Err(ProviderError::Timeout { seconds: 5 })
    }
}

#[tokio::test]
async fn hanging_provider_trips_timeout_without_blocking_http() {
    let fixed_now = "2026-12-23T10:11:50Z".parse::<DateTime<Utc>>().unwrap();
    let clock: Arc<dyn Clock + Send + Sync> = Arc::new(FixedClock(fixed_now));
    let shared = SharedState::new(fixed_now);
    let provider: Arc<dyn AgentProvider> = Arc::new(HangingMockProvider);

    let cfg = SchedulerConfig {
        active_poll_interval: Duration::from_millis(50),
        idle_poll_interval: Duration::from_millis(50),
        provider_timeout: Duration::from_millis(120),
        base_backoff: Duration::from_millis(500),
        max_backoff: Duration::from_millis(500),
    };

    let (shutdown_tx, shutdown_rx) = watch::channel(false);
    let sched_handle = spawn_provider_loop(
        provider,
        shared.clone(),
        Arc::clone(&clock),
        cfg,
        shutdown_rx.clone(),
    );

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let srv_handle = tokio::spawn(serve(
        listener,
        AppState {
            shared: shared.clone(),
            clock: Arc::clone(&clock),
        },
        shutdown_rx,
    ));

    // HTTP stays responsive immediately while the provider is blocked.
    let (status_line, _) = http_get(addr, "/v1/health").await;
    assert!(status_line.starts_with("HTTP/1.1 200"));

    // Wait just past the 120ms timeout (far less than the 5s hang).
    tokio::time::sleep(Duration::from_millis(220)).await;
    let (_, body) = http_get(addr, "/v1/status").await;
    let parsed: StatusResponse = serde_json::from_str(&body).unwrap();
    assert_eq!(parsed.providers.len(), 1);
    assert!(parsed.providers[0].stale);
    assert!(parsed.providers[0].consecutive_failures >= 1);
    assert!(
        parsed.providers[0]
            .last_error
            .as_deref()
            .unwrap_or("")
            .contains("timed out")
    );

    let _ = shutdown_tx.send(true);
    let _ = srv_handle.await;
    let _ = sched_handle.await;
}

#[cfg(unix)]
#[tokio::test]
async fn daemon_binary_shuts_down_cleanly_on_sigterm() {
    // Reserve a free port, release it, then hand it to the spawned binary.
    let temp = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = temp.local_addr().unwrap().port();
    drop(temp);

    let bin = env!("CARGO_BIN_EXE_agy-usage-d");
    let mut child = Command::new(bin)
        .env("AGY_USAGE_BIND", format!("127.0.0.1:{port}"))
        .env("AGY_BIN", "/nonexistent/agy")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn agy-usage-d binary");

    // Wait for the HTTP listener to come up.
    let addr: std::net::SocketAddr = format!("127.0.0.1:{port}").parse().unwrap();
    let mut ready = false;
    for _ in 0..40 {
        if let Ok(Ok((status, _))) = tokio::time::timeout(
            Duration::from_millis(100),
            try_http_get(addr, "/v1/health"),
        )
        .await
            && status.starts_with("HTTP/1.1 200")
        {
            ready = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(ready, "daemon did not respond on /v1/health in time");

    // Send SIGTERM and assert clean exit code 0.
    let pid = child.id().to_string();
    let kill_status = Command::new("kill")
        .args(["-TERM", &pid])
        .status()
        .expect("invoke kill");
    assert!(kill_status.success());

    let exit_status = child.wait().expect("wait for daemon exit");
    assert_eq!(exit_status.code(), Some(0));
}

#[tokio::test]
async fn two_providers_run_concurrently_with_independent_fault_isolation() {
    let fixture = include_str!("../fixtures/agy_usage_sample.json");
    let fixed_now = "2026-12-23T10:11:50Z".parse::<DateTime<Utc>>().unwrap();
    let clock: Arc<dyn Clock + Send + Sync> = Arc::new(FixedClock(fixed_now));
    let shared = SharedState::new(fixed_now);

    let healthy: Arc<dyn AgentProvider> = Arc::new(FlakyMockProvider {
        should_fail: Arc::new(AtomicBool::new(false)),
        fixture,
    });
    let failing: Arc<dyn AgentProvider> = Arc::new(HangingMockProvider);

    let cfg = SchedulerConfig {
        active_poll_interval: Duration::from_millis(40),
        idle_poll_interval: Duration::from_millis(40),
        provider_timeout: Duration::from_millis(120),
        base_backoff: Duration::from_millis(400),
        max_backoff: Duration::from_millis(400),
    };

    let (shutdown_tx, shutdown_rx) = watch::channel(false);
    let h1 = spawn_provider_loop(
        healthy,
        shared.clone(),
        Arc::clone(&clock),
        cfg.clone(),
        shutdown_rx.clone(),
    );
    let h2 = spawn_provider_loop(
        failing,
        shared.clone(),
        Arc::clone(&clock),
        cfg,
        shutdown_rx.clone(),
    );

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let srv_handle = tokio::spawn(serve(
        listener,
        AppState {
            shared: shared.clone(),
            clock: Arc::clone(&clock),
        },
        shutdown_rx,
    ));

    tokio::time::sleep(Duration::from_millis(220)).await;

    let (_, body) = http_get(addr, "/v1/status").await;
    let parsed: StatusResponse = serde_json::from_str(&body).unwrap();
    assert_eq!(parsed.providers.len(), 2);

    let agy = parsed
        .providers
        .iter()
        .find(|p| p.provider == "antigravity")
        .unwrap();
    let hang = parsed
        .providers
        .iter()
        .find(|p| p.provider == "hanging")
        .unwrap();

    // Provider A stays completely fresh and healthy even while Provider B times out.
    assert!(!agy.stale);
    assert_eq!(agy.consecutive_failures, 0);
    assert!(agy.snapshot.is_some());

    assert!(hang.stale);
    assert!(hang.consecutive_failures >= 1);

    let _ = shutdown_tx.send(true);
    let _ = srv_handle.await;
    let _ = h1.await;
    let _ = h2.await;
}
