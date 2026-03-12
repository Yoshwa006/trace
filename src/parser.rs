// parser.rs — Log parsing: JSON and plaintext, with deduplication and level detection.

use chrono::{DateTime, Local};
use serde_json::Value;
use std::borrow::Cow;

// ─────────────────────────────────────────────────────────────────────────────
//  Log Level
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Level {
    Trace,
    Debug,
    Info,
    Warn,
    Error,
    Fatal,
    Unknown,
}

impl Level {
    pub fn from_str(s: &str) -> Self {
        match s.to_uppercase().as_str() {
            "TRACE"               => Level::Trace,
            "DEBUG"               => Level::Debug,
            "INFO" | "NOTICE"     => Level::Info,
            "WARN" | "WARNING"    => Level::Warn,
            "ERROR" | "ERR"       => Level::Error,
            "FATAL" | "CRITICAL"  => Level::Fatal,
            _                     => Level::Unknown,
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Level::Trace   => "TRACE",
            Level::Debug   => "DEBUG",
            Level::Info    => " INFO",
            Level::Warn    => " WARN",
            Level::Error   => "ERROR",
            Level::Fatal   => "FATAL",
            Level::Unknown => "  ???",
        }
    }

    /// ANSI colour index for ratatui Color::Indexed
    pub fn color_index(&self) -> u8 {
        match self {
            Level::Trace   => 244, // grey
            Level::Debug   => 75,  // steel blue
            Level::Info    => 114, // soft green
            Level::Warn    => 220, // amber
            Level::Error   => 203, // salmon red
            Level::Fatal   => 197, // hot pink/red
            Level::Unknown => 250, // light grey
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────────
//  Log Entry
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Debug, Clone)]
pub struct LogEntry {
    pub raw:       String,
    pub level:     Level,
    pub timestamp: Option<String>,
    pub message:   String,
    pub fields:    Option<Value>,   // full parsed JSON if available
    pub count:     usize,           // deduplication counter
    pub received:  DateTime<Local>,
}

impl LogEntry {
    /// Fingerprint used for deduplication (level + message, ignoring timestamp).
    pub fn fingerprint(&self) -> String {
        format!("{:?}::{}", self.level, self.message)
    }
}

// ─────────────────────────────────────────────────────────────────────────────
//  Parser
// ─────────────────────────────────────────────────────────────────────────────

pub fn parse_line(raw: &str) -> LogEntry {
    let trimmed = raw.trim();

    // Try JSON first
    if trimmed.starts_with('{') {
        if let Ok(val) = serde_json::from_str::<Value>(trimmed) {
            return parse_json(raw.to_owned(), val);
        }
    }

    parse_plaintext(raw.to_owned())
}

// ── JSON parsing ──────────────────────────────────────────────────────────────

fn parse_json(raw: String, val: Value) -> LogEntry {
    let level = extract_level(&val);
    let timestamp = extract_timestamp(&val);
    let message = extract_message(&val);

    LogEntry {
        raw,
        level,
        timestamp,
        message,
        fields: Some(val),
        count: 1,
        received: Local::now(),
    }
}

fn extract_level(val: &Value) -> Level {
    // Common field names for log level
    for key in &["level", "lvl", "severity", "log_level", "loglevel"] {
        if let Some(v) = val.get(key) {
            let s = match v {
                Value::String(s) => Cow::Borrowed(s.as_str()),
                Value::Number(n) => Cow::Owned(level_from_number(n.as_i64().unwrap_or(0))),
                _ => continue,
            };
            return Level::from_str(&s);
        }
    }
    Level::Unknown
}

fn level_from_number(n: i64) -> String {
    // Bunyan / pino numeric levels
    match n {
        10 => "TRACE",
        20 => "DEBUG",
        30 => "INFO",
        40 => "WARN",
        50 => "ERROR",
        60 => "FATAL",
        _ => "UNKNOWN",
    }
    .to_owned()
}

fn extract_timestamp(val: &Value) -> Option<String> {
    for key in &["time", "timestamp", "ts", "@timestamp", "datetime", "date"] {
        if let Some(v) = val.get(key) {
            let s = match v {
                Value::String(s) => s.clone(),
                Value::Number(n) => format!("{}", n),
                _ => continue,
            };
            // Truncate to HH:MM:SS if ISO8601
            let display = if s.len() >= 19 { s[11..19].to_owned() } else { s };
            return Some(display);
        }
    }
    None
}

fn extract_message(val: &Value) -> String {
    for key in &["msg", "message", "text", "body", "log", "event"] {
        if let Some(Value::String(s)) = val.get(key) {
            return s.clone();
        }
    }
    // Fallback: compact-print the whole value minus common meta fields
    val.to_string()
}

// ── Plaintext parsing ─────────────────────────────────────────────────────────

fn parse_plaintext(raw: String) -> LogEntry {
    let upper = raw.to_uppercase();

    // Detect level by scanning the line
    let level = if upper.contains("FATAL") || upper.contains("CRITICAL") {
        Level::Fatal
    } else if upper.contains("ERROR") || upper.contains(" ERR ") {
        Level::Error
    } else if upper.contains("WARN") {
        Level::Warn
    } else if upper.contains("INFO") {
        Level::Info
    } else if upper.contains("DEBUG") {
        Level::Debug
    } else if upper.contains("TRACE") {
        Level::Trace
    } else {
        Level::Unknown
    };

    // Try to extract a timestamp at the start (simple heuristic)
    let (timestamp, message) = extract_plaintext_ts(&raw);

    LogEntry {
        raw,
        level,
        timestamp,
        message,
        fields: None,
        count: 1,
        received: Local::now(),
    }
}

fn extract_plaintext_ts(s: &str) -> (Option<String>, String) {
    // Match HH:MM:SS or HH:MM:SS.mmm at the start, possibly after a date
    let bytes = s.as_bytes();
    // Look for pattern XX:XX:XX
    for i in 0..s.len().saturating_sub(8) {
        if bytes[i+2] == b':' && bytes[i+5] == b':' {
            if bytes[i..i+2].iter().all(|b| b.is_ascii_digit())
                && bytes[i+3..i+5].iter().all(|b| b.is_ascii_digit())
                && bytes[i+6..i+8].iter().all(|b| b.is_ascii_digit())
            {
                let ts = s[i..i+8].to_owned();
                let rest = s[i+8..].trim_start_matches(|c: char| !c.is_alphanumeric());
                return (Some(ts), rest.to_owned());
            }
        }
    }
    (None, s.to_owned())
}

// ─────────────────────────────────────────────────────────────────────────────
//  Deduplication
// ─────────────────────────────────────────────────────────────────────────────

pub struct Deduplicator {
    last_fingerprint: Option<String>,
}

impl Deduplicator {
    pub fn new() -> Self {
        Self { last_fingerprint: None }
    }

    /// Returns `true` if this entry is a duplicate of the previous one.
    /// Caller should increment `prev.count` instead of pushing a new entry.
    pub fn is_duplicate(&mut self, entry: &LogEntry) -> bool {
        let fp = entry.fingerprint();
        if self.last_fingerprint.as_deref() == Some(&fp) {
            true
        } else {
            self.last_fingerprint = Some(fp);
            false
        }
    }
}
