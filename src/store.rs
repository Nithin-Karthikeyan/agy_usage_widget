//! Embedded SQLite snapshot store (`rusqlite` with `bundled` SQLite).
//!
//! SQL 101 (quick primer for this file):
//! - A **table** is like a typed spreadsheet (`quota_snapshots`).
//! - Each **row** is one saved quota measurement at a point in time.
//! - An **index** (`idx_quota_provider_bucket_time`) keeps time-range lookups
//!   fast even after tens of thousands of rows.
//! - We always pass values via placeholders (`?1`, `?2`, ...) instead of
//!   string formatting to prevent SQL injection and type bugs.
//! - `rusqlite` with `features = ["bundled"]` compiles SQLite straight into
//!   our Rust binary — no system `libsqlite3` install required.

use std::path::Path;
use std::sync::{Arc, Mutex};

use chrono::{DateTime, Utc};
use rusqlite::{Connection, Result as SqlResult, params};

use crate::domain::QuotaSnapshot;

/// Single time-series measurement for one quota bucket.
#[derive(Debug, Clone, PartialEq)]
pub struct BucketPoint {
    pub recorded_at: DateTime<Utc>,
    pub remaining_fraction: f64,
}

/// Thread-safe handle shared between provider polling tasks.
pub type SharedStore = Arc<Mutex<Store>>;

pub struct Store {
    conn: Connection,
}

