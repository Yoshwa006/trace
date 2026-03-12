// main.rs — trace: smart real-time log aggregator TUI
//
// Usage:
//   trace --file app.log
//   cat app.log | trace
//   kubectl logs -f pod | trace
//   trace --file app.log --no-tail

mod parser;
mod ui;

use std::{
    io::{self, BufRead},
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};

use anyhow::{Context, Result};
use clap::Parser;
use tokio::{
    fs::File,
    io::{AsyncBufReadExt, BufReader},
    sync::mpsc,
    task,
    time::sleep,
};

use parser::{Deduplicator, parse_line};
use ui::AppState;

// ─────────────────────────────────────────────────────────────────────────────
//  CLI
// ─────────────────────────────────────────────────────────────────────────────

/// trace — real-time log aggregator TUI
///
/// Examples:
///   trace -f app.log
///   kubectl logs -f pod | trace
///   cat huge.log | trace --no-tail
#[derive(Parser, Debug)]
#[command(author, version, about, long_about = None)]
struct Args {
    /// Log file to read (omit to read from stdin)
    #[arg(short, long, value_name = "FILE")]
    file: Option<PathBuf>,

    /// Follow mode: continue tailing new lines (like tail -f)
    /// Enabled by default; use --no-tail to disable
    #[arg(long, default_value_t = true, action = clap::ArgAction::Set)]
    tail: bool,

    /// Maximum number of log entries to keep in memory
    #[arg(long, default_value_t = 50_000)]
    max_entries: usize,
}

// ─────────────────────────────────────────────────────────────────────────────
//  Entry point
// ─────────────────────────────────────────────────────────────────────────────

#[tokio::main]
async fn main() -> Result<()> {
    let args = Args::parse();

    let source_label = args
        .file
        .as_ref()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "stdin".to_string());

    let state = Arc::new(Mutex::new(AppState::new(source_label)));

    // ── Channel for ingested lines ────────────────────────────────────────────
    let (tx, mut rx) = mpsc::channel::<String>(8192);

    // ── Ingestion task ────────────────────────────────────────────────────────
    let file_path = args.file.clone();
    let tail_mode = args.tail;

    task::spawn(async move {
        if let Some(path) = file_path {
            if let Err(e) = ingest_file(path, tail_mode, tx).await {
                eprintln!("ingest error: {e}");
            }
        } else {
            if let Err(e) = ingest_stdin(tx).await {
                eprintln!("ingest error: {e}");
            }
        }
    });

    // ── State updater task ────────────────────────────────────────────────────
    let state_writer = Arc::clone(&state);
    task::spawn(async move {
        let mut dedup = Deduplicator::new();
        while let Some(line) = rx.recv().await {
            let entry = parse_line(&line);
            let mut s = state_writer.lock().unwrap();
            if dedup.is_duplicate(&entry) {
                s.increment_last();
            } else {
                s.push(entry);
            }
        }
    });

    // ── SIGINT handler: restore terminal before exit ───────────────────────────
    let state_sigint = Arc::clone(&state);
    ctrlc::set_handler(move || {
        // Attempt graceful TUI teardown — then exit
        let _ = crossterm::terminal::disable_raw_mode();
        let _ = crossterm::execute!(
            std::io::stdout(),
            crossterm::terminal::LeaveAlternateScreen,
            crossterm::event::DisableMouseCapture,
        );
        println!("\ntrace: interrupted");
        std::process::exit(0);
    })
    .context("failed to set Ctrl-C handler")?;

    // ── Run TUI (blocking, on current thread) ─────────────────────────────────
    // We spawn it as a blocking task so the tokio runtime is still alive
    let state_tui = Arc::clone(&state);
    task::spawn_blocking(move || {
        ui::run_tui(state_tui)
    })
    .await??;

    Ok(())
}

// ─────────────────────────────────────────────────────────────────────────────
//  Ingestion: file (with optional tail)
// ─────────────────────────────────────────────────────────────────────────────

async fn ingest_file(
    path: PathBuf,
    tail: bool,
    tx: mpsc::Sender<String>,
) -> Result<()> {
    let file = File::open(&path)
        .await
        .with_context(|| format!("cannot open '{}'", path.display()))?;

    let mut reader = BufReader::new(file);
    let mut line = String::new();

    loop {
        match reader.read_line(&mut line).await? {
            0 => {
                // EOF
                if tail {
                    // Poll every 100 ms for new content
                    sleep(Duration::from_millis(100)).await;
                } else {
                    break;
                }
            }
            _ => {
                let trimmed = line.trim_end_matches('\n').trim_end_matches('\r').to_owned();
                if !trimmed.is_empty() {
                    if tx.send(trimmed).await.is_err() {
                        break; // receiver dropped → TUI exited
                    }
                }
                line.clear();
            }
        }
    }
    Ok(())
}

// ─────────────────────────────────────────────────────────────────────────────
//  Ingestion: stdin (blocking reader in a spawn_blocking)
// ─────────────────────────────────────────────────────────────────────────────

async fn ingest_stdin(tx: mpsc::Sender<String>) -> Result<()> {
    task::spawn_blocking(move || {
        let stdin = io::stdin();
        for line in stdin.lock().lines() {
            match line {
                Ok(l) if !l.is_empty() => {
                    if tx.blocking_send(l).is_err() {
                        break;
                    }
                }
                Ok(_) => {}
                Err(_) => break,
            }
        }
    })
    .await?;
    Ok(())
}
