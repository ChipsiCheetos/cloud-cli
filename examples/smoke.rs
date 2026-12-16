//! Ручной smoke-прогон сетевого слоя: логин, список файлов и опционально
//! загрузка, presigned-ссылка и удаление по env-переменным.
//!
//! Запуск: `cargo run --example smoke` (переменные см. в README).

use std::path::Path;

use anyhow::{Context, Result};

use cloud_cli::api::{ApiClient, FileResponse};
use cloud_cli::config::AppConfig;

#[tokio::main]
async fn main() -> Result<()> {
    let mut cfg = AppConfig::load()?;
    let client = ApiClient::new(cfg.base_url.clone())?;
    println!("server: {}", client.base_url());

    let email =
        std::env::var("CLOUD_EMAIL").context("set CLOUD_EMAIL (user email) to test login")?;
    let password = std::env::var("CLOUD_PASSWORD").context("set CLOUD_PASSWORD to test login")?;

    let token = client.login(&email, &password).await?;
    let preview: String = token.access_token.chars().take(8).collect();
    println!(
        "login successful: token_type={}, token={preview}...",
        token.token_type
    );

    cfg.access_token = Some(token.access_token);
    cfg.save()?;
    println!("token saved to {}", AppConfig::path()?.display());

    let token = cfg
        .access_token
        .as_deref()
        .context("there is no token in the config")?;

    let files = client.list_files(token).await?;
    println!("files on server: {}", files.len());
    for (position, file) in files.iter().enumerate() {
        let lock = if file.is_password_protected {
            " [password]"
        } else {
            ""
        };
        println!(
            "  {}) {} - {} ({} bytes){lock}",
            position + 1,
            file.id,
            file.original_name,
            file.size_bytes
        );
    }

    // Пароль файла, не путать с паролем учётной записи.
    let file_password = std::env::var("CLOUD_FILE_PASSWORD").ok();

    // id файла, загруженного в этом запуске: чтобы не вводить UUID руками.
    let mut uploaded_id: Option<String> = None;

    if let Ok(path) = std::env::var("CLOUD_UPLOAD") {
        let ttl_seconds = std::env::var("CLOUD_TTL")
            .ok()
            .map(|value| value.parse::<u64>())
            .transpose()
            .context("CLOUD_TTL must be a whole number of seconds")?;
        let max_downloads = std::env::var("CLOUD_MAX_DOWNLOADS")
            .ok()
            .map(|value| value.parse::<i32>())
            .transpose()
            .context("CLOUD_MAX_DOWNLOADS must be a whole number")?;

        let uploaded = client
            .upload_file(
                token,
                Path::new(&path),
                file_password.as_deref(),
                max_downloads,
                ttl_seconds,
                |_, _| {},
            )
            .await?;
        println!(
            "uploaded: {} - {} ({} bytes, mime={})",
            uploaded.id, uploaded.original_name, uploaded.size_bytes, uploaded.mime_type
        );
        uploaded_id = Some(uploaded.id.clone());
        if let Some(expires_at) = uploaded.expires_at {
            println!("  expires: {expires_at}");
        }
    }

    // Источники id: явный UUID > номер из списка > только что загруженный файл.
    let download_id = if let Ok(id) = std::env::var("CLOUD_DOWNLOAD_ID") {
        Some(id)
    } else if let Ok(index) = std::env::var("CLOUD_DOWNLOAD_INDEX") {
        Some(file_id_at(&files, &index)?)
    } else {
        uploaded_id.clone()
    };

    if let Some(file_id) = download_id {
        let link = client
            .download_url(&file_id, file_password.as_deref())
            .await?;
        println!("download link ({file_id}): {link}");
    }

    let delete_id = if let Ok(id) = std::env::var("CLOUD_DELETE_ID") {
        Some(id)
    } else if let Ok(index) = std::env::var("CLOUD_DELETE_INDEX") {
        Some(file_id_at(&files, &index)?)
    } else if std::env::var_os("CLOUD_DELETE_AFTER").is_some() {
        Some(
            uploaded_id
                .clone()
                .context("CLOUD_DELETE_AFTER requires CLOUD_UPLOAD in the same run")?,
        )
    } else {
        None
    };

    if let Some(file_id) = delete_id {
        let status = client
            .delete_file(token, &file_id, file_password.as_deref())
            .await?;
        println!("delete {file_id}: {}", status.status);
    }

    Ok(())
}

/// Превращает 1-based номер из env-переменной в id файла из списка.
fn file_id_at(files: &[FileResponse], raw: &str) -> Result<String> {
    let number: usize = raw
        .parse()
        .with_context(|| format!("expected a file number, got {raw:?}"))?;
    let position = number
        .checked_sub(1)
        .context("the file number must be at least 1")?;

    files
        .get(position)
        .map(|file| file.id.clone())
        .with_context(|| format!("no file number {number} (total {})", files.len()))
}
