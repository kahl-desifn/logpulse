//! Parsers must read real lines correctly and never panic on bad ones.

use logpulse::model::Level;
use logpulse::parser::{parse_json, parse_nginx, Format};

const COMBINED: &str = r#"10.1.2.3 - - [10/Oct/2026:13:55:36 +0000] "GET /api/users?id=7 HTTP/1.1" 503 1234 "-" "curl/8.5.0" 0.250"#;

#[test]
fn a_combined_line_gives_status_path_client_and_latency() {
    let event = parse_nginx(COMBINED).expect("parsed");
    assert_eq!(event.status, Some(503));
    assert_eq!(event.bytes, Some(1234));
    assert_eq!(event.path.as_deref(), Some("/api/users?id=7"));
    assert_eq!(
        event.client.map(|ip| ip.to_string()).as_deref(),
        Some("10.1.2.3")
    );
    assert_eq!(event.latency_ms, Some(250.0));
    assert!(event.is_error());
    // 2026-10-10T13:55:36Z
    assert_eq!(event.timestamp, Some(1_791_640_536));
}

#[test]
fn a_common_line_has_no_latency_rather_than_a_guess() {
    let line = r#"10.1.2.3 - - [10/Oct/2026:13:55:36 +0000] "POST /login HTTP/1.1" 401 12"#;
    let event = parse_nginx(line).expect("parsed");
    assert_eq!(event.status, Some(401));
    assert_eq!(event.latency_ms, None);
    assert!(event.is_client_error());
    assert!(!event.is_error());
}

#[test]
fn a_json_line_gives_level_and_latency() {
    let line = r#"{"timestamp":"2026-10-10T13:55:36Z","level":"error","path":"/checkout","latency_ms":812.5,"bytes":99,"client":"192.0.2.7"}"#;
    let event = parse_json(line).expect("parsed");
    assert_eq!(event.level, Some(Level::Error));
    assert_eq!(event.latency_ms, Some(812.5));
    assert_eq!(event.path.as_deref(), Some("/checkout"));
    assert!(event.is_error(), "an ERROR level counts as an error");
    assert_eq!(event.timestamp, Some(1_791_640_536));
}

#[test]
fn garbage_returns_none_and_never_panics() {
    let bad = [
        "",
        "   ",
        "not a log line at all",
        r#"{"broken": "#,
        r#"10.1.2.3 - - [10/Oct/2026:13:55:36 +0000] "GET / HTTP/1.1" abc 1"#,
        "\u{feff}10.1.2.3 - - [10/Oct/2026:13:55:36 +0000] \"GET / HTTP/1.1\" 200 1",
    ];
    for line in bad {
        assert!(parse_nginx(line).is_none(), "nginx accepted {line:?}");
        assert!(parse_json(line).is_none(), "json accepted {line:?}");
    }
}

#[test]
fn a_bad_timestamp_keeps_the_line_but_drops_the_time() {
    // The status is still worth counting; only the time is lost, so the line
    // stays out of the per-minute buckets instead of being thrown away.
    let line = r#"10.1.2.3 - - [99/Xxx/2026:13:55:36 +0000] "GET / HTTP/1.1" 200 1"#;
    let event = parse_nginx(line).expect("status is readable");
    assert_eq!(event.status, Some(200));
    assert_eq!(event.timestamp, None);
}

#[test]
fn auto_format_picks_the_right_parser() {
    assert!(Format::Auto.parse(COMBINED).is_some());
    assert!(Format::Auto
        .parse(r#"{"level":"info","path":"/x"}"#)
        .is_some());
    assert!(Format::Auto.parse("garbage").is_none());
}
