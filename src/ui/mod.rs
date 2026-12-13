pub mod config_view;
pub mod debug_overlay;
pub mod exclude_browser;
pub mod file_browser;
pub mod info_popup;
pub mod search_view;
pub mod settings_view;
pub mod theme;

use ratatui::{
    layout::Rect,
    text::Span,
    widgets::{Clear, Paragraph},
    Frame,
};
use unicode_width::UnicodeWidthStr;

use crate::app::{App, Screen};

pub fn render(f: &mut Frame, app: &App) {
    // Click targets are rebuilt every frame by the renderers below.
    app.hits.borrow_mut().clear();
    app.preview_geom.set(Default::default());

    match &app.screen {
        Screen::Search => search_view::render(f, app),
        Screen::AddLocation { .. } if app.return_to_popup => search_view::render(f, app),
        Screen::Config | Screen::AddLocation { .. } => config_view::render(f, app),
        Screen::Settings => settings_view::render(f, app),
    }
    if app.exclude_browser.is_some() {
        exclude_browser::render(f, f.area(), app);
    }
    if app.show_debug_overlay {
        debug_overlay::render(f, f.area(), app);
    }
    render_toast(f, app);
}

/// Brief confirmation (e.g. "Copied …") in the bottom-right corner.
fn render_toast(f: &mut Frame, app: &App) {
    let Some((msg, at)) = &app.mouse.toast else { return };
    if at.elapsed() > std::time::Duration::from_millis(2500) { return; }
    let area = f.area();
    let text = format!(" {} ", msg);
    let w = (text.width() as u16).min(area.width);
    if w == 0 || area.height == 0 { return; }
    let rect = Rect::new(area.right() - w, area.bottom() - 1, w, 1);
    f.render_widget(Clear, rect);
    f.render_widget(Paragraph::new(Span::styled(text, theme::Theme::tab_active())), rect);
}
