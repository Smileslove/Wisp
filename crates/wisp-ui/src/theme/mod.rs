// SPDX-License-Identifier: GPL-3.0-or-later
//
// Palette role model adapted from Winc at commit
// d92e169e1ad59ee0512ce444d9adfd29a1ac541d (crates/winc-app/src/theme.rs),
// extended with Wisp's continuous-block hierarchy and token-derived presets.

//! Theme registry and token-derived palettes for the Wisp shell.
//!
//! Adding a new built-in theme requires only:
//! 1. Adding a variant to [`ThemeMode`] and listing it in [`ThemeMode::ALL`].
//! 2. Defining a compact [`ThemeTokens`] preset in `presets.rs`.
//!
//! All derived UI chrome roles (hover, selection, borders, gutters, carets,
//! scrims, and separators) are computed consistently by [`Palette::from_tokens`].

mod presets;

use crate::backend::Color;
use wisp_syntax::TokenKind;

pub(crate) use presets::{WISP_CHARCOAL, WISP_DAY, WISP_MIST, WISP_NIGHT, WISP_PAPER, WISP_SLATE};

/// Core color tokens used to derive a complete [`Palette`].
///
/// Keeping theme definitions at the token level guarantees consistent contrast
/// and interaction hierarchy across all built-in and future themes.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ThemeTokens {
    /// Whether this theme uses a dark background.
    pub dark: bool,
    /// Window frame, gaps, and status-bar background.
    pub frame_bg: Color,
    /// Editor and sidebar surface background.
    pub surface_bg: Color,
    /// Alternate fill for odd editor blocks.
    pub block_alt_bg: Color,
    /// Horizontal boundary between adjacent editor blocks.
    pub block_separator: Color,
    /// Primary UI and editor text.
    pub text: Color,
    /// Secondary UI text.
    pub text_muted: Color,
    /// Placeholder and dimmed text.
    pub text_dim: Color,
    /// Ordinary line numbers.
    pub gutter_text: Color,
    /// Active line number.
    pub gutter_text_current: Color,
    /// Fine-line accent (focus outlines, links).
    pub accent: Color,
    /// Solid accent fill (switches, active tabs, selected rows).
    pub accent_fill: Color,
    /// Editor text selection fill.
    pub selection: Color,
    /// Error status and diff-deleted color.
    pub error: Color,
    /// Warning status color.
    pub warning: Color,
    /// 9-slot syntax colors: text, keyword, builtin/type, string, number,
    /// comment, function, decorator, property.
    pub syntax: [Color; 9],
}

