use std::path::{Path, PathBuf};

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
        let progress_tx = tx.clone();
        let result: Result<_, ApiError> = client
            .upload_file(
                &token,
                Path::new(&path),
                password.as_deref(),
                max_downloads,
                ttl_seconds,
                move |sent, total| {
                    let _ = progress_tx.try_send(Msg::UploadProgress { sent, total });
                },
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

pub(super) fn download(
    tx: mpsc::Sender<Msg>,
    client: ApiClient,
    file_id: String,
    file_name: String,
    password: Option<String>,
) {
    tokio::spawn(async move {
        let result = download_impl(&tx, &client, &file_id, &file_name, password.as_deref()).await;
        let _ = tx.send(Msg::DownloadDone(result)).await;
    });
}

async fn download_impl(
    tx: &mpsc::Sender<Msg>,
    client: &ApiClient,
    file_id: &str,
    file_name: &str,
    password: Option<&str>,
) -> Result<(String, PathBuf), ApiError> {
    let dir = downloads_dir()?;
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|err| ApiError::Io(format!("failed to create {}: {err}", dir.display())))?;

    let destination = unique_destination(&dir, file_name).await?;
    let name = destination
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| file_name.to_owned());

    let mut part = destination.as_os_str().to_os_string();
    part.push(".part");
    let part_path = PathBuf::from(part);

    let progress_tx = tx.clone();
    let result = client
        .download_file(file_id, password, &part_path, move |downloaded, total| {
            let _ = progress_tx.try_send(Msg::DownloadProgress { downloaded, total });
        })
        .await;

    let outcome = match result {
        Ok(_) => match tokio::fs::rename(&part_path, &destination).await {
            Ok(()) => Ok((name, destination)),
            Err(err) => Err(ApiError::Io(format!(
                "failed to save {}: {err}",
                destination.display()
            ))),
        },
        Err(err) => Err(err),
    };

    if outcome.is_err() {
        let _ = tokio::fs::remove_file(&part_path).await;
    }

    outcome
}

fn downloads_dir() -> Result<PathBuf, ApiError> {
    dirs::download_dir()
        .or_else(|| dirs::home_dir().map(|home| home.join("Downloads")))
        .ok_or_else(|| ApiError::Io("downloads directory is not available".to_owned()))
}

/// Имя без пути: защищает `Downloads` от `../` в имени с сервера.
fn safe_file_name(file_name: &str) -> PathBuf {
    Path::new(file_name)
        .file_name()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("download"))
}

/// Кандидат имени: `document.pdf`, `document (1).pdf`, …; без расширения — `README (1)`.
fn candidate_name(base: &Path, counter: u64) -> PathBuf {
    if counter == 0 {
        return base.to_path_buf();
    }

    let stem = base
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_else(|| "download".to_owned());
    match base.extension() {
        Some(ext) => PathBuf::from(format!("{stem} ({counter}).{}", ext.to_string_lossy())),
        None => PathBuf::from(format!("{stem} ({counter})")),
    }
}

async fn unique_destination(dir: &Path, file_name: &str) -> Result<PathBuf, ApiError> {
    let base = safe_file_name(file_name);
    let mut counter = 0u64;
    loop {
        let candidate = dir.join(candidate_name(&base, counter));
        let exists = tokio::fs::try_exists(&candidate).await.map_err(|err| {
            ApiError::Io(format!("failed to check {}: {err}", candidate.display()))
        })?;
        if !exists {
            return Ok(candidate);
        }
        counter += 1;
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::{candidate_name, safe_file_name};

    #[test]
    fn candidate_names_get_numeric_suffixes() {
        let base = Path::new("document.pdf");
        assert_eq!(candidate_name(base, 0), PathBuf::from("document.pdf"));
        assert_eq!(candidate_name(base, 1), PathBuf::from("document (1).pdf"));
        assert_eq!(
            candidate_name(Path::new("README"), 2),
            PathBuf::from("README (2)")
        );
        assert_eq!(
            candidate_name(Path::new("archive.tar.gz"), 1),
            PathBuf::from("archive.tar (1).gz")
        );
    }

    #[test]
    fn safe_file_name_strips_directories() {
        assert_eq!(safe_file_name("../../evil.txt"), PathBuf::from("evil.txt"));
        assert_eq!(safe_file_name(".."), PathBuf::from("download"));
        assert_eq!(safe_file_name("doc.pdf"), PathBuf::from("doc.pdf"));
    }
}
