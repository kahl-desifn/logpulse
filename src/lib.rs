//! logpulse: stream a log file, keep bounded statistics, and flag anomalies.
//!
//! The file is never loaded into memory: one line is parsed at a time and only
//! counters, fixed-size histograms and a bounded set of heavy hitters survive.

#![deny(missing_docs)]
#![warn(clippy::pedantic)]

pub mod anomaly;
pub mod model;
pub mod parser;
pub mod stats;
pub mod stream;
pub mod tui;
