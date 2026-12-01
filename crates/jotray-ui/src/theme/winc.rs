// SPDX-License-Identifier: Apache-2.0
//
// Adapted from Winc at commit d92e169e1ad59ee0512ce444d9adfd29a1ac541d:
// crates/winc-app/src/theme/winc.rs and the palette derivation in theme.rs.
// Modifications: reduced four Winc palettes to the default Night/Day pair and
// materialized only the color roles used by Jotray. Heynote's continuous block
// editor informs the hierarchy; Jotray uses quieter, theme-specific fills and
// separators without card chrome or language headers.

//! Default Winc Night and Winc Day color tokens.

use super::{mix, Palette, BLACK, WHITE};
use crate::backend::Color;

const fn hex(rgb: u32) -> Color {
    Color::hex(rgb)
}

const fn night() -> Palette {
    let frame = hex(0x15171C);
    let card = hex(0x1B1E24);
    let text = hex(0xD4D8DF);
    let accent_fill = hex(0x3D6FC4);
    let selection = hex(0x2C4468);
    Palette {
        dark: true,
        frame_bg: frame,
        sidebar_bg: card,
        editor_bg: card,
        block_alt_bg: hex(0x202832),
        block_separator: frame,
        gutter_tint: BLACK.alpha(0.08),
        gutter_separator: WHITE.alpha(0.025),
        tab_fill: mix(accent_fill, card, 0.24),
        group_bg: mix(WHITE, card, 0.035),
        tab_divider: WHITE.alpha(0.08),
        border: mix(WHITE, card, 0.07),
        text,
        text_muted: hex(0x959CA8),
        text_dim: hex(0x656C78),
        accent: hex(0x78AEF2),
        accent_fill,
        hover: WHITE.alpha(0.05),
        selected: mix(accent_fill, card, 0.32),
        selected_unfocused: mix(accent_fill, card, 0.16),
        selected_inactive: mix(WHITE, card, 0.12),
        switch_off: WHITE.alpha(0.16),
        switch_knob: WHITE,
        scrim_strong: BLACK.alpha(0.5),
        shadow: BLACK.alpha(0.5),
        separator: WHITE.alpha(0.06),
        gutter_text: hex(0x4E5562),
        gutter_text_current: hex(0xA9B0BC),
        current_line: WHITE.alpha(0.045),
        selection,
        selection_inactive: mix(selection, mix(WHITE, card, 0.12), 0.3),
        caret: mix(WHITE, text, 0.4),
        error: hex(0xF07F7F),
        warning: hex(0xE2BA6A),
        syntax: [
            text,
            hex(0xD7915C),
            hex(0x6DDAD6),
            hex(0x75B18B),
            hex(0xC28EC4),
            hex(0x7F8796),
            hex(0x6FB7F0),
            hex(0xE4CF7A),
            hex(0xF9AEB9),
        ],
    }
}

const fn day() -> Palette {
    let card = hex(0xFBFBFC);
    let text = hex(0x24272E);
    let accent_fill = hex(0x2B66D2);
    let selection = hex(0xC9DCFA);
    Palette {
        dark: false,
        frame_bg: hex(0xE9EBEF),
        sidebar_bg: card,
        editor_bg: card,
        block_alt_bg: hex(0xF3F8F4),
        block_separator: hex(0xDFE2E0),
        gutter_tint: BLACK.alpha(0.038),
        gutter_separator: BLACK.alpha(0.05),
        tab_fill: mix(accent_fill, card, 0.10),
        group_bg: mix(BLACK, card, 0.03),
        tab_divider: BLACK.alpha(0.10),
        border: mix(BLACK, card, 0.09),
        text,
        text_muted: hex(0x5C6370),
        text_dim: hex(0x9AA0AB),
        accent: accent_fill,
        accent_fill,
        hover: BLACK.alpha(0.045),
        selected: mix(accent_fill, card, 0.16),
        selected_unfocused: mix(accent_fill, card, 0.08),
        selected_inactive: mix(BLACK, card, 0.07),
        switch_off: BLACK.alpha(0.14),
        switch_knob: WHITE,
        scrim_strong: BLACK.alpha(0.3),
        shadow: BLACK.alpha(0.14),
        separator: BLACK.alpha(0.07),
        gutter_text: hex(0xA4AAB5),
        gutter_text_current: hex(0x5A606B),
        current_line: BLACK.alpha(0.04),
        selection,
        selection_inactive: mix(selection, mix(BLACK, card, 0.08), 0.3),
        caret: BLACK,
        error: hex(0xC2373A),
        warning: hex(0x9A6200),
        syntax: [
            text,
            hex(0xA43E3A),
            hex(0x156686),
            hex(0x1D691A),
            hex(0x58309D),
            hex(0x6B717D),
            hex(0x0A59CA),
            hex(0x574504),
            hex(0x7E2166),
        ],
    }
}

/// Default dark Winc theme ("Winc Night").
pub(crate) static WINC_NIGHT: Palette = night();
/// Default light Winc theme ("Winc Day").
pub(crate) static WINC_DAY: Palette = day();
