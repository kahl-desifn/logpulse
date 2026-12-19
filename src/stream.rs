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
    let mut reader = reader;
    let mut scan = Scan::default();
    // One buffer for the whole file: no per-line allocation, and the parse
    // borrows it, so a 2 GB file costs the same memory as a 2 MB one.
    let mut buffer: Vec<u8> = Vec::with_capacity(1024);
    loop {
        buffer.clear();
        let read = reader
            .read_until(b'\n', &mut buffer)
            .context("reading a line")?;
        if read == 0 {
            break;
        }
        let mut line: &[u8] = &buffer;
        while matches!(line.last(), Some(b'\n' | b'\r')) {
            line = &line[..line.len() - 1];
        }
        scan.longest_line = scan.longest_line.max(line.len());
        // Valid UTF-8 is the normal case and needs no copy; anything else is
        // replaced rather than dropped, so a binary byte does not end the scan.
        let parsed = match std::str::from_utf8(line) {
            Ok(text) => format.parse(text),
            Err(_) => format.parse(&String::from_utf8_lossy(line)),
        };
        match parsed {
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
