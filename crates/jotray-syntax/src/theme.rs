//! Theme system for syntax highlighting

use crate::colors::{Color, ColorPalette};
use serde::{Deserialize, Serialize};

/// A complete theme with all color definitions
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Theme {
    pub name: String,
    pub colors: ThemeColors,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThemeColors {
    // Editor background and text
    pub background: Color,
    pub foreground: Color,
    pub cursor: Color,
    pub selection: Color,
    pub line_highlight: Color,

    // Syntax highlighting
    pub keyword: Color,
    pub string: Color,
    pub comment: Color,
    pub function: Color,
    pub number: Color,
    pub operator: Color,
    pub type_color: Color,

    // UI elements
    pub border: Color,
    pub error: Color,
    pub warning: Color,
}

impl Theme {
    /// Create a dark theme
    pub fn dark() -> Self {
        let palette = ColorPalette::dark();
        Self {
            name: "dark".to_string(),
            colors: ThemeColors {
                background: palette.background,
                foreground: palette.foreground,
                cursor: palette.cursor,
                selection: palette.selection,
                line_highlight: Color::new(45, 45, 45),
                keyword: palette.keyword,
                string: palette.string,
                comment: palette.comment,
                function: palette.function,
                number: palette.number,
                operator: Color::new(200, 200, 200),
                type_color: Color::new(150, 190, 255),
                border: Color::new(60, 60, 60),
                error: Color::new(255, 100, 100),
                warning: Color::new(255, 200, 100),
            },
        }
    }

    /// Create a light theme
    pub fn light() -> Self {
        let palette = ColorPalette::light();
        Self {
            name: "light".to_string(),
            colors: ThemeColors {
                background: palette.background,
                foreground: palette.foreground,
                cursor: palette.cursor,
                selection: palette.selection,
                line_highlight: Color::new(240, 240, 240),
                keyword: palette.keyword,
                string: palette.string,
                comment: palette.comment,
                function: palette.function,
                number: palette.number,
                operator: Color::new(80, 80, 80),
                type_color: Color::new(0, 0, 150),
                border: Color::new(200, 200, 200),
                error: Color::new(200, 0, 0),
                warning: Color::new(200, 100, 0),
            },
        }
    }

    /// Get theme by name
    pub fn from_name(name: &str) -> Self {
        match name.to_lowercase().as_str() {
            "light" => Self::light(),
            _ => Self::dark(),
        }
    }
}

impl Default for Theme {
    fn default() -> Self {
        Self::dark()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_dark_theme() {
        let theme = Theme::dark();
        assert_eq!(theme.name, "dark");
        assert_eq!(theme.colors.background, Color::new(30, 30, 30));
    }

    #[test]
    fn test_light_theme() {
        let theme = Theme::light();
        assert_eq!(theme.name, "light");
        assert_eq!(theme.colors.background, Color::new(255, 255, 255));
    }

    #[test]
    fn test_theme_from_name() {
        let dark = Theme::from_name("dark");
        let light = Theme::from_name("light");
        assert_ne!(dark.colors.background, light.colors.background);
    }
}
