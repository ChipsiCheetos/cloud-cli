use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};
use ratatui::widgets::{Block, BorderType, Clear, Padding, Paragraph, Wrap};

use super::components::wrapped_lines;
use super::theme;
use crate::app::{App, NotificationKind};

/// Стек уведомлений в правом нижнем углу: новые снизу, стек растёт вверх.
pub(super) fn draw_notifications(frame: &mut Frame, app: &App, area: Rect) {
    let items = app.notifications.items();
    if items.is_empty() || area.width < 4 {
        return;
    }

    let width = 46u16.min(area.width.saturating_sub(2));
    let text_width = width.saturating_sub(4).max(1) as usize;
    let mut bottom = area.bottom();

    for item in items {
        let lines = wrapped_lines(&item.text, text_width) as u16;
        let height = lines + 2;

        let Some(y) = bottom.checked_sub(height) else {
            break;
        };
        if y < area.y {
            break;
        }

        let x = area.x + area.width - width - 1;
        let rect = Rect::new(x, y, width, height);
        let (color, label) = notification_style(item.kind);

        frame.render_widget(Clear, rect);

        let block = Block::bordered()
            .border_type(BorderType::Rounded)
            .border_style(Style::new().fg(color))
            .style(Style::new().bg(theme::BG_DARK))
            .title(format!(" {label} "))
            .title_style(Style::new().fg(color).bold())
            .padding(Padding::horizontal(1));

        frame.render_widget(
            Paragraph::new(item.text.as_str())
                .wrap(Wrap { trim: true })
                .style(Style::new().fg(theme::FG).bg(theme::BG_DARK))
                .block(block),
            rect,
        );

        bottom = y.saturating_sub(1);
    }
}

fn notification_style(kind: NotificationKind) -> (Color, &'static str) {
    match kind {
        NotificationKind::Success => (theme::GREEN, "✓ success"),
        NotificationKind::Error => (theme::RED, "✕ error"),
        NotificationKind::Warning => (theme::YELLOW, "⚠ warning"),
        NotificationKind::Info => (theme::CYAN, "ℹ info"),
    }
}
