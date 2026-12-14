use std::path::Path;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::widgets::TableState;
use tokio::sync::mpsc;

use crate::api::{ApiClient, FileResponse};
use crate::config::AppConfig;

/// Сколько тиков (по 250 мс) уведомление висит на экране: 40 × 250 мс = 10 с.
const NOTIFICATION_TTL_TICKS: u64 = 40;

/// Сколько уведомлений показываем одновременно.
const MAX_NOTIFICATIONS: usize = 3;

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
    fn next(self) -> Self {
        match self {
            Self::Email => Self::Password,
            Self::Password => Self::Email,
        }
    }

    fn prev(self) -> Self {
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
    fn next(self) -> Self {
        match self {
            Self::Path => Self::Password,
            Self::Password => Self::Ttl,
            Self::Ttl => Self::MaxDownloads,
            Self::MaxDownloads => Self::Path,
        }
    }

    fn prev(self) -> Self {
        match self {
            Self::Path => Self::MaxDownloads,
            Self::Password => Self::Path,
            Self::Ttl => Self::Password,
            Self::MaxDownloads => Self::Ttl,
        }
    }
}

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

pub struct UploadForm {
    pub path: String,
    pub password: String,
    pub ttl: String,
    pub max_downloads: String,
    pub focus: UploadField,
}

impl Default for UploadForm {
    fn default() -> Self {
        Self {
            path: String::new(),
            password: String::new(),
            ttl: String::new(),
            max_downloads: String::new(),
            focus: UploadField::Path,
        }
    }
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
    ConfirmDelete { file_id: String },
    PasswordForDelete { file_id: String },
    PasswordForPresigned { file_id: String },
}

/// События одного канала: клавиши, тик и ответы фоновых задач.
pub enum Msg {
    Key(KeyEvent),
    Tick,
    LoginDone {
        token: Result<String, String>,
        save_error: Option<String>,
    },
    FilesLoaded(Result<Vec<FileResponse>, String>),
    UploadDone(Result<FileResponse, String>),
    DeleteDone(Result<(String, String), String>),
    PresignedReady(Result<(String, String), String>),
}

pub struct App {
    tx: mpsc::Sender<Msg>,
    client: ApiClient,
    config: AppConfig,
    pub base_url: String,
    pub should_quit: bool,
    pub screen: Screen,
    token: Option<String>,
    pub files: Vec<FileResponse>,
    pub table_state: TableState,
    pub files_loading: bool,
    pub login_email: String,
    pub login_password: String,
    pub login_focus: LoginField,
    pub login_busy: bool,
    pub upload_open: bool,
    pub upload: UploadForm,
    pub upload_busy: bool,
    pub prompt: Option<Prompt>,
    pub notifications: Vec<Notification>,
    tick: u64,
}

impl App {
    pub fn new(tx: mpsc::Sender<Msg>, client: ApiClient, config: AppConfig) -> Self {
        let base_url = client.base_url().to_owned();
        let token = config.access_token.clone();
        let screen = if token.is_some() {
            Screen::FileList
        } else {
            Screen::Login
        };

        Self {
            tx,
            client,
            config,
            base_url,
            should_quit: false,
            screen,
            token,
            files: Vec::new(),
            table_state: TableState::default(),
            files_loading: false,
            login_email: String::new(),
            login_password: String::new(),
            login_focus: LoginField::Email,
            login_busy: false,
            upload_open: false,
            upload: UploadForm::default(),
            upload_busy: false,
            prompt: None,
            notifications: Vec::new(),
            tick: 0,
        }
    }

    /// Если в конфиге уже есть токен, сразу грузим список.
    pub fn start(&mut self) {
        if self.token.is_some() {
            self.load_files();
        }
    }

