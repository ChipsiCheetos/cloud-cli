use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Style;
use ratatui::widgets::{Block, Padding, Paragraph};

use super::theme;
use crate::api::FileResponse;

pub(super) fn render_field(frame: &mut Frame, area: Rect, title: &str, value: &str, active: bool) {
    let border_color = if active { theme::CYAN } else { theme::COMMENT };
    let title_color = if active { theme::CYAN } else { theme::FG_DARK };
    let block = Block::bordered()
        .border_style(Style::new().fg(border_color))
        .title(title)
        .title_style(Style::new().fg(title_color))
        .padding(Padding::horizontal(1));

    frame.render_widget(
        Paragraph::new(value.to_owned())
            .style(Style::new().fg(theme::FG))
            .block(block),
        area,
    );
}

pub(super) fn popup(area: Rect, width: u16, height: u16) -> Rect {
    let [_, middle_row, _] = Layout::vertical([
        Constraint::Fill(1),
        Constraint::Length(height),
        Constraint::Fill(1),
    ])
    .areas(area);
    let [_, middle_col, _] = Layout::horizontal([
        Constraint::Fill(1),
        Constraint::Length(width),
        Constraint::Fill(1),
    ])
    .areas(middle_row);
    middle_col
}

pub(super) fn masked(value: &str) -> String {
    "*".repeat(value.chars().count())
}

pub(super) fn downloads(file: &FileResponse) -> String {
    match file.max_downloads {
        Some(max) => format!("{}/{}", file.download_count, max),
        None => file.download_count.to_string(),
    }
}

/// Процент выполнения для `Gauge`: 0 при неизвестном `total`, не больше 100.
pub(super) fn percent(done: u64, total: u64) -> u16 {
    if total == 0 {
        return 0;
    }
    ((done.min(total) as u128 * 100) / total as u128) as u16
}

/// Объём в десятичных единицах для прогресс-баров.
pub(super) fn format_volume(bytes: u64) -> String {
    format_size(bytes.min(i64::MAX as u64) as i64)
}

/// Размер в десятичных единицах (1 KB = 1000 B), как в проводнике:
/// байты без дроби, дальше один знак после запятой.
pub(super) fn format_size(bytes: i64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let bytes = bytes.max(0);

    if bytes < 1000 {
        return format!("{bytes} B");
    }

    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1000.0 && unit < UNITS.len() - 1 {
        value /= 1000.0;
        unit += 1;
    }

    // После округления 999_999 B дало бы «1000.0 KB» — шагаем в следующий юнит.
    let mut rounded = (value * 10.0).round() / 10.0;
    if rounded >= 1000.0 && unit < UNITS.len() - 1 {
        rounded /= 1000.0;
        unit += 1;
    }

    format!("{rounded:.1} {}", UNITS[unit])
}

/// Высота уведомления: сколько строк займёт текст после переноса по словам.
pub(super) fn wrapped_lines(text: &str, width: usize) -> usize {
    if width == 0 {
        return 1;
    }

    let mut total = 0;

    for line in text.split('\n') {
        let mut current = 0;
        let mut lines = 1;

        for word in line.split_whitespace() {
            let len = word.chars().count();
            let needed = if current == 0 { len } else { current + 1 + len };

            if needed <= width {
                current = needed;
            } else if len <= width {
                lines += 1;
                current = len;
            } else {
                if current > 0 {
                    lines += 1;
                }
                let chunks = len.div_ceil(width);
                lines += chunks - 1;
                current = len % width;
                if current == 0 {
                    current = width;
                }
            }
        }

        total += lines;
    }

    total.max(1)
}

/// `2026-12-31T23:59:59Z` → `2026-12-31 23:59`.
pub(super) fn short_date(value: &str) -> String {
    let mut text: String = value.chars().take(16).collect();
    if let Some(position) = text.find('T') {
        text.replace_range(position..=position, " ");
    }
    text
}

#[cfg(test)]
mod tests {
    use super::{format_size, percent, wrapped_lines};

    #[test]
    fn format_size_uses_decimal_units() {
        assert_eq!(format_size(0), "0 B");
        assert_eq!(format_size(999), "999 B");
        assert_eq!(format_size(1_000), "1.0 KB");
        assert_eq!(format_size(1_500), "1.5 KB");
        assert_eq!(format_size(1_000_000), "1.0 MB");
        assert_eq!(format_size(1_500_000), "1.5 MB");
        assert_eq!(format_size(1_000_000_000), "1.0 GB");
        assert_eq!(format_size(999_999), "1.0 MB");
        assert_eq!(format_size(-5), "0 B");
    }

    #[test]
    fn wrapped_lines_accounts_for_words_and_newlines() {
        assert_eq!(wrapped_lines("", 20), 1);
        assert_eq!(wrapped_lines("short text", 20), 1);
        assert_eq!(wrapped_lines("one\ntwo", 20), 2);
        assert_eq!(wrapped_lines("aaaa bbbb cccc", 9), 2);
        assert_eq!(wrapped_lines("abcdefghijkl", 5), 3);
    }

    #[test]
    fn percent_is_clamped_and_handles_unknown_total() {
        assert_eq!(percent(0, 0), 0);
        assert_eq!(percent(0, 10), 0);
        assert_eq!(percent(1, 3), 33);
        assert_eq!(percent(5, 5), 100);
        assert_eq!(percent(10, 5), 100);
    }
}
