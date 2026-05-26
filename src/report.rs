use crate::aggregator::{AggregatedReport, QueryStats};

// ── Search ────────────────────────────────────────────────────────────────────

pub struct SearchMatch {
    pub line_no:  usize,
    pub severity: Option<String>,
    pub message:  String,
    #[allow(dead_code)]
    pub raw:      String,
}

pub fn print_search_results(matches: &[SearchMatch], query: &str, format: &str) {
    if format == "json" {
        let v: Vec<serde_json::Value> = matches.iter().map(|m| serde_json::json!({
            "line":     m.line_no,
            "severity": m.severity,
            "message":  m.message,
        })).collect();
        println!("{}", serde_json::to_string_pretty(&serde_json::json!({
            "query":   query,
            "count":   matches.len(),
            "results": v,
        })).unwrap());
        return;
    }

    println!("Search: {:?}  ({} match{})\n", query, matches.len(),
        if matches.len() == 1 { "" } else { "es" });

    if matches.is_empty() {
        println!("No matching lines found.");
        return;
    }

    println!("{:>7}  {:<8}  {}", "Line", "Severity", "Message");
    println!("{}", "-".repeat(100));
    for m in matches {
        println!("{:>7}  {:<8}  {}",
            m.line_no,
            m.severity.as_deref().unwrap_or("-"),
            truncate(&m.message, 88));
    }
}

// ── Slow queries ─────────────────────────────────────────────────────────────

pub fn print_slow_queries(queries: &[&QueryStats], min_duration: f64, format: &str) {
    let filtered: Vec<&&QueryStats> = queries
        .iter()
        .filter(|q| q.total_ms >= min_duration)
        .collect();

    if format == "json" {
        let v: Vec<serde_json::Value> = filtered.iter().map(|q| serde_json::json!({
            "fingerprint": q.fingerprint,
            "calls":       q.call_count,
            "total_ms":    q.total_ms,
            "max_ms":      q.max_ms,
            "min_ms":      q.min_ms,
            "example":     q.example_query,
        })).collect();
        println!("{}", serde_json::to_string_pretty(&v).unwrap());
        return;
    }

    if filtered.is_empty() {
        println!("No slow queries found.");
        return;
    }

    println!(
        "{:<60}  {:>8}  {:>12}  {:>10}  {:>10}",
        "Fingerprint", "Calls", "Total(ms)", "Max(ms)", "Min(ms)"
    );
    println!("{}", "-".repeat(108));
    for q in filtered {
        println!(
            "{:<60}  {:>8}  {:>12.1}  {:>10.1}  {:>10.1}",
            truncate(&q.fingerprint, 60),
            q.call_count,
            q.total_ms,
            q.max_ms,
            q.min_ms,
        );
    }
}

// ── Autovacuum ────────────────────────────────────────────────────────────────

pub fn print_autovacuum(tables: &[(&String, &u64)], format: &str) {
    if format == "json" {
        let v: Vec<serde_json::Value> = tables.iter()
            .map(|(t, c)| serde_json::json!({ "table": t, "count": c }))
            .collect();
        println!("{}", serde_json::to_string_pretty(&v).unwrap());
        return;
    }
    if tables.is_empty() {
        println!("No autovacuum events found.");
        return;
    }
    println!("{:<50}  {:>10}", "Table", "Count");
    println!("{}", "-".repeat(62));
    for (table, count) in tables {
        println!("{:<50}  {:>10}", table, count);
    }
}

// ── Checkpoints ───────────────────────────────────────────────────────────────

pub fn print_checkpoints(report: &AggregatedReport, format: &str) {
    if format == "json" {
        let avg = if report.checkpoint_count > 0 {
            report.checkpoint_total_ms / report.checkpoint_count as f64
        } else { 0.0 };
        println!("{}", serde_json::to_string_pretty(&serde_json::json!({
            "count":    report.checkpoint_count,
            "total_ms": report.checkpoint_total_ms,
            "avg_ms":   avg,
        })).unwrap());
        return;
    }
    println!("Checkpoint events:  {}", report.checkpoint_count);
    println!("Total time (ms):    {:.1}", report.checkpoint_total_ms);
    if report.checkpoint_count > 0 {
        println!(
            "Avg time (ms):      {:.1}",
            report.checkpoint_total_ms / report.checkpoint_count as f64
        );
    }
}

