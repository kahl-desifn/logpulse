//! The detector has to find an injected spike and stay quiet on a flat log.

use std::io::Cursor;

use logpulse::anomaly::Kind;
use logpulse::parser::Format;
use logpulse::stream::scan_reader;

fn nginx_line(minute: u32, status: u16, latency: f64, path: &str) -> String {
    let second = minute * 60;
    let clock = format!(
        "{:02}:{:02}:{:02}",
        second / 3600,
        (second % 3600) / 60,
        second % 60
    );
    format!(
        "10.0.0.1 - - [10/Oct/2026:{clock} +0000] \"GET {path} HTTP/1.1\" {status} 512 \"-\" \"curl/8\" {latency:.3}\n"
    )
}

fn flat_log(minutes: u32, per_minute: usize) -> String {
    let mut out = String::new();
    for minute in 0..minutes {
        for index in 0..per_minute {
            let path = if index % 3 == 0 { "/api/a" } else { "/api/b" };
            out.push_str(&nginx_line(minute, 200, 0.020, path));
        }
    }
    out
}

#[test]
fn a_flat_log_has_no_findings() {
    let scan = scan_reader(Cursor::new(flat_log(10, 40)), Format::Nginx).expect("scan");
    assert!(scan.findings.is_empty(), "unexpected: {:?}", scan.findings);
}

#[test]
fn an_injected_error_burst_is_found_and_located() {
    let mut log = flat_log(10, 40);
    // Minute 5: most requests fail.
    for index in 0..40 {
        let path = if index % 3 == 0 { "/api/a" } else { "/api/b" };
        log.push_str(&nginx_line(5, 500, 0.030, path));
    }
    let scan = scan_reader(Cursor::new(log), Format::Nginx).expect("scan");
    let spikes: Vec<_> = scan
        .findings
        .iter()
        .filter(|finding| finding.kind == Kind::ErrorSpike)
        .collect();
    assert_eq!(
        spikes.len(),
        1,
        "one minute should be flagged: {:?}",
        scan.findings
    );
    assert_eq!(
        spikes[0].start % 3600,
        5 * 60,
        "the flagged minute is minute 5"
    );
}

#[test]
fn an_injected_latency_spike_is_found() {
    let mut log = flat_log(10, 40);
    for index in 0..40 {
        let path = if index % 3 == 0 { "/api/a" } else { "/api/b" };
        log.push_str(&nginx_line(7, 200, 2.500, path));
    }
    let scan = scan_reader(Cursor::new(log), Format::Nginx).expect("scan");
    assert!(
        scan.findings
            .iter()
            .any(|finding| finding.kind == Kind::LatencySpike),
        "expected a latency spike: {:?}",
        scan.findings
    );
}

#[test]
fn a_quiet_minute_in_a_busy_log_is_a_traffic_drop() {
    let mut log = String::new();
    for minute in 0..10 {
        let per_minute = if minute == 4 { 2 } else { 60 };
        for index in 0..per_minute {
            log.push_str(&nginx_line(minute, 200, 0.020, "/api/a"));
            if index == 0 && minute == 9 {
                log.push_str("");
            }
        }
    }
    let scan = scan_reader(Cursor::new(log), Format::Nginx).expect("scan");
    assert!(
        scan.findings
            .iter()
            .any(|finding| finding.kind == Kind::TrafficDrop),
        "expected a traffic drop: {:?}",
        scan.findings
    );
}
