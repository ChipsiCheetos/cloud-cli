use std::io::Write;
use std::time::Duration;

use anyhow::{Context, Result};
use crossterm::event::{Event, EventStream, KeyEventKind};
use crossterm::queue;
use crossterm::terminal::{BeginSynchronizedUpdate, EndSynchronizedUpdate};
use futures_util::StreamExt;
use tokio::sync::mpsc;

use crate::api::ApiClient;
use crate::app::{App, Msg};
use crate::config::AppConfig;
use crate::input::Key;
use crate::ui::{self, ViewState};

/// Запускает TUI. Терминал восстанавливается при любом исходе:
/// `ratatui::init()` уже ставит panic hook, а `restore()` ниже
/// покрывает обычное завершение и ошибки из цикла.
pub async fn run(config: AppConfig, client: ApiClient) -> Result<()> {
    let mut terminal = ratatui::init();
    let result = run_loop(&mut terminal, config, client).await;
    ratatui::restore();
    result
}

async fn run_loop(
    terminal: &mut ratatui::DefaultTerminal,
    config: AppConfig,
    client: ApiClient,
) -> Result<()> {
    let (tx, mut rx) = mpsc::channel::<Msg>(64);
    let mut app = App::new(tx, client, config);
    app.start();

    let mut view = ViewState::default();
    let mut events = EventStream::new();
    let mut tick = tokio::time::interval(Duration::from_millis(250));

    while !app.should_quit {
        draw_frame(terminal, &app, &mut view)?;

        tokio::select! {
            maybe_event = events.next() => match maybe_event {
                Some(Ok(Event::Key(event))) if event.kind == KeyEventKind::Press => {
                    if let Some(key) = Key::from_event(event) {
                        app.update(Msg::Key(key));
                    }
                }
                Some(Ok(_)) => {}
                Some(Err(err)) => return Err(err).context("failed to read a terminal event"),
                None => break,
            },
            _ = tick.tick() => app.update(Msg::Tick),
            maybe_msg = rx.recv() => {
                if let Some(msg) = maybe_msg {
                    app.update(msg);
                }
            }
        }
    }

    Ok(())
}

/// Рисует кадр внутри synchronized output (`CSI ?2026h` / `CSI ?2026l`).
///
/// При ресайзе ratatui перерисовывает всё заново, и без синхронизации
/// терминал успевает показать пустой экран между кадрами.
fn draw_frame(
    terminal: &mut ratatui::DefaultTerminal,
    app: &App,
    view: &mut ViewState,
) -> Result<()> {
    queue!(terminal.backend_mut(), BeginSynchronizedUpdate)
        .context("failed to begin a synchronized frame")?;

    let draw_result = terminal
        .draw(|frame| ui::draw(frame, app, view))
        .map(|_| ())
        .context("failed to draw the frame");

    // `End` отправляем даже при ошибке: иначе терминал останется в режиме синхронизации.
    let end_result = queue!(terminal.backend_mut(), EndSynchronizedUpdate)
        .and_then(|()| terminal.backend_mut().flush())
        .context("failed to end the synchronized frame");

    draw_result?;
    end_result
}
