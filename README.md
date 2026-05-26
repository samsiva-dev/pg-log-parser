# pg-log-parser

> A fast, Rust-based PostgreSQL log analyzer for spotting slow queries, lock contention, checkpoint pressure, autovacuum activity, temp-file usage, and errors — with table, JSON, and Markdown output, plus live `--watch` tailing.

![build](https://img.shields.io/github/actions/workflow/status/samsiva-dev/pg-log-parser/rust.yml?branch=main)
![rust](https://img.shields.io/badge/rust-edition%202024-orange)
![license](https://img.shields.io/badge/license-MIT-blue)

![demo](output_demo.svg)

---

## Table of Contents

- [Features](#features)
- [Installation](#installation)
- [Quick Start](#quick-start)
- [Commands](#commands)
- [Output Formats](#output-formats)
- [Supported Log Format](#supported-log-format)
- [Query Fingerprinting](#query-fingerprinting)
- [Real-time Monitoring](#real-time-monitoring)
- [Project Layout](#project-layout)
- [Development & CI](#development--ci)
- [License](#license)

---

## Features

- **Slow queries** — ranked by total execution time, grouped by normalized fingerprint, with call count and min/max/total duration.
- **Autovacuum activity** — per-table frequency from `automatic vacuum of table ...` lines.
- **Checkpoints** — event count plus aggregated write / sync / total time and averages.
- **Lock waits & deadlocks** — grouped by relation and lock type, with deadlock detection and process IDs.
- **Temp-file pressure** — temp files above a configurable size threshold (default 10 MB), cross-referenced with slow queries when possible.
- **Errors / Fatals / Panics** — grouped and counted, with example messages.
- **Full report** — every event type in one pass, in table, JSON, or Markdown.
- **Search** — case-insensitive keyword search, with optional severity filter and result limit.
- **Live `--watch`** — tails the log file, handles log rotation automatically, refreshes every 500 ms.
- **Zero runtime dependencies** — a single statically-linked binary.

---

## Installation

**Prerequisites:** Rust toolchain (uses `edition = "2024"`, so a recent stable `rustc` is required).

```sh
git clone https://github.com/samsiva-dev/pg-log-parser.git
cd pg-log-parser
cargo build --release

# binary lives at:
./target/release/pglog-parser
```

Optional alias for development:

```sh
alias pglog='cargo run --release --'
```

---

## Quick Start

```sh
# Full report against the bundled sample log
cargo run -- report -f sample.log

# Top 10 slowest query fingerprints
cargo run -- slow-queries -f sample.log --top 10

# Tail a production log and stream a live full report
cargo run -- report -f /var/log/postgresql/postgresql.log --watch
```

---

## Commands

All commands accept `-f, --file <FILE>` (required) and `--format <table|json>` (the `report` command additionally supports `markdown`). All commands except `search` accept `--watch`.

### `slow-queries`

Ranks queries by total execution time, grouped by fingerprint.

| Flag | Default | Description |
|---|---|---|
| `--top <N>` | `20` | Number of fingerprints to display |
| `--min-duration <MS>` | `0.0` | Filter out queries faster than this |

```sh
cargo run -- slow-queries -f sample.log --top 10 --min-duration 1000
```

### `autovacuum`

Reports autovacuum events per table.

```sh
cargo run -- autovacuum -f sample.log --format json
```

### `checkpoints`

Counts checkpoint events and aggregates write / sync / total time.

```sh
cargo run -- checkpoints -f sample.log
```

### `lock-waits`

Lock-wait events grouped by relation and lock type, plus lock-timeout cancellations and deadlock detection.

```sh
cargo run -- lock-waits -f sample.log
```

### `temp-pressure`

Temp files created during query execution, filtered by size.

| Flag | Default | Description |
|---|---|---|
| `--threshold <BYTES>` | `10485760` (10 MB) | Only show temp files at or above this size |

```sh
cargo run -- temp-pressure -f sample.log --threshold 52428800  # 50 MB
```

### `errors`

Groups ERROR / FATAL / PANIC lines, deduplicating by the first 120 characters of the message.

| Flag | Default | Description |
|---|---|---|
| `--top <N>` | `30` | Number of error patterns to display |

```sh
cargo run -- errors -f sample.log --top 15
```

### `report`

Runs every analyzer and produces a combined report.

| Flag | Default | Description |
|---|---|---|
| `--format <FORMAT>` | `table` | One of `table`, `json`, `markdown` |

```sh
cargo run -- report -f sample.log --format markdown > report.md
```

### `search`

Case-insensitive keyword search across all log lines. Does **not** support `--watch`.

| Flag | Default | Description |
|---|---|---|
| `-q, --query <QUERY>` | *(required)* | Phrase to match (case-insensitive) |
| `--severity <SEV>` | *(any)* | Restrict to a severity (`ERROR`, `FATAL`, `LOG`, ...) |
| `--limit <N>` | `0` (unlimited) | Maximum matches to display |

```sh
cargo run -- search -f sample.log -q "deadlock detected"
cargo run -- search -f sample.log -q "connection" --severity ERROR --limit 50
```

---

## Output Formats

| Format | Where | Best for |
|---|---|---|
| `table` | all commands | Reading in a terminal |
| `json` | all commands | Piping into `jq`, dashboards, alerting |
| `markdown` | `report` only | Pasting into GitHub issues, runbooks, wikis |

---

## Supported Log Format

The parser expects standard PostgreSQL server logs with severity markers (`LOG`, `ERROR`, `FATAL`, `PANIC`, `WARNING`, `NOTICE`, `INFO`, `DETAIL`, `DEBUG`). Lines without a severity marker are skipped.

Recognized events:

- **Duration** — `duration: 5234.112 ms  statement: SELECT ...`
- **Autovacuum** — `automatic vacuum of table "schema.table": ...`
- **Checkpoint** — `checkpoint starting: ...` / `checkpoint complete: ... write=X s, sync=Y s, total=Z s`
- **Temp file** — `temporary file: path "...", size NNNN`
- **Lock wait** — `process NNNN still waiting for LOCKTYPE on RELATION after XXX ms`
- **Lock timeout** — `canceling statement due to lock timeout`
- **Deadlock** — `deadlock detected`

Sample lines:

```text
2026-05-26 00:01:00.003 IST [2981] LOG:  checkpoint starting: time
2026-05-26 00:05:12.344 IST [3102] postgres@appdb LOG:  duration: 5234.112 ms  statement: SELECT ...
2026-05-26 00:07:44.901 IST [3210] ERROR:  deadlock detected
```

---

## Query Fingerprinting

To group identical queries that differ only in literals, every statement is normalized before aggregation:

- String and numeric literals → `$?`
- `IN (?, ?, ?, ...)` → `IN (...)`
- Whitespace collapsed; converted to uppercase

This lets `slow-queries` report a single row for thousands of equivalent statements with different parameters. Implementation: [`src/fingerprint.rs`](src/fingerprint.rs).

---

## Real-time Monitoring

`--watch` tails the log file, polling every 500 ms. It detects log rotation by watching for the file shrinking and re-opens automatically. The terminal is cleared between refreshes.

```sh
cargo run -- slow-queries -f /var/log/postgresql/postgresql.log --watch
```

`search` is the only subcommand that does not support `--watch`.

---

## Project Layout

```
pg-log-parser/
├── src/
│   ├── main.rs         # CLI entry point & subcommand routing
│   ├── parser.rs       # Regex-based line classification
│   ├── model.rs        # LogEntry / EventKind data structures
│   ├── aggregator.rs   # Stats aggregation, sorting, top-N filtering
│   ├── report.rs       # Table / JSON / Markdown output
│   └── fingerprint.rs  # Query normalization
├── sample.log          # Example PostgreSQL log
├── output_demo.svg     # Terminal demo image used in this README
└── .github/workflows/rust.yml
```

---

## Development & CI

```sh
cargo build
cargo test
cargo run -- report -f sample.log
```

CI runs `cargo build --verbose` and `cargo test --verbose` on `ubuntu-latest` for every push and pull request to `main` (`.github/workflows/rust.yml`).

---

## License

MIT. 