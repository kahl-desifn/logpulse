//! Bounded statistics: counters, a fixed-size latency histogram, per-minute
//! buckets for the last hour of data, and a capped set of heavy hitters.

// Counts and byte totals are far below 2^52, so the f64 conversions used for
// rates and averages cannot lose anything that matters here.
#![allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]

use std::collections::HashMap;

use crate::model::{Event, Level};

/// How many minute buckets are kept. An hour of minutes: anything older is
/// folded into the totals and dropped, so memory does not grow with file size.
pub const BUCKET_LIMIT: usize = 60;

/// How many distinct paths are tracked. Beyond this the smallest counts are
/// dropped, which keeps a scan of a multi-GB file flat.
pub const PATH_LIMIT: usize = 128;

/// Latency histogram buckets in milliseconds: 1, 2, 4 ... up to about 4 s.
const HISTOGRAM_BUCKETS: usize = 13;

/// One minute of traffic.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Minute {
    /// Minute start, seconds since the epoch.
    pub start: i64,
    /// Lines seen in this minute.
    pub count: u64,
    /// Server errors (5xx or level ERROR).
    pub errors: u64,
    /// Sum of latency in milliseconds, for an average.
    pub latency_ms: f64,
    /// Largest latency in milliseconds.
    pub max_latency_ms: f64,
}

impl Minute {
    /// Error rate for this minute.
    #[must_use]
    pub fn error_rate(&self) -> f64 {
        if self.count == 0 {
            0.0
        } else {
            self.errors as f64 / self.count as f64
        }
    }

    /// Mean latency for this minute.
    #[must_use]
    pub fn mean_latency_ms(&self) -> f64 {
        if self.count == 0 {
            0.0
        } else {
            self.latency_ms / self.count as f64
        }
    }
}

/// Everything the scan keeps.
#[derive(Debug, Clone, Default)]
pub struct Stats {
    /// Lines read.
    pub lines: u64,
    /// Lines a parser understood.
    pub parsed: u64,
    /// Lines no parser understood.
    pub unparsed: u64,
    /// Server errors.
    pub errors: u64,
    /// Client errors.
    pub client_errors: u64,
    /// Total bytes reported by the log, when it reports them.
    pub bytes: u64,
    /// Warnings, from application logs.
    pub warnings: u64,
    /// Latency histogram, log2 buckets in milliseconds.
    pub histogram: [u64; HISTOGRAM_BUCKETS],
    /// Per-minute buckets, oldest first, capped at [`BUCKET_LIMIT`].
    pub minutes: Vec<Minute>,
    /// Paths with their counts.
    pub paths: HashMap<String, u64>,
    /// Reused buffer for the path key, so a hit does not allocate.
    scratch: String,
    /// Smallest count currently kept in `paths`, for the eviction rule.
    floor: u64,
}

impl Stats {
    /// Fold one event in.
    pub fn record(&mut self, event: &Event) {
        self.lines += 1;
        self.parsed += 1;
        if event.is_error() {
            self.errors += 1;
        }
        if event.is_client_error() {
            self.client_errors += 1;
        }
        if event.level == Some(Level::Warn) {
            self.warnings += 1;
        }
        if let Some(bytes) = event.bytes {
            self.bytes += bytes;
        }
        if let Some(latency) = event.latency_ms {
            self.histogram[bucket(latency)] += 1;
        }
        if let Some(path) = &event.path {
            self.add_path(path);
        }
        if let Some(timestamp) = event.timestamp {
            self.add_to_minute(timestamp, event);
        }
    }

    /// Count a line no parser understood.
    pub fn record_unparsed(&mut self) {
        self.lines += 1;
        self.unparsed += 1;
    }