    pub fn update(&mut self, msg: Msg) {
        match msg {
            Msg::Key(key) => self.on_key(key),
            Msg::Tick => {
                self.tick = self.tick.wrapping_add(1);
                let tick = self.tick;
                self.notifications
                    .retain(|item| tick.wrapping_sub(item.tick) <= NOTIFICATION_TTL_TICKS);
            }
            Msg::LoginDone { token, save_error } => {
                self.login_busy = false;
                match token {
                    Ok(token) => {
                        self.config.access_token = Some(token.clone());
                        self.token = Some(token);
                        self.screen = Screen::FileList;
                        self.login_password.clear();
                        match save_error {
                            Some(err) => self.notify(
                                NotificationKind::Warning,
                                format!("signed in, but the token was not saved: {err}"),
                            ),
                            None => self.notify(NotificationKind::Success, "signed in".to_owned()),
                        }
                        self.load_files();
                    }
                    Err(err) => {
                        self.notify(NotificationKind::Error, format!("sign-in failed: {err}"))
                    }
                }
            }
            Msg::FilesLoaded(result) => {
                self.files_loading = false;
                match result {
                    Ok(files) => {
                        let previous = self.table_state.selected().unwrap_or(0);
                        self.files = files;
                        if self.files.is_empty() {
                            self.table_state.select(None);
                        } else {
                            self.table_state
                                .select(Some(previous.min(self.files.len() - 1)));
                        }
                    }
                    Err(err) if self.files.is_empty() && looks_unauthorized(&err) => {
                        self.token = None;
                        self.config.access_token = None;
                        let config = self.config.clone();
                        tokio::spawn(async move {
                            let _ = config.save();
                        });
                        self.screen = Screen::Login;
                        self.notify(
                            NotificationKind::Error,
                            "session expired - sign in again".to_owned(),
                        );
                    }
                    Err(err) => self.notify(NotificationKind::Error, err),
                }
            }
            Msg::UploadDone(result) => {
                self.upload_busy = false;
                match result {
                    Ok(file) => {
                        self.upload_open = false;
                        self.upload = UploadForm::default();
                        self.notify(
                            NotificationKind::Success,
                            format!("uploaded: {}", file.original_name),
                        );
                        self.load_files();
                    }
                    Err(err) => {
                        self.notify(NotificationKind::Error, format!("upload failed: {err}"))
                    }
                }
            }
            Msg::DeleteDone(result) => match result {
                Ok((file_id, status)) => {
                    let name = self.file_name(&file_id);
                    self.notify(
                        NotificationKind::Success,
                        format!("deleted \"{name}\" ({status})"),
                    );
                    self.load_files();
                }
                Err(err) => self.notify(NotificationKind::Error, format!("delete failed: {err}")),
            },
            Msg::PresignedReady(result) => match result {
                Ok((file_id, url)) => {
                    let name = self.file_name(&file_id);
                    match self.copy_to_clipboard(&url) {
                        Ok(()) => self.notify(
                            NotificationKind::Success,
                            format!("presigned link to \"{name}\" copied (60 s)"),
                        ),
                        Err(err) => self.notify(NotificationKind::Error, err),
                    }
                }
                Err(err) => self.notify(NotificationKind::Error, format!("presigned link: {err}")),
            },
        }
    }

    fn on_key(&mut self, key: KeyEvent) {
        if is_ctrl(&key, 'c', 'с') {
            self.should_quit = true;
            return;
        }

        if self.prompt.is_some() {
            self.on_prompt_key(key);
            return;
        }
        if self.upload_open {
            self.on_upload_key(key);
            return;
        }

        match self.screen {
            Screen::Login => self.on_login_key(key),
            Screen::FileList => self.on_list_key(key),
        }
    }

