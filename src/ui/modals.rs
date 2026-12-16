use ratatui::Frame;
use ratatui::layout::{Alignment, Constraint, Layout, Rect};
use ratatui::style::Style;
use ratatui::text::Line;
use ratatui::widgets::{Block, Clear, Gauge, Padding, Paragraph};

use super::components::{format_volume, masked, percent, popup, render_field};
use super::theme;
use crate::app::{Prompt, UploadField, UploadForm};

pub(super) fn draw_upload(frame: &mut Frame, form: &UploadForm, area: Rect) {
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
        &form.path,
        form.focus == UploadField::Path,
    );
    render_field(
        frame,
        password_area,
        " password (optional) ",
        &masked(&form.password),
        form.focus == UploadField::Password,
    );
    render_field(
        frame,
        ttl_area,
        " TTL, seconds (optional) ",
        &form.ttl,
        form.focus == UploadField::Ttl,
    );
    render_field(
        frame,
        max_area,
        " max downloads (optional) ",
        &form.max_downloads,
        form.focus == UploadField::MaxDownloads,
    );

    if form.busy {
        let percent = percent(form.sent, form.total);
        frame.render_widget(
            Gauge::default()
                .percent(percent)
                .label(format!(
                    "uploading {percent}% · {} / {}",
                    format_volume(form.sent),
                    format_volume(form.total)
                ))
                .gauge_style(Style::new().fg(theme::PURPLE).bg(theme::BG_HIGHLIGHT)),
            help_area,
        );
    } else {
        let help =
            Paragraph::new("Tab/Shift+Tab/↑↓ field · Enter submit · Esc cancel · Ctrl+V paste")
                .style(Style::new().fg(theme::COMMENT))
                .alignment(Alignment::Center);
        frame.render_widget(help, help_area);
    }
}

pub(super) fn draw_prompt(frame: &mut Frame, prompt: &Prompt, area: Rect) {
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
