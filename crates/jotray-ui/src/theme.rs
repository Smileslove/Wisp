// SPDX-License-Identifier: Apache-2.0
//
// Adapted from Winc at commit d92e169e1ad59ee0512ce444d9adfd29a1ac541d:
// crates/winc-app/src/theme.rs. Modifications: retained only the color roles
// needed by Jotray's quick-note shell and renamed the modes Dark/Light. The
// continuous-block hierarchy is visually informed by Heynote; Jotray keeps it
// flat and compact with explicit alternating, gutter, and separator roles.

//! Winc Night/Day theme roles used by the Jotray shell.

mod winc;

use crate::backend::Color;
use jotray_syntax::TokenKind;

pub(crate) use winc::{WINC_DAY, WINC_NIGHT};

/// A compact Winc-derived palette extended for Jotray's continuous editor.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Palette {
    /// Whether this palette is dark.
    pub dark: bool,
    /// Window frame, gaps, and status-bar background.
    pub frame_bg: Color,
    /// Sidebar island background.
    pub sidebar_bg: Color,
    /// Editor island background.
    pub editor_bg: Color,
    /// Alternate fill for odd editor blocks.
    pub block_alt_bg: Color,
    /// Horizontal boundary between adjacent editor blocks.
    pub block_separator: Color,
    /// Line-number gutter overlay painted within each editor block.
    pub gutter_tint: Color,
    /// Vertical boundary between the line-number gutter and editor text.
    pub gutter_separator: Color,
    /// Active document tab fill.
    pub tab_fill: Color,
    /// Neutral raised surface used by settings navigation and grouped rows.
    pub group_bg: Color,
    /// Divider between adjacent unselected document tabs.
    pub tab_divider: Color,
    /// Subtle separators.
    pub border: Color,
    /// Primary UI and editor text.
    pub text: Color,
    /// Secondary UI text.
    pub text_muted: Color,
    /// Placeholder and line-number text.
    pub text_dim: Color,
    /// Fine-line accent.
    pub accent: Color,
    /// Solid accent fill.
    pub accent_fill: Color,
    /// Hover overlay.
    pub hover: Color,
    /// Selected tree row.
    pub selected: Color,
    /// Inactive selected row.
    pub selected_unfocused: Color,
    /// Neutral selection used by settings when keyboard focus is elsewhere.
    pub selected_inactive: Color,
    /// Off-state settings switch track.
    pub switch_off: Color,
    /// Settings switch knob.
    pub switch_knob: Color,
    /// Strong modal scrim used behind the large settings panel.
    pub scrim_strong: Color,
    /// Soft card shadow used by modal panels.
    pub shadow: Color,
    /// Subtle separators outside the editor block hierarchy.
    pub separator: Color,
    /// Ordinary line numbers.
    pub gutter_text: Color,
    /// Active line number.
    pub gutter_text_current: Color,
    /// Active editor line overlay.
    pub current_line: Color,
    /// Editor selection.
    pub selection: Color,
    /// Selection while editor focus is elsewhere.
    pub selection_inactive: Color,
    /// Editor caret.
    pub caret: Color,
    /// Error status.
    pub error: Color,
    /// Warning/status-message color.
    pub warning: Color,
    /// Syntax colors in the order text, keyword, builtin/type, string, number,
    /// comment, function, decorator, property.
    pub syntax: [Color; 9],
}

impl Palette {
    /// Map theme-independent lexical roles to the compact WinC-derived palette.
    pub(crate) const fn token_color(&self, kind: TokenKind) -> Color {
        match kind {
            TokenKind::Text => self.syntax[0],
            TokenKind::Keyword => self.syntax[1],
            TokenKind::Builtin | TokenKind::Type | TokenKind::Emphasis => self.syntax[2],
            TokenKind::String | TokenKind::Inserted => self.syntax[3],
            TokenKind::Escape | TokenKind::Number => self.syntax[4],
            TokenKind::Comment => self.syntax[5],
            TokenKind::Function | TokenKind::Link => self.syntax[6],
            TokenKind::Decorator | TokenKind::Heading => self.syntax[7],
            TokenKind::Property | TokenKind::Variable | TokenKind::Attribute => self.syntax[8],
            TokenKind::Tag | TokenKind::Strong => self.syntax[1],
            TokenKind::Deleted => self.error,
            TokenKind::Warning => self.warning,
            TokenKind::Separator => self.text_dim,
        }
    }
}

/// User-selectable Winc theme family.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ThemeMode {
    /// Winc Night.
    #[default]
    Dark,
    /// Winc Day.
    Light,
}

impl ThemeMode {
    /// Dark-mode constructor.
    pub const fn dark() -> Self {
        Self::Dark
    }

    /// Light-mode constructor.
    pub const fn light() -> Self {
        Self::Light
    }

    /// Return whether this is Winc Night.
    pub const fn is_dark(self) -> bool {
        matches!(self, Self::Dark)
    }

