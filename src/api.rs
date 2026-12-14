use std::path::Path;

use anyhow::{Context, Result, bail};
use reqwest::header::LOCATION;
use reqwest::multipart::{Form, Part};
use reqwest::redirect::Policy;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use tokio_util::io::ReaderStream;

/// Ответ сервера на `POST /users/login`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TokenResponse {
    pub access_token: String,
    pub token_type: String,
}

/// Пользователь (`UserResponseSchema`); профиль клиент пока не показывает.
#[allow(dead_code)]
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserResponse {
    pub id: String,
    pub email: String,
}

/// Файл (`FileResponseSchema`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileResponse {
    pub id: String,
    pub original_name: String,
    pub checksum: String,
    pub size_bytes: i64,
    pub mime_type: String,
    pub expires_at: Option<String>,
    pub created_at: String,
    pub max_downloads: Option<i32>,
    pub download_count: i32,
    pub is_password_protected: bool,
    pub owner_id: String,
}

/// Служебный ответ (`StatusResponseSchema`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StatusResponse {
    pub status: String,
}

/// Читает тело ответа и разбирает его как JSON.
/// Статус проверяем сами: `error_for_status()` выбрасывает тело, а FastAPI
/// кладёт причину ошибки в `{"detail": "..."}`.
async fn parse_json<T: DeserializeOwned>(resp: reqwest::Response, what: &str) -> Result<T> {
    let status = resp.status();
    let body = resp
        .text()
        .await
        .context("failed to read the server response body")?;

    if !status.is_success() {
        bail!("{what}: server returned {status}: {body}");
    }

    serde_json::from_str(&body)
        .with_context(|| format!("unexpected response format ({what}): {body}"))
}

/// Асинхронный клиент API. `reqwest::Client` создаётся один раз
/// и переиспользуется: внутри у него пул соединений.
#[derive(Debug, Clone)]
pub struct ApiClient {
    base_url: String,
    http: reqwest::Client,
    /// Клиент без автоперехода по редиректам — только для `GET /files/{id}`.
    /// Сервер отвечает `307` на presigned URL, и так `X-File-Password`
    /// не утечёт на S3-хост, а ссылка читается из заголовка `Location`.
    http_no_redirect: reqwest::Client,
}

impl ApiClient {
    pub fn new(base_url: impl Into<String>) -> Result<Self> {
        let base_url = base_url.into().trim_end_matches('/').to_string();
        let http = reqwest::Client::builder()
            .build()
            .context("failed to create the reqwest HTTP client")?;
        let http_no_redirect = reqwest::Client::builder()
            .redirect(Policy::none())
            .build()
            .context("failed to create the no-redirect reqwest HTTP client")?;
        Ok(Self {
            base_url,
            http,
            http_no_redirect,
        })
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    fn url(&self, path: &str) -> String {
        format!("{}/{}", self.base_url, path.trim_start_matches('/'))
    }

    /// Постоянная ссылка на файл в API (без сети): `GET /files/{id}`
    /// отвечает `307` на presigned URL, поэтому её можно открыть в браузере.
    pub fn file_url(&self, file_id: &str) -> String {
        self.url(&format!("/files/{file_id}"))
    }

    /// `POST /users/login` — `application/x-www-form-urlencoded`
    /// (OAuth2PasswordRequestForm: `username` = email).
    pub async fn login(&self, email: &str, password: &str) -> Result<TokenResponse> {
        let url = self.url("/users/login");

        let resp = self
            .http
            .post(&url)
            .form(&[("username", email), ("password", password)])
            .send()
            .await
            .with_context(|| format!("failed to send request to {url}"))?;

        parse_json(resp, "login").await
    }

    /// `GET /files/` — список файлов текущего пользователя.
    /// Слэш в конце обязателен: на `/files` FastAPI отвечает `307`.
    pub async fn list_files(&self, token: &str) -> Result<Vec<FileResponse>> {
        let url = self.url("/files/");

        let resp = self
            .http
            .get(&url)
            .bearer_auth(token)
            .send()
            .await
            .with_context(|| format!("failed to send request to {url}"))?;

        parse_json(resp, "file list").await
    }

    /// `POST /files/` — потоковая загрузка файла с диска.
    /// Пароль передаётся полем формы `password`, а не заголовком.
    pub async fn upload_file(
        &self,
        token: &str,
        path: &Path,
        password: Option<&str>,
        max_downloads: Option<i32>,
        ttl_seconds: Option<u64>,
    ) -> Result<FileResponse> {
        let url = self.url("/files/");

        let file = tokio::fs::File::open(path)
            .await
            .with_context(|| format!("failed to open {}", path.display()))?;
        let size = file
            .metadata()
            .await
            .with_context(|| format!("failed to read the size of {}", path.display()))?
            .len();

        let file_name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .context("the path has no file name")?;

        let mime = mime_guess::from_path(path)
            .first_or_octet_stream()
            .to_string();

        let stream = ReaderStream::new(file);
        let part = Part::stream_with_length(reqwest::Body::wrap_stream(stream), size)
            .file_name(file_name)
            .mime_str(&mime)
            .with_context(|| format!("invalid MIME type {mime}"))?;

        let mut form = Form::new().part("file", part);
        if let Some(password) = password {
            form = form.text("password", password.to_owned());
        }
        if let Some(max_downloads) = max_downloads {
            form = form.text("max_downloads", max_downloads.to_string());
        }
        if let Some(ttl_seconds) = ttl_seconds {
            form = form.text("ttl_seconds", ttl_seconds.to_string());
        }

        let resp = self
            .http
            .post(&url)
            .bearer_auth(token)
            .multipart(form)
            .send()
            .await
            .with_context(|| format!("failed to upload {} to {url}", path.display()))?;

        parse_json(resp, "upload").await
    }

    /// `GET /files/{id}` — presigned-ссылка на скачивание.
    /// Для запароленного файла нужен `X-File-Password`.
    pub async fn download_url(&self, file_id: &str, password: Option<&str>) -> Result<String> {
        let url = self.url(&format!("/files/{file_id}"));

        let mut req = self.http_no_redirect.get(&url);
        if let Some(password) = password {
            req = req.header("X-File-Password", password);
        }

        let resp = req
            .send()
            .await
            .with_context(|| format!("failed to send request to {url}"))?;

        let status = resp.status();
        if !status.is_redirection() {
            let body = resp
                .text()
                .await
                .context("failed to read the server response body")?;
            bail!("download: expected a redirect, server returned {status}: {body}");
        }

        resp.headers()
            .get(LOCATION)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned)
            .with_context(|| format!("no Location header in the {status} response"))
    }

    /// `DELETE /files/{id}` — удаление своего файла.
    /// Для запароленного файла нужен `X-File-Password`.
    pub async fn delete_file(
        &self,
        token: &str,
        file_id: &str,
        password: Option<&str>,
    ) -> Result<StatusResponse> {
        let url = self.url(&format!("/files/{file_id}"));

        let mut req = self.http.delete(&url).bearer_auth(token);
        if let Some(password) = password {
            req = req.header("X-File-Password", password);
        }

        let resp = req
            .send()
            .await
            .with_context(|| format!("failed to send DELETE to {url}"))?;

        parse_json(resp, "delete").await
    }
}
