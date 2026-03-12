# trace 🔍

A production-grade, real-time **log aggregator TUI** written in Rust.

Reads from `stdin` or a file, parses JSON and plaintext logs, and presents them in a fast, navigable terminal dashboard with syntax highlighting, regex filtering, and a JSON inspector.

```
┌─ trace ──────────────────────────────────────────────────────────────────────┐
│  ● LIVE  source: app.log                                                      │
├─ Live Feed  (1 247 logs) ─────────────────────────────────────────────────────┤
│  12:04:01  INFO   Server started on :8080                                     │
│  12:04:02  DEBUG  Accepting connection from 10.0.0.5                          │
│▶ 12:04:05  ERROR  Database pool exhausted                            ×3       │
│  12:04:06  WARN   Retry attempt 1/5                                           │
├─ Inspector (selected entry) ──────────────────────────────────────────────────┤
│  level      ERROR  ×3 duplicates                                              │
│  timestamp  12:04:05                                                          │
│  message    Database pool exhausted                                           │
│  ─── fields ──────────────────────────────────────────────────────────────── │
│    service:  api-gateway                                                      │
│    pool_size: 10                                                              │
│    waited_ms: 5432                                                            │
├───────────────────────────────────────────────────────────────────────────────┤
│  12.3 logs/s  total: 1247  ptr: 84 320 bytes  [1247/1247]                    │
└───────────────────────────────────────────────────────────────────────────────┘
```

---

## Features

| Feature | Detail |
|---|---|
| **JSON + Plaintext** | Auto-detects format per line; supports bunyan, pino, logrus, zap, and plain syslog |
| **Level highlighting** | TRACE / DEBUG / INFO / WARN / ERROR / FATAL with distinct colours |
| **Deduplication** | Consecutive identical lines collapsed with `×N` counter |
| **Regex filter** | Press `/` to type a live regex filter; `Esc` to clear |
| **JSON Inspector** | Bottom pane shows the selected entry as a pretty-printed key-value tree |
| **Tail mode** | Default: follows new lines like `tail -f`; disable with `--no-tail` |
| **Async ingestion** | `tokio`-based reader keeps UI responsive under log bursts |
| **Graceful SIGINT** | Ctrl-C always restores terminal state |

---

## Installation

```bash
git clone https://github.com/YOUR/trace
cd trace
cargo build --release
# Binary: ./target/release/trace

# Optional: install globally
sudo cp target/release/trace /usr/local/bin/
```

---

## Usage

```bash
# Tail a file (default)
trace --file app.log

# Pipe from any command
kubectl logs -f my-pod | trace
docker logs -f container | trace
journalctl -f | trace

# Read entire file (no tail)
trace --file app.log --no-tail

# Stdin, explicit
cat big.log | trace
```

---

## Keyboard Shortcuts

| Key | Action |
|---|---|
| `↑` / `k` | Scroll up |
| `↓` / `j` | Scroll down |
| `PgUp` / `u` | Page up |
| `PgDn` / `d` | Page down |
| `g` | Jump to top |
| `G` | Jump to bottom (resume auto-scroll) |
| `/` | Open search / filter (regex) |
| `Esc` | Clear filter / exit search |
| `p` / `Space` | Pause / resume ingestion |
| `q` / `Ctrl-C` | Quit |

---

## Supported JSON formats

| Format | Libraries / Tools |
|---|---|
| `{"level":"info","msg":"...","time":"..."}` | logrus, zap |
| `{"level":30,"msg":"...","time":1234567890}` | pino, bunyan (numeric level) |
| `{"severity":"ERROR","message":"...","@timestamp":"..."}` | Elasticsearch ECS |
| `{"log_level":"WARN","body":"..."}` | OpenTelemetry |

---

## Project Structure

```
trace/
├── Cargo.toml
└── src/
    ├── main.rs     CLI parsing, tokio runtime, ingestion tasks
    ├── parser.rs   Log parsing (JSON + plaintext), deduplication
    └── ui.rs       Ratatui TUI: feed, inspector, status bar, search
```

---

## Performance

- Zero-copy string slicing where possible (`Cow<str>`)
- Async `BufReader` for file ingestion — non-blocking even at 100k lines/sec
- Ring-capped in-memory store (default 50 000 entries)
- TUI redraws at 80 ms tick — negligible CPU when idle
