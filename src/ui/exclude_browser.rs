use ratatui::{
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Clear, List, ListItem, Paragraph},
    Frame,
};

use crate::app::{App, ExcludeBrowser, ExcludeFocus};
use crate::mouse::{self, Target};
use crossterm::event::KeyCode;
use crate::ui::theme::{Theme, BG, BG4, AQUA, FG, FG4, GREEN, RED, YELLOW};

pub fn render(f: &mut Frame, area: Rect, app: &App) {
    let eb = match &app.exclude_browser {
        Some(eb) => eb,
        None => return,
    };

    // Centre a 72% × 60% popup.
    let popup_w = (area.width as usize * 72 / 100).min(area.width as usize) as u16;
    let popup_h = (area.height as usize * 60 / 100).min(area.height as usize) as u16;
    let popup_w = popup_w.max(40);
    let popup_h = popup_h.max(10);
    let x = (area.width.saturating_sub(popup_w)) / 2;
    let y = (area.height.saturating_sub(popup_h)) / 2;
    let popup_area = Rect::new(x, y, popup_w, popup_h);

    f.render_widget(Clear, popup_area);
    app.hit(area, Target::Absorb);

    let title = format!(
        " Exclude Paths — {} ",
        eb.current_path.trim_end_matches('/')
    );
    let outer = Block::default()
        .style(Style::default().bg(BG))
        .borders(Borders::ALL)
        .border_style(Theme::fb_border())
        .title(Span::styled(title, Theme::fb_border().add_modifier(Modifier::BOLD)));

    let inner = outer.inner(popup_area);
    f.render_widget(outer, popup_area);

    if inner.height < 3 || inner.width < 20 {
        return;
    }

    // Footer hint (last 1 row of inner).
    let footer_h = 1u16;
    let content_h = inner.height.saturating_sub(footer_h);
    let content_area = Rect::new(inner.x, inner.y, inner.width, content_h);
    let footer_area = Rect::new(inner.x, inner.y + content_h, inner.width, footer_h);

    render_footer(f, footer_area, eb, app);

    // Split content area: left 35% / right 65%.
    let left_w = (content_area.width as usize * 35 / 100).max(10) as u16;
    let right_w = content_area.width.saturating_sub(left_w);
    let left_area = Rect::new(content_area.x, content_area.y, left_w, content_area.height);
    let right_area = Rect::new(content_area.x + left_w, content_area.y, right_w, content_area.height);

    app.hit(left_area, Target::ExclLeftPane);
    app.hit(right_area, Target::ExclRightPane);
    render_excludes_pane(f, left_area, eb, app);
    render_browse_pane(f, right_area, eb, app);
}

fn render_footer(f: &mut Frame, area: Rect, _eb: &ExcludeBrowser, app: &App) {
    let dim = Style::default().fg(FG4).bg(BG);
    let key = Style::default().fg(AQUA).bg(BG);
    let sep = Style::default().fg(BG4).bg(BG);

    let spans: Vec<Span> = vec![
        Span::styled("↑↓", key), Span::styled(" Nav", dim),
        Span::styled(" │ ", sep),
        Span::styled("Enter", key), Span::styled(" Dir", dim),
        Span::styled(" │ ", sep),
        Span::styled("←", key), Span::styled(" Up", dim),
        Span::styled(" │ ", sep),
        Span::styled("Space", key), Span::styled(" Add/Remove", dim),
        Span::styled(" │ ", sep),
        Span::styled("Tab", key), Span::styled(" Switch pane", dim),
        Span::styled(" │ ", sep),
        Span::styled("Del", key), Span::styled(" Remove (left)", dim),
        Span::styled(" │ ", sep),
        Span::styled("Esc", key), Span::styled(" Done", dim),
    ];

    app.hit_spans(area.x, area.y, area.right(), &spans, &[
        (3, 4, mouse::key(KeyCode::Enter)),
        (6, 7, mouse::key(KeyCode::Left)),
        (9, 10, mouse::key(KeyCode::Char(' '))),
        (12, 13, mouse::key(KeyCode::Tab)),
        (15, 16, mouse::key(KeyCode::Delete)),
        (18, 19, mouse::key(KeyCode::Esc)),
    ]);
    f.render_widget(
        Paragraph::new(Line::from(spans)).style(Style::default().bg(BG)),
        area,
    );
}

fn render_excludes_pane(f: &mut Frame, area: Rect, eb: &ExcludeBrowser, app: &App) {
    let is_active = eb.focus == ExcludeFocus::Left;
    let border_style = if is_active { Theme::pane_active() } else { Theme::pane_inactive() };
    let title_style = if is_active {
        Theme::pane_active().add_modifier(Modifier::BOLD)
    } else {
        Theme::pane_inactive()
    };

    let block = Block::default()
        .style(Style::default().bg(BG))
        .borders(Borders::ALL)
        .border_style(border_style)
        .title(Span::styled(" Excluded ", title_style));

    let inner = block.inner(area);
    f.render_widget(block, area);
    f.render_widget(Clear, inner);

    if inner.height == 0 { return; }

    if eb.excluded.is_empty() {
        f.render_widget(
            Paragraph::new(Span::styled(" (none)", Style::default().fg(FG4).bg(BG)))
                .style(Style::default().bg(BG)),
            Rect::new(inner.x, inner.y, inner.width, 1),
        );
        return;
    }

    let pixel_h = inner.height as usize;
    let total = eb.excluded.len();
    let scroll = if is_active {
        let s = 0usize;
        if eb.excl_selected < s {
            eb.excl_selected
        } else if pixel_h > 0 && eb.excl_selected >= s + pixel_h {
            eb.excl_selected + 1 - pixel_h
        } else {
            s
        }
    } else {
        0
    };
    let end = (scroll + pixel_h).min(total);
    let max_name = (inner.width as usize).saturating_sub(2).max(1);
    for idx in scroll..end {
        app.hit(Rect::new(inner.x, inner.y + (idx - scroll) as u16, inner.width, 1), Target::ExclLeftRow(idx));
    }

    let items: Vec<ListItem> = eb.excluded[scroll..end]
        .iter()
        .enumerate()
        .map(|(i, name)| {
            let idx = i + scroll;
            let is_sel = is_active && idx == eb.excl_selected;
            let style = if is_sel {
                Style::default().fg(YELLOW).add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(FG).bg(BG)
            };
            let prefix = if is_sel { "▶ " } else { "  " };
            let display: String = name.chars().take(max_name.saturating_sub(prefix.len())).collect();
            ListItem::new(Line::from(vec![
                Span::styled(prefix.to_string(), style),
                Span::styled(display, style),
            ]))
        })
        .collect();

    f.render_widget(
        List::new(items)
            .style(Style::default().bg(BG))
            .highlight_style(Style::default())
            .highlight_symbol(""),
        inner,
    );
}

