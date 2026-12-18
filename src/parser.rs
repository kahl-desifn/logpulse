//! Line parsers: Nginx combined/common access logs and JSON lines.
//!
//! Every parser is total: a line it does not understand returns `None` and the
//! caller counts it as unparsed. Nothing here can panic on input.

use std::net::IpAddr;

use crate::model::{Event, Level};

/// Which parser to use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// Nginx `combined` or `common` access log.
    Nginx,
    /// One JSON object per line.
    Json,
    /// Try both, cheapest first.
    Auto,
}

impl Format {
    /// Parse `line` with this format.
    #[must_use]
    pub fn parse(self, line: &str) -> Option<Event> {
        match self {
            Self::Nginx => parse_nginx(line),
            Self::Json => parse_json(line),
            Self::Auto => {
                let trimmed = line.trim_start();
                if trimmed.starts_with('{') {
                    parse_json(line).or_else(|| parse_nginx(line))
                } else {
                    parse_nginx(line).or_else(|| parse_json(line))
                }
            }
        }
    }
}

/// Parse an Nginx access log line.
///
/// Combined looks like:
/// `1.2.3.4 - - [10/Oct/2026:13:55:36 +0000] "GET /a HTTP/1.1" 200 1234 "-" "curl/8" 0.012`
/// The trailing request time is not standard; when it is missing the latency is
/// left empty rather than guessed.
#[must_use]
pub fn parse_nginx(line: &str) -> Option<Event> {
    let line = line.trim();
    let mut event = Event::empty();

    let client_end = line.find(' ')?;
    let client = line[..client_end].parse::<IpAddr>().ok()?;
    event.client = Some(client);

    let open = line.find('[')?;
    let close = line[open..].find(']')? + open;
    event.timestamp = parse_clf_time(&line[open + 1..close]);

    let quoted_start = line[close..].find('"')? + close;
    let quoted_end = line[quoted_start + 1..].find('"')? + quoted_start + 1;
    let request = &line[quoted_start + 1..quoted_end];
    if let Some(path) = request.split_whitespace().nth(1) {
        event.path = Some(path.to_string());
    }

    let mut rest = line[quoted_end + 1..].split_whitespace();
    let status = rest.next()?;
    let status = status.parse::<u16>().ok()?;
    event.status = Some(status);
    if let Some(bytes) = rest.next() {
        event.bytes = bytes.parse::<u64>().ok();
    }
    // Anything after the referrer and user agent, if present, is the request time.
    let tail: Vec<&str> = rest.collect();
    if let Some(last) = tail.last() {
        if let Ok(seconds) = last.parse::<f64>() {
            event.latency_ms = Some(seconds * 1000.0);
        }
    }
    Some(event)
}

fn parse_clf_time(text: &str) -> Option<i64> {
    // 10/Oct/2026:13:55:36 +0000
    let mut parts = text.split(['/', ':', ' ']);
    let day: i64 = parts.next()?.parse().ok()?;
    let month = match parts.next()? {
        "Jan" => 1,
        "Feb" => 2,
        "Mar" => 3,
        "Apr" => 4,
        "May" => 5,
        "Jun" => 6,
        "Jul" => 7,
        "Aug" => 8,
        "Sep" => 9,
        "Oct" => 10,
        "Nov" => 11,
        "Dec" => 12,
        _ => return None,
    };
    let year: i64 = parts.next()?.parse().ok()?;
    let hour: i64 = parts.next()?.parse().ok()?;
    let minute: i64 = parts.next()?.parse().ok()?;
    let second: i64 = parts.next()?.parse().ok()?;
    Some(days_from_civil(year, month, day) * 86_400 + hour * 3600 + minute * 60 + second)
}

/// Days since 1970-01-01 for a civil date, after Howard Hinnant's algorithm.
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let year_of_era = year - era * 400;
    let month_index = (month + 9) % 12;
    let day_of_year = (153 * month_index + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

/// Parse one JSON object per line.
#[must_use]
pub fn parse_json(line: &str) -> Option<Event> {
    let value: serde_json::Value = serde_json::from_str(line.trim()).ok()?;
    let object = value.as_object()?;
    let mut event = Event::empty();

    event.status = object
        .get("status")
        .and_then(serde_json::Value::as_u64)
        .and_then(|status| u16::try_from(status).ok());
    event.bytes = object.get("bytes").and_then(serde_json::Value::as_u64);
    event.path = object
        .get("path")
        .or_else(|| object.get("url"))
        .or_else(|| object.get("request"))
        .and_then(serde_json::Value::as_str)
        .map(ToString::to_string);
    event.latency_ms = object
        .get("latency_ms")
        .or_else(|| object.get("duration_ms"))
        .or_else(|| object.get("elapsed"))
        .and_then(serde_json::Value::as_f64)
        .or_else(|| {
            object
                .get("latency")
                .and_then(serde_json::Value::as_f64)
                .map(|seconds| seconds * 1000.0)
        });
    event.level = object
        .get("level")
        .or_else(|| object.get("severity"))
        .and_then(serde_json::Value::as_str)
        .and_then(Level::parse);
    event.client = object
        .get("client")
        .or_else(|| object.get("remote_addr"))
        .and_then(serde_json::Value::as_str)
        .and_then(|text| text.parse::<IpAddr>().ok());
    event.timestamp = object
        .get("timestamp")
        .or_else(|| object.get("time"))
        .or_else(|| object.get("ts"))
        .and_then(timestamp_seconds);
    Some(event)
}

fn timestamp_seconds(value: &serde_json::Value) -> Option<i64> {
    if let Some(number) = value.as_i64() {
        // A value this large is milliseconds.
        return Some(if number > 100_000_000_000 {
            number / 1000
        } else {
            number
        });
    }
    let text = value.as_str()?;
    // 2026-10-10T13:55:36Z or with an offset; the date part is what buckets need.
    let date = text.get(0..10)?;
    let mut parts = date.split('-');
    let year: i64 = parts.next()?.parse().ok()?;
    let month: i64 = parts.next()?.parse().ok()?;
    let day: i64 = parts.next()?.parse().ok()?;
    let time = text.get(11..19).unwrap_or("00:00:00");
    let mut clock = time.split(':');
    let hour: i64 = clock.next().and_then(|v| v.parse().ok()).unwrap_or(0);
    let minute: i64 = clock.next().and_then(|v| v.parse().ok()).unwrap_or(0);
    let second: i64 = clock.next().and_then(|v| v.parse().ok()).unwrap_or(0);
    Some(days_from_civil(year, month, day) * 86_400 + hour * 3600 + minute * 60 + second)
}
