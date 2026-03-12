use anyhow::Result;
// ui.rs — Ratatui TUI: Live Feed pane, Inspector pane, status bar, search overlay.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crossterm::{
    event::{self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyModifiers},
    execute,
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};
use ratatui::{
    backend::CrosstermBackend,
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{
        Block, BorderType, Borders, Clear, List, ListItem, ListState, Paragraph, Wrap,
    },
    Frame, Terminal,
};
use regex::Regex;

use crate::parser::{Level, LogEntry};

// ─────────────────────────────────────────────────────────────────────────────
//  App State
// ─────────────────────────────────────────────────────────────────────────────

pub struct AppState {
    pub logs:           Vec<LogEntry>,
    pub list_state:     ListState,
    pub search_mode:    bool,
    pub search_query:   String,
    pub filter_regex:   Option<Regex>,
    pub filter_error:   Option<String>,
    pub paused:         bool,
    pub logs_per_sec:   f64,
    pub total_ingested: u64,
    pub file_pointer:   u64,         // bytes read so far
    pub source_label:   String,
    // Ring-buffer stats
    lps_window:         Vec<(Instant, usize)>,
}

impl AppState {
    pub fn new(source_label: String) -> Self {
        let mut ls = ListState::default();
        ls.select(None);
        Self {
            logs: Vec::new(),
            list_state: ls,
            search_mode: false,
            search_query: String::new(),
            filter_regex: None,
            filter_error: None,
            paused: false,
            logs_per_sec: 0.0,
            total_ingested: 0,
            file_pointer: 0,
            source_label,
            lps_window: Vec::new(),
        }
    }

    pub fn push(&mut self, entry: LogEntry) {
        if !self.paused {
            self.logs.push(entry);
            // Trim to 50 000 entries to cap memory
            if self.logs.len() > 50_000 {
                self.logs.drain(0..1000);
            }
        }
        self.total_ingested += 1;
        self.lps_window.push((Instant::now(), 1));
    }

    pub fn increment_last(&mut self) {
        if let Some(last) = self.logs.last_mut() {
            last.count += 1;
        }
        self.total_ingested += 1;
    }

    pub fn update_lps(&mut self) {
        let now = Instant::now();
        let cutoff = now - Duration::from_secs(1);
        self.lps_window.retain(|(t, _)| *t > cutoff);
        self.logs_per_sec = self.lps_window.iter().map(|(_, n)| *n as f64).sum();
    }

    pub fn filtered_indices(&self) -> Vec<usize> {
        match &self.filter_regex {
            None => (0..self.logs.len()).collect(),
            Some(re) => self
                .logs
                .iter()
                .enumerate()
                .filter(|(_, e)| re.is_match(&e.raw))
                .map(|(i, _)| i)
                .collect(),
        }
    }

    pub fn compile_filter(&mut self) {
        if self.search_query.is_empty() {
            self.filter_regex = None;
            self.filter_error = None;
        } else {
            match Regex::new(&self.search_query) {
                Ok(re) => {
                    self.filter_regex = Some(re);
                    self.filter_error = None;
                }
                Err(e) => {
                    self.filter_regex = None;
                    self.filter_error = Some(e.to_string());
                }
            }
        }
    }

    pub fn selected_entry(&self) -> Option<&LogEntry> {
        self.list_state.selected().and_then(|i| {
            let indices = self.filtered_indices();
            indices.get(i).and_then(|&ri| self.logs.get(ri))
        })
    }

    pub fn scroll_to_bottom(&mut self) {
        let count = self.filtered_indices().len();
        if count > 0 {
            self.list_state.select(Some(count - 1));
        }
    }

    pub fn scroll_up(&mut self) {
        let i = self.list_state.selected().unwrap_or(0);
        self.list_state.select(Some(i.saturating_sub(1)));
    }

    pub fn scroll_down(&mut self) {
        let count = self.filtered_indices().len();
        if count == 0 { return; }
        let i = self.list_state.selected().unwrap_or(0);
        self.list_state.select(Some((i + 1).min(count - 1)));
    }

