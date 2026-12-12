use serde::{Deserialize, Serialize};
use anyhow::{Context, Result};

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct AppConfig {
    pub base_url: String,
    pub access_token: Option<String>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            base_url: String::from("http://127.0.0.1:8000"),
            access_token: None,
        }
    }
}

impl AppConfig {
    fn get_path() -> Result<std::path::PathBuf> {
        let mut path = dirs::config_dir().context("Path not found.")?;
        path.push("fileshare-tui");
        std::fs::create_dir_all(&path)?;
        path.push("config.json");
        Ok(path)
    }

    pub fn load() -> Result<Self> {
        let path = Self::get_path()?;
        if path.exists() {
            let content = std::fs::read_to_string(&path)?;
            let cfg: Self = serde_json::from_str(&content)?;
            Ok(cfg)
        } else {
            let cfg = Self::default();
            cfg.save()?;
            Ok(cfg)
        }
    }
    pub fn save(&self) -> Result<()> {
        let path = Self::get_path()?;
        let json = serde_json::to_string_pretty(self)?;
        std::fs::write(&path, json)?;
        Ok(())
    }
}