// ── Lock waits ────────────────────────────────────────────────────────────────

pub fn print_lock_waits(report: &AggregatedReport, format: &str) {
    let waits = report.top_lock_waits(50);

    if format == "json" {
        let v: Vec<serde_json::Value> = waits.iter().map(|w| serde_json::json!({
            "relation":  w.relation,
            "lock_type": w.lock_type,
            "count":     w.count,
            "total_ms":  w.total_ms,
            "max_ms":    w.max_ms,
        })).collect();
        println!("{}", serde_json::to_string_pretty(&serde_json::json!({
            "lock_waits":    v,
            "deadlocks":     report.deadlock_count,
            "deadlock_details": &report.deadlock_details,
        })).unwrap());
        return;
    }

    println!("=== Lock Waits ===");
    if waits.is_empty() {
        println!("  (none)");
    } else {
        println!("{:<40}  {:<16}  {:>8}  {:>10}  {:>10}",
            "Relation", "LockType", "Count", "Total(ms)", "Max(ms)");
        println!("{}", "-".repeat(92));
        for w in &waits {
            println!("{:<40}  {:<16}  {:>8}  {:>10.1}  {:>10.1}",
                w.relation.as_deref().unwrap_or("-"),
                w.lock_type.as_deref().unwrap_or("-"),
                w.count, w.total_ms, w.max_ms);
        }
    }

    println!("\n=== Deadlocks ===");
    println!("  Total: {}", report.deadlock_count);
    for (i, d) in report.deadlock_details.iter().take(5).enumerate() {
        println!("  [{}] {}", i + 1, truncate(d, 120));
    }
}

// ── Temp pressure ─────────────────────────────────────────────────────────────

pub fn print_temp_pressure(report: &AggregatedReport, threshold: u64, format: &str) {
    let files = report.temp_files_above(threshold);

    if format == "json" {
        let v: Vec<serde_json::Value> = files.iter().map(|t| serde_json::json!({
            "size_bytes":        t.total_bytes,
            "size_mb":           t.total_bytes as f64 / 1_048_576.0,
            "query_fingerprint": t.query_fingerprint,
        })).collect();
        println!("{}", serde_json::to_string_pretty(&serde_json::json!({
            "threshold_bytes": threshold,
            "total_temp_files": report.temp_file_count,
            "total_temp_bytes": report.temp_file_total_bytes,
            "above_threshold":  v,
        })).unwrap());
        return;
    }

    println!("Total temp files: {}  (total bytes: {})",
        report.temp_file_count, report.temp_file_total_bytes);
    println!("Threshold: {} bytes ({:.1} MB)\n", threshold, threshold as f64 / 1_048_576.0);

    if files.is_empty() {
        println!("No temp files above threshold.");
        return;
    }

    println!("{:>14}  {:>10}  {:<60}", "Bytes", "MB", "QueryFingerprint");
    println!("{}", "-".repeat(90));
    for t in &files {
        println!("{:>14}  {:>10.2}  {:<60}",
            t.total_bytes,
            t.total_bytes as f64 / 1_048_576.0,
            t.query_fingerprint.as_deref().unwrap_or("(no cross-reference)"));
    }
}

// ── Errors ────────────────────────────────────────────────────────────────────

pub fn print_errors(report: &AggregatedReport, top: usize, format: &str) {
    let errors = report.top_errors(top);

    if format == "json" {
        let v: Vec<serde_json::Value> = errors.iter().map(|e| serde_json::json!({
            "severity": e.severity,
            "count":    e.count,
            "examples": e.examples,
        })).collect();
        println!("{}", serde_json::to_string_pretty(&v).unwrap());
        return;
    }

    if errors.is_empty() {
        println!("No ERROR/FATAL/PANIC lines found.");
        return;
    }

    println!("{:<8}  {:>8}  {}", "Severity", "Count", "Message");
    println!("{}", "-".repeat(100));
    for e in &errors {
        let example = e.examples.first().map(|s| s.as_str()).unwrap_or("");
        println!("{:<8}  {:>8}  {}", e.severity, e.count, truncate(example, 80));
    }
}

// ── Full report ───────────────────────────────────────────────────────────────

pub fn print_full(report: &AggregatedReport, format: &str) {
    match format {
        "json"     => print_full_json(report),
        "markdown" => print_full_markdown(report),
        _          => print_full_table(report),
    }
}

