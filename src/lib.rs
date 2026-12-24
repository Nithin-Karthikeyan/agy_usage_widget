//! Library root for `agy-usage-d`.
//!
//! WHY split the crate into `src/lib.rs` + `src/main.rs`?
//! In Rust, integration tests under `tests/` can only import items from a
//! library target (`lib.rs`), not directly from a binary entry point
//! (`main.rs`). Putting our modules here keeps `main.rs` thin and makes
//! every layer easy to test independently.

pub mod analytics;
pub mod cache;
pub mod domain;
pub mod ipc;
pub mod providers;
pub mod scheduler;
pub mod store;
pub mod tasks_watcher;
