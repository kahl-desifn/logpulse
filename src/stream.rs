//! Reading a file one line at a time, with a fixed memory ceiling.

use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::Path;

use anyhow::{Context, Result};

use crate::anomaly::{self, Finding};
use crate::parser::Format;
use crate::stats::Stats;

/// The result of one pass over a file.
#[derive(Debug, Clone, Default)]
pub struct Scan {
    /// Counters and histograms.
    pub stats: Stats,
    /// Flagged minutes.
    pub findings: Vec<Finding>,
    /// Longest line seen, in bytes.
    pub longest_line: usize,
}

/// Scan the file at `path`.
///
/// # Errors
///
/// Returns an error when the file cannot be opened or read.
pub fn scan(path: &Path, format: Format) -> Result<Scan> {
    let file = File::open(path).with_context(|| format!("opening {}", path.display()))?;
    let reader = BufReader::with_capacity(256 * 1024, file);
    scan_reader(reader, format)
}

/// Scan anything that reads lines. Kept separate so tests can feed a string.
///
/// # Errors
///
/// Returns an error when reading fails.
pub fn scan_reader<R: BufRead>(reader: R, format: Format) -> Result<Scan> {
    let mut scan = Scan::default();
    let mut buffer = Vec::with_capacity(1024);
    for line in reader.split(b'\n') {
        let line = line.context("reading a line")?;
        scan.longest_line = scan.longest_line.max(line.len());
        buffer.clear();
        buffer.extend_from_slice(&line);
        // A log line is text; invalid UTF-8 is replaced rather than dropped, so
        // a binary byte in the middle of a file does not end the scan.
        let text = String::from_utf8_lossy(&buffer);
        match format.parse(&text) {
            Some(event) => scan.stats.record(&event),
            None => scan.stats.record_unparsed(),
        }
    }
    scan.findings = anomaly::detect(&scan.stats);
    Ok(scan)
}

/// Peak resident memory of this process in kilobytes, from `/proc`.
#[must_use]
pub fn peak_rss_kb() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    status
        .lines()
        .find(|line| line.starts_with("VmHWM:"))
        .and_then(|line| line.split_whitespace().nth(1)?.parse().ok())
}