    pub fn page_up(&mut self) {
        let i = self.list_state.selected().unwrap_or(0);
        self.list_state.select(Some(i.saturating_sub(20)));
    }

    pub fn page_down(&mut self) {
        let count = self.filtered_indices().len();
        if count == 0 { return; }
        let i = self.list_state.selected().unwrap_or(0);
        self.list_state.select(Some((i + 20).min(count - 1)));
    }
}

// ─────────────────────────────────────────────────────────────────────────────
//  Colour helpers
// ─────────────────────────────────────────────────────────────────────────────

fn level_color(level: &Level) -> Color {
    Color::Indexed(level.color_index())
}

const BG:         Color = Color::Rgb(12, 14, 18);
const SURFACE:    Color = Color::Rgb(20, 24, 32);
const BORDER:     Color = Color::Rgb(40, 50, 68);
const ACCENT:     Color = Color::Rgb(88, 166, 255);
const DIM:        Color = Color::Rgb(80, 90, 110);
const TEXT:       Color = Color::Rgb(200, 210, 225);
const SELECTED_BG:Color = Color::Rgb(28, 38, 58);

// ─────────────────────────────────────────────────────────────────────────────
//  Main TUI loop
// ─────────────────────────────────────────────────────────────────────────────

pub fn run_tui(state: Arc<Mutex<AppState>>) -> anyhow::Result<()> {    enable_raw_mode()?;
    let mut stdout = std::io::stdout();
    execute!(stdout, EnterAlternateScreen, EnableMouseCapture)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    let tick = Duration::from_millis(80);
    let mut last_tick = Instant::now();

    // Auto-scroll: follow tail unless user has manually scrolled up
    let mut auto_scroll = true;

    loop {
        // ── Draw ─────────────────────────────────────────────────────────────
        {
            let mut s = state.lock().unwrap();
            s.update_lps();

            if auto_scroll {
                s.scroll_to_bottom();
            }

            terminal.draw(|f| draw(f, &mut s))?;
        }

        // ── Events ───────────────────────────────────────────────────────────
        let timeout = tick.checked_sub(last_tick.elapsed()).unwrap_or_default();
        if event::poll(timeout)? {
            if let Event::Key(key) = event::read()? {
                let mut s = state.lock().unwrap();

                if s.search_mode {
                    match key.code {
                        KeyCode::Esc => {
                            s.search_mode = false;
                            s.search_query.clear();
                            s.compile_filter();
                        }
                        KeyCode::Enter => {
                            s.search_mode = false;
                            s.compile_filter();
                            auto_scroll = false;
                        }
                        KeyCode::Backspace => {
                            s.search_query.pop();
                        }
                        KeyCode::Char(c) => {
                            s.search_query.push(c);
                        }
                        _ => {}
                    }
                } else {
                    match (key.modifiers, key.code) {
                        // Quit
                        (_, KeyCode::Char('q'))
                        | (KeyModifiers::CONTROL, KeyCode::Char('c')) => break,

                        // Search
                        (_, KeyCode::Char('/')) => {
                            s.search_mode = true;
                        }

                        // Clear filter
                        (_, KeyCode::Esc) => {
                            s.search_query.clear();
                            s.compile_filter();
                            auto_scroll = true;
                        }

                        // Pause / resume
                        (_, KeyCode::Char('p')) | (_, KeyCode::Char(' ')) => {
                            s.paused = !s.paused;
                        }

                        // Navigation
                        (_, KeyCode::Up)   | (_, KeyCode::Char('k')) => {
                            auto_scroll = false;
                            s.scroll_up();
                        }
                        (_, KeyCode::Down) | (_, KeyCode::Char('j')) => {
                            s.scroll_down();
                            let count = s.filtered_indices().len();
                            auto_scroll = s.list_state.selected() == Some(count.saturating_sub(1));
                        }
                        (_, KeyCode::PageUp)   | (_, KeyCode::Char('u')) => {
                            auto_scroll = false;
                            s.page_up();
                        }
                        (_, KeyCode::PageDown) | (_, KeyCode::Char('d')) => {
                            s.page_down();
                            let count = s.filtered_indices().len();
                            auto_scroll = s.list_state.selected() == Some(count.saturating_sub(1));
                        }
                        (_, KeyCode::Char('g')) => {
                            auto_scroll = false;
                            s.list_state.select(Some(0));
                        }
                        (_, KeyCode::Char('G')) => {
                            auto_scroll = true;
                            s.scroll_to_bottom();
                        }

                        _ => {}
                    }
                }
            }
        }

        if last_tick.elapsed() >= tick {
            last_tick = Instant::now();
        }
    }

    // ── Restore terminal ──────────────────────────────────────────────────────
    disable_raw_mode()?;
    execute!(
        terminal.backend_mut(),
        LeaveAlternateScreen,
        DisableMouseCapture
    )?;
    terminal.show_cursor()?;
    Ok(())
}

