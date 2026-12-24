//! Burn-rate math and quota exhaustion prediction.
//!
//! Pure functions only (zero I/O, zero SQLite dependency) so every edge case
//! — normal pace, projected cap-out, and post-reset rollover — is trivial to test.

use chrono::{DateTime, Utc};

use crate::cache::BucketBurnRate;
use crate::store::BucketPoint;

/// Computes burn rate (`pct_per_hour`) and projected exhaustion time for one bucket.
///
/// Key edge case — **window rollover**:
/// When a 5h/weekly quota resets, `remaining_fraction` jumps *upward*
/// (e.g., `0.15` -> `1.00`). If we naively took `first - last`, we'd get a
/// bogus negative burn rate! Walking consecutive pairs and keeping only
/// non-increasing intervals handles rollovers cleanly.
pub fn compute_burn_rate(
    bucket_id: &str,
    points: &[BucketPoint],
    reset_time: Option<DateTime<Utc>>,
    now: DateTime<Utc>,
) -> Option<BucketBurnRate> {
    if points.len() < 2 {
        return None;
    }

    let mut total_consumed_frac = 0.0_f64;
    let mut total_elapsed_secs = 0.0_f64;

    for pair in points.windows(2) {
        let prev = &pair[0];
        let curr = &pair[1];

        let dt_secs = curr
            .recorded_at
            .signed_duration_since(prev.recorded_at)
            .num_seconds() as f64;
        if dt_secs <= 0.0 {
            continue;
        }

        // Ignore upward jumps caused by quota window resets.
        if curr.remaining_fraction > prev.remaining_fraction {
            total_consumed_frac = 0.0;
            total_elapsed_secs = 0.0;
            continue;
        }

        total_consumed_frac += prev.remaining_fraction - curr.remaining_fraction;
        total_elapsed_secs += dt_secs;
    }

    if total_elapsed_secs <= 0.0 || total_consumed_frac <= 0.0 {
        return Some(BucketBurnRate {
            bucket_id: bucket_id.to_string(),
            pct_per_hour: 0.0,
            seconds_to_exhaustion: None,
            will_exhaust_before_reset: false,
        });
    }

    let elapsed_hours = total_elapsed_secs / 3600.0;
    let pct_per_hour = (total_consumed_frac * 100.0) / elapsed_hours;

    let latest_pct = points.last().unwrap().remaining_fraction.clamp(0.0, 1.0) * 100.0;
    let hours_to_exhaustion = latest_pct / pct_per_hour;
    let seconds_to_exhaustion = (hours_to_exhaustion * 3600.0).round().max(0.0) as u64;

    let will_exhaust_before_reset = match reset_time {
        Some(rt) => {
            let secs_until_reset = rt.signed_duration_since(now).num_seconds();
            secs_until_reset > 0 && seconds_to_exhaustion < secs_until_reset as u64
        }
        None => false,
    };

    Some(BucketBurnRate {
        bucket_id: bucket_id.to_string(),
        pct_per_hour: (pct_per_hour * 100.0).round() / 100.0,
        seconds_to_exhaustion: Some(seconds_to_exhaustion),
        will_exhaust_before_reset,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pt(ts: &str, frac: f64) -> BucketPoint {
        BucketPoint {
            recorded_at: ts.parse::<DateTime<Utc>>().unwrap(),
            remaining_fraction: frac,
        }
    }

    #[test]
    fn normal_pace_does_not_exhaust_before_reset() {
        let now = "2026-12-23T11:00:00Z".parse().unwrap();
        let reset = Some("2026-12-23T14:00:00Z".parse().unwrap()); // 3h left
        // 10% consumed over 1h -> 10%/h -> 80% remaining = 8h left (> 3h).
        let points = vec![pt("2026-12-23T10:00:00Z", 0.90), pt("2026-12-23T11:00:00Z", 0.80)];

        let br = compute_burn_rate("gemini-5h", &points, reset, now).unwrap();
        assert!((br.pct_per_hour - 10.0).abs() < 0.01);
        assert_eq!(br.seconds_to_exhaustion, Some(8 * 3600));
        assert!(!br.will_exhaust_before_reset);
    }

    #[test]
    fn fast_burn_flags_exhaustion_before_reset() {
        let now = "2026-12-23T11:00:00Z".parse().unwrap();
        let reset = Some("2026-12-23T14:00:00Z".parse().unwrap()); // 3h left
        // 30% consumed over 1h -> 30%/h -> 45% remaining = 1.5h left (< 3h).
        let points = vec![pt("2026-12-23T10:00:00Z", 0.75), pt("2026-12-23T11:00:00Z", 0.45)];

        let br = compute_burn_rate("gemini-5h", &points, reset, now).unwrap();
        assert!((br.pct_per_hour - 30.0).abs() < 0.01);
        assert_eq!(br.seconds_to_exhaustion, Some(5400));
        assert!(br.will_exhaust_before_reset);
    }

    #[test]
    fn rollover_across_window_reset_ignores_pre_reset_drop() {
        let now = "2026-12-23T12:00:00Z".parse().unwrap();
        let reset = Some("2026-12-23T16:00:00Z".parse().unwrap());
        // Dropped heavily before reset, then jumped back to 1.00, then dropped 10%/h.
        let points = vec![
            pt("2026-12-23T09:00:00Z", 0.60),
            pt("2026-12-23T10:00:00Z", 0.10),
            pt("2026-12-23T11:00:00Z", 1.00), // reset happened here!
            pt("2026-12-23T12:00:00Z", 0.90),
        ];

        let br = compute_burn_rate("gemini-5h", &points, reset, now).unwrap();
        assert!((br.pct_per_hour - 10.0).abs() < 0.01);
        assert_eq!(br.seconds_to_exhaustion, Some(9 * 3600));
        assert!(!br.will_exhaust_before_reset);
    }
}
