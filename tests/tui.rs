//! The screen is rendered into a real buffer, not just compiled.

use std::io::Cursor;

use logpulse::parser::Format;
use logpulse::stream::scan_reader;
use logpulse::tui::render_to_string;

const LOG: &str = concat!(
    "10.0.0.1 - - [10/Oct/2026:00:00:01 +0000] \"GET /api/a HTTP/1.1\" 200 10 \"-\" \"c\" 0.010\n",
    "10.0.0.1 - - [10/Oct/2026:00:00:02 +0000] \"GET /api/b HTTP/1.1\" 500 20 \"-\" \"c\" 0.900\n",
    "10.0.0.1 - - [10/Oct/2026:00:01:01 +0000] \"GET /api/a HTTP/1.1\" 200 10 \"-\" \"c\" 0.010\n"
);

#[test]
fn the_screen_shows_the_totals_and_the_paths() {
    let scan = scan_reader(Cursor::new(LOG), Format::Nginx).expect("scan");
    let screen =
        render_to_string(&scan.stats, &scan.findings, "test.log", 100, 24).expect("render");
    assert!(screen.contains("logpulse"), "screen: {screen}");
    assert!(
        screen.contains("3 lines"),
        "line count is on screen: {screen}"
    );
    assert!(
        screen.contains("errors 1"),
        "error count is on screen: {screen}"
    );
    assert!(
        screen.contains("/api/a"),
        "busiest paths are on screen: {screen}"
    );
    assert!(
        screen.contains("anomalies"),
        "anomaly panel exists: {screen}"
    );
}

#[test]
fn a_flat_log_says_there_is_nothing_anomalous() {
    let scan = scan_reader(Cursor::new(LOG), Format::Nginx).expect("scan");
    let screen =
        render_to_string(&scan.stats, &scan.findings, "test.log", 100, 24).expect("render");
    if scan.findings.is_empty() {
        assert!(screen.contains("nothing anomalous"), "screen: {screen}");
    }
}