    fn on_login_key(&mut self, key: KeyEvent) {
        if is_ctrl(&key, 'v', 'м') {
            if let Some(text) = self.clipboard_text() {
                let text = single_line(&text);
                match self.login_focus {
                    LoginField::Email => self.login_email.push_str(&text),
                    LoginField::Password => self.login_password.push_str(&text),
                }
            }
            return;
        }

        match key.code {
            KeyCode::Tab if key.modifiers.contains(KeyModifiers::SHIFT) => {
                self.login_focus = self.login_focus.prev();
            }
            KeyCode::BackTab => self.login_focus = self.login_focus.prev(),
            KeyCode::Tab | KeyCode::Down => self.login_focus = self.login_focus.next(),
            KeyCode::Up => self.login_focus = self.login_focus.prev(),
            KeyCode::Enter => self.submit_login(),
            KeyCode::Backspace => match self.login_focus {
                LoginField::Email => {
                    self.login_email.pop();
                }
                LoginField::Password => {
                    self.login_password.pop();
                }
            },
            _ => {
                if let Some(ch) = typed(&key) {
                    match self.login_focus {
                        LoginField::Email => self.login_email.push(ch),
                        LoginField::Password => self.login_password.push(ch),
                    }
                }
            }
        }
    }

    fn submit_login(&mut self) {
        if self.login_busy {
            return;
        }

        let email = self.login_email.trim().to_owned();
        if email.is_empty() || self.login_password.is_empty() {
            self.notify(
                NotificationKind::Error,
                "enter email and password".to_owned(),
            );
            return;
        }

        self.login_busy = true;
        self.notify(NotificationKind::Info, "signing in...".to_owned());

        let client = self.client.clone();
        let tx = self.tx.clone();
        let mut config = self.config.clone();
        let password = self.login_password.clone();

        tokio::spawn(async move {
            match client.login(&email, &password).await {
                Ok(token) => {
                    config.access_token = Some(token.access_token.clone());
                    let save_error = config.save().err().map(|err| format!("{err:#}"));
                    let _ = tx
                        .send(Msg::LoginDone {
                            token: Ok(token.access_token),
                            save_error,
                        })
                        .await;
                }
                Err(err) => {
                    let _ = tx
                        .send(Msg::LoginDone {
                            token: Err(format!("{err:#}")),
                            save_error: None,
                        })
                        .await;
                }
            }
        });
    }

    fn on_list_key(&mut self, key: KeyEvent) {
        if key.code == KeyCode::Up || is_char(&key, 'k', 'л') {
            self.select_prev();
        } else if key.code == KeyCode::Down || is_char(&key, 'j', 'о') {
            self.select_next();
        } else if is_char(&key, 'q', 'й') {
            self.should_quit = true;
        } else if is_char(&key, 'u', 'г') {
            self.open_upload();
        } else if is_char(&key, 'c', 'с') {
            self.copy_api_link();
        } else if is_char(&key, 'p', 'з') {
            self.request_presigned();
        } else if is_char(&key, 'd', 'в') {
            self.request_delete();
        } else if is_char(&key, 'r', 'к') {
            self.load_files();
        }
    }

    fn select_next(&mut self) {
        if self.files.is_empty() {
            return;
        }
        let next = match self.table_state.selected() {
            Some(index) => (index + 1) % self.files.len(),
            None => 0,
        };
        self.table_state.select(Some(next));
    }

    fn select_prev(&mut self) {
        if self.files.is_empty() {
            return;
        }
        let prev = match self.table_state.selected() {
            Some(0) | None => self.files.len() - 1,
            Some(index) => index - 1,
        };
        self.table_state.select(Some(prev));
    }

    fn selected_file(&self) -> Option<&FileResponse> {
        self.table_state
            .selected()
            .and_then(|index| self.files.get(index))
    }

    fn load_files(&mut self) {
        let Some(token) = self.token.clone() else {
            return;
        };

        self.files_loading = true;
        let client = self.client.clone();
        let tx = self.tx.clone();

        tokio::spawn(async move {
            let result = client
                .list_files(&token)
                .await
                .map_err(|err| format!("{err:#}"));
            let _ = tx.send(Msg::FilesLoaded(result)).await;
        });
    }

