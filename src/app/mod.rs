mod keymap;
mod notifications;
mod state;
mod tasks;

use std::path::PathBuf;

use tokio::sync::mpsc;

use crate::api::{ApiClient, ApiError, FileResponse};
use crate::config::AppConfig;
use crate::input::Key;
use keymap::{is_char, is_ctrl};

pub use notifications::{Notification, NotificationKind, Notifications};
pub use state::{
    Download, LoginField, Modal, Prompt, PromptAction, Screen, UploadField, UploadForm,
};

/// События одного канала: клавиши, тик и ответы фоновых задач.
pub enum Msg {
    Key(Key),
    Tick,
    LoginDone {
        token: Result<String, ApiError>,
        save_error: Option<String>,
    },
    FilesLoaded(Result<Vec<FileResponse>, ApiError>),
    UploadProgress {
        sent: u64,
        total: u64,
    },
    UploadDone(Result<FileResponse, ApiError>),
    DownloadProgress {
        downloaded: u64,
        total: Option<u64>,
    },
    DownloadDone(Result<(String, PathBuf), ApiError>),
    DeleteDone(Result<(String, String), ApiError>),
    PresignedReady(Result<(String, String), ApiError>),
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
    pub selected: Option<usize>,
    pub files_loading: bool,
    pub login_email: String,
    pub login_password: String,
    pub login_focus: LoginField,
    pub login_busy: bool,
    pub modal: Option<Modal>,
    pub download: Option<Download>,
    pub notifications: Notifications,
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
            selected: None,
            files_loading: false,
            login_email: String::new(),
            login_password: String::new(),
            login_focus: LoginField::Email,
            login_busy: false,
            modal: None,
            download: None,
            notifications: Notifications::default(),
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
            Msg::Tick => self.notifications.tick(),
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
                        let previous = self.selected.unwrap_or(0);
                        self.files = files;
                        self.selected = if self.files.is_empty() {
                            None
                        } else {
                            Some(previous.min(self.files.len() - 1))
                        };
                    }
                    Err(err) if self.files.is_empty() && err.is_unauthorized() => {
                        self.token = None;
                        self.config.access_token = None;
                        tasks::save_config(self.config.clone());
                        self.screen = Screen::Login;
                        self.notify(
                            NotificationKind::Error,
                            "session expired - sign in again".to_owned(),
                        );
                    }
                    Err(err) => self.notify(
                        NotificationKind::Error,
                        format!("failed to load files: {err}"),
                    ),
                }
            }
            Msg::UploadProgress { sent, total } => {
                if let Some(Modal::Upload(form)) = &mut self.modal
                    && form.busy
                {
                    form.sent = sent;
                    form.total = total;
                }
            }
            Msg::UploadDone(result) => {
                if let Some(Modal::Upload(form)) = &mut self.modal {
                    form.busy = false;
                }
                match result {
                    Ok(file) => {
                        self.modal = None;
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
            Msg::DownloadProgress { downloaded, total } => {
                if let Some(download) = &mut self.download {
                    download.downloaded = downloaded;
                    if total.is_some() {
                        download.total = total;
                    }
                }
            }
            Msg::DownloadDone(result) => {
                self.download = None;
                match result {
                    Ok((name, path)) => self.notify(
                        NotificationKind::Success,
                        format!("downloaded \"{name}\" to {}", path.display()),
                    ),
                    Err(err) => {
                        self.notify(NotificationKind::Error, format!("download failed: {err}"))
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

    fn on_key(&mut self, key: Key) {
        if is_ctrl(key, 'c', 'с') {
            self.should_quit = true;
            return;
        }

        if let Some(modal) = self.modal.take() {
            match modal {
                Modal::Prompt(prompt) => self.on_prompt_key(key, prompt),
                Modal::Upload(form) => self.on_upload_key(key, form),
            }
            return;
        }

        match self.screen {
            Screen::Login => self.on_login_key(key),
            Screen::FileList => self.on_list_key(key),
        }
    }

    fn on_login_key(&mut self, key: Key) {
        if is_ctrl(key, 'v', 'м') {
            if let Some(text) = self.clipboard_text() {
                let text = single_line(&text);
                match self.login_focus {
                    LoginField::Email => self.login_email.push_str(&text),
                    LoginField::Password => self.login_password.push_str(&text),
                }
            }
            return;
        }

        match key {
            Key::BackTab => self.login_focus = self.login_focus.prev(),
            Key::Tab | Key::Down => self.login_focus = self.login_focus.next(),
            Key::Up => self.login_focus = self.login_focus.prev(),
            Key::Enter => self.submit_login(),
            Key::Backspace => match self.login_focus {
                LoginField::Email => {
                    self.login_email.pop();
                }
                LoginField::Password => {
                    self.login_password.pop();
                }
            },
            Key::Char(ch) => match self.login_focus {
                LoginField::Email => self.login_email.push(ch),
                LoginField::Password => self.login_password.push(ch),
            },
            _ => {}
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

        tasks::login(
            self.tx.clone(),
            self.client.clone(),
            self.config.clone(),
            email,
            self.login_password.clone(),
        );
    }

    fn on_list_key(&mut self, key: Key) {
        if key == Key::Up || is_char(key, 'k', 'л') {
            self.select_prev();
        } else if key == Key::Down || is_char(key, 'j', 'о') {
            self.select_next();
        } else if is_char(key, 'q', 'й') {
            self.should_quit = true;
        } else if is_char(key, 'u', 'г') {
            self.open_upload();
        } else if is_char(key, 'c', 'с') {
            self.copy_api_link();
        } else if is_char(key, 'p', 'з') {
            self.request_presigned();
        } else if is_char(key, 's', 'ы') {
            self.request_download();
        } else if is_char(key, 'd', 'в') {
            self.request_delete();
        } else if is_char(key, 'r', 'к') {
            self.load_files();
        }
    }

    fn select_next(&mut self) {
        if self.files.is_empty() {
            return;
        }
        let next = match self.selected {
            Some(index) => (index + 1) % self.files.len(),
            None => 0,
        };
        self.selected = Some(next);
    }

    fn select_prev(&mut self) {
        if self.files.is_empty() {
            return;
        }
        let prev = match self.selected {
            Some(0) | None => self.files.len() - 1,
            Some(index) => index - 1,
        };
        self.selected = Some(prev);
    }

    fn selected_file(&self) -> Option<&FileResponse> {
        self.selected.and_then(|index| self.files.get(index))
    }

    fn load_files(&mut self) {
        let Some(token) = self.token.clone() else {
            return;
        };

        self.files_loading = true;
        tasks::load_files(self.tx.clone(), self.client.clone(), token);
    }

    fn open_upload(&mut self) {
        self.modal = Some(Modal::Upload(UploadForm::default()));
    }

    fn on_upload_key(&mut self, key: Key, mut form: UploadForm) {
        if !form.busy {
            match key {
                Key::Esc => return,
                Key::Enter => return self.submit_upload(form),
                _ => {}
            }

            if is_ctrl(key, 'v', 'м') {
                if let Some(text) = self.clipboard_text() {
                    let text = single_line(&text);
                    focused_upload_field_mut(&mut form).push_str(&text);
                }
            } else {
                match key {
                    Key::BackTab | Key::Up => form.focus = form.focus.prev(),
                    Key::Tab | Key::Down => form.focus = form.focus.next(),
                    Key::Backspace => {
                        focused_upload_field_mut(&mut form).pop();
                    }
                    Key::Char(ch) => focused_upload_field_mut(&mut form).push(ch),
                    _ => {}
                }
            }
        }

        self.modal = Some(Modal::Upload(form));
    }

    fn submit_upload(&mut self, mut form: UploadForm) {
        if let Err(message) = self.start_upload(&mut form) {
            self.notify(NotificationKind::Error, message);
        }
        self.modal = Some(Modal::Upload(form));
    }

    fn start_upload(&mut self, form: &mut UploadForm) -> Result<(), String> {
        let path = form.path.trim().trim_matches('"').trim().to_owned();
        if path.is_empty() {
            return Err("file path is required".to_owned());
        }

        let ttl_seconds = match form.ttl.trim() {
            "" => None,
            raw => match raw.parse::<u64>() {
                Ok(value) if value > 0 => Some(value),
                Ok(_) => return Err("TTL must be greater than 0".to_owned()),
                Err(_) => return Err("TTL must be a whole number of seconds".to_owned()),
            },
        };

        let max_downloads = match form.max_downloads.trim() {
            "" => None,
            raw => match raw.parse::<i32>() {
                Ok(value) if value > 0 => Some(value),
                Ok(_) => return Err("max downloads must be greater than 0".to_owned()),
                Err(_) => return Err("max downloads must be a whole number".to_owned()),
            },
        };

        let password = if form.password.is_empty() {
            None
        } else {
            Some(form.password.clone())
        };

        let Some(token) = self.token.clone() else {
            return Err("no token - sign in again".to_owned());
        };

        form.busy = true;
        form.sent = 0;
        form.total = 0;
        self.notify(NotificationKind::Info, "uploading file...".to_owned());
        tasks::upload(
            self.tx.clone(),
            self.client.clone(),
            token,
            path,
            password,
            max_downloads,
            ttl_seconds,
        );
        Ok(())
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
            self.modal = Some(Modal::Prompt(Prompt {
                title: format!(
                    "File \"{}\" is password-protected",
                    short_name(&file.original_name, 40)
                ),
                hint: Some("Enter the password to get the link.".to_owned()),
                input: Some(String::new()),
                action: PromptAction::PasswordForPresigned { file_id: file.id },
            }));
        } else {
            self.spawn_presigned(file.id, None);
        }
    }

    fn spawn_presigned(&mut self, file_id: String, password: Option<String>) {
        self.notify(
            NotificationKind::Info,
            "requesting presigned link...".to_owned(),
        );
        tasks::presigned(self.tx.clone(), self.client.clone(), file_id, password);
    }

    fn request_download(&mut self) {
        if self.download.is_some() {
            self.notify(
                NotificationKind::Info,
                "a download is already in progress".to_owned(),
            );
            return;
        }

        let Some(file) = self.selected_file().cloned() else {
            self.notify(NotificationKind::Info, "no file selected".to_owned());
            return;
        };

        if file.is_password_protected {
            self.modal = Some(Modal::Prompt(Prompt {
                title: format!(
                    "File \"{}\" is password-protected",
                    short_name(&file.original_name, 40)
                ),
                hint: Some("Enter the password to download the file.".to_owned()),
                input: Some(String::new()),
                action: PromptAction::PasswordForDownload {
                    file_id: file.id,
                    file_name: file.original_name,
                    size_bytes: file.size_bytes,
                },
            }));
        } else {
            self.start_download(file.id, file.original_name, file.size_bytes, None);
        }
    }

    fn start_download(
        &mut self,
        file_id: String,
        file_name: String,
        size_bytes: i64,
        password: Option<String>,
    ) {
        if self.download.is_some() {
            self.notify(
                NotificationKind::Info,
                "a download is already in progress".to_owned(),
            );
            return;
        }

        self.download = Some(Download {
            name: file_name.clone(),
            downloaded: 0,
            total: Some(size_bytes.max(0) as u64),
        });
        tasks::download(
            self.tx.clone(),
            self.client.clone(),
            file_id,
            file_name,
            password,
        );
    }

    fn request_delete(&mut self) {
        let Some(file) = self.selected_file().cloned() else {
            self.notify(NotificationKind::Info, "no file selected".to_owned());
            return;
        };

        let title = format!("Delete \"{}\"?", short_name(&file.original_name, 40));
        self.modal = Some(Modal::Prompt(if file.is_password_protected {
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
        }));
    }

    fn on_prompt_key(&mut self, key: Key, mut prompt: Prompt) {
        let editable = prompt.input.is_some();

        match key {
            Key::Esc => return,
            Key::Enter => {
                self.confirm_prompt(prompt);
                return;
            }
            Key::Backspace if editable => {
                if let Some(input) = prompt.input.as_mut() {
                    input.pop();
                }
            }
            _ if is_char(key, 'y', 'н') && !editable => {
                self.confirm_prompt(prompt);
                return;
            }
            _ if is_char(key, 'n', 'т') && !editable => return,
            _ => {
                if is_ctrl(key, 'v', 'м') && editable {
                    if let Some(text) = self.clipboard_text()
                        && let Some(input) = prompt.input.as_mut()
                    {
                        input.push_str(&single_line(&text));
                    }
                } else if let Key::Char(ch) = key
                    && let Some(input) = prompt.input.as_mut()
                {
                    input.push(ch);
                }
            }
        }

        self.modal = Some(Modal::Prompt(prompt));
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
            PromptAction::PasswordForDownload {
                file_id,
                file_name,
                size_bytes,
            } => {
                let password = prompt.input.take().filter(|value| !value.is_empty());
                self.start_download(file_id, file_name, size_bytes, password);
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
        tasks::delete(
            self.tx.clone(),
            self.client.clone(),
            token,
            file_id,
            password,
        );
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
        self.notifications.push(kind, text);
    }
}

fn focused_upload_field_mut(form: &mut UploadForm) -> &mut String {
    match form.focus {
        UploadField::Path => &mut form.path,
        UploadField::Password => &mut form.password,
        UploadField::Ttl => &mut form.ttl,
        UploadField::MaxDownloads => &mut form.max_downloads,
    }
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
