//! Mouse support: click targets registered during render, event dispatch,
//! preview text selection, and clipboard copy.
//!
//! Renderers call `app.hit(rect, Target)` for every clickable region. Regions
//! registered later are drawn on top, so the dispatcher searches the list in
//! reverse and the topmost region wins. Most targets map onto an existing
//! keypress, which is queued and replayed through the normal key handler so
//! mouse and keyboard always behave identically.

use std::collections::VecDeque;
use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crossterm::event::{
    DisableMouseCapture, EnableMouseCapture, KeyCode, KeyEvent, KeyModifiers, MouseButton,
    MouseEvent, MouseEventKind,
};
use ratatui::layout::{Position, Rect};
use ratatui::text::Span;
use unicode_width::UnicodeWidthChar;

use crate::app::{App, ExcludeFocus, FbColorSpan};

/// Whether mouse capture is on for this session (from `settings.mouse_enabled`).
static MOUSE_ON: AtomicBool = AtomicBool::new(false);

const DOUBLE_CLICK: Duration = Duration::from_millis(400);
const WHEEL_LINES: usize = 3;

pub fn set_enabled(on: bool) {
    MOUSE_ON.store(on, Ordering::Relaxed);
}

/// Turn mouse capture on (if enabled). Call after (re-)entering the alternate screen.
pub fn capture<W: Write>(w: &mut W) {
    if MOUSE_ON.load(Ordering::Relaxed) {
        let _ = crossterm::execute!(w, EnableMouseCapture);
    }
}

/// Turn mouse capture off. Call before handing the terminal to an editor or exiting.
pub fn release<W: Write>(w: &mut W) {
    let _ = crossterm::execute!(w, DisableMouseCapture);
}

// ── Targets ───────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq)]
pub enum Target {
    /// Replay this key through the normal key handler.
    Key(KeyCode, KeyModifiers),
    /// Swallow the click (modal body with nothing clickable underneath).
    Absorb,
    ResultRow(usize),
    /// Search text box; `x0` is the screen column of the first query character.
    SearchInput { x0: u16 },
    OpenFileBrowser,
    SettingsTab(usize),
    SettingsRow(usize),
    LocationRow(usize),
    LocationToggle(usize),
    LocationPickerRow(usize),
    InfoTab(usize),
    FbLeftPane,
    FbMiddlePane,
    FbMiddleRow(usize),
    FbRightDirPane,
    /// Row in the right pane when it lists a folder.
    FbRightRow(usize),
    FbPreview,
    FormField(usize),
    FormSave,
    ExclLeftPane,
    ExclLeftRow(usize),
    ExclRightPane,
    ExclRightRow(usize),
}

pub fn key(code: KeyCode) -> Target {
    Target::Key(code, KeyModifiers::NONE)
}

pub fn ctrl(c: char) -> Target {
    Target::Key(KeyCode::Char(c), KeyModifiers::CONTROL)
}

/// Geometry of the file preview as last rendered, used to map mouse cells to text.
#[derive(Debug, Clone, Copy, Default)]
pub struct PreviewGeom {
    /// Text cells only (excludes the scrollbar column).
    pub rect: Rect,
    /// First display row shown at `rect.y`.
    pub scroll: usize,
    pub total_rows: usize,
}

/// Selection in the file preview, in display-row / cell-column coordinates.
#[derive(Debug, Clone, PartialEq)]
pub struct PreviewSel {
    pub path: String,
    pub wrap: bool,
    pub anchor: (usize, usize),
    pub head: (usize, usize),
}

impl PreviewSel {
    /// (start, end) ordered, inclusive.
    pub fn range(&self) -> ((usize, usize), (usize, usize)) {
        if self.anchor <= self.head { (self.anchor, self.head) } else { (self.head, self.anchor) }
    }
    pub fn contains(&self, row: usize, col: usize) -> bool {
        let (s, e) = self.range();
        (row, col) >= s && (row, col) <= e
    }
}

#[derive(Default)]
pub struct MouseState {
    pub pending_keys: VecDeque<KeyEvent>,
    last_click: Option<(Instant, u16, u16)>,
    /// True while the left button is held after pressing inside the preview.
    selecting: bool,
    /// True once the pointer moved during the current preview press.
    dragged: bool,
    /// Short confirmation shown in the corner ("Copied …").
    pub toast: Option<(String, Instant)>,
}

impl App {
    /// Register a clickable region for the frame being drawn.
    pub fn hit(&self, rect: Rect, target: Target) {
        if rect.width > 0 && rect.height > 0 {
            self.hits.borrow_mut().push((rect, target));
        }
    }