    fn open_upload(&mut self) {
        self.upload = UploadForm::default();
        self.upload_open = true;
        self.upload_busy = false;
    }

    fn on_upload_key(&mut self, key: KeyEvent) {
        if self.upload_busy {
            return;
        }

        if key.code == KeyCode::Esc {
            self.upload_open = false;
            return;
        }

        if is_ctrl(&key, 'v', 'м') {
            if let Some(text) = self.clipboard_text() {
                let text = single_line(&text);
                self.focused_upload_field_mut().push_str(&text);
            }
            return;
        }

        match key.code {
            KeyCode::Tab if key.modifiers.contains(KeyModifiers::SHIFT) => {
                self.upload.focus = self.upload.focus.prev();
            }
            KeyCode::Tab | KeyCode::Down => self.upload.focus = self.upload.focus.next(),
            KeyCode::BackTab | KeyCode::Up => self.upload.focus = self.upload.focus.prev(),
            KeyCode::Enter => self.submit_upload(),
            KeyCode::Backspace => {
                self.focused_upload_field_mut().pop();
            }
            _ => {
                if let Some(ch) = typed(&key) {
                    self.focused_upload_field_mut().push(ch);
                }
            }
        }
    }

    fn focused_upload_field_mut(&mut self) -> &mut String {
        match self.upload.focus {
            UploadField::Path => &mut self.upload.path,
            UploadField::Password => &mut self.upload.password,
            UploadField::Ttl => &mut self.upload.ttl,
            UploadField::MaxDownloads => &mut self.upload.max_downloads,
        }
    }

    fn submit_upload(&mut self) {
        if self.upload_busy {
            return;
        }

        let path = self.upload.path.trim().trim_matches('"').trim().to_owned();
        if path.is_empty() {
            self.notify(NotificationKind::Error, "file path is required".to_owned());
            return;
        }

        let ttl_seconds = match self.upload.ttl.trim() {
            "" => None,
            raw => match raw.parse::<u64>() {
                Ok(value) if value > 0 => Some(value),
                Ok(_) => {
                    self.notify(
                        NotificationKind::Error,
                        "TTL must be greater than 0".to_owned(),
                    );
                    return;
                }
                Err(_) => {
                    self.notify(
                        NotificationKind::Error,
                        "TTL must be a whole number of seconds".to_owned(),
                    );
                    return;
                }
            },
        };

        let max_downloads = match self.upload.max_downloads.trim() {
            "" => None,
            raw => match raw.parse::<i32>() {
                Ok(value) if value > 0 => Some(value),
                Ok(_) => {
                    self.notify(
                        NotificationKind::Error,
                        "max downloads must be greater than 0".to_owned(),
                    );
                    return;
                }
                Err(_) => {
                    self.notify(
                        NotificationKind::Error,
                        "max downloads must be a whole number".to_owned(),
                    );
                    return;
                }
            },
        };

        let password = if self.upload.password.is_empty() {
            None
        } else {
            Some(self.upload.password.clone())
        };

        let Some(token) = self.token.clone() else {
            self.notify(
                NotificationKind::Error,
                "no token - sign in again".to_owned(),
            );
            return;
        };

        self.upload_busy = true;
        self.notify(NotificationKind::Info, "uploading file...".to_owned());

        let client = self.client.clone();
        let tx = self.tx.clone();

        tokio::spawn(async move {
            let result = client
                .upload_file(
                    &token,
                    Path::new(&path),
                    password.as_deref(),
                    max_downloads,
                    ttl_seconds,
                )
                .await
                .map_err(|err| format!("{err:#}"));
            let _ = tx.send(Msg::UploadDone(result)).await;
        });
    }