fn print_full_table(report: &AggregatedReport) {
    println!("============== Slow Queries ==============");
    print_slow_queries(&report.top_slow_queries(20), 0.0, "table");

    println!("\n============== Autovacuum ==============");
    print_autovacuum(&report.top_autovacuum_tables(20), "table");

    println!("\n============== Checkpoints ==============");
    print_checkpoints(report, "table");

    println!("\n============== Lock Waits / Deadlocks ==============");
    print_lock_waits(report, "table");

    println!("\n============== Temp File Pressure ==============");
    print_temp_pressure(report, 10_485_760, "table");

    println!("\n============== Errors ==============");
    print_errors(report, 20, "table");
}

fn print_full_json(report: &AggregatedReport) {
    let slow: Vec<serde_json::Value> = report.top_slow_queries(20).iter().map(|q| serde_json::json!({
        "fingerprint": q.fingerprint, "calls": q.call_count,
        "total_ms": q.total_ms, "max_ms": q.max_ms, "min_ms": q.min_ms,
    })).collect();
    let av: Vec<serde_json::Value> = report.top_autovacuum_tables(20).iter()
        .map(|(t, c)| serde_json::json!({ "table": t, "count": c })).collect();
    let lw: Vec<serde_json::Value> = report.top_lock_waits(50).iter().map(|w| serde_json::json!({
        "relation": w.relation, "lock_type": w.lock_type,
        "count": w.count, "total_ms": w.total_ms, "max_ms": w.max_ms,
    })).collect();
    let errs: Vec<serde_json::Value> = report.top_errors(30).iter().map(|e| serde_json::json!({
        "severity": e.severity, "count": e.count, "examples": e.examples,
    })).collect();
    let out = serde_json::json!({
        "slow_queries": slow,
        "autovacuum":   av,
        "checkpoints":  { "count": report.checkpoint_count, "total_ms": report.checkpoint_total_ms },
        "lock_waits":   lw,
        "deadlocks":    report.deadlock_count,
        "temp_files":   { "count": report.temp_file_count, "total_bytes": report.temp_file_total_bytes },
        "errors":       errs,
    });
    println!("{}", serde_json::to_string_pretty(&out).unwrap());
}

fn print_full_markdown(report: &AggregatedReport) {
    println!("## Slow Queries\n");
    println!("| Fingerprint | Calls | Total(ms) | Max(ms) | Min(ms) |");
    println!("|---|---|---|---|---|");
    for q in report.top_slow_queries(20) {
        println!("| {} | {} | {:.1} | {:.1} | {:.1} |",
            truncate(&q.fingerprint, 60), q.call_count, q.total_ms, q.max_ms, q.min_ms);
    }

    println!("\n## Autovacuum\n");
    println!("| Table | Count |");
    println!("|---|---|");
    for (t, c) in report.top_autovacuum_tables(20) {
        println!("| {} | {} |", t, c);
    }

    println!("\n## Checkpoints\n");
    println!("- Events: {}", report.checkpoint_count);
    println!("- Total time (ms): {:.1}", report.checkpoint_total_ms);

    println!("\n## Lock Waits\n");
    println!("| Relation | LockType | Count | Total(ms) | Max(ms) |");
    println!("|---|---|---|---|---|");
    for w in report.top_lock_waits(20) {
        println!("| {} | {} | {} | {:.1} | {:.1} |",
            w.relation.as_deref().unwrap_or("-"),
            w.lock_type.as_deref().unwrap_or("-"),
            w.count, w.total_ms, w.max_ms);
    }

    println!("\n## Deadlocks\n");
    println!("- Total: {}", report.deadlock_count);

    println!("\n## Temp Files\n");
    println!("- Count: {}", report.temp_file_count);
    println!("- Total bytes: {}", report.temp_file_total_bytes);

    println!("\n## Errors\n");
    println!("| Severity | Count | Message |");
    println!("|---|---|---|");
    for e in report.top_errors(20) {
        let ex = e.examples.first().map(|s| s.as_str()).unwrap_or("");
        println!("| {} | {} | {} |", e.severity, e.count, truncate(ex, 80));
    }
}

fn truncate(s: &str, max: usize) -> String {
    if s.len() <= max {
        s.to_string()
    } else {
        format!("{}…", &s[..max.saturating_sub(1)])
    }
}
