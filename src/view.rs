use ratatui::Frame;
use ratatui::layout::{Alignment, Constraint, Layout, Rect};
use ratatui::style::{Color, Style};
use ratatui::text::Line;
use ratatui::widgets::{Block, BorderType, Cell, Clear, Padding, Paragraph, Row, Table, Wrap};

use crate::api::FileResponse;
use crate::app::{App, LoginField, NotificationKind, Prompt, Screen, UploadField};
use crate::theme;

/// Рисует кадр. Единственная мутация — прокрутка `TableState`,
/// которую ratatui обновляет сам при рендере.
pub fn draw(frame: &mut Frame, app: &mut App) {
    let area = frame.area();
    frame.render_widget(
        Block::new().style(Style::new().bg(theme::BG).fg(theme::FG)),
        area,
    );

    let outer = Block::bordered()
        .border_style(Style::new().fg(theme::BLUE))
        .title(format!(" fileshare-tui · {} ", app.base_url))
        .title_style(Style::new().fg(theme::FG).bold());
    let inner = outer.inner(area);
    frame.render_widget(outer, area);

    match app.screen {
        Screen::Login => draw_login(frame, app, inner),
        Screen::FileList => draw_file_list(frame, app, inner),
    }

    if app.upload_open {
        draw_upload(frame, app, inner);
    }
    if let Some(prompt) = &app.prompt {
        draw_prompt(frame, prompt, inner);
    }

    // Уведомления рисуем последними: они должны быть поверх таблицы и модалок.
    draw_notifications(frame, app, inner);
}

fn draw_login(frame: &mut Frame, app: &App, area: Rect) {
    let area = popup(area, 56, 10);
    frame.render_widget(Clear, area);

    let block = Block::bordered()
        .border_style(Style::new().fg(theme::BLUE))
        .title(" login ")
        .title_style(Style::new().fg(theme::FG).bold())
        .padding(Padding::horizontal(1));
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let [email_area, password_area, help_area] = Layout::vertical([
        Constraint::Length(3),
        Constraint::Length(3),
        Constraint::Fill(1),
    ])
    .areas(inner);

    render_field(
        frame,
        email_area,
        " email ",
        &app.login_email,
        app.login_focus == LoginField::Email,
    );
    render_field(
        frame,
        password_area,
        " password ",
        &masked(&app.login_password),
        app.login_focus == LoginField::Password,
    );

    let help = if app.login_busy {
        Line::from("signing in...").style(Style::new().fg(theme::YELLOW))
    } else {
        Line::from("Tab/Shift+Tab/↑↓ field · Enter sign in · Ctrl+V paste · Ctrl+C quit")
            .style(Style::new().fg(theme::COMMENT))
    };
    frame.render_widget(Paragraph::new(help).alignment(Alignment::Center), help_area);
}

fn draw_file_list(frame: &mut Frame, app: &mut App, area: Rect) {
    let [table_area, help_area] =
        Layout::vertical([Constraint::Min(3), Constraint::Length(1)]).areas(area);

    if app.files.is_empty() {
        let text = if app.files_loading {
            "loading file list..."
        } else {
            "no files - press u to upload"
        };
        frame.render_widget(
            Paragraph::new(text)
                .style(Style::new().fg(theme::COMMENT))
                .alignment(Alignment::Center)
                .block(Block::new().padding(Padding::vertical(1))),
            table_area,
        );
    } else {
        let widths = [
            Constraint::Min(20),
            Constraint::Length(10),
            Constraint::Length(12),
            Constraint::Length(8),
            Constraint::Length(17),
        ];
        let rows: Vec<Row> = app
            .files
            .iter()
            .map(|file| {
                Row::new(vec![
                    Cell::from(file.original_name.clone()),
                    Cell::from(format_size(file.size_bytes)),
                    Cell::from(downloads(file)),
                    Cell::from(if file.is_password_protected {
                        "yes"
                    } else {
                        "no"
                    }),
                    Cell::from(
                        file.expires_at
                            .as_deref()
                            .map(short_date)
                            .unwrap_or_else(|| "-".to_owned()),
                    ),
                ])
            })
            .collect();

        let header = Row::new(vec!["name", "size", "downloads", "password", "expires"])
            .style(Style::new().fg(theme::BLUE).bold());

        let table = Table::new(rows, widths)
            .header(header)
            .column_spacing(1)
            .row_highlight_style(Style::new().bg(theme::BG_HIGHLIGHT).fg(theme::FG).bold())
            .highlight_symbol("› ");

        frame.render_stateful_widget(table, table_area, &mut app.table_state);
    }

    let mut help = String::from(
        "↑↓ select · u upload · c API link · p presigned · d delete · r refresh · q quit",
    );
    if app.files_loading && !app.files.is_empty() {
        help.push_str(" · refreshing...");
    }
    frame.render_widget(
        Paragraph::new(help)
            .style(Style::new().fg(theme::COMMENT))
            .block(Block::new().padding(Padding::horizontal(1))),
        help_area,
    );
}

