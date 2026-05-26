use clap::{Parser, Subcommand};
use std::fs;
use std::io::{BufRead, BufReader, Seek};
use std::time::Duration;

mod model;
mod parser;
mod fingerprint;
mod aggregator;
mod report;

#[derive(Parser)]
#[command(name = "pglog-parser", about = "PostgreSQL log analyzer")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Top slow queries ranked by total duration
    SlowQueries {
        #[arg(short, long)]
        file: String,
        #[arg(short, long, default_value_t = 20)]
        top: usize,
        /// Only include queries slower than this (ms)
        #[arg(long, default_value_t = 0.0)]
        min_duration: f64,
        /// Output format: table | json
        #[arg(long, default_value = "table")]
        format: String,
        /// Tail the file and process new lines as they arrive
        #[arg(long)]
        watch: bool,
    },
    /// Autovacuum frequency per table
    Autovacuum {
        #[arg(short, long)]
        file: String,
        /// Output format: table | json
        #[arg(long, default_value = "table")]
        format: String,
        #[arg(long)]
        watch: bool,
    },
    /// Checkpoint event summary
    Checkpoints {
        #[arg(short, long)]
        file: String,
        #[arg(long, default_value = "table")]
        format: String,
        #[arg(long)]
        watch: bool,
    },
    /// Lock wait and deadlock report
    LockWaits {
        #[arg(short, long)]
        file: String,
        #[arg(long, default_value = "table")]
        format: String,
        #[arg(long)]
        watch: bool,
    },
    /// Queries generating large temp files (cross-referenced with slow queries)
    TempPressure {
        #[arg(short, long)]
        file: String,
        /// Only show temp files above this size in bytes (default: 10 MB)
        #[arg(long, default_value_t = 10_485_760)]
        threshold: u64,
        #[arg(long, default_value = "table")]
        format: String,
        #[arg(long)]
        watch: bool,
    },
    /// Error / Fatal / Panic lines grouped and counted
    Errors {
        #[arg(short, long)]
        file: String,
        #[arg(short, long, default_value_t = 30)]
        top: usize,
        #[arg(long, default_value = "table")]
        format: String,
        #[arg(long)]
        watch: bool,
    },
    /// Full report across all event types
    Report {
        #[arg(short, long)]
        file: String,
        /// Output format: table | json | markdown
        #[arg(long, default_value = "table")]
        format: String,
        #[arg(long)]
        watch: bool,
    },
    /// Search for a keyword or phrase across all log lines
    Search {
        #[arg(short, long)]
        file: String,
        /// Keyword or phrase to search for (case-insensitive)
        #[arg(short = 'q', long)]
        query: String,
        /// Only show lines matching this severity (ERROR, FATAL, LOG, …)
        #[arg(long)]
        severity: Option<String>,
        /// Maximum number of matching lines to print (0 = unlimited)
        #[arg(long, default_value_t = 0)]
        limit: usize,
        /// Output format: table | json
        #[arg(long, default_value = "table")]
        format: String,
    },
}

fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();

    match cli.command {
        Commands::SlowQueries { file, top, min_duration, format, watch } => {
            run_or_watch(watch, &file, |report| {
                let top_queries = report.top_slow_queries(top);
                crate::report::print_slow_queries(&top_queries, min_duration, &format);
            })?;
        }
        Commands::Autovacuum { file, format, watch } => {
            run_or_watch(watch, &file, |report| {
                crate::report::print_autovacuum(&report.top_autovacuum_tables(20), &format);
            })?;
        }
        Commands::Checkpoints { file, format, watch } => {
            run_or_watch(watch, &file, |report| {
                crate::report::print_checkpoints(report, &format);
            })?;
        }
        Commands::LockWaits { file, format, watch } => {
            run_or_watch(watch, &file, |report| {
                crate::report::print_lock_waits(report, &format);
            })?;
        }
        Commands::TempPressure { file, threshold, format, watch } => {
            run_or_watch(watch, &file, |report| {
                crate::report::print_temp_pressure(report, threshold, &format);
            })?;
        }
        Commands::Errors { file, top, format, watch } => {
            run_or_watch(watch, &file, |report| {
                crate::report::print_errors(report, top, &format);
            })?;
        }
        Commands::Report { file, format, watch } => {
            run_or_watch(watch, &file, |report| {
                crate::report::print_full(report, &format);
            })?;
        }
        Commands::Search { file, query, severity, limit, format } => {
            let matches = search_log(&file, &query, severity.as_deref(), limit)?;
            crate::report::print_search_results(&matches, &query, &format);
        }
    }

    Ok(())
}

