use crate::input::Key;

/// Сравнение букв без учёта регистра. `to_lowercase()` у `char` возвращает
/// итератор, поэтому сравниваем через `Iterator::eq` — так работает и кириллица.
fn same_letter(ch: char, expected: char) -> bool {
    ch.to_lowercase().eq(expected.to_lowercase())
}

/// Горячая клавиша без модификаторов, латиница или кириллица —
/// команды работают в любой раскладке.
pub(super) fn is_char(key: Key, latin: char, cyrillic: char) -> bool {
    matches!(key, Key::Char(ch) if same_letter(ch, latin) || same_letter(ch, cyrillic))
}

/// Ctrl+буква с учётом раскладки: `Ctrl+V` и `Ctrl+М`, `Ctrl+C` и `Ctrl+С`.
pub(super) fn is_ctrl(key: Key, latin: char, cyrillic: char) -> bool {
    matches!(key, Key::Ctrl(ch) if same_letter(ch, latin) || same_letter(ch, cyrillic))
}

#[cfg(test)]
mod tests {
    use super::{is_char, is_ctrl};
    use crate::input::Key;

    #[test]
    fn hotkeys_work_in_both_layouts() {
        assert!(is_char(Key::Char('q'), 'q', 'й'));
        assert!(is_char(Key::Char('Й'), 'q', 'й'));
        assert!(is_char(Key::Char('D'), 'd', 'в'));
        assert!(!is_char(Key::Ctrl('c'), 'c', 'с'));
        assert!(!is_char(Key::Char('x'), 'q', 'й'));
    }

    #[test]
    fn ctrl_hotkeys_work_in_both_layouts() {
        assert!(is_ctrl(Key::Ctrl('v'), 'v', 'м'));
        assert!(is_ctrl(Key::Ctrl('М'), 'v', 'м'));
        assert!(is_ctrl(Key::Ctrl('с'), 'c', 'с'));
        assert!(!is_ctrl(Key::Char('c'), 'c', 'с'));
    }
}