    fn copy_api_link(&mut self) {
        let Some(file) = self.selected_file() else {
            self.notify(NotificationKind::Info, "no file selected".to_owned());
            return;
        };

        let url = self.client.file_url(&file.id);
        let name = file.original_name.clone();

        match self.copy_to_clipboard(&url) {
            Ok(()) => self.notify(
                NotificationKind::Success,
                format!("API link to \"{name}\" copied"),
            ),
            Err(err) => self.notify(NotificationKind::Error, err),
        }
    }

    fn request_presigned(&mut self) {
        let Some(file) = self.selected_file().cloned() else {
            self.notify(NotificationKind::Info, "no file selected".to_owned());
            return;
        };

        if file.is_password_protected {
            self.prompt = Some(Prompt {
                title: format!(
                    "File \"{}\" is password-protected",
                    short_name(&file.original_name, 40)
                ),
                hint: Some("Enter the password to get the link.".to_owned()),
                input: Some(String::new()),
                action: PromptAction::PasswordForPresigned { file_id: file.id },
            });
        } else {
            self.spawn_presigned(file.id, None);
        }
    }

    fn spawn_presigned(&mut self, file_id: String, password: Option<String>) {
        self.notify(
            NotificationKind::Info,
            "requesting presigned link...".to_owned(),
        );

        let client = self.client.clone();
        let tx = self.tx.clone();

        tokio::spawn(async move {
            let result = client
                .download_url(&file_id, password.as_deref())
                .await
                .map(|url| (file_id.clone(), url))
                .map_err(|err| format!("{err:#}"));
            let _ = tx.send(Msg::PresignedReady(result)).await;
        });
    }

    fn request_delete(&mut self) {
        let Some(file) = self.selected_file().cloned() else {
            self.notify(NotificationKind::Info, "no file selected".to_owned());
            return;
        };

        let title = format!("Delete \"{}\"?", short_name(&file.original_name, 40));
        self.prompt = Some(if file.is_password_protected {
            Prompt {
                title,
                hint: Some("File is password-protected - enter the password.".to_owned()),
                input: Some(String::new()),
                action: PromptAction::PasswordForDelete { file_id: file.id },
            }
        } else {
            Prompt {
                title,
                hint: None,
                input: None,
                action: PromptAction::ConfirmDelete { file_id: file.id },
            }
        });
    }

    fn on_prompt_key(&mut self, key: KeyEvent) {
        let Some(mut prompt) = self.prompt.take() else {
            return;
        };
        let editable = prompt.input.is_some();

        match key.code {
            KeyCode::Esc => return,
            KeyCode::Enter => {
                self.confirm_prompt(prompt);
                return;
            }
            KeyCode::Backspace if editable => {
                if let Some(input) = prompt.input.as_mut() {
                    input.pop();
                }
            }
            _ if is_char(&key, 'y', 'н') && !editable => {
                self.confirm_prompt(prompt);
                return;
            }
            _ if is_char(&key, 'n', 'т') && !editable => return,
            _ => {
                if is_ctrl(&key, 'v', 'м') && editable {
                    if let Some(text) = self.clipboard_text()
                        && let Some(input) = prompt.input.as_mut()
                    {
                        input.push_str(&single_line(&text));
                    }
                } else if let Some(ch) = typed(&key)
                    && let Some(input) = prompt.input.as_mut()
                {
                    input.push(ch);
                }
            }
        }

        self.prompt = Some(prompt);
    }

    fn confirm_prompt(&mut self, mut prompt: Prompt) {
        match prompt.action {
            PromptAction::ConfirmDelete { file_id } => self.spawn_delete(file_id, None),
            PromptAction::PasswordForDelete { file_id } => {
                let password = prompt.input.take().filter(|value| !value.is_empty());
                self.spawn_delete(file_id, password);
            }
            PromptAction::PasswordForPresigned { file_id } => {
                let password = prompt.input.take().filter(|value| !value.is_empty());
                self.spawn_presigned(file_id, password);
            }
        }
    }

