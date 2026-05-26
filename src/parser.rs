use regex::Regex;
use std::sync::OnceLock;
use crate::model::*;

static SEVERITY_RE:    OnceLock<Regex> = OnceLock::new();
static DURATION_RE:    OnceLock<Regex> = OnceLock::new();
static AUTOVACUUM_RE:  OnceLock<Regex> = OnceLock::new();
static CHECKPOINT_RE:  OnceLock<Regex> = OnceLock::new();
static TEMPFILE_RE:    OnceLock<Regex> = OnceLock::new();
static LOCKWAIT_RE:    OnceLock<Regex> = OnceLock::new();
static LOCKTIMEOUT_RE: OnceLock<Regex> = OnceLock::new();
static DEADLOCK_RE:    OnceLock<Regex> = OnceLock::new();
static DEADLOCK_PID_RE:OnceLock<Regex> = OnceLock::new();

fn severity_re() -> &'static Regex {
    SEVERITY_RE.get_or_init(|| {
        Regex::new(r"(LOG|DEBUG|INFO|NOTICE|WARNING|ERROR|FATAL|PANIC|DETAIL):\s{2}(.+)$").unwrap()
    })
}

fn duration_re() -> &'static Regex {
    DURATION_RE.get_or_init(|| {
        Regex::new(r"duration: ([\d.]+) ms\s+statement: (.+)$").unwrap()
    })
}

fn autovacuum_re() -> &'static Regex {
    AUTOVACUUM_RE.get_or_init(|| {
        Regex::new(r#"automatic vacuum of table "([^"]+)".*elapsed: ([\d.]+) s"#).unwrap()
    })
}

fn checkpoint_re() -> &'static Regex {
    CHECKPOINT_RE.get_or_init(|| {
        Regex::new(
            r"checkpoint (starting|complete):.*write=([\d.]+) s, sync=([\d.]+) s, total=([\d.]+) s"
        ).unwrap()
    })
}

fn tempfile_re() -> &'static Regex {
    TEMPFILE_RE.get_or_init(|| {
        Regex::new(r#"temporary file: path "[^"]+", size (\d+)"#).unwrap()
    })
}

/// "process 1234 still waiting for ShareLock on transaction 5678 after 1234.567 ms"
fn lockwait_re() -> &'static Regex {
    LOCKWAIT_RE.get_or_init(|| {
        Regex::new(r"process \d+ still waiting for (\w+) on ([^\s]+) .*after ([\d.]+) ms").unwrap()
    })
}

/// "canceling statement due to lock timeout"
fn locktimeout_re() -> &'static Regex {
    LOCKTIMEOUT_RE.get_or_init(|| {
        Regex::new(r"canceling statement due to lock timeout").unwrap()
    })
}

fn deadlock_re() -> &'static Regex {
    DEADLOCK_RE.get_or_init(|| {
        Regex::new(r"deadlock detected").unwrap()
    })
}

fn deadlock_pid_re() -> &'static Regex {
    DEADLOCK_PID_RE.get_or_init(|| {
        Regex::new(r"Process (\d+):").unwrap()
    })
}

/// Parse a single log line into a LogEntry + EventKind.
/// Returns None if the line doesn't contain a recognizable severity anchor.
pub fn parse_line(raw: &str) -> Option<(LogEntry, EventKind)> {
    let caps = severity_re().captures(raw)?;
    let sev_str  = caps[1].to_string();
    let severity = LogSeverity::from(sev_str.as_str());
    let message  = caps[2].to_string();

    let entry = LogEntry {
        timestamp: None,
        pid:       None,
        user:      None,
        database:  None,
        severity,
        message: message.clone(),
        raw: raw.to_string(),
    };

    let kind = classify_message(&sev_str, &message);
    Some((entry, kind))
}

fn classify_message(severity: &str, msg: &str) -> EventKind {
    if let Some(caps) = duration_re().captures(msg) {
        let duration_ms: f64 = caps[1].parse().unwrap_or(0.0);
        let query        = caps[2].to_string();
        let fingerprint  = crate::fingerprint::normalize(&query);
        return EventKind::SlowQuery(SlowQueryEvent { duration_ms, query, fingerprint });
    }

    if let Some(caps) = autovacuum_re().captures(msg) {
        let table       = caps[1].to_string();
        let duration_ms = caps[2].parse::<f64>().unwrap_or(0.0) * 1000.0;
        return EventKind::Autovacuum(AutovacuumEvent {
            table, duration_ms, dead_tuples: None, pages_removed: None,
        });
    }

    if let Some(caps) = checkpoint_re().captures(msg) {
        let write_ms = caps[2].parse::<f64>().unwrap_or(0.0) * 1000.0;
        let sync_ms  = caps[3].parse::<f64>().unwrap_or(0.0) * 1000.0;
        let total_ms = caps[4].parse::<f64>().unwrap_or(0.0) * 1000.0;
        return EventKind::Checkpoint(CheckpointEvent {
            kind: CheckpointKind::Scheduled,
            write_time_ms: write_ms, sync_time_ms: sync_ms, total_time_ms: total_ms,
            buffers_written: 0, distance_mb: 0.0, estimate_mb: 0.0,
        });
    }

    if let Some(caps) = tempfile_re().captures(msg) {
        let size: u64 = caps[1].parse().unwrap_or(0);
        return EventKind::TempFile(TempFileEvent {
            size_bytes: size,
            query_hint: None,
            query_fingerprint: None,
        });
    }

    // lock_timeout cancellation
    if locktimeout_re().is_match(msg) {
        return EventKind::LockWait(LockWaitEvent {
            duration_ms: 0.0,
            relation: None,
            lock_type: Some("lock_timeout".to_string()),
        });
    }

    // still waiting for lock
    if let Some(caps) = lockwait_re().captures(msg) {
        let lock_type   = caps[1].to_string();
        let relation    = caps[2].to_string();
        let duration_ms = caps[3].parse().unwrap_or(0.0);
        return EventKind::LockWait(LockWaitEvent {
            duration_ms,
            relation: Some(relation),
            lock_type: Some(lock_type),
        });
    }

    // deadlock detected
    if deadlock_re().is_match(msg) {
        let pids: Vec<u32> = deadlock_pid_re()
            .captures_iter(msg)
            .filter_map(|c| c[1].parse().ok())
            .collect();
        return EventKind::Deadlock(DeadlockEvent {
            process_ids: pids,
            detail: Some(msg.to_string()),
        });
    }

    // surface ERROR / FATAL / PANIC lines that aren't already classified
    if matches!(severity, "ERROR" | "FATAL" | "PANIC") {
        return EventKind::ErrorLine(ErrorLineEvent {
            severity: severity.to_string(),
            message: msg.to_string(),
        });
    }

    EventKind::Generic
}