/// A materialized color palette for the Wisp shell and continuous editor.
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
    /// Subtle separators and borders.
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
    /// Materialize a full [`Palette`] from compact [`ThemeTokens`].
    pub(crate) const fn from_tokens(t: ThemeTokens) -> Self {
        let card = t.surface_bg;
        if t.dark {
            Self {
                dark: true,
                frame_bg: t.frame_bg,
                sidebar_bg: card,
                editor_bg: card,
                block_alt_bg: t.block_alt_bg,
                block_separator: t.block_separator,
                gutter_tint: BLACK.alpha(0.08),
                gutter_separator: WHITE.alpha(0.025),
                tab_fill: mix(t.accent_fill, card, 0.24),
                group_bg: mix(WHITE, card, 0.035),
                tab_divider: WHITE.alpha(0.08),
                border: mix(WHITE, card, 0.07),
                text: t.text,
                text_muted: t.text_muted,
                text_dim: t.text_dim,
                accent: t.accent,
                accent_fill: t.accent_fill,
                hover: WHITE.alpha(0.05),
                selected: mix(t.accent_fill, card, 0.32),
                selected_unfocused: mix(t.accent_fill, card, 0.16),
                selected_inactive: mix(WHITE, card, 0.12),
                switch_off: WHITE.alpha(0.16),
                switch_knob: WHITE,
                scrim_strong: BLACK.alpha(0.5),
                shadow: BLACK.alpha(0.5),
                separator: WHITE.alpha(0.06),
                gutter_text: t.gutter_text,
                gutter_text_current: t.gutter_text_current,
                current_line: WHITE.alpha(0.045),
                selection: t.selection,
                selection_inactive: mix(t.selection, mix(WHITE, card, 0.12), 0.3),
                caret: mix(WHITE, t.text, 0.4),
                error: t.error,
                warning: t.warning,
                syntax: t.syntax,
            }
        } else {
            Self {
                dark: false,
                frame_bg: t.frame_bg,
                sidebar_bg: card,
                editor_bg: card,
                block_alt_bg: t.block_alt_bg,
                block_separator: t.block_separator,
                gutter_tint: BLACK.alpha(0.038),
                gutter_separator: BLACK.alpha(0.05),
                tab_fill: mix(t.accent_fill, card, 0.10),
                group_bg: mix(BLACK, card, 0.03),
                tab_divider: BLACK.alpha(0.10),
                border: mix(BLACK, card, 0.09),
                text: t.text,
                text_muted: t.text_muted,
                text_dim: t.text_dim,
                accent: t.accent,
                accent_fill: t.accent_fill,
                hover: BLACK.alpha(0.045),
                selected: mix(t.accent_fill, card, 0.16),
                selected_unfocused: mix(t.accent_fill, card, 0.08),
                selected_inactive: mix(BLACK, card, 0.07),
                switch_off: BLACK.alpha(0.14),
                switch_knob: WHITE,
                scrim_strong: BLACK.alpha(0.3),
                shadow: BLACK.alpha(0.14),
                separator: BLACK.alpha(0.07),
                gutter_text: t.gutter_text,
                gutter_text_current: t.gutter_text_current,
                current_line: BLACK.alpha(0.04),
                selection: t.selection,
                selection_inactive: mix(t.selection, mix(BLACK, card, 0.08), 0.3),
                caret: BLACK,
                error: t.error,
                warning: t.warning,
                syntax: t.syntax,
            }
        }
    }

    /// Map theme-independent lexical roles to this palette's syntax colors.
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

    /// Theme-adapted 3-step rainbow bracket color derived from this palette's syntax tokens.
    pub(crate) const fn rainbow_bracket_color(&self, depth: usize) -> Color {
        match depth % 3 {
            0 => self.syntax[4],
            1 => self.syntax[6],
            _ => self.syntax[1],
        }
    }

    /// Soft background fill for the matching bracket pair adjacent to the caret.
    pub(crate) const fn bracket_match_bg(&self) -> Color {
        if self.dark {
            self.accent.alpha(0.20)
        } else {
            self.accent.alpha(0.14)
        }
    }

    /// Subtle border stroke for the matching bracket pair adjacent to the caret.
    pub(crate) const fn bracket_match_border(&self) -> Color {
        if self.dark {
            self.accent.alpha(0.55)
        } else {
            self.accent.alpha(0.45)
        }
    }

    /// Soft background fill for same-word occurrence highlights matching the active selection.
    pub(crate) const fn occurrence_bg(&self) -> Color {
        if self.dark {
            self.text.alpha(0.08)
        } else {
            self.accent.alpha(0.08)
        }
    }

    /// Subtle border stroke for same-word occurrence highlights matching the active selection.
    pub(crate) const fn occurrence_border(&self) -> Color {
        if self.dark {
            self.text.alpha(0.24)
        } else {
            self.accent.alpha(0.26)
        }
    }

    /// Layered amber background for non-current in-editor find matches.
    pub(crate) const fn find_match_bg(&self) -> Color {
        if self.dark {
            Color::hex(0xF59E0B).alpha(0.24)
        } else {
            Color::hex(0xF59E0B).alpha(0.22)
        }
    }

    /// Stronger amber background for the active/current find match.
    pub(crate) const fn find_current_bg(&self) -> Color {
        if self.dark {
            Color::hex(0xF59E0B).alpha(0.46)
        } else {
            Color::hex(0xF59E0B).alpha(0.42)
        }
    }

    /// High-contrast outline stroke for the active/current find match.
    pub(crate) const fn find_current_border(&self) -> Color {
        if self.dark {
            Color::hex(0xFBBF24).alpha(0.92)
        } else {
            Color::hex(0xD97706).alpha(0.92)
        }
    }
}

/// High-level appearance mode controlling how Wisp picks light vs dark themes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum AppearanceMode {
    /// Follow the operating system's light/dark appearance automatically.
    #[default]
    System,
    /// Always use the user's preferred light theme.
    Light,
    /// Always use the user's preferred dark theme.
    Dark,
}

impl AppearanceMode {
    /// Ordered list of appearance modes for settings UI controls.
    pub const ALL: &'static [Self] = &[Self::System, Self::Light, Self::Dark];

    /// Stable lowercase identifier persisted in `config.toml`.
    pub const fn id(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }

    /// Parse a persisted appearance mode identifier, falling back to [`Self::System`].
    pub fn from_id(id: &str) -> Self {
        match id.trim().to_ascii_lowercase().as_str() {
            "light" => Self::Light,
            "dark" => Self::Dark,
            _ => Self::System,
        }
    }

