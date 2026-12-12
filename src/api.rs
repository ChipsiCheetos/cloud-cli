use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

/// Ответ сервера на `POST /users/login`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TokenResponse {
    pub access_token: String,
    pub token_type: String,
}

/// Пользователь (`UserResponseSchema`). Понадобится в этапах 3–5.
#[allow(dead_code)]
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserResponse {
    pub id: String,
    pub email: String,
}

/// Файл (`FileResponseSchema`). Понадобится в этапах 3–5.
#[allow(dead_code)]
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

/// Служебный ответ (`StatusResponseSchema`). Понадобится в этапах 3–5.
#[allow(dead_code)]
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StatusResponse {
    pub status: String,
}

/// Асинхронный клиент API. `reqwest::Client` создаётся один раз
/// и переиспользуется: внутри у него пул соединений.
#[derive(Debug, Clone)]
pub struct ApiClient {
    base_url: String,
    http: reqwest::Client,
}

impl ApiClient {
    pub fn new(base_url: impl Into<String>) -> Result<Self> {
        let base_url = base_url.into().trim_end_matches('/').to_string();
        let http = reqwest::Client::builder()
            .build()
            .context("не удалось создать HTTP-клиент reqwest")?;
        Ok(Self { base_url, http })
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    fn url(&self, path: &str) -> String {
        format!("{}/{}", self.base_url, path.trim_start_matches('/'))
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
            .with_context(|| format!("не удалось отправить запрос на {url}"))?;

        let status = resp.status();
        let body = resp
            .text()
            .await
            .context("не удалось прочитать тело ответа сервера")?;

        if !status.is_success() {
            bail!("логин отклонён сервером ({status}): {body}");
        }

        serde_json::from_str::<TokenResponse>(&body)
            .with_context(|| format!("неожиданный формат ответа на логин: {body}"))
    }
}