// ─────────────────────────────────────────────────────────────────────────────
//  Draw
// ─────────────────────────────────────────────────────────────────────────────

fn draw(f: &mut Frame, state: &mut AppState) {
    let area = f.size();

    // Background
    f.render_widget(
        Block::default().style(Style::default().bg(BG)),
        area,
    );

    // Layout: header(1) + feed(~60%) + inspector(~30%) + statusbar(1)
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),   // header
            Constraint::Min(6),      // live feed
            Constraint::Length(12),  // inspector
            Constraint::Length(1),   // status bar
        ])
        .split(area);

    draw_header(f, state, chunks[0]);
    draw_feed(f, state, chunks[1]);
    draw_inspector(f, state, chunks[2]);
    draw_statusbar(f, state, chunks[3]);

    if state.search_mode {
        draw_search_overlay(f, state, area);
    }
}

// ── Header ────────────────────────────────────────────────────────────────────

fn draw_header(f: &mut Frame, state: &AppState, area: Rect) {
    let paused = if state.paused {
        Span::styled(" ⏸ PAUSED ", Style::default().fg(Color::Rgb(255, 200, 0)).bg(Color::Rgb(40, 30, 0)).add_modifier(Modifier::BOLD))
    } else {
        Span::styled(" ● LIVE ", Style::default().fg(Color::Rgb(80, 220, 120)).bg(Color::Rgb(0, 30, 10)).add_modifier(Modifier::BOLD))
    };

    let filter_indicator = if state.filter_regex.is_some() {
        Span::styled(
            format!("  🔍 /{}/", state.search_query),
            Style::default().fg(ACCENT).add_modifier(Modifier::ITALIC),
        )
    } else {
        Span::raw("")
    };

    let line = Line::from(vec![
        Span::styled(
            "  ▸ trace ",
            Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
        ),
        Span::styled("│ ", Style::default().fg(BORDER)),
        paused,
        filter_indicator,
        Span::styled(
            format!("  source: {}", state.source_label),
            Style::default().fg(DIM),
        ),
        Span::styled(
            "  [/ search] [p pause] [g/G top/bottom] [q quit]",
            Style::default().fg(Color::Rgb(55, 65, 85)),
        ),
    ]);

    f.render_widget(
        Paragraph::new(line).style(Style::default().bg(SURFACE)),
        area,
    );
}

// ── Live Feed ─────────────────────────────────────────────────────────────────

fn draw_feed(f: &mut Frame, state: &mut AppState, area: Rect) {
    let indices = state.filtered_indices();
    let selected = state.list_state.selected();

    let items: Vec<ListItem> = indices
        .iter()
        .map(|&i| {
            let entry = &state.logs[i];
            build_log_line(entry, false)
        })
        .collect();

    let count_label = if state.filter_regex.is_some() {
        format!(" {} / {} logs ", indices.len(), state.logs.len())
    } else {
        format!(" {} logs ", state.logs.len())
    };

    let block = Block::default()
        .title(Line::from(vec![
            Span::styled(" ╔ Live Feed", Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)),
            Span::styled(count_label, Style::default().fg(DIM)),
        ]))
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(BORDER))
        .style(Style::default().bg(BG));

    let list = List::new(items)
        .block(block)
        .highlight_style(
            Style::default()
                .bg(SELECTED_BG)
                .add_modifier(Modifier::BOLD),
        )
        .highlight_symbol("▶ ");

    f.render_stateful_widget(list, area, &mut state.list_state);
}

