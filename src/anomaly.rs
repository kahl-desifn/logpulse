//! Finding the minutes that do not look like the rest.
//!
//! The baseline is the median of the per-minute buckets, which survives an
//! injected spike far better than a mean. A minute is reported when its error
//! rate or latency clears the baseline by a wide margin, or when traffic
//! collapses to a fraction of it.

// Counts per minute are nowhere near 2^52, so converting them to f64 for the
// comparisons below cannot lose anything that matters.
#![allow(clippy::cast_precision_loss)]

use crate::stats::{Minute, Stats};

/// What kind of oddity a minute shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Many more server errors than usual.
    ErrorSpike,
    /// Much slower than usual.
    LatencySpike,
    /// Far fewer lines than usual.
    TrafficDrop,
}

impl Kind {
    /// Label used in reports and in the UI.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::ErrorSpike => "error spike",
            Self::LatencySpike => "latency spike",
            Self::TrafficDrop => "traffic drop",
        }
    }
}

/// One flagged minute.
#[derive(Debug, Clone, PartialEq)]
pub struct Finding {
    /// Minute start, seconds since the epoch.
    pub start: i64,
    /// What was odd.
    pub kind: Kind,
    /// Human-readable numbers behind the finding.
    pub detail: String,
    /// How far past the threshold, for ordering.
    pub score: f64,
}

/// Minimum lines in a minute before it can be judged.
const MIN_SAMPLE: u64 = 20;

/// Scan the buckets in `stats` for anomalies.
#[must_use]
pub fn detect(stats: &Stats) -> Vec<Finding> {
    let minutes: Vec<&Minute> = stats.minutes.iter().collect();
    if minutes.len() < 3 {
        return Vec::new();
    }
    let counts = median(minutes.iter().map(|minute| minute.count));
    let errors = median(minutes.iter().map(|minute| minute.errors));
    let latencies = median_f64(minutes.iter().map(|minute| minute.mean_latency_ms()));

    let mut findings = Vec::new();
    for minute in &minutes {
        // A quiet minute can still be a traffic drop, so the sample floor only
        // gates the two checks that need enough lines to mean anything.
        let enough = minute.count >= MIN_SAMPLE;
        // An error spike has to be both proportional and absolute: a jump from
        // 0 to 1 error in a quiet minute is not news.
        let error_threshold = (errors as f64 * 3.0).max(errors as f64 + 5.0);
        if enough && minute.errors as f64 > error_threshold && minute.error_rate() > 0.05 {
            findings.push(Finding {
                start: minute.start,
                kind: Kind::ErrorSpike,
                detail: format!(
                    "{} errors of {} lines ({:.1}%), baseline {}",
                    minute.errors,
                    minute.count,
                    minute.error_rate() * 100.0,
                    errors
                ),
                score: minute.errors as f64 / error_threshold.max(1.0),
            });
        }
        if enough && latencies > 0.0 && minute.mean_latency_ms() > latencies * 3.0 {
            findings.push(Finding {
                start: minute.start,
                kind: Kind::LatencySpike,
                detail: format!(
                    "mean {:.0} ms against a baseline of {:.0} ms",
                    minute.mean_latency_ms(),
                    latencies
                ),
                score: minute.mean_latency_ms() / latencies,
            });
        }
        if counts >= MIN_SAMPLE && (minute.count as f64) < counts as f64 / 3.0 {
            findings.push(Finding {
                start: minute.start,
                kind: Kind::TrafficDrop,
                detail: format!("{} lines against a baseline of {}", minute.count, counts),
                score: counts as f64 / minute.count.max(1) as f64,
            });
        }
    }
    findings.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    findings
}

fn median(values: impl Iterator<Item = u64>) -> u64 {
    let mut values: Vec<u64> = values.collect();
    if values.is_empty() {
        return 0;
    }
    values.sort_unstable();
    values[values.len() / 2]
}

fn median_f64(values: impl Iterator<Item = f64>) -> f64 {
    let mut values: Vec<f64> = values.collect();
    if values.is_empty() {
        return 0.0;
    }
    values.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    values[values.len() / 2]
}
