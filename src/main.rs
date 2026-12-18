//! Command line entry point.

use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand, ValueEnum};

use logpulse::parser::Format;
use logpulse::stream;
use logpulse::tui;

#[derive(Parser)]
#[command(
    name = "logpulse",
    version,
    about = "Stream JSON or Nginx logs, keep bounded statistics, flag anomalies"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Print totals and latency percentiles, then exit
    Stats {
        /// Log file to read
        file: PathBuf,
        /// Log format
        #[arg(long, value_enum, default_value_t = FormatArg::Auto)]
        format: FormatArg,
        /// Also print peak memory use, from /proc
        #[arg(long)]
        report_rss: bool,
        /// Also print every per-minute bucket
        #[arg(long)]
        minutes: bool,
    },
    /// Print the flagged minutes, then exit
    Detect {
        /// Log file to read
        file: PathBuf,
        /// Log format
        #[arg(long, value_enum, default_value_t = FormatArg::Auto)]
        format: FormatArg,
        /// Exit non-zero when anything was flagged
        #[arg(long)]
        fail_on_finding: bool,
    },
    /// Open the interactive view
    View {
        /// Log file to read
        file: PathBuf,
        /// Log format
        #[arg(long, value_enum, default_value_t = FormatArg::Auto)]
        format: FormatArg,
    },
    /// Render the view once into plain text, without taking over the terminal
    Print {
        /// Log file to read
        file: PathBuf,
        /// Log format
        #[arg(long, value_enum, default_value_t = FormatArg::Auto)]
        format: FormatArg,
    },
}

#[derive(Clone, Copy, ValueEnum)]
enum FormatArg {
    Auto,
    Nginx,
    Json,
}

impl From<FormatArg> for Format {
    fn from(value: FormatArg) -> Self {
        match value {
            FormatArg::Auto => Self::Auto,
            FormatArg::Nginx => Self::Nginx,
            FormatArg::Json => Self::Json,
        }
    }
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(code) => code,
        Err(err) => {
            eprintln!("logpulse: {err:#}");
            ExitCode::from(2)
        }
    }
}

fn run(cli: Cli) -> Result<ExitCode> {
    match cli.command {
        Command::Stats {
            file,
            format,
            report_rss,
            minutes,
        } => {
            let scan = stream::scan(&file, format.into())?;
            let stats = &scan.stats;
            println!("file: {}", file.display());
            println!("lines: {}", stats.lines);
            println!("parsed: {}", stats.parsed);
            println!("unparsed: {}", stats.unparsed);
            println!("errors: {}", stats.errors);
            println!("client_errors: {}", stats.client_errors);
            println!("warnings: {}", stats.warnings);
            println!("bytes: {}", stats.bytes);
            println!("latency_mean_ms: {:.2}", stats.mean_latency_ms());
            println!("latency_p50_ms: {:.0}", stats.quantile_ms(0.50));
            println!("latency_p95_ms: {:.0}", stats.quantile_ms(0.95));
            println!("latency_p99_ms: {:.0}", stats.quantile_ms(0.99));
            println!("minutes: {}", stats.minutes.len());
            println!("longest_line_bytes: {}", scan.longest_line);
            if minutes {
                println!("minute\tcount\terrors\tmean_ms\tmax_ms");
                for minute in &stats.minutes {
                    println!(
                        "{}\t{}\t{}\t{:.1}\t{:.1}",
                        minute.start,
                        minute.count,
                        minute.errors,
                        minute.mean_latency_ms(),
                        minute.max_latency_ms
                    );
                }
            }
            if report_rss {
                match stream::peak_rss_kb() {
                    Some(kb) => println!("peak_rss_kb: {kb}"),
                    None => println!("peak_rss_kb: unknown"),
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        Command::Detect {
            file,
            format,
            fail_on_finding,
        } => {
            let scan = stream::scan(&file, format.into())?;
            if scan.findings.is_empty() {
                println!("no anomalies in {} minutes", scan.stats.minutes.len());
            }
            for finding in &scan.findings {
                println!(
                    "{}\t{}\t{}\t{:.2}",
                    finding.start,
                    finding.kind.label(),
                    finding.detail,
                    finding.score
                );
            }
            if fail_on_finding && !scan.findings.is_empty() {
                return Ok(ExitCode::from(1));
            }
            Ok(ExitCode::SUCCESS)
        }
        Command::View { file, format } => {
            tui::run(&file, format.into())
                .with_context(|| format!("viewing {}", file.display()))?;
            Ok(ExitCode::SUCCESS)
        }
        Command::Print { file, format } => {
            let scan = stream::scan(&file, format.into())?;
            let screen = tui::render_to_string(
                &scan.stats,
                &scan.findings,
                &file.display().to_string(),
                100,
                24,
            )?;
            println!("{screen}");
            Ok(ExitCode::SUCCESS)
        }
    }
}