    /// Short user-facing mode label.
    pub const fn label(self) -> &'static str {
        match self {
            Self::System => "跟随系统",
            Self::Light => "浅色",
            Self::Dark => "深色",
        }
    }

    /// Resolve the active [`ThemeMode`] from mode, OS polarity, and preferred light/dark themes.
    pub const fn resolve(
        self,
        system_dark: bool,
        light_theme: ThemeMode,
        dark_theme: ThemeMode,
    ) -> ThemeMode {
        let light = if light_theme.is_dark() {
            ThemeMode::Light
        } else {
            light_theme
        };
        let dark = if dark_theme.is_dark() {
            dark_theme
        } else {
            ThemeMode::Dark
        };
        match self {
            Self::System => {
                if system_dark {
                    dark
                } else {
                    light
                }
            }
            Self::Light => light,
            Self::Dark => dark,
        }
    }
}

/// User-selectable built-in Wisp themes (3 light, 3 dark).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ThemeMode {
    /// Default cool dark theme ("深色").
    #[default]
    Dark,
    /// Warm low-blue-light dark charcoal theme ("暖炭").
    Charcoal,
    /// Cool high-contrast slate blue dark theme ("深蓝").
    Slate,
    /// Default crisp neutral light theme ("浅色").
    Light,
    /// Warm paper light theme for long-form writing ("暖纸").
    Paper,
    /// Soft low-glare cool gray light theme ("薄雾").
    Mist,
}