fn build_log_line(entry: &LogEntry, _selected: bool) -> ListItem<'static> {
    let lc = level_color(&entry.level);
    let label = entry.level.label();

    let ts = entry
        .timestamp
        .as_deref()
        .unwrap_or("--:--:--")
        .to_owned();

    // Truncate message for display
    let msg = if entry.message.len() > 200 {
        format!("{}…", &entry.message[..200])
    } else {
        entry.message.clone()
    };

    let dup = if entry.count > 1 {
        format!(" ×{}", entry.count)
    } else {
        String::new()
    };

    let line = Line::from(vec![
        Span::styled(format!(" {ts} "), Style::default().fg(DIM)),
        Span::styled(
            format!(" {label} "),
            Style::default()
                .fg(Color::Black)
                .bg(lc)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw(" "),
        Span::styled(msg, Style::default().fg(TEXT)),
        Span::styled(dup, Style::default().fg(Color::Rgb(255, 180, 50)).add_modifier(Modifier::BOLD)),
    ]);

    ListItem::new(line)
}

// ── Inspector ─────────────────────────────────────────────────────────────────

fn draw_inspector(f: &mut Frame, state: &AppState, area: Rect) {
    let content = match state.selected_entry() {
        None => vec![Line::from(Span::styled(
            "  No entry selected — use ↑↓ to navigate",
            Style::default().fg(DIM).add_modifier(Modifier::ITALIC),
        ))],
        Some(entry) => build_inspector_lines(entry),
    };

    let block = Block::default()
        .title(Line::from(vec![
            Span::styled(" ╔ Inspector", Style::default().fg(Color::Rgb(160, 200, 255)).add_modifier(Modifier::BOLD)),
            Span::styled(" (selected entry)", Style::default().fg(DIM)),
        ]))
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(BORDER))
        .style(Style::default().bg(SURFACE));

    let paragraph = Paragraph::new(content)
        .block(block)
        .wrap(Wrap { trim: false });

    f.render_widget(paragraph, area);
}

fn build_inspector_lines(entry: &LogEntry) -> Vec<Line<'static>> {
    let lc = level_color(&entry.level);
    let mut lines = vec![
        Line::from(vec![
            Span::styled("  level     ", Style::default().fg(DIM)),
            Span::styled(
                format!(" {} ", entry.level.label()),
                Style::default().fg(Color::Black).bg(lc).add_modifier(Modifier::BOLD),
            ),
            if entry.count > 1 {
                Span::styled(
                    format!("  ×{} duplicates", entry.count),
                    Style::default().fg(Color::Rgb(255, 180, 50)),
                )
            } else {
                Span::raw("")
            },
        ]),
        Line::from(vec![
            Span::styled("  timestamp ", Style::default().fg(DIM)),
            Span::styled(
                entry.timestamp.clone().unwrap_or_else(|| "—".to_owned()),
                Style::default().fg(TEXT),
            ),
        ]),
        Line::from(vec![
            Span::styled("  message   ", Style::default().fg(DIM)),
            Span::styled(entry.message.clone(), Style::default().fg(Color::Rgb(230, 240, 255))),
        ]),
    ];

    // Pretty-print JSON fields
    if let Some(val) = &entry.fields {
        lines.push(Line::from(Span::styled(
            "  ─── fields ────────────────────────────────",
            Style::default().fg(BORDER),
        )));
        flatten_json(val, "  ", &mut lines);
    } else {
        lines.push(Line::from(vec![
            Span::styled("  raw       ", Style::default().fg(DIM)),
            Span::styled(entry.raw.clone(), Style::default().fg(DIM)),
        ]));
    }

    lines
}