    fn spawn_delete(&mut self, file_id: String, password: Option<String>) {
        let Some(token) = self.token.clone() else {
            self.notify(
                NotificationKind::Error,
                "no token - sign in again".to_owned(),
            );
            return;
        };

        self.notify(NotificationKind::Info, "deleting file...".to_owned());

        let client = self.client.clone();
        let tx = self.tx.clone();

        tokio::spawn(async move {
            let result = client
                .delete_file(&token, &file_id, password.as_deref())
                .await
                .map(|status| (file_id.clone(), status.status))
                .map_err(|err| format!("{err:#}"));
            let _ = tx.send(Msg::DeleteDone(result)).await;
        });
    }

    fn file_name(&self, file_id: &str) -> String {
        self.files
            .iter()
            .find(|file| file.id == file_id)
            .map(|file| file.original_name.clone())
            .unwrap_or_else(|| file_id.to_owned())
    }

    fn copy_to_clipboard(&self, text: &str) -> Result<(), String> {
        arboard::Clipboard::new()
            .and_then(|mut clipboard| clipboard.set_text(text.to_owned()))
            .map_err(|err| format!("clipboard unavailable: {err}"))
    }

    fn clipboard_text(&mut self) -> Option<String> {
        match arboard::Clipboard::new().and_then(|mut clipboard| clipboard.get_text()) {
            Ok(text) => Some(text),
            Err(err) => {
                self.notify(
                    NotificationKind::Error,
                    format!("failed to read clipboard: {err}"),
                );
                None
            }
        }
    }

    fn notify(&mut self, kind: NotificationKind, text: String) {
        if let Some(existing) = self
            .notifications
            .iter_mut()
            .find(|item| item.kind == kind && item.text == text)
        {
            existing.tick = self.tick;
            return;
        }

        self.notifications.insert(
            0,
            Notification {
                kind,
                text,
                tick: self.tick,
            },
        );
        self.notifications.truncate(MAX_NOTIFICATIONS);
    }
}

fn typed(key: &KeyEvent) -> Option<char> {
    match key.code {
        KeyCode::Char(ch)
            if !key.modifiers.contains(KeyModifiers::CONTROL)
                && !key.modifiers.contains(KeyModifiers::ALT) =>
        {
            Some(ch)
        }
        _ => None,
    }
}

/// Сравнение букв без учёта регистра. `to_lowercase()` у `char` возвращает
/// итератор, поэтому сравниваем через `Iterator::eq` — так работает и кириллица.
fn same_letter(ch: char, expected: char) -> bool {
    ch.to_lowercase().eq(expected.to_lowercase())
}

/// Горячая клавиша без модификаторов, латиница или кириллица —
/// команды работают в любой раскладке.
fn is_char(key: &KeyEvent, latin: char, cyrillic: char) -> bool {
    if key.modifiers.contains(KeyModifiers::CONTROL) || key.modifiers.contains(KeyModifiers::ALT) {
        return false;
    }

    match key.code {
        KeyCode::Char(ch) => same_letter(ch, latin) || same_letter(ch, cyrillic),
        _ => false,
    }
}

/// Ctrl+буква с учётом раскладки: `Ctrl+V` и `Ctrl+М`, `Ctrl+C` и `Ctrl+С`.
fn is_ctrl(key: &KeyEvent, latin: char, cyrillic: char) -> bool {
    key.modifiers.contains(KeyModifiers::CONTROL)
        && matches!(key.code, KeyCode::Char(ch) if same_letter(ch, latin) || same_letter(ch, cyrillic))
}

/// В буфер попадает только одна строка: переводы строк в поля не нужны.
fn single_line(text: &str) -> String {
    text.trim().replace(['\r', '\n'], " ")
}

/// Обрезает имя файла для заголовка модалки, чтобы тот не переносился.
fn short_name(name: &str, max_chars: usize) -> String {
    let mut chars = name.chars();
    let short: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{short}…")
    } else {
        short
    }
}

fn looks_unauthorized(error: &str) -> bool {
    error.contains("401")
}
