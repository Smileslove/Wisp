//! Application configuration management

use crate::error::Result;
use crate::storage::atomic_write;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Application-wide configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    /// UI theme: effective theme id ("dark", "light", "paper", etc.), kept for compatibility
    pub theme: String,

    /// Appearance mode: "system", "light", or "dark" (empty in legacy configs triggers migration)
    #[serde(default)]
    pub appearance_mode: String,

    /// Preferred light theme id ("light", "paper", "mist")
    #[serde(default = "default_light_theme")]
    pub light_theme: String,

    /// Preferred dark theme id ("dark", "charcoal", "slate")
    #[serde(default = "default_dark_theme")]
    pub dark_theme: String,

    /// Editor font size in logical pixels (clamped to 10-32 when loaded or set)
    pub font_size: u32,

    /// Editor line-height multiplier in percent (clamped to 120-250; default 170 = 1.7x)
    #[serde(default = "default_line_height_percent")]
    pub line_height_percent: u32,

    /// Editor font family; empty keeps the platform monospace default.
    #[serde(default)]
    pub editor_font_family: String,

    /// Interface font family; empty keeps Wisp's WinC-style monospace default.
    #[serde(default)]
    pub ui_font_family: String,

    /// Interface font size in logical pixels, independent of editor text.
    #[serde(default = "default_ui_font_size")]
    pub ui_font_size: u32,

    /// Whether the editor displays line numbers
    #[serde(default = "default_true")]
    pub show_line_numbers: bool,

    /// Whether the editor soft-wraps long lines
    #[serde(default = "default_true")]
    pub word_wrap: bool,

    /// Whether the editor renders inline color swatches for color literals
    #[serde(default = "default_true")]
    pub show_color_swatches: bool,

    /// Whether Markdown blocks default to live preview editing mode
    #[serde(default = "default_true")]
    pub markdown_live_preview: bool,

    /// Whether the editor renders leading and trailing whitespace markers
    #[serde(default)]
    pub show_boundary_whitespace: bool,

    /// Whether the editor highlights invisible control characters (ZWSP, BOM, NBSP, etc.)
    #[serde(default)]
    pub show_control_characters: bool,

    /// Whether the editor colorizes nested bracket pairs by nesting depth
    #[serde(default = "default_true")]
    pub rainbow_brackets: bool,

    /// Whether the editor caret blinks while focused
    #[serde(default = "default_true")]
    pub caret_blink: bool,

    /// Whether the sidebar is visible
    #[serde(default = "default_true")]
    pub sidebar_visible: bool,

    /// Default window width in pixels
    pub window_width: u32,

    /// Default window height in pixels
    pub window_height: u32,

    /// Global hotkey for toggling the window
    /// Format: "Cmd+Shift+D" or "Ctrl+Shift+D"
    pub hotkey_toggle: String,

    /// Auto-save interval in milliseconds
    pub auto_save_ms: u32,

    /// Indentation width: 0 for tabs, or 2/4/8 spaces
    #[serde(default = "default_indent_spaces")]
    pub indent_spaces: u8,

    /// ID of the last active workspace
    pub last_workspace_id: Option<String>,

    /// Whether to remember window position
    pub remember_window_position: bool,

    /// Last window X position
    pub window_x: Option<i32>,

    /// Last window Y position
    pub window_y: Option<i32>,

    /// Whether the window stays pinned above other applications instead of hiding on blur
    #[serde(default)]
    pub always_on_top: bool,

    /// Whether toggling the window moves it to the screen currently containing the mouse cursor
    #[serde(default = "default_true")]
    pub follow_cursor_screen: bool,

    /// Whether Wisp registers to launch automatically when signing into the OS
    #[serde(default)]
    pub launch_at_login: bool,

    /// Whether Wisp shows an application icon in the macOS Dock and Cmd+Tab switcher
    #[serde(default)]
    pub show_dock_icon: bool,

    /// Selected runtime application icon style (`default`, `liquid_glass`, `midnight`)
    #[serde(default = "default_app_icon")]
    pub app_icon: String,

    /// Persisted open document tab IDs in display order for session restoration
    #[serde(default)]
    pub open_tab_ids: Vec<String>,

    /// Last active block cursor line (0-based) for session restoration
    #[serde(default)]
    pub last_cursor_line: usize,

    /// Last active block cursor column (0-based Unicode scalar offset) for session restoration
    #[serde(default)]
    pub last_cursor_column: usize,

    /// Stable block IDs that were collapsed in the previous session
    #[serde(default)]
    pub collapsed_block_ids: Vec<String>,

    /// Whether Wisp checks GitHub Releases for updates in the background (at most once per 24h)
    #[serde(default = "default_true")]
    pub auto_check_updates: bool,

    /// Unix timestamp (seconds) of the last automatic update check
    #[serde(default)]
    pub last_update_check_epoch: Option<u64>,

    /// Last app version whose release notes were seen (drives post-upgrade What's New)
    #[serde(default)]
    pub last_seen_version: Option<String>,

    /// Version string explicitly skipped by the user (suppresses status-bar badge for that version)
    #[serde(default)]
    pub skipped_update_version: Option<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            theme: "dark".to_string(),
            appearance_mode: "system".to_string(),
            light_theme: default_light_theme(),
            dark_theme: default_dark_theme(),
            font_size: 14,
            line_height_percent: default_line_height_percent(),
            editor_font_family: String::new(),
            ui_font_family: String::new(),
            ui_font_size: default_ui_font_size(),
            show_line_numbers: true,
            word_wrap: true,
            show_color_swatches: true,
            markdown_live_preview: true,
            show_boundary_whitespace: false,
            show_control_characters: false,
            rainbow_brackets: true,
            caret_blink: true,
            sidebar_visible: true,
            window_width: 900,
            window_height: 700,
            hotkey_toggle: if cfg!(target_os = "macos") {
                "Cmd+Shift+D".to_string()
            } else {
                "Ctrl+Shift+D".to_string()
            },
            auto_save_ms: 300,
            indent_spaces: default_indent_spaces(),
            last_workspace_id: None,
            remember_window_position: true,
            window_x: None,
            window_y: None,
            always_on_top: false,
            follow_cursor_screen: true,
            launch_at_login: false,
            show_dock_icon: false,
            app_icon: default_app_icon(),
            open_tab_ids: Vec::new(),
            last_cursor_line: 0,
            last_cursor_column: 0,
            collapsed_block_ids: Vec::new(),
            auto_check_updates: true,
            last_update_check_epoch: None,
            last_seen_version: None,
            skipped_update_version: None,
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
        let mut config: Self = toml::from_str(&content)?;
        config.migrate_legacy_theme_fields();
        config.set_font_size(config.font_size);
        config.set_line_height_percent(config.line_height_percent);
        config.set_ui_font_size(config.ui_font_size);
        Ok(config)
    }

    fn migrate_legacy_theme_fields(&mut self) {
        if self.appearance_mode.trim().is_empty() {
            let legacy = self.theme.trim().to_ascii_lowercase();
            match legacy.as_str() {
                "light" | "day" | "paper" | "mist" => {
                    self.appearance_mode = "light".to_string();
                    self.light_theme = if legacy == "day" {
                        "light".to_string()
                    } else {
                        legacy
                    };
                }
                "charcoal" | "umber" | "slate" | "nord" | "dark" => {
                    self.appearance_mode = "dark".to_string();
                    self.dark_theme = match legacy.as_str() {
                        "umber" => "charcoal".to_string(),
                        "nord" => "slate".to_string(),
                        other => other.to_string(),
                    };
                }
                _ => {
                    self.appearance_mode = "system".to_string();
                }
            }
        }
    }

    /// Save config to a TOML file
    pub fn save_to_file(&self, path: impl AsRef<Path>) -> Result<()> {
        let content = toml::to_string_pretty(self)?;
        atomic_write(path.as_ref(), content.as_bytes())
    }

    /// Set the theme
    pub fn set_theme(&mut self, theme: impl Into<String>) {
        self.theme = theme.into();
    }

    /// Set the appearance mode ("system", "light", or "dark")
    pub fn set_appearance_mode(&mut self, mode: impl Into<String>) {
        self.appearance_mode = mode.into();
    }

    /// Set the preferred light theme id
    pub fn set_light_theme(&mut self, theme: impl Into<String>) {
        self.light_theme = theme.into();
    }

    /// Set the preferred dark theme id
    pub fn set_dark_theme(&mut self, theme: impl Into<String>) {
        self.dark_theme = theme.into();
    }

    /// Set the font size
    pub fn set_font_size(&mut self, size: u32) {
        self.font_size = size.clamp(10, 32);
    }

    /// Set the editor line-height multiplier in percent (120-250, i.e. 1.2x-2.5x).
    pub fn set_line_height_percent(&mut self, percent: u32) {
        self.line_height_percent = percent.clamp(120, 250);
    }

    /// Set interface text size without changing the editor's size.
    pub fn set_ui_font_size(&mut self, size: u32) {
        self.ui_font_size = size.clamp(10, 24);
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

fn default_light_theme() -> String {
    "light".to_string()
}

fn default_dark_theme() -> String {
    "dark".to_string()
}

fn default_indent_spaces() -> u8 {
    4
}

fn default_line_height_percent() -> u32 {
    170
}

fn default_ui_font_size() -> u32 {
    14
}

fn default_true() -> bool {
    true
}

fn default_app_icon() -> String {
    "default".to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_default_config() {
        let config = Config::default();
        assert_eq!(config.theme, "dark");
        assert_eq!(config.font_size, 14);
        assert_eq!(config.line_height_percent, 170);
        assert!(config.show_line_numbers);
        assert!(config.word_wrap);
        assert!(config.sidebar_visible);
        assert!(!config.always_on_top);
        assert!(config.follow_cursor_screen);
        assert_eq!(config.auto_save_ms, 300);
        assert_eq!(config.indent_spaces, 4);
    }

    #[test]
    fn test_set_font_size() {
        let mut config = Config::default();
        config.set_font_size(18);
        assert_eq!(config.font_size, 18);

        // Test clamping
        config.set_font_size(100);
        assert_eq!(config.font_size, 32);

        config.set_line_height_percent(200);
        assert_eq!(config.line_height_percent, 200);
        config.set_line_height_percent(50);
        assert_eq!(config.line_height_percent, 120);
        config.set_line_height_percent(500);
        assert_eq!(config.line_height_percent, 250);
    }

    #[test]
    fn test_config_serialization() {
        let config = Config::default();
        let toml_str = toml::to_string(&config).unwrap();
        let loaded: Config = toml::from_str(&toml_str).unwrap();
        assert_eq!(config.theme, loaded.theme);
        assert_eq!(config.font_size, loaded.font_size);
        assert_eq!(config.show_line_numbers, loaded.show_line_numbers);
        assert_eq!(config.sidebar_visible, loaded.sidebar_visible);
        assert_eq!(config.indent_spaces, loaded.indent_spaces);
    }

    #[test]
    fn test_legacy_config_defaults_new_fields_and_round_trips() -> Result<()> {
        let legacy = r#"
theme = "light"
font_size = 15
window_width = 800
window_height = 600
hotkey_toggle = "Ctrl+Shift+D"
auto_save_ms = 500
remember_window_position = false
"#;

        let loaded: Config = toml::from_str(legacy)?;

        assert_eq!(loaded.indent_spaces, 4);
        assert!(loaded.editor_font_family.is_empty());
        assert!(loaded.ui_font_family.is_empty());
        assert_eq!(loaded.ui_font_size, 14);
        assert_eq!(loaded.line_height_percent, 170);
        assert!(loaded.show_line_numbers);
        assert!(loaded.word_wrap);
        assert!(loaded.sidebar_visible);
        assert!(!loaded.always_on_top);
        assert!(loaded.follow_cursor_screen);

        let serialized = toml::to_string(&loaded)?;
        let round_trip: Config = toml::from_str(&serialized)?;
        assert_eq!(round_trip.font_size, 15);
        assert!(round_trip.show_line_numbers);
        assert!(round_trip.word_wrap);
        assert!(round_trip.sidebar_visible);
        Ok(())
    }

    #[test]
    fn test_loading_clamps_invalid_font_size() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("config.toml");

        Config {
            font_size: 0,
            ui_font_size: 0,
            ..Config::default()
        }
        .save_to_file(&path)?;
        let loaded = Config::load_from_file(&path)?;
        assert_eq!((loaded.font_size, loaded.ui_font_size), (10, 10));

        Config {
            font_size: u32::MAX,
            ui_font_size: u32::MAX,
            ..Config::default()
        }
        .save_to_file(&path)?;
        let loaded = Config::load_from_file(&path)?;
        assert_eq!((loaded.font_size, loaded.ui_font_size), (32, 24));
        Ok(())
    }

    #[test]
    fn test_default_appearance_is_system_and_legacy_config_migrates() -> Result<()> {
        let defaults = Config::default();
        assert_eq!(defaults.appearance_mode, "system");
        assert_eq!(defaults.light_theme, "light");
        assert_eq!(defaults.dark_theme, "dark");

        let directory = tempfile::tempdir()?;
        let path = directory.path().join("legacy.toml");
        std::fs::write(
            &path,
            r#"
theme = "paper"
font_size = 14
window_width = 900
window_height = 700
hotkey_toggle = "Cmd+Shift+D"
auto_save_ms = 300
remember_window_position = true
"#,
        )?;
        let loaded = Config::load_from_file(&path)?;
        assert_eq!(loaded.appearance_mode, "light");
        assert_eq!(loaded.light_theme, "paper");
        assert_eq!(loaded.dark_theme, "dark");
        Ok(())
    }
}