fn flatten_json(val: &serde_json::Value, prefix: &str, out: &mut Vec<Line<'static>>) {
    use serde_json::Value::*;
    let p = prefix.to_owned();
    match val {
        Object(map) => {
            for (k, v) in map {
                match v {
                    Object(_) | Array(_) => {
                        out.push(Line::from(vec![
                            Span::styled(format!("{p}  {k}: "), Style::default().fg(ACCENT)),
                        ]));
                        flatten_json(v, &format!("{p}  "), out);
                    }
                    _ => {
                        out.push(Line::from(vec![
                            Span::styled(format!("{p}  {k}: "), Style::default().fg(ACCENT)),
                            Span::styled(json_val_str(v), json_val_style(v)),
                        ]));
                    }
                }
            }
        }
        Array(arr) => {
            for (i, v) in arr.iter().enumerate() {
                out.push(Line::from(vec![
                    Span::styled(format!("{p}  [{i}]: "), Style::default().fg(DIM)),
                    Span::styled(json_val_str(v), json_val_style(v)),
                ]));
            }
        }
        _ => {
            out.push(Line::from(Span::styled(
                format!("{p}  {}", json_val_str(val)),
                json_val_style(val),
            )));
        }
    }
}

fn json_val_str(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::String(s) => s.clone(),
        _ => v.to_string(),
    }
}

fn json_val_style(v: &serde_json::Value) -> Style {
    match v {
        serde_json::Value::String(_) => Style::default().fg(Color::Rgb(152, 195, 121)),
        serde_json::Value::Number(_) => Style::default().fg(Color::Rgb(209, 154, 102)),
        serde_json::Value::Bool(_)   => Style::default().fg(Color::Rgb(198, 120, 221)),
        serde_json::Value::Null      => Style::default().fg(DIM).add_modifier(Modifier::ITALIC),
        _                            => Style::default().fg(TEXT),
    }
}

// ── Status bar ────────────────────────────────────────────────────────────────

fn draw_statusbar(f: &mut Frame, state: &AppState, area: Rect) {
    let lps = format!(" {:.1} logs/s", state.logs_per_sec);
    let total = format!("  total: {}  ", state.total_ingested);
    let ptr = format!("  ptr: {} bytes  ", state.file_pointer);
    let pos = if let Some(i) = state.list_state.selected() {
        format!("  [{}/{}]  ", i + 1, state.filtered_indices().len())
    } else {
        "  [—]  ".to_owned()
    };

    let line = Line::from(vec![
        Span::styled(lps,   Style::default().fg(Color::Rgb(80, 220, 120)).add_modifier(Modifier::BOLD)),
        Span::styled(total, Style::default().fg(DIM)),
        Span::styled(ptr,   Style::default().fg(DIM)),
        Span::styled(pos,   Style::default().fg(ACCENT)),
    ]);

    f.render_widget(
        Paragraph::new(line)
            .style(Style::default().bg(SURFACE))
            .alignment(Alignment::Left),
        area,
    );
}

// ── Search overlay ────────────────────────────────────────────────────────────

fn draw_search_overlay(f: &mut Frame, state: &AppState, area: Rect) {
    // Centered popup
    let popup = Rect {
        x: area.width / 4,
        y: area.height / 2 - 2,
        width: area.width / 2,
        height: 5,
    };

    f.render_widget(Clear, popup);

    let err_line = if let Some(e) = &state.filter_error {
        Line::from(Span::styled(
            format!("  ⚠ {}", &e[..e.len().min(60)]),
            Style::default().fg(Color::Rgb(255, 80, 80)),
        ))
    } else {
        Line::from(Span::styled(
            "  Enter regex — Esc to cancel, Enter to apply",
            Style::default().fg(DIM).add_modifier(Modifier::ITALIC),
        ))
    };

    let content = vec![
        Line::from(vec![
            Span::styled("  / ", Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)),
            Span::styled(state.search_query.clone(), Style::default().fg(TEXT)),
            Span::styled("█", Style::default().fg(ACCENT)), // cursor
        ]),
        err_line,
    ];

    let block = Block::default()
        .title(Span::styled(" Search / Filter (regex) ", Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)))
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(ACCENT))
        .style(Style::default().bg(Color::Rgb(16, 20, 30)));

    f.render_widget(Paragraph::new(content).block(block), popup);
}
