#![allow(dead_code)]

use chrono::NaiveDateTime;

#[derive(Debug, Clone)]
pub struct LogEntry {
    pub timestamp:     Option<NaiveDateTime>,
    pub pid:           Option<u32>,
    pub user:          Option<String>,
    pub database:      Option<String>,
    pub severity:      LogSeverity,
    pub message:       String,
    pub raw:           String,
}

#[derive(Debug, Clone)]
pub enum LogSeverity {
    Log, Debug, Info, Warning, Error, Notice, Panic, Detail, Fatal, Unknown(String),
}

impl From<&str> for LogSeverity {
    fn from(s: &str) -> Self {
        match s.to_lowercase().as_str() {
            "log" => LogSeverity::Log,
            "debug" => LogSeverity::Debug,
            "info" => LogSeverity::Info,
            "warning" => LogSeverity::Warning,
            "error" => LogSeverity::Error,
            "notice" => LogSeverity::Notice,
            "panic" => LogSeverity::Panic,
            "detail" => LogSeverity::Detail,
            "fatal" => LogSeverity::Fatal,
            other => LogSeverity::Unknown(other.to_string()),
        }
    }
}

#[derive(Debug, Clone)]
pub struct SlowQueryEvent {
    pub duration_ms:    f64,
    pub query:          String,
    pub fingerprint:    String,
}

#[derive(Debug, Clone)]
pub struct AutovacuumEvent {
    pub table:         String,          
    pub duration_ms:   f64,
    pub dead_tuples:   Option<u64>,
    pub pages_removed: Option<u64>,
}

#[derive(Debug, Clone)]
pub struct CheckpointEvent {
    pub kind:           CheckpointKind,
    pub write_time_ms:  f64,
    pub sync_time_ms:   f64,
    pub total_time_ms:  f64,
    pub buffers_written: u64,
    pub distance_mb:    f64,
    pub estimate_mb:    f64,
}

#[derive(Debug, Clone)]
pub enum CheckpointKind { Scheduled, Requested }

#[derive(Debug, Clone)]
pub struct TempFileEvent {
    pub size_bytes:       u64,
    pub query_hint:       Option<String>,
    /// Fingerprint of a slow-query event on the same PID (cross-referenced at parse time)
    pub query_fingerprint: Option<String>,
}

#[derive(Debug, Clone)]
pub struct LockWaitEvent {
    pub duration_ms: f64,
    pub relation:    Option<String>,
    pub lock_type:   Option<String>,
}

#[derive(Debug, Clone)]
pub struct DeadlockEvent {
    pub process_ids: Vec<u32>,
    pub detail:      Option<String>,
}

#[derive(Debug, Clone)]
pub struct ErrorLineEvent {
    pub severity: String,
    pub message:  String,
}

#[derive(Debug, Clone)]
pub enum EventKind {
    SlowQuery(SlowQueryEvent),
    Autovacuum(AutovacuumEvent),
    Checkpoint(CheckpointEvent),
    TempFile(TempFileEvent),
    LockWait(LockWaitEvent),
    Deadlock(DeadlockEvent),
    ErrorLine(ErrorLineEvent),
    Generic,
}