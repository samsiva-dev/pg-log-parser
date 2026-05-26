#![allow(dead_code)]
use std::collections::HashMap;
use crate::model::{EventKind, SlowQueryEvent, AutovacuumEvent};

#[derive(Debug, Default)]
pub struct QueryStats {
    pub fingerprint:    String,
    pub call_count:     u64,
    pub total_ms:       f64,
    pub max_ms:         f64,
    pub min_ms:         f64,
    pub example_query:  String,
}

#[derive(Debug, Default, Clone)]
pub struct LockWaitStats {
    pub count:       u64,
    pub total_ms:    f64,
    pub max_ms:      f64,
    /// Most recent relation seen
    pub relation:    Option<String>,
    pub lock_type:   Option<String>,
}

#[derive(Debug, Default, Clone)]
pub struct TempFileStat {
    pub count:             u64,
    pub total_bytes:       u64,
    pub max_bytes:         u64,
    /// Cross-referenced slow-query fingerprint, if any
    pub query_fingerprint: Option<String>,
}

#[derive(Debug, Default, Clone)]
pub struct ErrorStat {
    pub severity: String,
    pub count:    u64,
    pub examples: Vec<String>,
}

#[derive(Debug, Default)]
pub struct AggregatedReport {
    pub slow_queries:           HashMap<String, QueryStats>,
    pub autovacuum_counts:      HashMap<String, u64>,
    pub checkpoint_total_ms:    f64,
    pub checkpoint_count:       u64,
    pub temp_file_count:        u64,
    pub temp_file_total_bytes:  u64,
    pub temp_files:             Vec<TempFileStat>,
    /// lock waits keyed by relation (or "lock_timeout" sentinel)
    pub lock_waits:             HashMap<String, LockWaitStats>,
    pub deadlock_count:         u64,
    pub deadlock_details:       Vec<String>,
    /// errors keyed by message (first 120 chars) to deduplicate
    pub errors:                 HashMap<String, ErrorStat>,
}

impl AggregatedReport {
    pub fn ingest(&mut self, kind: &EventKind) {
        match kind {
            EventKind::SlowQuery(e)  => self.ingest_slow_query(e),
            EventKind::Autovacuum(e) => self.ingest_autovacuum(e),
            EventKind::Checkpoint(e) => {
                self.checkpoint_total_ms += e.total_time_ms;
                self.checkpoint_count += 1;
            },
            EventKind::TempFile(e) => {
                self.temp_file_count += 1;
                self.temp_file_total_bytes += e.size_bytes;
                self.temp_files.push(TempFileStat {
                    count: 1,
                    total_bytes: e.size_bytes,
                    max_bytes: e.size_bytes,
                    query_fingerprint: e.query_fingerprint.clone(),
                });
            },
            EventKind::LockWait(e) => {
                let key = e.relation.clone()
                    .unwrap_or_else(|| e.lock_type.clone().unwrap_or_else(|| "unknown".to_string()));
                let stats = self.lock_waits.entry(key.clone()).or_insert_with(|| LockWaitStats {
                    relation:  e.relation.clone(),
                    lock_type: e.lock_type.clone(),
                    ..Default::default()
                });
                stats.count    += 1;
                stats.total_ms += e.duration_ms;
                if e.duration_ms > stats.max_ms { stats.max_ms = e.duration_ms; }
            },
            EventKind::Deadlock(e) => {
                self.deadlock_count += 1;
                if let Some(d) = &e.detail {
                    self.deadlock_details.push(d.clone());
                }
            },
            EventKind::ErrorLine(e) => {
                let key = truncate_key(&e.message, 120);
                let stat = self.errors.entry(key).or_insert_with(|| ErrorStat {
                    severity: e.severity.clone(),
                    count: 0,
                    examples: Vec::new(),
                });
                stat.count += 1;
                if stat.examples.len() < 3 {
                    stat.examples.push(e.message.clone());
                }
            },
            EventKind::Generic => {},
        }
    }

    fn ingest_slow_query(&mut self, e: &SlowQueryEvent) {
        let stats = self.slow_queries
            .entry(e.fingerprint.clone())
            .or_insert_with(|| QueryStats {
                fingerprint:   e.fingerprint.clone(),
                min_ms:        f64::MAX,
                example_query: e.query.clone(),
                ..Default::default()
            });

        stats.call_count += 1;
        stats.total_ms   += e.duration_ms;
        if e.duration_ms > stats.max_ms { stats.max_ms = e.duration_ms; }
        if e.duration_ms < stats.min_ms { stats.min_ms = e.duration_ms; }
    }

    fn ingest_autovacuum(&mut self, e: &AutovacuumEvent) {
        *self.autovacuum_counts.entry(e.table.clone()).or_insert(0) += 1;
    }

    /// Return slow queries sorted by total_ms descending
    pub fn top_slow_queries(&self, n: usize) -> Vec<&QueryStats> {
        let mut v: Vec<&QueryStats> = self.slow_queries.values().collect();
        v.sort_by(|a, b| b.total_ms.partial_cmp(&a.total_ms).unwrap());
        v.into_iter().take(n).collect()
    }

    /// Return autovacuum tables sorted by frequency descending
    pub fn top_autovacuum_tables(&self, n: usize) -> Vec<(&String, &u64)> {
        let mut v: Vec<(&String, &u64)> = self.autovacuum_counts.iter().collect();
        v.sort_by(|a, b| b.1.cmp(a.1));
        v.into_iter().take(n).collect()
    }

    /// Return lock-wait relations sorted by count descending
    pub fn top_lock_waits(&self, n: usize) -> Vec<&LockWaitStats> {
        let mut v: Vec<&LockWaitStats> = self.lock_waits.values().collect();
        v.sort_by(|a, b| b.count.cmp(&a.count));
        v.into_iter().take(n).collect()
    }

    /// Return temp files above a byte threshold, sorted by size desc
    pub fn temp_files_above(&self, threshold_bytes: u64) -> Vec<&TempFileStat> {
        let mut v: Vec<&TempFileStat> = self.temp_files.iter()
            .filter(|t| t.total_bytes >= threshold_bytes)
            .collect();
        v.sort_by(|a, b| b.total_bytes.cmp(&a.total_bytes));
        v
    }

    /// Return errors sorted by count descending
    pub fn top_errors(&self, n: usize) -> Vec<&ErrorStat> {
        let mut v: Vec<&ErrorStat> = self.errors.values().collect();
        v.sort_by(|a, b| b.count.cmp(&a.count));
        v.into_iter().take(n).collect()
    }
}

fn truncate_key(s: &str, max: usize) -> String {
    if s.len() <= max { s.to_string() } else { s[..max].to_string() }
}