mod dto;
mod error;

use std::path::Path;

use futures_util::StreamExt;
use reqwest::header::{CONTENT_LENGTH, LOCATION};
use reqwest::multipart::{Form, Part};
use reqwest::redirect::Policy;
use serde::de::DeserializeOwned;
use tokio::io::AsyncWriteExt;
use tokio_util::io::ReaderStream;

pub use dto::{FileResponse, StatusResponse, TokenResponse, UserResponse};
pub use error::ApiError;

/// Читает тело ответа и разбирает его как JSON.
/// Статус проверяем сами: `error_for_status()` выбрасывает тело, а FastAPI
/// кладёт причину ошибки в `{"detail": "..."}`.
async fn parse_json<T: DeserializeOwned>(
    resp: reqwest::Response,
    what: &str,
) -> Result<T, ApiError> {
    let status = resp.status();
    let body = resp.text().await.map_err(|err| {
        ApiError::Network(format!("failed to read the server response body: {err}"))
    })?;

    if !status.is_success() {
        return Err(ApiError::from_status(status, &body));
    }

    serde_json::from_str(&body)
        .map_err(|err| ApiError::Parse(format!("unexpected {what} response: {err}")))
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
    pub fn new(base_url: impl Into<String>) -> Result<Self, ApiError> {
        let base_url = base_url.into().trim_end_matches('/').to_string();
        let http = reqwest::Client::builder()
            .build()
            .map_err(|err| ApiError::Network(format!("failed to create the HTTP client: {err}")))?;
        let http_no_redirect = reqwest::Client::builder()
            .redirect(Policy::none())
            .build()
            .map_err(|err| {
                ApiError::Network(format!(
                    "failed to create the no-redirect HTTP client: {err}"
                ))
            })?;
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
    pub async fn login(&self, email: &str, password: &str) -> Result<TokenResponse, ApiError> {
        let url = self.url("/users/login");

        let resp = self
            .http
            .post(&url)
            .form(&[("username", email), ("password", password)])
            .send()
            .await
            .map_err(|err| ApiError::Network(format!("failed to send request to {url}: {err}")))?;

        parse_json(resp, "login").await
    }

    /// `GET /files/` — список файлов текущего пользователя.
    /// Слэш в конце обязателен: на `/files` FastAPI отвечает `307`.
    pub async fn list_files(&self, token: &str) -> Result<Vec<FileResponse>, ApiError> {
        let url = self.url("/files/");

        let resp = self
            .http
            .get(&url)
            .bearer_auth(token)
            .send()
            .await
            .map_err(|err| ApiError::Network(format!("failed to send request to {url}: {err}")))?;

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
        mut on_progress: impl FnMut(u64, u64) + Send + 'static,
    ) -> Result<FileResponse, ApiError> {
        let url = self.url("/files/");

        let file = tokio::fs::File::open(path)
            .await
            .map_err(|err| ApiError::Io(format!("failed to open {}: {err}", path.display())))?;
        let size = file
            .metadata()
            .await
            .map_err(|err| {
                ApiError::Io(format!(
                    "failed to read the size of {}: {err}",
                    path.display()
                ))
            })?
            .len();
        on_progress(0, size);

        let file_name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .ok_or_else(|| ApiError::Io("the path has no file name".to_owned()))?;

        let mime = mime_guess::from_path(path)
            .first_or_octet_stream()
            .to_string();

        let mut sent = 0u64;
        let stream = ReaderStream::new(file).map(move |chunk| {
            let chunk = chunk?;
            sent += chunk.len() as u64;
            on_progress(sent, size);
            Ok::<_, std::io::Error>(chunk)
        });
        let part = Part::stream_with_length(reqwest::Body::wrap_stream(stream), size)
            .file_name(file_name)
            .mime_str(&mime)
            .map_err(|err| ApiError::Io(format!("invalid MIME type {mime}: {err}")))?;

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
            .map_err(|err| {
                ApiError::Network(format!(
                    "failed to upload {} to {url}: {err}",
                    path.display()
                ))
            })?;

        parse_json(resp, "upload").await
    }

    /// `GET /files/{id}` — presigned-ссылка на скачивание.
    /// Для запароленного файла нужен `X-File-Password`.
    pub async fn download_url(
        &self,
        file_id: &str,
        password: Option<&str>,
    ) -> Result<String, ApiError> {
        let url = self.url(&format!("/files/{file_id}"));

        let mut req = self.http_no_redirect.get(&url);
        if let Some(password) = password {
            req = req.header("X-File-Password", password);
        }

        let resp = req
            .send()
            .await
            .map_err(|err| ApiError::Network(format!("failed to send request to {url}: {err}")))?;

        let status = resp.status();
        if !status.is_redirection() {
            let body = resp.text().await.map_err(|err| {
                ApiError::Network(format!("failed to read the server response body: {err}"))
            })?;
            return Err(if status.is_client_error() || status.is_server_error() {
                ApiError::from_status(status, &body)
            } else {
                ApiError::Parse(format!("expected a redirect, server returned {status}"))
            });
        }

        resp.headers()
            .get(LOCATION)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned)
            .ok_or_else(|| ApiError::Parse(format!("no Location header in the {status} response")))
    }

    /// Скачивает файл по presigned-ссылке в `dest` потоком.
    /// `on_progress(получено, всего)` вызывается после каждого записанного чанка;
    /// `всего` берётся из `Content-Length`, если сервер его прислал.
    pub async fn download_file(
        &self,
        file_id: &str,
        password: Option<&str>,
        dest: &Path,
        mut on_progress: impl FnMut(u64, Option<u64>) + Send,
    ) -> Result<u64, ApiError> {
        let url = self.download_url(file_id, password).await?;

        let resp = self
            .http
            .get(&url)
            .send()
            .await
            .map_err(|err| ApiError::Network(format!("failed to request download: {err}")))?;

        let status = resp.status();
        if !status.is_success() {
            let body = resp.text().await.map_err(|err| {
                ApiError::Network(format!("failed to read the server response body: {err}"))
            })?;
            return Err(ApiError::from_status(status, &body));
        }

        let total = resp
            .headers()
            .get(CONTENT_LENGTH)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.parse::<u64>().ok());

        let mut file = tokio::fs::File::create(dest)
            .await
            .map_err(|err| ApiError::Io(format!("failed to create {}: {err}", dest.display())))?;

        let mut stream = resp.bytes_stream();
        let mut downloaded = 0u64;
        while let Some(chunk) = stream.next().await {
            let chunk =
                chunk.map_err(|err| ApiError::Network(format!("download interrupted: {err}")))?;
            file.write_all(&chunk).await.map_err(|err| {
                ApiError::Io(format!("failed to write {}: {err}", dest.display()))
            })?;
            downloaded += chunk.len() as u64;
            on_progress(downloaded, total);
        }

        file.flush()
            .await
            .map_err(|err| ApiError::Io(format!("failed to save {}: {err}", dest.display())))?;

        Ok(downloaded)
    }

    /// `DELETE /files/{id}` — удаление своего файла.
    /// Для запароленного файла нужен `X-File-Password`.
    pub async fn delete_file(
        &self,
        token: &str,
        file_id: &str,
        password: Option<&str>,
    ) -> Result<StatusResponse, ApiError> {
        let url = self.url(&format!("/files/{file_id}"));

        let mut req = self.http.delete(&url).bearer_auth(token);
        if let Some(password) = password {
            req = req.header("X-File-Password", password);
        }

        let resp = req
            .send()
            .await
            .map_err(|err| ApiError::Network(format!("failed to send DELETE to {url}: {err}")))?;

        parse_json(resp, "delete").await
    }
}