    /// Register click targets for groups of spans laid out left-to-right from (x, y).
    /// `groups` = (first span index, last span index inclusive, target).
    pub fn hit_spans(&self, x: u16, y: u16, max_x: u16, spans: &[Span], groups: &[(usize, usize, Target)]) {
        let mut starts = Vec::with_capacity(spans.len() + 1);
        let mut cx = x as u32;
        for s in spans {
            starts.push(cx);
            cx += s.width() as u32;
        }
        starts.push(cx);
        for (a, b, t) in groups {
            if *b >= spans.len() { continue; }
            let x0 = starts[*a].min(max_x as u32);
            let x1 = starts[*b + 1].min(max_x as u32);
            if x1 > x0 {
                self.hit(Rect::new(x0 as u16, y, (x1 - x0) as u16, 1), t.clone());
            }
        }
    }

    fn hit_at(&self, col: u16, row: u16) -> Option<(Rect, Target)> {
        let p = Position::new(col, row);
        self.hits.borrow().iter().rev().find(|(r, _)| r.contains(p)).cloned()
    }

    pub fn push_key(&mut self, code: KeyCode, mods: KeyModifiers) {
        self.mouse.pending_keys.push_back(KeyEvent::new(code, mods));
    }

    pub fn toast(&mut self, msg: impl Into<String>) {
        self.mouse.toast = Some((msg.into(), Instant::now()));
    }
}

// ── Dispatch ──────────────────────────────────────────────────────────────────

pub fn handle(app: &mut App, ev: MouseEvent) {
    match ev.kind {
        MouseEventKind::Down(MouseButton::Left) => left_down(app, ev.column, ev.row),
        MouseEventKind::Drag(MouseButton::Left) => drag(app, ev.column, ev.row),
        MouseEventKind::Up(MouseButton::Left) => left_up(app),
        MouseEventKind::Down(MouseButton::Right) => right_down(app, ev.column, ev.row),
        MouseEventKind::Down(MouseButton::Middle) => middle_down(app, ev.column, ev.row),
        MouseEventKind::ScrollUp => wheel(app, ev.column, ev.row, true),
        MouseEventKind::ScrollDown => wheel(app, ev.column, ev.row, false),
        _ => {}
    }
}

