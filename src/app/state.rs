#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Login,
    FileList,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoginField {
    Email,
    Password,
}

impl LoginField {
    pub(super) fn next(self) -> Self {
        match self {
            Self::Email => Self::Password,
            Self::Password => Self::Email,
        }
    }

    pub(super) fn prev(self) -> Self {
        match self {
            Self::Email => Self::Password,
            Self::Password => Self::Email,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UploadField {
    Path,
    Password,
    Ttl,
    MaxDownloads,
}

impl UploadField {
    pub(super) fn next(self) -> Self {
        match self {
            Self::Path => Self::Password,
            Self::Password => Self::Ttl,
            Self::Ttl => Self::MaxDownloads,
            Self::MaxDownloads => Self::Path,
        }
    }

    pub(super) fn prev(self) -> Self {
        match self {
            Self::Path => Self::MaxDownloads,
            Self::Password => Self::Path,
            Self::Ttl => Self::Password,
            Self::MaxDownloads => Self::Ttl,
        }
    }
}

pub struct UploadForm {
    pub path: String,
    pub password: String,
    pub ttl: String,
    pub max_downloads: String,
    pub focus: UploadField,
    /// Пока запрос в полёте, модалка не закрывается и не принимает ввод.
    pub busy: bool,
    /// Сколько байт файла уже прочитано и передано в HTTP-стек.
    pub sent: u64,
    /// Размер файла; 0, пока задача не прочитала метаданные.
    pub total: u64,
}

impl Default for UploadForm {
    fn default() -> Self {
        Self {
            path: String::new(),
            password: String::new(),
            ttl: String::new(),
            max_downloads: String::new(),
            focus: UploadField::Path,
            busy: false,
            sent: 0,
            total: 0,
        }
    }
}

/// Активное скачивание: имя, прогресс и известный общий размер.
pub struct Download {
    pub name: String,
    pub downloaded: u64,
    pub total: Option<u64>,
}

pub struct Prompt {
    pub title: String,
    /// Уточнение под заголовком; рисуется через пустую строку.
    pub hint: Option<String>,
    /// `Some` — модалка просит пароль файла, `None` — подтверждение.
    pub input: Option<String>,
    pub action: PromptAction,
}

pub enum PromptAction {
    ConfirmDelete {
        file_id: String,
    },
    PasswordForDelete {
        file_id: String,
    },
    PasswordForPresigned {
        file_id: String,
    },
    PasswordForDownload {
        file_id: String,
        file_name: String,
        size_bytes: i64,
    },
}

/// Открытое модальное окно: одновременно может быть только одно.
pub enum Modal {
    Upload(UploadForm),
    Prompt(Prompt),
}
