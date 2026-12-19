//! Edge cases found while auditing the reader and the parsers: line endings,
//! missing trailing newline, enormous lines, invalid UTF-8, odd values.

use std::io::Cursor;

use logpulse::parser::Format;
use logpulse::stream::scan_reader;

fn scan(bytes: &[u8], format: Format) -> logpulse::stream::Scan {
    scan_reader(Cursor::new(bytes.to_vec()), format).expect("scan")
}

const LINE: &str =
    "10.0.0.1 - - [10/Oct/2026:00:00:01 +0000] \"GET /api/a HTTP/1.1\" 200 10 \"-\" \"c\" 0.010\n";

#[test]
fn crlf_line_endings_are_read_the_same_as_lf() {
    let lf = scan(LINE.repeat(3).as_bytes(), Format::Nginx);
    let crlf = scan(
        LINE.replace('\n', "\r\n").repeat(3).as_bytes(),
        Format::Nginx,
    );
    assert_eq!(lf.stats.parsed, 3);
    assert_eq!(crlf.stats.parsed, 3, "CRLF must not break the parse");
    assert_eq!(crlf.stats.unparsed, 0);
    assert_eq!(lf.stats.errors, crlf.stats.errors);
}

#[test]
fn a_file_without_a_trailing_newline_still_counts_its_last_line() {
    let text = LINE.repeat(2).trim_end_matches('\n').to_string();
    let scan = scan(text.as_bytes(), Format::Nginx);
    assert_eq!(scan.stats.lines, 2, "the last line is not lost");
    assert_eq!(scan.stats.parsed, 2);
}

#[test]
fn a_very_long_line_is_read_and_does_not_eat_the_next_one() {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"x".repeat(1024 * 1024).as_slice());
    bytes.extend_from_slice(b"\n");
    bytes.extend_from_slice(LINE.as_bytes());
    let scan = scan(&bytes, Format::Nginx);
    assert_eq!(scan.stats.lines, 2);
    assert_eq!(
        scan.stats.parsed, 1,
        "the real line after the junk is parsed"
    );
    assert_eq!(scan.stats.unparsed, 1);
    assert!(scan.longest_line >= 1024 * 1024);
}

#[test]
fn invalid_utf8_does_not_stop_the_scan() {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"\xff\xfe binary garbage \x80\n");
    bytes.extend_from_slice(LINE.as_bytes());
    let scan = scan(&bytes, Format::Nginx);
    assert_eq!(scan.stats.lines, 2);
    assert_eq!(scan.stats.parsed, 1);
    assert_eq!(scan.stats.unparsed, 1);
}

#[test]
fn an_empty_file_is_a_clean_zero_scan() {
    let scan = scan(b"", Format::Auto);
    assert_eq!(scan.stats.lines, 0);
    assert_eq!(scan.stats.parsed, 0);
    assert!(scan.findings.is_empty());
    assert_eq!(scan.stats.mean_latency_ms(), 0.0);
    assert_eq!(scan.stats.quantile_ms(0.95), 0.0);
}

#[test]
fn a_file_of_only_newlines_is_all_unparsed() {
    let scan = scan(b"\n\n\n\n", Format::Auto);
    assert_eq!(scan.stats.lines, 4);
    assert_eq!(scan.stats.unparsed, 4);
}

#[test]
fn odd_values_do_not_panic_and_do_not_invent_numbers() {
    let lines = [
        // Negative latency.
        "10.0.0.1 - - [10/Oct/2026:00:00:01 +0000] \"GET /a HTTP/1.1\" 200 10 \"-\" \"c\" -1.500\n",
        // Status out of range.
        "10.0.0.1 - - [10/Oct/2026:00:00:01 +0000] \"GET /a HTTP/1.1\" 9999 10 \"-\" \"c\" 0.010\n",
        // A path that is only a slash.
        "10.0.0.1 - - [10/Oct/2026:00:00:01 +0000] \"GET / HTTP/1.1\" 200 10 \"-\" \"c\" 0.010\n",
        // A year far in the future.
        "10.0.0.1 - - [10/Oct/2099:00:00:01 +0000] \"GET /a HTTP/1.1\" 200 10 \"-\" \"c\" 0.010\n",
    ];
    let scan = scan(lines.join("").as_bytes(), Format::Nginx);
    assert_eq!(scan.stats.parsed, 4, "all four are still access log lines");
    assert_eq!(
        scan.stats.errors, 0,
        "9999 is not a 5xx and must not be counted as one"
    );
    assert!(scan.stats.top_paths(4).iter().any(|(path, _)| path == "/"));
}

#[test]
fn json_with_unknown_fields_and_string_numbers_is_handled() {
    let lines = [
        r#"{"level":"warn","path":"/x","extra":{"a":1},"latency_ms":"12"}"#,
        r#"{"level":"error","path":"/y","latency":0.5}"#,
        r#"{"level":"INFO","status":204,"path":"/z","ts":1791640000}"#,
        r#"{"nothing":"useful"}"#,
        r#"[1,2,3]"#,
    ];
    let scan = scan(lines.join("\n").as_bytes(), Format::Json);
    assert_eq!(scan.stats.parsed, 4, "an array is not an event");
    assert_eq!(scan.stats.warnings, 1);
    assert_eq!(scan.stats.errors, 1, "the ERROR line counts");
    assert_eq!(scan.stats.client_errors, 0);
    // "12" as a string is not a number, so it is ignored; the only latency is
    // the 0.5 seconds on the error line, which lands in the 256 ms histogram
    // bucket (percentiles are bucket midpoints, not exact values).
    assert_eq!(scan.stats.quantile_ms(0.5), 256.0);
}