fn left_down(app: &mut App, col: u16, row: u16) {
    let now = Instant::now();
    let double = matches!(app.mouse.last_click,
        Some((t, c, r)) if c == col && r == row && now.duration_since(t) < DOUBLE_CLICK);
    // A double click consumes the pair so a third click starts fresh.
    app.mouse.last_click = if double { None } else { Some((now, col, row)) };

    let Some((rect, target)) = app.hit_at(col, row) else { return };
    match target {
        Target::Key(code, mods) => app.push_key(code, mods),
        Target::Absorb => {}
        Target::ResultRow(i) => {
            app.selected = i;
            if double { app.push_key(KeyCode::Enter, KeyModifiers::NONE); }
        }
        Target::SearchInput { x0 } => {
            let target_w = col.saturating_sub(x0) as usize;
            let mut w = 0usize;
            let mut pos = 0usize;
            for ch in app.query.chars() {
                let cw = ch.width().unwrap_or(1);
                if w + cw > target_w { break; }
                w += cw;
                pos += 1;
            }
            app.cursor_pos = pos;
        }
        Target::OpenFileBrowser => {
            app.cursor_pos = app.query.chars().count();
            app.push_key(KeyCode::Right, KeyModifiers::NONE);
        }
        Target::SettingsTab(i) => {
            app.settings_popup_tab = i;
            app.settings_popup_selected = 0;
            app.settings_header_selected = true;
        }
        Target::SettingsRow(i) => {
            app.settings_header_selected = false;
            app.settings_popup_selected = i;
            // Toggles act on one click; the index actions (rebuild/clear) need a
            // double click because "clear" has no confirmation step.
            let is_action = i >= 11;
            if !is_action || double {
                app.push_key(KeyCode::Enter, KeyModifiers::NONE);
            }
        }
        Target::LocationRow(i) => {
            app.settings_header_selected = false;
            app.settings_popup_selected = i;
            if double { app.push_key(KeyCode::Enter, KeyModifiers::NONE); }
        }
        Target::LocationToggle(i) => {
            app.settings_header_selected = false;
            app.settings_popup_selected = i;
            app.push_key(KeyCode::Char(' '), KeyModifiers::NONE);
        }
        Target::LocationPickerRow(i) => {
            app.location_popup_selected = i;
            app.push_key(KeyCode::Enter, KeyModifiers::NONE);
        }
        Target::InfoTab(i) => {
            app.info_popup_tab = i;
            app.info_popup_scroll = 0;
        }
        Target::FbLeftPane => {
            if let Some(fb) = &mut app.fb { fb.preview_focused = false; }
            app.push_key(KeyCode::Left, KeyModifiers::NONE);
        }
        Target::FbMiddlePane => {
            if let Some(fb) = &mut app.fb { fb.preview_focused = false; }
        }
        Target::FbMiddleRow(i) => {
            if let Some(fb) = &mut app.fb {
                fb.preview_focused = false;
                if fb.middle.selected != i {
                    fb.middle.selected = i;
                    crate::trigger_fb_right(fb, &app.config, &app.credentials);
                }
            }
            if double { app.push_key(KeyCode::Enter, KeyModifiers::NONE); }
        }
        Target::FbRightDirPane => {
            if let Some(fb) = &mut app.fb { fb.preview_focused = false; }
            app.push_key(KeyCode::Right, KeyModifiers::NONE);
        }
        Target::FbRightRow(i) => {
            // Go into the folder shown on the right with the clicked entry selected.
            if let Some(fb) = &mut app.fb {
                fb.preview_focused = false;
                fb.initial_focus = fb.right.entries.get(i).map(|e| e.name.clone());
            }
            app.push_key(KeyCode::Right, KeyModifiers::NONE);
        }
        Target::FbPreview => {
            let geom = app.preview_geom.get();
            if let Some(fb) = &mut app.fb {
                fb.preview_focused = true;
                let pos = preview_pos(&geom, rect, col, row);
                fb.preview_sel = Some(PreviewSel {
                    path: fb.right_lines_path.clone(),
                    wrap: fb.preview_wrap,
                    anchor: pos,
                    head: pos,
                });
                app.mouse.selecting = true;
                app.mouse.dragged = false;
            }
        }
        Target::FormField(i) => {
            let already = app.form.focused_field == i;
            app.form.focused_field = i;
            let fields = app.form.fields_in_order();
            if let Some(field) = fields.get(i) {
                app.form.cursor_pos = app.form.get_field(field).chars().count();
                match field {
                    crate::app::InputField::Type => app.push_key(KeyCode::Char(' '), KeyModifiers::NONE),
                    crate::app::InputField::Exclusions if already || double => {
                        app.push_key(KeyCode::Enter, KeyModifiers::NONE)
                    }
                    _ => {}
                }
            }
        }
        Target::FormSave => {
            app.form.focused_field = app.form.field_count();
            app.push_key(KeyCode::Enter, KeyModifiers::NONE);
        }
        Target::ExclLeftPane => {
            if let Some(eb) = &mut app.exclude_browser { eb.focus = ExcludeFocus::Left; }
        }
        Target::ExclLeftRow(i) => {
            if let Some(eb) = &mut app.exclude_browser {
                eb.focus = ExcludeFocus::Left;
                eb.excl_selected = i;
            }
        }
        Target::ExclRightPane => {
            if let Some(eb) = &mut app.exclude_browser { eb.focus = ExcludeFocus::Right; }
        }
        Target::ExclRightRow(i) => {
            if let Some(eb) = &mut app.exclude_browser {
                eb.focus = ExcludeFocus::Right;
                eb.selected_entry = i;
            }
            if double { app.push_key(KeyCode::Enter, KeyModifiers::NONE); }
        }
    }
}

fn drag(app: &mut App, col: u16, row: u16) {
    if !app.mouse.selecting { return; }
    let mut geom = app.preview_geom.get();
    let Some(fb) = &mut app.fb else { return };
    let r = geom.rect;
    if r.height == 0 { return; }
    // Dragging past the top/bottom edge scrolls the preview one row per event.
    let max_scroll = geom.total_rows.saturating_sub(r.height as usize);
    if row < r.y && fb.preview_scroll > 0 {
        fb.preview_scroll = fb.preview_scroll.min(max_scroll).saturating_sub(1);
        geom.scroll = fb.preview_scroll;
    } else if row >= r.y + r.height && fb.preview_scroll < max_scroll {
        fb.preview_scroll = (fb.preview_scroll + 1).min(max_scroll);
        geom.scroll = fb.preview_scroll;
    }
    let pos = preview_pos(&geom, r, col, row);
    if let Some(sel) = &mut fb.preview_sel {
        if sel.head != pos {
            sel.head = pos;
            app.mouse.dragged = true;
        }
    }
}

