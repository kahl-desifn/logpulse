//! The terminal UI: totals, a latency histogram, the busiest paths and the
//! flagged minutes on one screen.

use std::io::Write;
use std::path::Path;

use anyhow::Result;
use crossterm::event::{self, Event as KeyEvent, KeyCode};
use crossterm::execute;
use crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen,
};
use ratatui::backend::CrosstermBackend;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph};
use ratatui::{Frame, Terminal};

use crate::anomaly::Finding;
use crate::parser::Format;
use crate::stats::Stats;
use crate::stream;

/// Draw one screen of results. Kept free of terminal setup so a test can render
/// it into a `TestBackend`.
pub fn draw(frame: &mut Frame, stats: &Stats, findings: &[Finding], title: &str) {
    let area = frame.area();
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Length(8),
            Constraint::Min(5),
        ])
        .split(area);

    let header = Paragraph::new(Line::from(vec![
        Span::styled("logpulse ", Style::default().add_modifier(Modifier::BOLD)),
        Span::raw(format!("{title}  ")),
        Span::raw(format!(
            "{} lines, {} parsed, {} unparsed",
            stats.lines, stats.parsed, stats.unparsed
        )),
    ]))
    .block(Block::default().borders(Borders::ALL).title("scan"));
    frame.render_widget(header, rows[0]);

    let summary = Paragraph::new(vec![
        Line::from(format!(
            "errors {}  client errors {}  warnings {}  bytes {}",
            stats.errors, stats.client_errors, stats.warnings, stats.bytes
        )),
        Line::from(format!(
            "latency mean {:.1} ms  p50 {:.0} ms  p95 {:.0} ms  p99 {:.0} ms",
            stats.mean_latency_ms(),
            stats.quantile_ms(0.50),
            stats.quantile_ms(0.95),
            stats.quantile_ms(0.99)
        )),
        Line::from(format!("histogram {}", sparkline(&stats.histogram))),
    ])
    .block(Block::default().borders(Borders::ALL).title("totals"));
    frame.render_widget(summary, rows[1]);

    let columns = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(45), Constraint::Percentage(55)])
        .split(rows[2]);

    let mut path_lines = Vec::new();
    for (path, count) in stats.top_paths(8) {
        path_lines.push(Line::from(format!("{count:>8}  {path}")));
    }
    if path_lines.is_empty() {
        path_lines.push(Line::from("no paths in this log"));
    }
    frame.render_widget(
        Paragraph::new(path_lines).block(
            Block::default()
                .borders(Borders::ALL)
                .title("busiest paths"),
        ),
        columns[0],
    );

    let mut finding_lines = Vec::new();
    for finding in findings.iter().take(6) {
        finding_lines.push(Line::from(Span::styled(
            format!(
                "{}  {}  {}",
                clock(finding.start),
                finding.kind.label(),
                finding.detail
            ),
            Style::default().fg(Color::Red),
        )));
    }
    if finding_lines.is_empty() {
        finding_lines.push(Line::from("nothing anomalous in the scanned minutes"));
    }
    frame.render_widget(
        Paragraph::new(finding_lines)
            .block(Block::default().borders(Borders::ALL).title("anomalies")),
        columns[1],
    );
}

/// Run the interactive view until `q` is pressed.
///
/// # Errors
///
/// Returns an error when the file cannot be scanned or the terminal fails.
pub fn run(path: &Path, format: Format) -> Result<()> {
    let scan = stream::scan(path, format)?;
    enable_raw_mode()?;
    let mut stdout = std::io::stdout();
    execute!(stdout, EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;
    let title = path.display().to_string();

    let result = loop {
        terminal.draw(|frame| draw(frame, &scan.stats, &scan.findings, &title))?;
        if let KeyEvent::Key(key) = event::read()? {
            if matches!(key.code, KeyCode::Char('q') | KeyCode::Esc) {
                break Ok(());
            }
        }
    };

    disable_raw_mode()?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen)?;
    terminal.show_cursor()?;
    std::io::stdout().flush()?;
    result
}

fn sparkline(histogram: &[u64]) -> String {
    let blocks = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
    let max = histogram.iter().copied().max().unwrap_or(0);
    if max == 0 {
        return String::new();
    }
    histogram
        .iter()
        .map(|count| {
            let index = usize::try_from(*count * (blocks.len() as u64 - 1) / max).unwrap_or(0);
            blocks[index.min(blocks.len() - 1)]
        })
        .collect()
}

fn clock(seconds: i64) -> String {
    let seconds_of_day = seconds.rem_euclid(86_400);
    format!(
        "{:02}:{:02}",
        seconds_of_day / 3600,
        (seconds_of_day % 3600) / 60
    )
}

/// Render the screen into a fixed-size buffer, for tests and for `--print`.
///
/// # Errors
///
/// Returns an error when the terminal backend cannot be created or drawn.
pub fn render_to_string(
    stats: &Stats,
    findings: &[Finding],
    title: &str,
    width: u16,
    height: u16,
) -> Result<String> {
    let backend = ratatui::backend::TestBackend::new(width, height);
    let mut terminal = Terminal::new(backend)?;
    terminal.draw(|frame| draw(frame, stats, findings, title))?;
    let buffer = terminal.backend().buffer();
    let mut out = String::new();
    for y in 0..buffer.area.height {
        for x in 0..buffer.area.width {
            out.push_str(buffer[(x, y)].symbol());
        }
        out.push('\n');
    }
    Ok(out)
}

/// Empty area helper kept for layout tests.
#[must_use]
pub fn empty_area(width: u16, height: u16) -> Rect {
    Rect::new(0, 0, width, height)
}