fn draw_upload(frame: &mut Frame, app: &App, area: Rect) {
    let area = popup(area, 64, 15);
    frame.render_widget(Clear, area);

    let block = Block::bordered()
        .border_style(Style::new().fg(theme::PURPLE))
        .title(" upload file ")
        .title_style(Style::new().fg(theme::FG).bold())
        .padding(Padding::horizontal(1));
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let [path_area, password_area, ttl_area, max_area, help_area] = Layout::vertical([
        Constraint::Length(3),
        Constraint::Length(3),
        Constraint::Length(3),
        Constraint::Length(3),
        Constraint::Fill(1),
    ])
    .areas(inner);

    render_field(
        frame,
        path_area,
        " file path ",
        &app.upload.path,
        app.upload.focus == UploadField::Path,
    );
    render_field(
        frame,
        password_area,
        " password (optional) ",
        &masked(&app.upload.password),
        app.upload.focus == UploadField::Password,
    );
    render_field(
        frame,
        ttl_area,
        " TTL, seconds (optional) ",
        &app.upload.ttl,
        app.upload.focus == UploadField::Ttl,
    );
    render_field(
        frame,
        max_area,
        " max downloads (optional) ",
        &app.upload.max_downloads,
        app.upload.focus == UploadField::MaxDownloads,
    );

    let help = if app.upload_busy {
        Line::from("uploading, please wait...")
            .style(Style::new().fg(theme::YELLOW))
            .alignment(Alignment::Center)
    } else {
        Line::from("Tab/Shift+Tab/↑↓ field · Enter submit · Esc cancel · Ctrl+V paste")
            .style(Style::new().fg(theme::COMMENT))
            .alignment(Alignment::Center)
    };
    frame.render_widget(Paragraph::new(help), help_area);
}

fn draw_prompt(frame: &mut Frame, prompt: &Prompt, area: Rect) {
    // Заголовок + пустая строка-разделитель + подсказка; без подсказки — одна строка.
    let message_lines = if prompt.hint.is_some() { 3 } else { 1 };
    let height = if prompt.input.is_some() {
        message_lines + 11
    } else {
        message_lines + 7
    };

    let area = popup(area, 64, height);
    frame.render_widget(Clear, area);

    let block_title = if prompt.input.is_some() {
        " file password "
    } else {
        " confirmation "
    };
    let block = Block::bordered()
        .border_style(Style::new().fg(theme::ORANGE))
        .title(block_title)
        .title_style(Style::new().fg(theme::FG).bold())
        .padding(Padding::uniform(1));
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let mut lines = vec![Line::from(prompt.title.clone()).style(Style::new().fg(theme::FG).bold())];
    if let Some(hint) = &prompt.hint {
        lines.push(Line::from(""));
        lines.push(Line::from(hint.clone()).style(Style::new().fg(theme::FG_DARK)));
    }
    let message = Paragraph::new(lines).alignment(Alignment::Center);

    let help = Paragraph::new(if prompt.input.is_some() {
        "Enter - submit · Esc - cancel"
    } else {
        "y / Enter - delete · Esc - cancel"
    })
    .style(Style::new().fg(theme::COMMENT))
    .alignment(Alignment::Center);

    if let Some(input) = &prompt.input {
        let [_, message_area, _, input_area, _, help_area] = Layout::vertical([
            Constraint::Fill(1),
            Constraint::Length(message_lines),
            Constraint::Length(1),
            Constraint::Length(3),
            Constraint::Fill(1),
            Constraint::Length(1),
        ])
        .areas(inner);

        frame.render_widget(message, message_area);
        render_field(frame, input_area, " file password ", &masked(input), true);
        frame.render_widget(help, help_area);
    } else {
        let [_, message_area, _, help_area] = Layout::vertical([
            Constraint::Fill(1),
            Constraint::Length(message_lines),
            Constraint::Fill(1),
            Constraint::Length(1),
        ])
        .areas(inner);

        frame.render_widget(message, message_area);
        frame.render_widget(help, help_area);
    }
}

/// Стек уведомлений в правом верхнем углу (в духе LazyVim): новые сверху.
fn draw_notifications(frame: &mut Frame, app: &App, area: Rect) {
    if app.notifications.is_empty() || area.width < 4 {
        return;
    }

    let width = 46u16.min(area.width.saturating_sub(2));
    let text_width = width.saturating_sub(4).max(1) as usize;
    let mut y = area.y;

    for item in &app.notifications {
        let lines = wrapped_lines(&item.text, text_width) as u16;
        let height = lines + 2;

        if y.saturating_add(height) > area.bottom() {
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
            Paragraph::new(item.text.clone())
                .wrap(Wrap { trim: true })
                .style(Style::new().fg(theme::FG).bg(theme::BG_DARK))
                .block(block),
            rect,
        );

        y += height + 1;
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

fn render_field(frame: &mut Frame, area: Rect, title: &str, value: &str, active: bool) {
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

fn popup(area: Rect, width: u16, height: u16) -> Rect {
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

fn masked(value: &str) -> String {
    "*".repeat(value.chars().count())
}

fn downloads(file: &FileResponse) -> String {
    match file.max_downloads {
        Some(max) => format!("{}/{}", file.download_count, max),
        None => file.download_count.to_string(),
    }
}

/// Размер в десятичных единицах (1 KB = 1000 B), как в проводнике:
/// байты без дроби, дальше один знак после запятой.
fn format_size(bytes: i64) -> String {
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
fn wrapped_lines(text: &str, width: usize) -> usize {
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
fn short_date(value: &str) -> String {
    let mut text: String = value.chars().take(16).collect();
    if let Some(position) = text.find('T') {
        text.replace_range(position..=position, " ");
    }
    text
}

#[cfg(test)]
mod tests {
    use super::{format_size, wrapped_lines};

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
}