fn left_up(app: &mut App) {
    if !app.mouse.selecting { return; }
    app.mouse.selecting = false;
    let geom = app.preview_geom.get();
    let Some(fb) = &mut app.fb else { return };
    if !app.mouse.dragged {
        // Plain click: clear any old selection.
        fb.preview_sel = None;
        return;
    }
    let Some(sel) = fb.preview_sel.clone() else { return };
    let rows = crate::ui::file_browser::preview_rows(&fb.right_lines, sel.wrap, geom.rect.width as usize);
    let text = selected_text(&rows, &sel);
    if text.is_empty() { return; }
    let n = text.chars().count();
    match copy_to_clipboard(&text) {
        Ok(()) => app.toast(format!("Copied {} chars", n)),
        Err(e) => app.toast(format!("Copy failed: {}", e)),
    }
}

fn right_down(app: &mut App, col: u16, row: u16) {
    let Some((_, target)) = app.hit_at(col, row) else { return };
    let path = match target {
        Target::ResultRow(i) => {
            app.selected = i;
            app.visible_results().get(i).map(|r| r.file.path.clone())
        }
        Target::FbMiddleRow(i) => app.fb.as_ref().and_then(|fb| {
            if fb.at_location_root { return None; }
            fb.middle.entries.get(i).map(|e| format!("{}/{}", fb.middle.path.trim_end_matches('/'), e.name))
        }),
        _ => None,
    };
    if let Some(p) = path {
        match copy_to_clipboard(&p) {
            Ok(()) => app.toast(format!("Copied {}", p)),
            Err(e) => app.toast(format!("Copy failed: {}", e)),
        }
    }
}

/// Middle-click a search result: open the file browser at it.
fn middle_down(app: &mut App, col: u16, row: u16) {
    if let Some((_, Target::ResultRow(i))) = app.hit_at(col, row) {
        app.selected = i;
        // Right with the cursor at the end of the query opens the file browser.
        app.cursor_pos = app.query.chars().count();
        app.push_key(KeyCode::Right, KeyModifiers::NONE);
    }
}

fn wheel(app: &mut App, col: u16, row: u16, up: bool) {
    let code = if up { KeyCode::Up } else { KeyCode::Down };
    let target = app.hit_at(col, row).map(|(_, t)| t);
    match target {
        Some(Target::FbPreview) => {
            let geom = app.preview_geom.get();
            if let Some(fb) = &mut app.fb {
                let max = geom.total_rows.saturating_sub(geom.rect.height as usize);
                fb.preview_scroll = if up {
                    fb.preview_scroll.min(max).saturating_sub(WHEEL_LINES)
                } else {
                    (fb.preview_scroll + WHEEL_LINES).min(max)
                };
            }
            return;
        }
        Some(Target::FbMiddlePane | Target::FbMiddleRow(_)) => {
            if let Some(fb) = &mut app.fb { fb.preview_focused = false; }
        }
        Some(Target::ExclLeftPane | Target::ExclLeftRow(_)) => {
            if let Some(eb) = &mut app.exclude_browser { eb.focus = ExcludeFocus::Left; }
        }
        Some(Target::ExclRightPane | Target::ExclRightRow(_)) => {
            if let Some(eb) = &mut app.exclude_browser { eb.focus = ExcludeFocus::Right; }
        }
        _ => {}
    }
    // Settings / locations / picker lists move one row per notch; long lists move faster.
    let one_row = app.show_settings_popup && app.settings_popup_tab <= 1;
    let n = if one_row { 1 } else { WHEEL_LINES };
    for _ in 0..n {
        app.push_key(code, KeyModifiers::NONE);
    }
}

// ── Preview selection helpers ────────────────────────────────────────────────

/// Map a screen cell to (display row, column) in the preview, clamped to the text area.
fn preview_pos(geom: &PreviewGeom, rect: Rect, col: u16, row: u16) -> (usize, usize) {
    let r = if geom.rect.width > 0 { geom.rect } else { rect };
    let y = row.clamp(r.y, r.y + r.height.saturating_sub(1)) - r.y;
    let x = col.clamp(r.x, r.x + r.width.saturating_sub(1)) - r.x;
    (geom.scroll + y as usize, x as usize)
}

