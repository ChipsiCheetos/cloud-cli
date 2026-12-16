use serde::{Deserialize, Serialize};

/// Ответ сервера на `POST /users/login`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TokenResponse {
    pub access_token: String,
    pub token_type: String,
}

/// Пользователь (`UserResponseSchema`); профиль клиент пока не показывает.
#[allow(dead_code)] // понадобится, когда появится экран профиля (GET /users/me)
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
