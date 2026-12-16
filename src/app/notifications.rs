/// Сколько тиков (по 250 мс) уведомление висит на экране: 40 × 250 мс = 10 с.
const NOTIFICATION_TTL_TICKS: u64 = 40;

/// Сколько уведомлений показываем одновременно.
const MAX_NOTIFICATIONS: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotificationKind {
    Success,
    Error,
    Warning,
    Info,
}

pub struct Notification {
    pub kind: NotificationKind,
    pub text: String,
    tick: u64,
}

/// Стек уведомлений: новые первыми в `items()`, дубли лишь продлевают таймер.
#[derive(Default)]
pub struct Notifications {
    items: Vec<Notification>,
    tick: u64,
}

impl Notifications {
    pub fn push(&mut self, kind: NotificationKind, text: String) {
        if let Some(existing) = self
            .items
            .iter_mut()
            .find(|item| item.kind == kind && item.text == text)
        {
            existing.tick = self.tick;
            return;
        }

        self.items.insert(
            0,
            Notification {
                kind,
                text,
                tick: self.tick,
            },
        );
        self.items.truncate(MAX_NOTIFICATIONS);
    }

    /// Один тик таймера: устаревшие уведомления исчезают.
    pub fn tick(&mut self) {
        self.tick = self.tick.wrapping_add(1);
        let tick = self.tick;
        self.items
            .retain(|item| tick.wrapping_sub(item.tick) <= NOTIFICATION_TTL_TICKS);
    }

    pub fn items(&self) -> &[Notification] {
        &self.items
    }
}

#[cfg(test)]
mod tests {
    use super::{NotificationKind, Notifications};

    #[test]
    fn keeps_newest_three_notifications() {
        let mut notifications = Notifications::default();
        for text in ["one", "two", "three", "four"] {
            notifications.push(NotificationKind::Info, text.to_owned());
        }

        let texts: Vec<&str> = notifications
            .items()
            .iter()
            .map(|item| item.text.as_str())
            .collect();
        assert_eq!(texts, ["four", "three", "two"]);
    }

    #[test]
    fn duplicate_refreshes_timer_instead_of_adding() {
        let mut notifications = Notifications::default();
        notifications.push(NotificationKind::Info, "syncing".to_owned());

        for _ in 0..30 {
            notifications.tick();
        }
        notifications.push(NotificationKind::Info, "syncing".to_owned());
        assert_eq!(notifications.items().len(), 1);

        for _ in 0..30 {
            notifications.tick();
        }
        assert_eq!(notifications.items().len(), 1);
    }

    #[test]
    fn removes_expired_notifications() {
        let mut notifications = Notifications::default();
        notifications.push(NotificationKind::Error, "failed".to_owned());

        for _ in 0..40 {
            notifications.tick();
        }
        assert_eq!(notifications.items().len(), 1);

        notifications.tick();
        assert!(notifications.items().is_empty());
    }
}