/// Extract the selected text. Rows that are wrap-continuations join without a newline.
pub fn selected_text(rows: &[(Vec<FbColorSpan>, bool)], sel: &PreviewSel) -> String {
    let ((r0, c0), (r1, c1)) = sel.range();
    let mut out = String::new();
    for r in r0..=r1.min(rows.len().saturating_sub(1)) {
        let Some((spans, cont)) = rows.get(r) else { break };
        if r > r0 && !cont { out.push('\n'); }
        let mut x = 0usize;
        for (text, _) in spans {
            for ch in text.chars() {
                if ch.is_control() { continue; }
                let w = ch.width().unwrap_or(1);
                let in_range = (r > r0 || x >= c0) && (r < r1 || x <= c1);
                if in_range { out.push(ch); }
                x += w;
            }
        }
    }
    out
}

// ── Clipboard ─────────────────────────────────────────────────────────────────

/// Copy text to the system clipboard. Uses a local clipboard tool when one is
/// available, otherwise (or over SSH) the terminal's OSC 52 escape sequence.
pub fn copy_to_clipboard(text: &str) -> Result<(), String> {
    let over_ssh = std::env::var_os("SSH_CONNECTION").is_some() || std::env::var_os("SSH_TTY").is_some();
    if !over_ssh {
        let wayland = std::env::var_os("WAYLAND_DISPLAY").is_some();
        let x11 = std::env::var_os("DISPLAY").is_some();
        let mut tools: Vec<(&str, &[&str])> = Vec::new();
        if wayland { tools.push(("wl-copy", &[])); }
        if x11 {
            tools.push(("xclip", &["-selection", "clipboard"]));
            tools.push(("xsel", &["--clipboard", "--input"]));
        }
        if cfg!(target_os = "macos") { tools.push(("pbcopy", &[])); }
        for (cmd, args) in tools {
            if run_copy_tool(cmd, args, text) { return Ok(()); }
        }
    }
    osc52(text).map_err(|e| e.to_string())
}

fn run_copy_tool(cmd: &str, args: &[&str], text: &str) -> bool {
    use std::process::{Command, Stdio};
    let child = Command::new(cmd)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    let Ok(mut child) = child else { return false };
    if let Some(mut stdin) = child.stdin.take() {
        if stdin.write_all(text.as_bytes()).is_err() { return false; }
    }
    // These tools fork a background owner of the selection; the parent exits quickly.
    matches!(child.wait(), Ok(s) if s.success())
}

fn osc52(text: &str) -> std::io::Result<()> {
    use base64::Engine;
    let b64 = base64::engine::general_purpose::STANDARD.encode(text.as_bytes());
    let mut out = std::io::stdout();
    write!(out, "\x1b]52;c;{}\x07", b64)?;
    out.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(s: &str, cont: bool) -> (Vec<FbColorSpan>, bool) {
        (vec![(s.to_string(), (0, 0, 0))], cont)
    }

    fn sel(a: (usize, usize), h: (usize, usize)) -> PreviewSel {
        PreviewSel { path: String::new(), wrap: false, anchor: a, head: h }
    }

    #[test]
    fn single_row_partial() {
        let rows = vec![row("hello world", false)];
        assert_eq!(selected_text(&rows, &sel((0, 6), (0, 10))), "world");
    }

    #[test]
    fn reversed_drag_is_normalised() {
        let rows = vec![row("hello world", false)];
        assert_eq!(selected_text(&rows, &sel((0, 4), (0, 0))), "hello");
    }

    #[test]
    fn multi_row_adds_newlines_but_not_for_wrap_continuations() {
        let rows = vec![row("abc", false), row("def", true), row("ghi", false)];
        assert_eq!(selected_text(&rows, &sel((0, 1), (2, 1))), "bcdef\ngh");
    }

    #[test]
    fn wide_chars_use_cell_columns() {
        let rows = vec![row("a漢b", false)];
        // 'a' at col 0, '漢' at cols 1-2, 'b' at col 3
        assert_eq!(selected_text(&rows, &sel((0, 1), (0, 3))), "漢b");
    }

    #[test]
    fn hit_spans_maps_groups_to_columns() {
        let app = crate::app::App::new(crate::config::Config::default(), Default::default());
        let spans = vec![Span::raw("ab"), Span::raw("cde"), Span::raw("f")];
        app.hit_spans(10, 0, 100, &spans, &[(1, 2, key(KeyCode::Tab))]);
        assert_eq!(app.hit_at(11, 0), None);
        assert_eq!(app.hit_at(12, 0).map(|h| h.1), Some(key(KeyCode::Tab)));
        assert_eq!(app.hit_at(15, 0).map(|h| h.1), Some(key(KeyCode::Tab)));
        assert_eq!(app.hit_at(16, 0), None);
    }
}
