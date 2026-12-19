//! One parsed log line.

use std::net::IpAddr;

/// Severity as far as the line says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    /// Debug or trace.
    Debug,
    /// Informational.
    Info,
    /// Warning.
    Warn,
    /// Error or fatal.
    Error,
}

impl Level {
    /// Read a level out of a JSON field, if it is one we know.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "debug" | "trace" => Some(Self::Debug),
            "info" | "notice" => Some(Self::Info),
            "warn" | "warning" => Some(Self::Warn),
            "error" | "err" | "fatal" | "critical" | "crit" | "alert" | "emerg" => {
                Some(Self::Error)
            }
            _ => None,
        }
    }

    /// Short label used in the UI.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Debug => "DEBUG",
            Self::Info => "INFO",
            Self::Warn => "WARN",
            Self::Error => "ERROR",
        }
    }
}

/// One log line, whatever format it came from.
#[derive(Debug, Clone, PartialEq)]
pub struct Event {
    /// Seconds since the Unix epoch, when the line carries a time.
    pub timestamp: Option<i64>,
    /// HTTP status, for access logs.
    pub status: Option<u16>,
    /// Request duration in milliseconds, when the line reports one.
    pub latency_ms: Option<f64>,
    /// Request path or message identifier.
    pub path: Option<String>,
    /// Response size in bytes.
    pub bytes: Option<u64>,
    /// Client address.
    pub client: Option<IpAddr>,
    /// Level, for application logs.
    pub level: Option<Level>,
}

impl Event {
    /// An empty event, for parsers to fill in.
    #[must_use]
    pub fn empty() -> Self {
        Self {
            timestamp: None,
            status: None,
            latency_ms: None,
            path: None,
            bytes: None,
            client: None,
            level: None,
        }
    }

    /// Whether this line counts as a server error.
    ///
    /// Only a real 5xx counts: a status outside 100-599 is a broken log line,
    /// not a server error, and counting it as one would invent outages.
    #[must_use]
    pub fn is_error(&self) -> bool {
        self.status
            .is_some_and(|status| (500..=599).contains(&status))
            || self.level == Some(Level::Error)
    }

    /// Whether this line counts as a client error.
    #[must_use]
    pub fn is_client_error(&self) -> bool {
        self.status
            .is_some_and(|status| (400..500).contains(&status))
    }
}
