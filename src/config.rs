use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

pub const DEFAULT_BASE_URL: &str = "http://127.0.0.1:8000";

const CONFIG_DIR: &str = "cloud-cli";
const CONFIG_FILE: &str = "config.json";
const LEGACY_CONFIG_DIR: &str = "fileshare-tui";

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
    fn config_dir(name: &str) -> Result<PathBuf> {
        let mut dir =
            dirs::config_dir().context("failed to determine the system config directory")?;
        dir.push(name);
        Ok(dir)
    }

    fn dir() -> Result<PathBuf> {
        Self::config_dir(CONFIG_DIR)
    }

    fn legacy_path() -> Result<PathBuf> {
        Ok(Self::config_dir(LEGACY_CONFIG_DIR)?.join(CONFIG_FILE))
    }

    pub fn path() -> Result<PathBuf> {
        Ok(Self::dir()?.join(CONFIG_FILE))
    }

    pub fn load() -> Result<Self> {
        let path = Self::path()?;
        if path.exists() {
            return Self::read(&path);
        }

        // Один раз переносим конфиг из старой папки `fileshare-tui`,
        // сам старый файл оставляем на диске как запасной.
        let legacy = Self::legacy_path()?;
        if legacy.exists() {
            let cfg = Self::read(&legacy)?;
            cfg.save()?;
            return Ok(cfg);
        }

        let cfg = Self::default();
        cfg.save()?;
        Ok(cfg)
    }

    fn read(path: &Path) -> Result<Self> {
        let content = std::fs::read_to_string(path)
            .with_context(|| format!("failed to read {}", path.display()))?;
        serde_json::from_str(&content)
            .with_context(|| format!("config file is corrupted: {}", path.display()))
    }

    pub fn save(&self) -> Result<()> {
        let dir = Self::dir()?;
        std::fs::create_dir_all(&dir)
            .with_context(|| format!("failed to create directory {}", dir.display()))?;

        let path = dir.join(CONFIG_FILE);
        let json = serde_json::to_string_pretty(self).context("failed to serialize the config")?;
        std::fs::write(&path, json)
            .with_context(|| format!("failed to write {}", path.display()))?;
        Ok(())
    }
}