/// Run once, or if watch=true tail the file and re-print on new lines.
fn run_or_watch<F>(watch: bool, file: &str, print: F) -> anyhow::Result<()>
where
    F: Fn(&aggregator::AggregatedReport),
{
    if !watch {
        let report = build_report_from_str(file)?;
        print(&report);
        return Ok(());
    }

    // --watch: read file from start, then tail for new content
    let f = fs::File::open(file)?;
    let mut reader = BufReader::new(f);
    let mut report = aggregator::AggregatedReport::default();

    // initial pass
    let mut line = String::new();
    loop {
        line.clear();
        let n = reader.read_line(&mut line)?;
        if n == 0 { break; }
        if let Some((_entry, kind)) = parser::parse_line(line.trim_end()) {
            report.ingest(&kind);
        }
    }
    print(&report);

    // tail loop
    loop {
        std::thread::sleep(Duration::from_millis(500));
        line.clear();
        let mut got_new = false;
        loop {
            line.clear();
            // If file was rotated, reopen
            let pos = reader.stream_position()?;
            let meta = fs::metadata(file)?;
            if meta.len() < pos {
                // rotation detected
                let f2 = fs::File::open(file)?;
                reader = BufReader::new(f2);
                report = aggregator::AggregatedReport::default();
            }
            let n = reader.read_line(&mut line)?;
            if n == 0 { break; }
            if let Some((_entry, kind)) = parser::parse_line(line.trim_end()) {
                report.ingest(&kind);
            }
            got_new = true;
        }
        if got_new {
            // clear screen and reprint
            print!("\x1B[2J\x1B[1;1H");
            print(&report);
        }
    }
}

/// Search raw log lines for a keyword, optionally filtered by severity.
fn search_log(
    file: &str,
    query: &str,
    severity_filter: Option<&str>,
    limit: usize,
) -> anyhow::Result<Vec<report::SearchMatch>> {
    let query_lower = query.to_lowercase();
    let sev_lower   = severity_filter.map(|s| s.to_lowercase());
    let content     = fs::read_to_string(file)?;
    let mut results = Vec::new();

    for (line_no, raw) in content.lines().enumerate() {
        if limit > 0 && results.len() >= limit { break; }

        let raw_lower = raw.to_ascii_lowercase();
        if !raw_lower.contains(&query_lower) { continue; }

        // optional severity filter
        if let Some(ref sev) = sev_lower {
            // PG format has "SEVERITY:  " somewhere in the line
            let marker = format!("{}:  ", sev);
            if !raw_lower.contains(&marker) { continue; }
        }

        let (severity, message) = if let Some((_entry, _kind)) = parser::parse_line(raw) {
            // re-capture severity + message via the same regex logic
            extract_sev_msg(raw)
        } else {
            (None, raw.to_string())
        };

        results.push(report::SearchMatch {
            line_no: line_no + 1,
            severity,
            message,
            raw: raw.to_string(),
        });
    }
    Ok(results)
}

fn extract_sev_msg(raw: &str) -> (Option<String>, String) {
    // "... SEVERITY:  message"
    for sev in &["LOG", "ERROR", "FATAL", "PANIC", "WARNING", "NOTICE", "INFO", "DEBUG", "DETAIL"] {
        let marker = format!("{}:  ", sev);
        if let Some(pos) = raw.find(&marker) {
            let msg = raw[pos + marker.len()..].to_string();
            return (Some(sev.to_string()), msg);
        }
    }
    (None, raw.to_string())
}

/// Build a report by reading the whole file at once.
fn build_report_from_str(file: &str) -> anyhow::Result<aggregator::AggregatedReport> {
    let content = fs::read_to_string(file)?;
    let mut report = aggregator::AggregatedReport::default();
    for line in content.lines() {
        if let Some((_entry, kind)) = parser::parse_line(line) {
            report.ingest(&kind);
        }
    }
    Ok(report)
}
