// SPDX-License-Identifier: Apache-2.0
//
// Adapted from Winc at commit d92e169e1ad59ee0512ce444d9adfd29a1ac541d:
// crates/winc-app/src/theme.rs. Modifications: retained only the color roles
// needed by Jotray's quick-note shell and renamed the modes Dark/Light.

//! Winc Night/Day theme roles used by the Jotray shell.

mod winc;

use crate::backend::Color;

pub(crate) use winc::{WINC_DAY, WINC_NIGHT};

/// A compact subset of Winc's UI palette.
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
    /// Block and subtle UI separators.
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
    /// Alternate block fill derived without changing Winc's source palettes.
    pub(crate) const fn block_alternate(&self) -> Color {
        if self.dark {
            mix(WHITE, self.editor_bg, 0.045)
        } else {
            mix(BLACK, self.editor_bg, 0.035)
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
}
