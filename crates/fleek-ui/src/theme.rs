//! Theme application and styling for UI

pub use fleek_syntax::theme::Theme;

pub struct ThemeManager {
    current_theme: Theme,
}

impl ThemeManager {
    pub fn new(theme_name: &str) -> Self {
        let current_theme = Theme::from_name(theme_name);
        Self { current_theme }
    }

    /// Set theme by name
    pub fn set_theme(&mut self, name: &str) {
        self.current_theme = Theme::from_name(name);
    }

    /// Get current theme
    pub fn theme(&self) -> &Theme {
        &self.current_theme
    }

    /// Toggle between dark and light
    pub fn toggle_theme(&mut self) {
        self.current_theme = if self.current_theme.name == "dark" {
            Theme::light()
        } else {
            Theme::dark()
        };
    }
}

impl Default for ThemeManager {
    fn default() -> Self {
        Self::new("dark")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_theme_manager_creation() {
        let mgr = ThemeManager::new("dark");
        assert_eq!(mgr.current_theme.name, "dark");
    }

    #[test]
    fn test_theme_toggle() {
        let mut mgr = ThemeManager::new("dark");
        mgr.toggle_theme();
        assert_eq!(mgr.current_theme.name, "light");
        mgr.toggle_theme();
        assert_eq!(mgr.current_theme.name, "dark");
    }
}