    fn add_path(&mut self, path: &str) {
        // Paths are grouped by their first segment, so ids in the URL do not
        // explode the map. The key is built in a scratch buffer and only cloned
        // when the path is new, which keeps the common case allocation free.
        write_segment(&mut self.scratch, path);
        if let Some(counter) = self.paths.get_mut(self.scratch.as_str()) {
            *counter += 1;
            return;
        }
        let counter = self.paths.entry(self.scratch.clone()).or_insert(0);
        *counter += 1;
        if self.paths.len() > PATH_LIMIT {
            let floor = self.paths.values().copied().min().unwrap_or(0);
            self.paths.retain(|_, count| *count > floor);
            self.floor = floor;
        }
    }

    fn add_to_minute(&mut self, timestamp: i64, event: &Event) {
        let start = timestamp - timestamp.rem_euclid(60);
        let last = self.minutes.last().map(|minute| minute.start);
        match last {
            Some(last) if start == last => {
                let minute = self.minutes.last_mut().expect("last minute exists");
                fold(minute, event);
            }
            Some(last) if start < last => {
                // Out-of-order line: update the bucket if it is still kept.
                if let Some(minute) = self.minutes.iter_mut().find(|minute| minute.start == start) {
                    fold(minute, event);
                }
            }
            _ => {
                let mut minute = Minute {
                    start,
                    ..Minute::default()
                };
                fold(&mut minute, event);
                self.minutes.push(minute);
                if self.minutes.len() > BUCKET_LIMIT {
                    self.minutes.remove(0);
                }
            }
        }
    }

    /// Average latency over everything that reported one.
    #[must_use]
    pub fn mean_latency_ms(&self) -> f64 {
        let samples: u64 = self.histogram.iter().sum();
        if samples == 0 {
            return 0.0;
        }
        let weighted: f64 = self
            .histogram
            .iter()
            .enumerate()
            .map(|(index, count)| {
                let midpoint = 2_f64.powi(i32::try_from(index).unwrap_or(0));
                midpoint * *count as f64
            })
            .sum();
        weighted / samples as f64
    }

    /// Latency at the given quantile, from the histogram.
    #[must_use]
    pub fn quantile_ms(&self, quantile: f64) -> f64 {
        let total: u64 = self.histogram.iter().sum();
        if total == 0 {
            return 0.0;
        }
        let target = (total as f64 * quantile.clamp(0.0, 1.0)).ceil() as u64;
        let mut seen = 0;
        for (index, count) in self.histogram.iter().enumerate() {
            seen += count;
            if seen >= target {
                return 2_f64.powi(i32::try_from(index).unwrap_or(0));
            }
        }
        2_f64.powi(i32::try_from(HISTOGRAM_BUCKETS - 1).unwrap_or(0))
    }

    /// The paths seen most often, largest first.
    #[must_use]
    pub fn top_paths(&self, limit: usize) -> Vec<(String, u64)> {
        let mut paths: Vec<(String, u64)> = self
            .paths
            .iter()
            .map(|(path, count)| (path.clone(), *count))
            .collect();
        paths.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        paths.truncate(limit);
        paths
    }
}

fn fold(minute: &mut Minute, event: &Event) {
    minute.count += 1;
    if event.is_error() {
        minute.errors += 1;
    }
    if let Some(latency) = event.latency_ms {
        minute.latency_ms += latency;
        minute.max_latency_ms = minute.max_latency_ms.max(latency);
    }
}

fn bucket(latency_ms: f64) -> usize {
    if latency_ms <= 0.0 {
        return 0;
    }
    let index = latency_ms.log2().floor();
    if index < 0.0 {
        0
    } else {
        usize::try_from(index as i64)
            .unwrap_or(0)
            .min(HISTOGRAM_BUCKETS - 1)
    }
}

fn write_segment(out: &mut String, path: &str) {
    out.clear();
    let without_query = path.split(['?', '#']).next().unwrap_or(path);
    let mut parts = without_query.split('/').filter(|part| !part.is_empty());
    match (parts.next(), parts.next()) {
        (Some(first), Some(second)) if first.len() <= 12 && second.len() <= 24 => {
            out.push('/');
            out.push_str(first);
            out.push('/');
            out.push_str(second);
        }
        (Some(first), _) => {
            out.push('/');
            out.push_str(first);
        }
        _ => out.push('/'),
    }
}
