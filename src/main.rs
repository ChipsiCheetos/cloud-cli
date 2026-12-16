#![forbid(unsafe_code)]

use anyhow::Result;

use cloud_cli::{api, config, smoke, tui};

#[tokio::main]
async fn main() -> Result<()> {
    // Smoke-тест сетевого слоя: $env:CLOUD_SMOKE = "1".
    if std::env::var_os("CLOUD_SMOKE").is_some() {
        return smoke::run().await;
    }

    let config = config::AppConfig::load()?;
    let client = api::ApiClient::new(config.base_url.clone())?;
    tui::run(config, client).await
}
