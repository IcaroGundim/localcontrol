use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use uuid::Uuid;

use crate::protocol::{DEFAULT_CONTROL_PORT, DEFAULT_DISCOVERY_PORT};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    pub device_id: String,
    pub alias: String,
    pub port: u16,
    pub discovery_port: u16,
    pub role: String, // "controller" | "controlled"
    pub accepting_control: bool,
    pub auth_mode: String, // "manual" | "pin"
    pub pin: String,
    pub allow_input: bool,
    pub quality: u8,
    pub max_width: u32,
    pub max_fps: u8,
    pub theme: String, // "dark" | "light"
}

impl Default for AppConfig {
    fn default() -> Self {
        let host = hostname::get()
            .ok()
            .and_then(|s| s.into_string().ok())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "Meu-Computador".to_string());

        Self {
            device_id: Uuid::new_v4().to_string(),
            alias: host,
            port: DEFAULT_CONTROL_PORT,
            discovery_port: DEFAULT_DISCOVERY_PORT,
            role: "controller".to_string(),
            accepting_control: true,
            auth_mode: "manual".to_string(),
            pin: generate_pin(),
            allow_input: true,
            quality: 65,
            max_width: 1280,
            max_fps: 30,
            theme: "light".to_string(),
        }
    }
}

pub fn generate_pin() -> String {
    let raw = Uuid::new_v4().as_u128();
    let num = (raw % 900_000) + 100_000;
    format!("{num:06}")
}

fn config_file_path() -> Option<PathBuf> {
    dirs::config_dir().map(|dir| dir.join("localcontrol").join("config.json"))
}

pub fn load_config() -> AppConfig {
    if let Some(path) = config_file_path() {
        if let Ok(content) = fs::read_to_string(&path) {
            if let Ok(mut cfg) = serde_json::from_str::<AppConfig>(&content) {
                if cfg.device_id.trim().is_empty() {
                    cfg.device_id = Uuid::new_v4().to_string();
                }
                if cfg.pin.trim().len() < 4 {
                    cfg.pin = generate_pin();
                }
                return cfg;
            }
        }
    }
    let cfg = AppConfig::default();
    let _ = save_config(&cfg);
    cfg
}

pub fn save_config(cfg: &AppConfig) -> Result<(), String> {
    let path = config_file_path().ok_or_else(|| "Pasta de configuração indisponível".to_string())?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Falha ao criar pasta de config: {e}"))?;
    }
    let json = serde_json::to_string_pretty(cfg)
        .map_err(|e| format!("Falha ao serializar config: {e}"))?;
    fs::write(&path, json).map_err(|e| format!("Falha ao gravar config: {e}"))?;
    Ok(())
}

pub fn current_os_name() -> String {
    if cfg!(target_os = "windows") {
        "windows".to_string()
    } else if cfg!(target_os = "macos") {
        "macos".to_string()
    } else {
        "linux".to_string()
    }
}