fn render_browse_pane(f: &mut Frame, area: Rect, eb: &ExcludeBrowser, app: &App) {
    let is_active = eb.focus == ExcludeFocus::Right;
    let border_style = if is_active { Theme::pane_active() } else { Theme::pane_inactive() };
    let title_style = if is_active {
        Theme::pane_active().add_modifier(Modifier::BOLD)
    } else {
        Theme::pane_inactive()
    };

    let dir_name = {
        let p = eb.current_path.trim_end_matches('/');
        p.rsplit('/').next().unwrap_or(p)
    };
    let title = format!(" {} ", dir_name);

    let block = Block::default()
        .style(Style::default().bg(BG))
        .borders(Borders::ALL)
        .border_style(border_style)
        .title(Span::styled(title, title_style));

    let inner = block.inner(area);
    f.render_widget(block, area);
    f.render_widget(Clear, inner);

    if inner.height == 0 { return; }

    if let Some(ref err) = eb.error {
        let msg = format!(" Error: {}", err);
        f.render_widget(
            Paragraph::new(Span::styled(msg, Style::default().fg(RED).bg(BG)))
                .style(Style::default().bg(BG))
                .wrap(ratatui::widgets::Wrap { trim: false }),
            inner,
        );
        return;
    }

    if eb.loading {
        f.render_widget(
            Paragraph::new(Span::styled(" Connecting…", Style::default().fg(FG4).bg(BG)))
                .style(Style::default().bg(BG)),
            Rect::new(inner.x, inner.y, inner.width, 1),
        );
        return;
    }

    if eb.entries.is_empty() {
        f.render_widget(
            Paragraph::new(Span::styled(" (empty)", Style::default().fg(FG4).bg(BG)))
                .style(Style::default().bg(BG)),
            Rect::new(inner.x, inner.y, inner.width, 1),
        );
        return;
    }

    let pixel_h = inner.height as usize;
    let total = eb.entries.len();
    let scroll = if is_active {
        let s = eb.scroll.min(total.saturating_sub(1));
        if eb.selected_entry < s {
            eb.selected_entry
        } else if pixel_h > 0 && eb.selected_entry >= s + pixel_h {
            eb.selected_entry + 1 - pixel_h
        } else {
            s
        }
    } else {
        eb.scroll.min(total.saturating_sub(1))
    };
    let end = (scroll + pixel_h).min(total);
    let max_name = (inner.width as usize).saturating_sub(4).max(1); // 2 prefix + potential [×]
    for idx in scroll..end {
        app.hit(Rect::new(inner.x, inner.y + (idx - scroll) as u16, inner.width, 1), Target::ExclRightRow(idx));
    }

    let items: Vec<ListItem> = eb.entries[scroll..end]
        .iter()
        .enumerate()
        .map(|(i, entry)| {
            let idx = i + scroll;
            let is_sel = is_active && idx == eb.selected_entry;

            // Compute relative path for this entry to check excluded set.
            let rel = entry_relative_path(&eb.root_path, &eb.current_path, &entry.name);
            let is_excl = eb.excluded.iter().any(|e| *e == rel);

            let style = if is_sel {
                Style::default().fg(YELLOW).add_modifier(Modifier::BOLD)
            } else if is_excl {
                Style::default().fg(FG4).bg(BG)
            } else {
                Style::default().fg(GREEN).bg(BG)
            };

            let prefix = if is_sel { "▶ " } else { "  " };
            let excl_badge = if is_excl { " [×]" } else { "/" };
            let display: String = entry.name.chars().take(max_name).collect();

            ListItem::new(Line::from(vec![
                Span::styled(prefix.to_string(), style),
                Span::styled(display, style),
                Span::styled(excl_badge.to_string(), if is_excl {
                    Style::default().fg(FG4).bg(BG)
                } else {
                    style
                }),
            ]))
        })
        .collect();

    f.render_widget(
        List::new(items)
            .style(Style::default().bg(BG))
            .highlight_style(Style::default())
            .highlight_symbol(""),
        inner,
    );
}

/// Compute the relative path for `entry_name` inside `current_path`, relative to `root_path`.
/// e.g. root=/mnt/storage, current=/mnt/storage/backup, name=remote → "backup/remote"
pub fn entry_relative_path(root_path: &str, current_path: &str, entry_name: &str) -> String {
    let root = root_path.trim_end_matches('/');
    let cur = current_path.trim_end_matches('/');
    let rel_dir = if cur.len() > root.len() {
        &cur[root.len() + 1..]
    } else {
        ""
    };
    if rel_dir.is_empty() {
        entry_name.to_string()
    } else {
        format!("{}/{}", rel_dir, entry_name)
    }
}
