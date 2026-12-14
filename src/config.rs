use std::path::PathBuf;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

pub const DEFAULT_BASE_URL: &str = "http://127.0.0.1:8000";

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct AppConfig {
    pub base_url: String,
    pub access_token: Option<String>,
}

// Ручной `Default`, а не `#[derive(Default)]`: производная реализация
// дала бы пустой `base_url`, а нам нужен адрес сервера по умолчанию.
impl Default for AppConfig {
    fn default() -> Self {
        Self {
            base_url: String::from(DEFAULT_BASE_URL),
            access_token: None,
        }
    }
}

impl AppConfig {
    fn dir() -> Result<PathBuf> {
        let mut dir =
            dirs::config_dir().context("failed to determine the system config directory")?;
        dir.push("fileshare-tui");
        Ok(dir)
    }

    pub fn path() -> Result<PathBuf> {
        Ok(Self::dir()?.join("config.json"))
    }

    pub fn load() -> Result<Self> {
        let path = Self::path()?;
        if !path.exists() {
            let cfg = Self::default();
            cfg.save()?;
            return Ok(cfg);
        }

        let content = std::fs::read_to_string(&path)
            .with_context(|| format!("failed to read {}", path.display()))?;
        let cfg = serde_json::from_str(&content)
            .with_context(|| format!("config file is corrupted: {}", path.display()))?;
        Ok(cfg)
    }

    pub fn save(&self) -> Result<()> {
        let dir = Self::dir()?;
        std::fs::create_dir_all(&dir)
            .with_context(|| format!("failed to create directory {}", dir.display()))?;

        let path = dir.join("config.json");
        let json = serde_json::to_string_pretty(self).context("failed to serialize the config")?;
        std::fs::write(&path, json)
            .with_context(|| format!("failed to write {}", path.display()))?;
        Ok(())
    }
}
