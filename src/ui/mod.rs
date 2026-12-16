mod components;
mod modals;
mod overlays;
mod screens;
mod theme;

use ratatui::Frame;
use ratatui::style::Style;
use ratatui::widgets::{Block, TableState};

use crate::app::{App, Modal, Screen};

/// Состояние отрисовки, которое живёт между кадрами: прокрутка таблицы.
#[derive(Default)]
pub struct ViewState {
    table: TableState,
}

/// Рисует кадр. `App` только читается, меняется лишь `ViewState`.
pub fn draw(frame: &mut Frame, app: &App, view: &mut ViewState) {
    let area = frame.area();
    frame.render_widget(
        Block::new().style(Style::new().bg(theme::BG).fg(theme::FG)),
        area,
    );

    let outer = Block::bordered()
        .border_style(Style::new().fg(theme::BLUE))
        .title(format!(" cloud-cli · {} ", app.base_url))
        .title_style(Style::new().fg(theme::FG).bold());
    let inner = outer.inner(area);
    frame.render_widget(outer, area);

    match app.screen {
        Screen::Login => screens::draw_login(frame, app, inner),
        Screen::FileList => screens::draw_file_list(frame, app, view, inner),
    }

    match &app.modal {
        Some(Modal::Upload(form)) => modals::draw_upload(frame, form, inner),
        Some(Modal::Prompt(prompt)) => modals::draw_prompt(frame, prompt, inner),
        None => {}
    }

    // Уведомления рисуем последними: они должны быть поверх таблицы и модалок.
    overlays::draw_notifications(frame, app, inner);
}