impl Store {
    /// Opens (or creates) a SQLite database at `path`, creating parent folders.
    pub fn open(path: &Path) -> SqlResult<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).ok();
        }
        let conn = Connection::open(path)?;
        let store = Self { conn };
        store.migrate()?;
        Ok(store)
    }

    /// Creates an isolated in-memory database (used by unit tests).
    pub fn open_in_memory() -> SqlResult<Self> {
        let conn = Connection::open_in_memory()?;
        let store = Self { conn };
        store.migrate()?;
        Ok(store)
    }

    /// Applies versioned schema migrations idempotently.
    ///
    /// WHY a `schema_migrations` table?
    /// When a future version adds a column or table, we can check which
    /// migration number is already applied instead of wiping user history.
    fn migrate(&self) -> SqlResult<()> {
        self.conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS schema_migrations (
                version INTEGER PRIMARY KEY,
                applied_at_utc TEXT NOT NULL
            );",
        )?;

        let current_version: i64 = self.conn.query_row(
            "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
            [],
            |row| row.get(0),
        )?;

        if current_version < 1 {
            self.conn.execute_batch(
                "CREATE TABLE IF NOT EXISTS quota_snapshots (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    provider TEXT NOT NULL,
                    group_name TEXT NOT NULL,
                    bucket_id TEXT NOT NULL,
                    window TEXT NOT NULL,
                    remaining_fraction REAL NOT NULL,
                    reset_time_utc TEXT,
                    recorded_at_utc TEXT NOT NULL
                );
                CREATE INDEX IF NOT EXISTS idx_quota_provider_bucket_time
                    ON quota_snapshots (provider, bucket_id, recorded_at_utc);",
            )?;
            self.conn.execute(
                "INSERT INTO schema_migrations (version, applied_at_utc) VALUES (?1, ?2)",
                params![1i64, Utc::now().to_rfc3339()],
            )?;
        }

        Ok(())
    }

    /// Returns the highest applied schema migration version.
    pub fn schema_version(&self) -> SqlResult<i64> {
        self.conn.query_row(
            "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
            [],
            |row| row.get(0),
        )
    }

    /// Persists every bucket inside a normalized `QuotaSnapshot`.
    pub fn record_snapshot(&self, snapshot: &QuotaSnapshot) -> SqlResult<()> {
        let recorded_at = snapshot.fetched_at.to_rfc3339();
        let tx = self.conn.unchecked_transaction()?;

        for group in &snapshot.groups {
            for bucket in &group.buckets {
                let reset_time = bucket.reset_time.map(|dt| dt.to_rfc3339());
                tx.execute(
                    "INSERT INTO quota_snapshots
                     (provider, group_name, bucket_id, window, remaining_fraction, reset_time_utc, recorded_at_utc)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                    params![
                        snapshot.provider,
                        group.name,
                        bucket.id,
                        bucket.window,
                        bucket.remaining_fraction,
                        reset_time,
                        recorded_at,
                    ],
                )?;
            }
        }

        tx.commit()
    }

    /// Queries chronological points for one `(provider, bucket_id)` since `since_utc`.
    pub fn recent_bucket_points(
        &self,
        provider: &str,
        bucket_id: &str,
        since_utc: DateTime<Utc>,
    ) -> SqlResult<Vec<BucketPoint>> {
        let since_str = since_utc.to_rfc3339();
        let mut stmt = self.conn.prepare(
            "SELECT recorded_at_utc, remaining_fraction
             FROM quota_snapshots
             WHERE provider = ?1 AND bucket_id = ?2 AND recorded_at_utc >= ?3
             ORDER BY recorded_at_utc ASC",
        )?;

        let rows = stmt.query_map(params![provider, bucket_id, since_str], |row| {
            let ts: String = row.get(0)?;
            let frac: f64 = row.get(1)?;
            Ok((ts, frac))
        })?;

        let mut points = Vec::new();
        for row in rows {
            let (ts, remaining_fraction) = row?;
            if let Ok(parsed) = ts.parse::<DateTime<Utc>>() {
                points.push(BucketPoint {
                    recorded_at: parsed,
                    remaining_fraction,
                });
            }
        }

        Ok(points)
    }

    /// Deletes rows strictly older than `cutoff_utc` to prevent unbounded DB growth.
    /// Returns the number of deleted rows.
    pub fn prune_older_than(&self, cutoff_utc: DateTime<Utc>) -> SqlResult<usize> {
        let cutoff_str = cutoff_utc.to_rfc3339();
        self.conn.execute(
            "DELETE FROM quota_snapshots WHERE recorded_at_utc < ?1",
            params![cutoff_str],
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{QuotaBucket, QuotaGroup};

    fn sample_snapshot(at: &str, frac: f64) -> QuotaSnapshot {
        let fetched_at = at.parse::<DateTime<Utc>>().unwrap();
        QuotaSnapshot {
            provider: "antigravity".to_string(),
            fetched_at,
            groups: vec![QuotaGroup {
                name: "Gemini Models".to_string(),
                description: None,
                buckets: vec![QuotaBucket {
                    id: "gemini-5h".to_string(),
                    name: "Five Hour Limit Remaining".to_string(),
                    window: "5h".to_string(),
                    remaining_fraction: frac,
                    reset_time: Some("2026-12-23T14:00:00Z".parse().unwrap()),
                    description: None,
                }],
            }],
        }
    }

    #[test]
    fn schema_roundtrip_and_retention_pruning() {
        let store = Store::open_in_memory().expect("in-memory sqlite");
        assert_eq!(store.schema_version().unwrap(), 1);

        let old = sample_snapshot("2026-12-01T10:00:00Z", 0.90);
        let p1 = sample_snapshot("2026-12-23T10:00:00Z", 0.80);
        let p2 = sample_snapshot("2026-12-23T11:00:00Z", 0.65);

        store.record_snapshot(&old).unwrap();
        store.record_snapshot(&p1).unwrap();
        store.record_snapshot(&p2).unwrap();

        let since = "2026-12-23T09:00:00Z".parse::<DateTime<Utc>>().unwrap();
        let pts = store
            .recent_bucket_points("antigravity", "gemini-5h", since)
            .unwrap();
        assert_eq!(pts.len(), 2);
        assert_eq!(pts[0].remaining_fraction, 0.80);
        assert_eq!(pts[1].remaining_fraction, 0.65);

        let cutoff = "2026-12-10T00:00:00Z".parse::<DateTime<Utc>>().unwrap();
        let deleted = store.prune_older_than(cutoff).unwrap();
        assert_eq!(deleted, 1);

        let all_pts = store
            .recent_bucket_points(
                "antigravity",
                "gemini-5h",
                "2026-01-01T00:00:00Z".parse().unwrap(),
            )
            .unwrap();
        assert_eq!(all_pts.len(), 2);
    }
}
