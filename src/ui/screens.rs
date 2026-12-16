use ratatui::Frame;
use ratatui::layout::{Alignment, Constraint, Layout, Rect};
use ratatui::style::Style;
use ratatui::text::Line;
use ratatui::widgets::{Block, Cell, Clear, Gauge, Padding, Paragraph, Row, Table};

use super::ViewState;
use super::components::{
    downloads, format_size, format_volume, masked, percent, popup, render_field, short_date,
};
use super::theme;
use crate::app::{App, LoginField};

pub(super) fn draw_login(frame: &mut Frame, app: &App, area: Rect) {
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

pub(super) fn draw_file_list(frame: &mut Frame, app: &App, view: &mut ViewState, area: Rect) {
    let download_height = if app.download.is_some() { 2 } else { 0 };
    let [table_area, download_area, help_area] = Layout::vertical([
        Constraint::Min(3),
        Constraint::Length(download_height),
        Constraint::Length(1),
    ])
    .areas(area);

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

        view.table.select(app.selected);
        frame.render_stateful_widget(table, table_area, &mut view.table);
    }

    if let Some(download) = &app.download {
        let [name_area, gauge_area] =
            Layout::vertical([Constraint::Length(1), Constraint::Length(1)]).areas(download_area);
        let percent = percent(download.downloaded, download.total.unwrap_or(0));
        let total = download.total.unwrap_or(0);

        frame.render_widget(
            Paragraph::new(format!("downloading \"{}\"", download.name))
                .style(Style::new().fg(theme::COMMENT))
                .block(Block::new().padding(Padding::horizontal(1))),
            name_area,
        );
        frame.render_widget(
            Gauge::default()
                .percent(percent)
                .label(format!(
                    "{percent}% · {} / {}",
                    format_volume(download.downloaded),
                    format_volume(total)
                ))
                .gauge_style(Style::new().fg(theme::CYAN).bg(theme::BG_HIGHLIGHT)),
            gauge_area,
        );
    }

    let mut help = String::from(
        "↑↓ select · u upload · s download · c API link · p presigned · d delete · r refresh · q quit",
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
