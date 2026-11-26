//! Application configuration management

use crate::error::Result;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Application-wide configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    /// UI theme: "dark" or "light"
    pub theme: String,

    /// Font size in pixels (12-20 recommended)
    pub font_size: u32,

    /// Default window width in pixels
    pub window_width: u32,

    /// Default window height in pixels
    pub window_height: u32,

    /// Global hotkey for toggling the window
    /// Format: "Cmd+Shift+D" or "Ctrl+Shift+D"
    pub hotkey_toggle: String,

    /// Auto-save interval in milliseconds
    pub auto_save_ms: u32,

    /// ID of the last active workspace
    pub last_workspace_id: Option<String>,

    /// Whether to remember window position
    pub remember_window_position: bool,

    /// Last window X position
    pub window_x: Option<i32>,

    /// Last window Y position
    pub window_y: Option<i32>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            theme: "dark".to_string(),
            font_size: 13,
            window_width: 900,
            window_height: 700,
            hotkey_toggle: if cfg!(target_os = "macos") {
                "Cmd+Shift+D".to_string()
            } else {
                "Ctrl+Shift+D".to_string()
            },
            auto_save_ms: 300,
            last_workspace_id: None,
            remember_window_position: true,
            window_x: None,
            window_y: None,
        }
    }
}

impl Config {
    /// Create a new config with default values
    pub fn new() -> Self {
        Self::default()
    }

    /// Load config from a TOML file
    pub fn load_from_file(path: impl AsRef<Path>) -> Result<Self> {
        let content = std::fs::read_to_string(path)?;
        let config = toml::from_str(&content)?;
        Ok(config)
    }

    /// Save config to a TOML file
    pub fn save_to_file(&self, path: impl AsRef<Path>) -> Result<()> {
        let content = toml::to_string_pretty(self)?;
        std::fs::write(path, content)?;
        Ok(())
    }

    /// Set the theme
    pub fn set_theme(&mut self, theme: impl Into<String>) {
        self.theme = theme.into();
    }

    /// Set the font size
    pub fn set_font_size(&mut self, size: u32) {
        self.font_size = size.clamp(10, 32);
    }

    /// Set window dimensions
    pub fn set_window_size(&mut self, width: u32, height: u32) {
        self.window_width = width.max(400);
        self.window_height = height.max(300);
    }

    /// Set window position
    pub fn set_window_position(&mut self, x: i32, y: i32) {
        if self.remember_window_position {
            self.window_x = Some(x);
            self.window_y = Some(y);
        }
    }

    /// Set the last active workspace
    pub fn set_last_workspace(&mut self, workspace_id: impl Into<String>) {
        self.last_workspace_id = Some(workspace_id.into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_default_config() {
        let config = Config::default();
        assert_eq!(config.theme, "dark");
        assert_eq!(config.font_size, 13);
        assert_eq!(config.auto_save_ms, 300);
    }

    #[test]
    fn test_set_font_size() {
        let mut config = Config::default();
        config.set_font_size(18);
        assert_eq!(config.font_size, 18);

        // Test clamping
        config.set_font_size(100);
        assert_eq!(config.font_size, 32);
    }

    #[test]
    fn test_config_serialization() {
        let config = Config::default();
        let toml_str = toml::to_string(&config).unwrap();
        let loaded: Config = toml::from_str(&toml_str).unwrap();
        assert_eq!(config.theme, loaded.theme);
        assert_eq!(config.font_size, loaded.font_size);
    }
}
