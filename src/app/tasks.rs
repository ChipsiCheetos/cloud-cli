use std::path::Path;

use tokio::sync::mpsc;

use super::Msg;
use crate::api::{ApiClient, ApiError};
use crate::config::AppConfig;

/// Логин: пароль уходит на сервер, токен сразу пишется в конфиг.
pub(super) fn login(
    tx: mpsc::Sender<Msg>,
    client: ApiClient,
    mut config: AppConfig,
    email: String,
    password: String,
) {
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
                        token: Err(err),
                        save_error: None,
                    })
                    .await;
            }
        }
    });
}

pub(super) fn save_config(config: AppConfig) {
    tokio::spawn(async move {
        let _ = config.save();
    });
}

pub(super) fn load_files(tx: mpsc::Sender<Msg>, client: ApiClient, token: String) {
    tokio::spawn(async move {
        let result: Result<_, ApiError> = client.list_files(&token).await;
        let _ = tx.send(Msg::FilesLoaded(result)).await;
    });
}

pub(super) fn upload(
    tx: mpsc::Sender<Msg>,
    client: ApiClient,
    token: String,
    path: String,
    password: Option<String>,
    max_downloads: Option<i32>,
    ttl_seconds: Option<u64>,
) {
    tokio::spawn(async move {
        let result: Result<_, ApiError> = client
            .upload_file(
                &token,
                Path::new(&path),
                password.as_deref(),
                max_downloads,
                ttl_seconds,
            )
            .await;
        let _ = tx.send(Msg::UploadDone(result)).await;
    });
}

pub(super) fn presigned(
    tx: mpsc::Sender<Msg>,
    client: ApiClient,
    file_id: String,
    password: Option<String>,
) {
    tokio::spawn(async move {
        let result: Result<_, ApiError> = client
            .download_url(&file_id, password.as_deref())
            .await
            .map(|url| (file_id.clone(), url));
        let _ = tx.send(Msg::PresignedReady(result)).await;
    });
}

pub(super) fn delete(
    tx: mpsc::Sender<Msg>,
    client: ApiClient,
    token: String,
    file_id: String,
    password: Option<String>,
) {
    tokio::spawn(async move {
        let result: Result<_, ApiError> = client
            .delete_file(&token, &file_id, password.as_deref())
            .await
            .map(|status| (file_id.clone(), status.status));
        let _ = tx.send(Msg::DeleteDone(result)).await;
    });
}
