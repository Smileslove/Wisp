//! Color definitions for syntax highlighting themes

use serde::{Deserialize, Serialize};

/// RGB color representation
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Color {
    pub fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    pub fn from_hex(hex: &str) -> Option<Self> {
        let hex = hex.trim_start_matches('#');
        if hex.len() != 6 {
            return None;
        }
        let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
        let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
        let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
        Some(Self { r, g, b })
    }
}

/// Named color palette
pub struct ColorPalette {
    pub background: Color,
    pub foreground: Color,
    pub cursor: Color,
    pub selection: Color,
    pub keyword: Color,
    pub string: Color,
    pub comment: Color,
    pub function: Color,
    pub number: Color,
}

impl ColorPalette {
    /// Dark theme palette (VS Code Dark)
    pub fn dark() -> Self {
        Self {
            background: Color::new(30, 30, 30),
            foreground: Color::new(224, 224, 224),
            cursor: Color::new(224, 224, 224),
            selection: Color::new(38, 79, 120),
            keyword: Color::new(86, 156, 214),
            string: Color::new(206, 145, 120),
            comment: Color::new(106, 153, 85),
            function: Color::new(220, 220, 170),
            number: Color::new(181, 206, 168),
        }
    }

    /// Light theme palette (VS Code Light)
    pub fn light() -> Self {
        Self {
            background: Color::new(255, 255, 255),
            foreground: Color::new(51, 51, 51),
            cursor: Color::new(51, 51, 51),
            selection: Color::new(173, 214, 255),
            keyword: Color::new(0, 0, 255),
            string: Color::new(163, 21, 21),
            comment: Color::new(0, 128, 0),
            function: Color::new(121, 94, 38),
            number: Color::new(9, 134, 88),
        }
    }
}
