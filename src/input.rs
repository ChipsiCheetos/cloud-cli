use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

/// Клавиша в терминах слоя состояния. Терминальные коды `crossterm`
/// превращаются здесь, чтобы `app` не зависел от библиотек терминала.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Char(char),
    Ctrl(char),
    Enter,
    Esc,
    Tab,
    BackTab,
    Up,
    Down,
    Backspace,
}

impl Key {
    /// Переводит событие crossterm в `Key`; `None` — клавиша не используется.
    pub fn from_event(event: KeyEvent) -> Option<Self> {
        let ctrl = event.modifiers.contains(KeyModifiers::CONTROL);
        let alt = event.modifiers.contains(KeyModifiers::ALT);
        let shift = event.modifiers.contains(KeyModifiers::SHIFT);

        match event.code {
            KeyCode::Char(ch) if ctrl => Some(Self::Ctrl(ch)),
            KeyCode::Char(ch) if !alt => Some(Self::Char(ch)),
            KeyCode::Enter => Some(Self::Enter),
            KeyCode::Esc => Some(Self::Esc),
            KeyCode::Tab if shift => Some(Self::BackTab),
            KeyCode::Tab => Some(Self::Tab),
            KeyCode::BackTab => Some(Self::BackTab),
            KeyCode::Up => Some(Self::Up),
            KeyCode::Down => Some(Self::Down),
            KeyCode::Backspace => Some(Self::Backspace),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Key;
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    fn event(code: KeyCode, modifiers: KeyModifiers) -> KeyEvent {
        KeyEvent::new(code, modifiers)
    }

    #[test]
    fn maps_terminal_events_to_keys() {
        assert_eq!(
            Key::from_event(event(KeyCode::Tab, KeyModifiers::NONE)),
            Some(Key::Tab)
        );
        assert_eq!(
            Key::from_event(event(KeyCode::Tab, KeyModifiers::SHIFT)),
            Some(Key::BackTab)
        );
        assert_eq!(
            Key::from_event(event(KeyCode::BackTab, KeyModifiers::SHIFT)),
            Some(Key::BackTab)
        );
        assert_eq!(
            Key::from_event(event(KeyCode::Char('м'), KeyModifiers::CONTROL)),
            Some(Key::Ctrl('м'))
        );
        assert_eq!(
            Key::from_event(event(KeyCode::Char('Q'), KeyModifiers::SHIFT)),
            Some(Key::Char('Q'))
        );
        assert_eq!(
            Key::from_event(event(KeyCode::Char('x'), KeyModifiers::ALT)),
            None
        );
        assert_eq!(
            Key::from_event(event(KeyCode::F(1), KeyModifiers::NONE)),
            None
        );
    }
}
