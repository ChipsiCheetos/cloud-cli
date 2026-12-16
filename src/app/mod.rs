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
                    Err(err) if err.is_unauthorized() => self.expire_session(),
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
        let path = normalize_path(&form.path);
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
        if prompt.input.as_deref() == Some("") {
            self.notify(NotificationKind::Error, "enter the password".to_owned());
            self.modal = Some(Modal::Prompt(prompt));
            return;
        }

        match prompt.action {
            PromptAction::ConfirmDelete { file_id } => self.spawn_delete(file_id, None),
            PromptAction::PasswordForDelete { file_id } => {
                self.spawn_delete(file_id, prompt.input.take());
            }
            PromptAction::PasswordForDownload {
                file_id,
                file_name,
                size_bytes,
            } => {
                self.start_download(file_id, file_name, size_bytes, prompt.input.take());
            }
        }
    }

    fn expire_session(&mut self) {
        self.token = None;
        self.config.access_token = None;
        tasks::save_config(self.config.clone());
        self.files.clear();
        self.selected = None;
        self.modal = None;
        self.screen = Screen::Login;
        self.notify(
            NotificationKind::Error,
            "session expired - sign in again".to_owned(),
        );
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

/// Проводник Windows («Копировать как путь») заворачивает путь в кавычки.
fn normalize_path(raw: &str) -> String {
    raw.trim().trim_matches('"').trim().to_owned()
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

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use tokio::sync::mpsc;

    use crate::api::{ApiClient, ApiError, FileResponse};
    use crate::config::AppConfig;
    use crate::input::Key;

    use super::{
        App, Download, LoginField, Modal, Msg, NotificationKind, Screen, UploadForm, normalize_path,
    };

    fn test_app() -> App {
        let (tx, _rx) = mpsc::channel(8);
        let client = ApiClient::new("http://127.0.0.1:8000").unwrap();
        let config = AppConfig {
            access_token: Some("token".to_owned()),
            ..AppConfig::default()
        };
        App::new(tx, client, config)
    }

    fn sample_file(id: &str, protected: bool) -> FileResponse {
        FileResponse {
            id: id.to_owned(),
            original_name: format!("{id}.pdf"),
            checksum: String::new(),
            size_bytes: 1_500,
            mime_type: "application/pdf".to_owned(),
            expires_at: None,
            created_at: "2026-12-11T15:00:00Z".to_owned(),
            max_downloads: None,
            download_count: 0,
            is_password_protected: protected,
            owner_id: "owner".to_owned(),
        }
    }

    fn last_notification(app: &App) -> (NotificationKind, &str) {
        let item = &app.notifications.items()[0];
        (item.kind, item.text.as_str())
    }

    #[test]
    fn normalize_path_strips_outer_quotes_and_spaces() {
        assert_eq!(normalize_path("  \"C:\\tmp\\a.bin\"  "), "C:\\tmp\\a.bin");
        assert_eq!(
            normalize_path(" D:\\plain path\\b.bin "),
            "D:\\plain path\\b.bin"
        );
        assert_eq!(normalize_path("  \"\"  "), "");
    }

    #[test]
    fn empty_password_keeps_prompt_open() {
        for hotkey in [Key::Char('d'), Key::Char('s')] {
            let mut app = test_app();
            app.files = vec![sample_file("f1", true)];
            app.selected = Some(0);

            app.update(Msg::Key(hotkey));
            assert!(matches!(app.modal, Some(Modal::Prompt(_))));

            app.update(Msg::Key(Key::Enter));
            assert!(matches!(app.modal, Some(Modal::Prompt(_))));
            assert!(app.download.is_none());
            assert_eq!(
                last_notification(&app),
                (NotificationKind::Error, "enter the password")
            );
        }
    }

    #[test]
    fn password_prompt_keeps_n_and_y_as_characters_and_esc_closes() {
        let mut app = test_app();
        app.files = vec![sample_file("f1", true)];
        app.selected = Some(0);

        app.update(Msg::Key(Key::Char('d')));
        app.update(Msg::Key(Key::Char('n')));
        app.update(Msg::Key(Key::Char('y')));
        let Some(Modal::Prompt(prompt)) = &app.modal else {
            panic!("password prompt should stay open");
        };
        assert_eq!(prompt.input.as_deref(), Some("ny"));

        app.update(Msg::Key(Key::Backspace));
        let Some(Modal::Prompt(prompt)) = &app.modal else {
            panic!("password prompt should stay open");
        };
        assert_eq!(prompt.input.as_deref(), Some("n"));

        app.update(Msg::Key(Key::Esc));
        assert!(app.modal.is_none());
    }

    #[test]
    fn submitted_password_reaches_delete_action() {
        let mut app = test_app();
        // Без токена spawn_delete не запускает сетевую задачу.
        app.token = None;
        app.files = vec![sample_file("f1", true)];
        app.selected = Some(0);

        app.update(Msg::Key(Key::Char('d')));
        for ch in "s3cret".chars() {
            app.update(Msg::Key(Key::Char(ch)));
        }
        app.update(Msg::Key(Key::Enter));

        assert!(app.modal.is_none());
        assert_eq!(
            last_notification(&app),
            (NotificationKind::Error, "no token - sign in again")
        );
    }

    #[test]
    fn confirm_prompt_n_and_esc_cancel_and_y_confirms() {
        let mut app = test_app();
        app.files = vec![sample_file("f1", false)];
        app.selected = Some(0);

        app.update(Msg::Key(Key::Char('d')));
        assert!(matches!(app.modal, Some(Modal::Prompt(_))));
        app.update(Msg::Key(Key::Char('n')));
        assert!(app.modal.is_none());

        app.update(Msg::Key(Key::Char('d')));
        app.update(Msg::Key(Key::Esc));
        assert!(app.modal.is_none());

        app.token = None;
        app.update(Msg::Key(Key::Char('d')));
        app.update(Msg::Key(Key::Char('y')));
        assert!(app.modal.is_none());
        assert_eq!(
            last_notification(&app),
            (NotificationKind::Error, "no token - sign in again")
        );
    }

    #[test]
    fn login_fields_cycle_and_empty_submit_is_rejected() {
        let (tx, _rx) = mpsc::channel(4);
        let client = ApiClient::new("http://127.0.0.1:8000").unwrap();
        let mut app = App::new(tx, client, AppConfig::default());

        assert_eq!(app.screen, Screen::Login);
        app.update(Msg::Key(Key::Tab));
        assert_eq!(app.login_focus, LoginField::Password);
        app.update(Msg::Key(Key::Down));
        assert_eq!(app.login_focus, LoginField::Email);
        app.update(Msg::Key(Key::BackTab));
        assert_eq!(app.login_focus, LoginField::Password);
        app.update(Msg::Key(Key::Up));
        assert_eq!(app.login_focus, LoginField::Email);

        app.update(Msg::Key(Key::Enter));
        assert!(!app.login_busy);
        assert_eq!(
            last_notification(&app),
            (NotificationKind::Error, "enter email and password")
        );
    }

    #[test]
    fn failed_login_clears_busy_and_notifies() {
        let mut app = test_app();
        app.login_busy = true;

        app.update(Msg::LoginDone {
            token: Err(ApiError::Unauthorized("bad".to_owned())),
            save_error: None,
        });

        assert!(!app.login_busy);
        assert_eq!(
            last_notification(&app),
            (NotificationKind::Error, "sign-in failed: unauthorized: bad")
        );
    }

    #[test]
    fn files_loaded_updates_list_and_clamps_selection() {
        let mut app = test_app();
        app.files_loading = true;
        app.selected = Some(7);

        app.update(Msg::FilesLoaded(Ok(vec![
            sample_file("a", false),
            sample_file("b", false),
        ])));

        assert!(!app.files_loading);
        assert_eq!(app.files.len(), 2);
        assert_eq!(app.selected, Some(1));

        app.update(Msg::FilesLoaded(Ok(Vec::new())));
        assert!(app.selected.is_none());
    }

    #[test]
    fn unauthorized_files_loaded_expires_session_even_with_files() {
        for existing in [Vec::<FileResponse>::new(), vec![sample_file("a", false)]] {
            let mut app = test_app();
            app.files = existing;
            app.selected = if app.files.is_empty() { None } else { Some(0) };
            app.modal = Some(Modal::Upload(UploadForm::default()));
            app.files_loading = true;

            app.update(Msg::FilesLoaded(Err(ApiError::Unauthorized(
                "expired".to_owned(),
            ))));

            assert_eq!(app.screen, Screen::Login);
            assert!(app.token.is_none());
            assert!(app.config.access_token.is_none());
            assert!(app.files.is_empty());
            assert!(app.selected.is_none());
            assert!(app.modal.is_none());
            assert!(!app.files_loading);
            assert_eq!(
                last_notification(&app),
                (NotificationKind::Error, "session expired - sign in again")
            );
        }
    }

    #[test]
    fn other_load_error_keeps_session_and_files() {
        let mut app = test_app();
        app.files = vec![sample_file("a", false)];
        app.selected = Some(0);

        app.update(Msg::FilesLoaded(Err(ApiError::Network(
            "offline".to_owned(),
        ))));

        assert_eq!(app.screen, Screen::FileList);
        assert!(app.token.is_some());
        assert_eq!(app.files.len(), 1);
        assert_eq!(
            last_notification(&app),
            (
                NotificationKind::Error,
                "failed to load files: network error: offline"
            )
        );
    }

    #[test]
    fn download_progress_and_finish_update_state() {
        let mut app = test_app();
        app.download = Some(Download {
            name: "a.pdf".to_owned(),
            downloaded: 0,
            total: Some(100),
        });

        app.update(Msg::DownloadProgress {
            downloaded: 40,
            total: Some(100),
        });
        let download = app.download.as_ref().unwrap();
        assert_eq!((download.downloaded, download.total), (40, Some(100)));

        app.update(Msg::DownloadProgress {
            downloaded: 50,
            total: None,
        });
        let download = app.download.as_ref().unwrap();
        assert_eq!((download.downloaded, download.total), (50, Some(100)));

        app.update(Msg::DownloadDone(Err(ApiError::Network("lost".to_owned()))));
        assert!(app.download.is_none());
        assert_eq!(
            last_notification(&app),
            (
                NotificationKind::Error,
                "download failed: network error: lost"
            )
        );

        app.download = Some(Download {
            name: "a.pdf".to_owned(),
            downloaded: 100,
            total: Some(100),
        });
        app.update(Msg::DownloadDone(Ok((
            "a.pdf".to_owned(),
            PathBuf::from("C:\\Downloads\\a.pdf"),
        ))));
        assert!(app.download.is_none());
        assert_eq!(last_notification(&app).0, NotificationKind::Success);
    }

    #[test]
    fn upload_progress_only_applies_while_busy() {
        let mut app = test_app();
        app.modal = Some(Modal::Upload(UploadForm {
            busy: true,
            ..UploadForm::default()
        }));

        app.update(Msg::UploadProgress {
            sent: 10,
            total: 100,
        });
        let Some(Modal::Upload(form)) = &app.modal else {
            panic!("upload modal should stay open");
        };
        assert_eq!((form.sent, form.total), (10, 100));

        let Some(Modal::Upload(form)) = &mut app.modal else {
            panic!("upload modal should stay open");
        };
        form.busy = false;
        app.update(Msg::UploadProgress {
            sent: 50,
            total: 100,
        });
        let Some(Modal::Upload(form)) = &app.modal else {
            panic!("upload modal should stay open");
        };
        assert_eq!((form.sent, form.total), (10, 100));

        let Some(Modal::Upload(form)) = &mut app.modal else {
            panic!("upload modal should stay open");
        };
        form.busy = true;
        app.update(Msg::UploadDone(Err(ApiError::Network("boom".to_owned()))));
        let Some(Modal::Upload(form)) = &app.modal else {
            panic!("upload modal should stay open");
        };
        assert!(!form.busy);
        assert_eq!(
            last_notification(&app),
            (
                NotificationKind::Error,
                "upload failed: network error: boom"
            )
        );
    }

    #[test]
    fn upload_form_validation_rejects_bad_input() {
        let mut app = test_app();
        let mut form = UploadForm::default();

        assert_eq!(
            app.start_upload(&mut form).unwrap_err(),
            "file path is required"
        );
        form.path = "  \"\"  ".to_owned();
        assert_eq!(
            app.start_upload(&mut form).unwrap_err(),
            "file path is required"
        );

        form.path = "D:\\data\\file.bin".to_owned();
        form.ttl = "0".to_owned();
        assert_eq!(
            app.start_upload(&mut form).unwrap_err(),
            "TTL must be greater than 0"
        );
        form.ttl = "ten".to_owned();
        assert_eq!(
            app.start_upload(&mut form).unwrap_err(),
            "TTL must be a whole number of seconds"
        );
        form.ttl.clear();

        form.max_downloads = "0".to_owned();
        assert_eq!(
            app.start_upload(&mut form).unwrap_err(),
            "max downloads must be greater than 0"
        );
        form.max_downloads = "-3".to_owned();
        assert_eq!(
            app.start_upload(&mut form).unwrap_err(),
            "max downloads must be greater than 0"
        );
        form.max_downloads = "many".to_owned();
        assert_eq!(
            app.start_upload(&mut form).unwrap_err(),
            "max downloads must be a whole number"
        );
        form.max_downloads.clear();

        app.token = None;
        assert_eq!(
            app.start_upload(&mut form).unwrap_err(),
            "no token - sign in again"
        );
        assert!(!form.busy);
    }

    #[test]
    fn upload_modal_keeps_open_when_submit_fails() {
        let mut app = test_app();

        app.update(Msg::Key(Key::Char('u')));
        app.update(Msg::Key(Key::Enter));

        assert!(matches!(app.modal, Some(Modal::Upload(_))));
        assert_eq!(
            last_notification(&app),
            (NotificationKind::Error, "file path is required")
        );
    }

    #[test]
    fn list_keys_navigate_quit_and_open_upload() {
        let mut app = test_app();
        app.files = vec![
            sample_file("a", false),
            sample_file("b", false),
            sample_file("c", false),
        ];
        app.selected = Some(0);

        app.update(Msg::Key(Key::Char('j')));
        assert_eq!(app.selected, Some(1));
        app.update(Msg::Key(Key::Down));
        assert_eq!(app.selected, Some(2));
        app.update(Msg::Key(Key::Char('j')));
        assert_eq!(app.selected, Some(0));
        app.update(Msg::Key(Key::Char('k')));
        assert_eq!(app.selected, Some(2));
        app.update(Msg::Key(Key::Up));
        assert_eq!(app.selected, Some(1));

        app.update(Msg::Key(Key::Char('u')));
        assert!(matches!(app.modal, Some(Modal::Upload(_))));
        app.update(Msg::Key(Key::Esc));
        assert!(app.modal.is_none());

        app.update(Msg::Key(Key::Char('q')));
        assert!(app.should_quit);
    }

    #[test]
    fn download_hotkey_reports_busy_or_missing_selection() {
        let mut app = test_app();

        app.update(Msg::Key(Key::Char('s')));
        assert_eq!(
            last_notification(&app),
            (NotificationKind::Info, "no file selected")
        );

        app.files = vec![sample_file("a", false)];
        app.selected = Some(0);
        app.download = Some(Download {
            name: "a.pdf".to_owned(),
            downloaded: 0,
            total: None,
        });
        app.update(Msg::Key(Key::Char('s')));
        assert_eq!(
            last_notification(&app),
            (NotificationKind::Info, "a download is already in progress")
        );
    }

    #[test]
    fn delete_error_notifies() {
        let mut app = test_app();

        app.update(Msg::DeleteDone(Err(ApiError::Forbidden(
            "not yours".to_owned(),
        ))));

        assert_eq!(
            last_notification(&app),
            (
                NotificationKind::Error,
                "delete failed: forbidden: not yours"
            )
        );
    }
}
