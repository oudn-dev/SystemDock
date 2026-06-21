use serde::{Serialize, Deserialize};
use directories::ProjectDirs;
use std::fs;
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub enum MainBarPosition {
    Bottom,
    Top,
    Left,
    Right,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct AppSettings {
    pub window_x: i32,
    pub window_y: i32,
    pub animations_enabled: bool,
    pub main_bar_position: MainBarPosition,
    pub main_bar_visible: bool,
    pub main_bar_auto_hide: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            window_x: 100,
            window_y: 100,
            animations_enabled: true,
            main_bar_position: MainBarPosition::Bottom,
            main_bar_visible: true,
            main_bar_auto_hide: false,
        }
    }
}

pub fn get_config_path() -> Option<PathBuf> {
    ProjectDirs::from("com", "resource-monitor", "SystemDock")
        .map(|proj| {
            let config_dir = proj.config_dir();
            let _ = fs::create_dir_all(config_dir);
            config_dir.join("config.toml")
        })
}

pub fn load_settings() -> AppSettings {
    get_config_path()
        .and_then(|path| fs::read_to_string(path).ok())
        .and_then(|content| toml::from_str(&content).ok())
        .unwrap_or_default()
}

pub fn save_settings(settings: &AppSettings) {
    if let Some(path) = get_config_path() {
        if let Ok(content) = toml::to_string(settings) {
            let _ = fs::write(path, content);
        }
    }
}