impl ThemeMode {
    /// Ordered list of all built-in themes (light row first, then dark row).
    pub const ALL: &'static [Self] = &[
        Self::Light,
        Self::Paper,
        Self::Mist,
        Self::Dark,
        Self::Charcoal,
        Self::Slate,
    ];

    /// Built-in light themes shown in the Light group.
    pub const LIGHT_THEMES: &'static [Self] = &[Self::Light, Self::Paper, Self::Mist];

    /// Built-in dark themes shown in the Dark group.
    pub const DARK_THEMES: &'static [Self] = &[Self::Dark, Self::Charcoal, Self::Slate];

    /// Parse a persisted light theme identifier, falling back to [`Self::Light`].
    pub fn light_from_id(id: &str) -> Self {
        let parsed = Self::from_id(id);
        if parsed.is_dark() {
            Self::Light
        } else {
            parsed
        }
    }

    /// Parse a persisted dark theme identifier, falling back to [`Self::Dark`].
    pub fn dark_from_id(id: &str) -> Self {
        let parsed = Self::from_id(id);
        if parsed.is_dark() {
            parsed
        } else {
            Self::Dark
        }
    }

    /// Default dark-mode constructor.
    pub const fn dark() -> Self {
        Self::Dark
    }

    /// Default light-mode constructor.
    pub const fn light() -> Self {
        Self::Light
    }

    /// Stable lowercase identifier persisted in `config.toml`.
    pub const fn id(self) -> &'static str {
        match self {
            Self::Dark => "dark",
            Self::Charcoal => "charcoal",
            Self::Slate => "slate",
            Self::Light => "light",
            Self::Paper => "paper",
            Self::Mist => "mist",
        }
    }

    /// Parse a persisted theme identifier, falling back to [`Self::Dark`].
    pub fn from_id(id: &str) -> Self {
        match id.trim().to_ascii_lowercase().as_str() {
            "light" | "day" => Self::Light,
            "paper" => Self::Paper,
            "mist" => Self::Mist,
            "charcoal" | "umber" => Self::Charcoal,
            "slate" | "nord" => Self::Slate,
            _ => Self::Dark,
        }
    }

    /// Return whether this theme is dark.
    pub const fn is_dark(self) -> bool {
        self.palette().dark
    }

    /// Toggle between each theme and its opposite-polarity companion.
    pub fn toggle(&mut self) {
        *self = match *self {
            Self::Dark => Self::Light,
            Self::Light => Self::Dark,
            Self::Charcoal => Self::Paper,
            Self::Paper => Self::Charcoal,
            Self::Slate => Self::Mist,
            Self::Mist => Self::Slate,
        };
    }

    /// Materialized palette for this theme.
    pub(crate) const fn palette(self) -> &'static Palette {
        match self {
            Self::Dark => &WISP_NIGHT,
            Self::Charcoal => &WISP_CHARCOAL,
            Self::Slate => &WISP_SLATE,
            Self::Light => &WISP_DAY,
            Self::Paper => &WISP_PAPER,
            Self::Mist => &WISP_MIST,
        }
    }

    /// Renderer background for this theme.
    pub(crate) const fn background(self) -> Color {
        self.palette().frame_bg
    }

    /// Short user-facing theme name.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Dark => "深色",
            Self::Charcoal => "暖炭",
            Self::Slate => "深蓝",
            Self::Light => "浅色",
            Self::Paper => "暖纸",
            Self::Mist => "薄雾",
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
    fn all_themes_roundtrip_ids_and_pair_toggle() {
        let mut seen_ids = std::collections::HashSet::new();
        for &mode in ThemeMode::ALL {
            assert!(
                seen_ids.insert(mode.id()),
                "duplicate theme id {}",
                mode.id()
            );
            assert_eq!(ThemeMode::from_id(mode.id()), mode);
            assert_eq!(ThemeMode::from_id(&mode.id().to_uppercase()), mode);

            let mut toggled = mode;
            toggled.toggle();
            assert_ne!(toggled.is_dark(), mode.is_dark());
            toggled.toggle();
            assert_eq!(toggled, mode);
        }
        assert_eq!(ThemeMode::from_id("unknown-theme"), ThemeMode::Dark);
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
    fn day_editor_roles_keep_the_wisp_block_hierarchy_distinct() {
        let palette = ThemeMode::Light.palette();

        assert_eq!(palette.editor_bg, Color::hex(0xFBFBFC));
        assert_eq!(palette.block_alt_bg, Color::hex(0xEDF3F0));
        assert_eq!(palette.block_separator, Color::hex(0xD4DAD7));
        assert_eq!(palette.gutter_tint, BLACK.alpha(0.038));
        assert_eq!(palette.gutter_separator, BLACK.alpha(0.05));
        assert_eq!(palette.current_line, BLACK.alpha(0.04));
        assert_ne!(palette.block_alt_bg, palette.editor_bg);
        assert_ne!(palette.block_separator, palette.separator);
        assert_ne!(palette.gutter_tint, palette.gutter_separator);
    }

    #[test]
    fn night_editor_roles_keep_block_surface_and_separator_clearly_separated() {
        let palette = ThemeMode::Dark.palette();

        assert_eq!(palette.editor_bg, Color::hex(0x1B1E24));
        assert_eq!(palette.block_alt_bg, Color::hex(0x232B36));
        assert_eq!(palette.block_separator, Color::hex(0x303744));
        assert_eq!(palette.gutter_tint, BLACK.alpha(0.08));
        assert_eq!(palette.gutter_separator, WHITE.alpha(0.025));
        assert_eq!(palette.current_line, WHITE.alpha(0.045));
        assert_ne!(palette.block_alt_bg, palette.editor_bg);
        assert_ne!(palette.block_separator, palette.separator);
        assert_ne!(palette.gutter_tint, palette.gutter_separator);
    }

    #[test]
    fn every_preset_keeps_block_and_syntax_roles_distinct() {
        fn channel_distance(a: Color, b: Color) -> f32 {
            ((a.r - b.r).abs() + (a.g - b.g).abs() + (a.b - b.b).abs()) * 255.0
        }

        for &mode in ThemeMode::ALL {
            let p = mode.palette();
            assert_ne!(p.block_alt_bg, p.editor_bg, "{mode:?} alt bg");
            assert_ne!(p.block_separator, p.editor_bg, "{mode:?} block separator");
            assert!(
                channel_distance(p.block_alt_bg, p.editor_bg) >= 30.0,
                "{mode:?} alternating block backgrounds must remain visibly distinct"
            );
            assert!(
                channel_distance(p.block_separator, p.editor_bg) >= 70.0,
                "{mode:?} block separator must remain clearly visible against editor_bg"
            );
            assert!(
                channel_distance(p.block_separator, p.block_alt_bg) >= 35.0,
                "{mode:?} block separator must remain clearly visible against block_alt_bg"
            );
            assert_ne!(p.text, p.editor_bg, "{mode:?} text contrast");
            assert_ne!(p.syntax[1], p.syntax[3], "{mode:?} keyword vs string");
            assert_ne!(p.syntax[5], p.text, "{mode:?} comment vs text");
        }
    }

    #[test]
    fn appearance_mode_resolves_light_dark_and_system_preferences() {
        assert_eq!(AppearanceMode::default(), AppearanceMode::System);
        assert_eq!(ThemeMode::LIGHT_THEMES.len(), 3);
        assert_eq!(ThemeMode::DARK_THEMES.len(), 3);
        assert!(ThemeMode::LIGHT_THEMES.iter().all(|t| !t.is_dark()));
        assert!(ThemeMode::DARK_THEMES.iter().all(|t| t.is_dark()));

        assert_eq!(
            AppearanceMode::System.resolve(false, ThemeMode::Paper, ThemeMode::Charcoal),
            ThemeMode::Paper
        );
        assert_eq!(
            AppearanceMode::System.resolve(true, ThemeMode::Paper, ThemeMode::Charcoal),
            ThemeMode::Charcoal
        );
        assert_eq!(
            AppearanceMode::Light.resolve(true, ThemeMode::Mist, ThemeMode::Slate),
            ThemeMode::Mist
        );
        assert_eq!(
            AppearanceMode::Dark.resolve(false, ThemeMode::Mist, ThemeMode::Slate),
            ThemeMode::Slate
        );
        for &mode in AppearanceMode::ALL {
            assert_eq!(AppearanceMode::from_id(mode.id()), mode);
        }
    }
}
