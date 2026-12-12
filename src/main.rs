mod api;
mod config;

use anyhow::{Context, Result};

#[tokio::main]
async fn main() -> Result<()> {
    let mut cfg = config::AppConfig::load()?;
    let client = api::ApiClient::new(cfg.base_url.clone())?;
    println!("сервер: {}", client.base_url());

    // Временный smoke-тест Этапа 2: креды берём из окружения,
    // чтобы не хардкодить пароль в репозитории.
    let email = std::env::var("FILESHARE_EMAIL")
        .context("задайте FILESHARE_EMAIL (email пользователя) для проверки логина")?;
    let password = std::env::var("FILESHARE_PASSWORD")
        .context("задайте FILESHARE_PASSWORD для проверки логина")?;

    let token = client.login(&email, &password).await?;
    let preview: String = token.access_token.chars().take(8).collect();
    println!(
        "логин успешен: token_type={}, token={preview}…",
        token.token_type
    );

    cfg.access_token = Some(token.access_token);
    cfg.save()?;
    println!("токен сохранён в {}", config::AppConfig::path()?.display());

    Ok(())
}