    /// Switch between Winc Night and Winc Day.
    pub fn toggle(&mut self) {
        *self = match *self {
            Self::Dark => Self::Light,
            Self::Light => Self::Dark,
        };
    }

    /// Palette for this mode.
    pub(crate) const fn palette(self) -> &'static Palette {
        match self {
            Self::Dark => &WINC_NIGHT,
            Self::Light => &WINC_DAY,
        }
    }

    /// Renderer background for this mode.
    pub(crate) const fn background(self) -> Color {
        self.palette().frame_bg
    }

    /// Short user-facing theme name.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Dark => "深色",
            Self::Light => "浅色",
        }
    }
}

pub(crate) const WHITE: Color = Color::hex(0xFFFFFF);
pub(crate) const BLACK: Color = Color::hex(0x000000);

/// Blend `foreground` onto the opaque `background` by `amount`.
pub(crate) const fn mix(foreground: Color, background: Color, amount: f32) -> Color {
    Color {
        r: background.r + (foreground.r - background.r) * amount,
        g: background.g + (foreground.g - background.g) * amount,
        b: background.b + (foreground.b - background.b) * amount,
        a: 1.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_is_winc_night() {
        let mode = ThemeMode::default();
        assert_eq!(mode, ThemeMode::Dark);
        assert_eq!(mode.background(), Color::hex(0x15171C));
    }

    #[test]
    fn toggle_selects_winc_day() {
        let mut mode = ThemeMode::dark();
        mode.toggle();
        assert_eq!(mode, ThemeMode::Light);
        assert_eq!(mode.background(), Color::hex(0xE9EBEF));
        assert_eq!(mode.label(), "浅色");
    }

    #[test]
    fn all_semantic_token_kinds_follow_the_winc_palette_mapping() {
        let palette = ThemeMode::Dark.palette();
        for (kind, expected) in [
            (TokenKind::Text, palette.syntax[0]),
            (TokenKind::Keyword, palette.syntax[1]),
            (TokenKind::Builtin, palette.syntax[2]),
            (TokenKind::Type, palette.syntax[2]),
            (TokenKind::String, palette.syntax[3]),
            (TokenKind::Escape, palette.syntax[4]),
            (TokenKind::Number, palette.syntax[4]),
            (TokenKind::Comment, palette.syntax[5]),
            (TokenKind::Function, palette.syntax[6]),
            (TokenKind::Decorator, palette.syntax[7]),
            (TokenKind::Property, palette.syntax[8]),
            (TokenKind::Variable, palette.syntax[8]),
            (TokenKind::Tag, palette.syntax[1]),
            (TokenKind::Attribute, palette.syntax[8]),
            (TokenKind::Heading, palette.syntax[7]),
            (TokenKind::Emphasis, palette.syntax[2]),
            (TokenKind::Strong, palette.syntax[1]),
            (TokenKind::Link, palette.syntax[6]),
            (TokenKind::Inserted, palette.syntax[3]),
            (TokenKind::Deleted, palette.error),
            (TokenKind::Warning, palette.warning),
            (TokenKind::Separator, palette.text_dim),
        ] {
            assert_eq!(palette.token_color(kind), expected, "{kind:?}");
        }
    }

    #[test]
    fn day_editor_roles_keep_the_jotray_block_hierarchy_distinct() {
        let palette = ThemeMode::Light.palette();

        assert_eq!(palette.editor_bg, Color::hex(0xFBFBFC));
        assert_eq!(palette.block_alt_bg, Color::hex(0xF3F8F4));
        assert_eq!(palette.block_separator, Color::hex(0xDFE2E0));
        assert_eq!(palette.gutter_tint, BLACK.alpha(0.038));
        assert_eq!(palette.gutter_separator, BLACK.alpha(0.05));
        assert_eq!(palette.current_line, BLACK.alpha(0.04));
        assert_ne!(palette.block_alt_bg, palette.editor_bg);
        assert_ne!(palette.block_separator, palette.separator);
        assert_ne!(palette.gutter_tint, palette.gutter_separator);
    }

    #[test]
    fn night_editor_roles_use_a_dark_boundary_not_the_white_ui_separator() {
        let palette = ThemeMode::Dark.palette();

        assert_eq!(palette.editor_bg, Color::hex(0x1B1E24));
        assert_eq!(palette.block_alt_bg, Color::hex(0x202832));
        assert_eq!(palette.block_separator, Color::hex(0x15171C));
        assert_eq!(palette.gutter_tint, BLACK.alpha(0.08));
        assert_eq!(palette.gutter_separator, WHITE.alpha(0.025));
        assert_eq!(palette.current_line, WHITE.alpha(0.045));
        assert_ne!(palette.block_alt_bg, palette.editor_bg);
        assert_ne!(palette.block_separator, palette.separator);
        assert_ne!(palette.gutter_tint, palette.gutter_separator);
    }
}
