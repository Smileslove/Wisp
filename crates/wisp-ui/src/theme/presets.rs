// SPDX-License-Identifier: GPL-3.0-or-later
//
// Default Dark/Light palettes preserve Wisp's calibrated Winc Night/Day baseline;
// Charcoal, Slate, Paper, and Mist are bespoke Wisp palettes tuned for
// continuous multi-block notes and code readability.

//! Curated built-in Wisp theme presets.

use super::{Palette, ThemeTokens};
use crate::backend::Color;

const fn hex(rgb: u32) -> Color {
    Color::hex(rgb)
}

/// Default cool dark theme ("深色").
pub(crate) static WISP_NIGHT: Palette = Palette::from_tokens(ThemeTokens {
    dark: true,
    frame_bg: hex(0x15171C),
    surface_bg: hex(0x1B1E24),
    block_alt_bg: hex(0x232B36),
    block_separator: hex(0x303744),
    text: hex(0xD4D8DF),
    text_muted: hex(0x959CA8),
    text_dim: hex(0x656C78),
    gutter_text: hex(0x4E5562),
    gutter_text_current: hex(0xA9B0BC),
    accent: hex(0x78AEF2),
    accent_fill: hex(0x3D6FC4),
    selection: hex(0x2C4468),
    error: hex(0xF07F7F),
    warning: hex(0xE2BA6A),
    syntax: [
        hex(0xD4D8DF), // text
        hex(0xD7915C), // keyword
        hex(0x6DDAD6), // builtin / type
        hex(0x75B18B), // string
        hex(0xC28EC4), // number / escape
        hex(0x7F8796), // comment
        hex(0x6FB7F0), // function / link
        hex(0xE4CF7A), // decorator / heading
        hex(0xF9AEB9), // property / variable / attribute
    ],
});

/// Warm low-blue-light charcoal dark theme ("暖炭").
pub(crate) static WISP_CHARCOAL: Palette = Palette::from_tokens(ThemeTokens {
    dark: true,
    frame_bg: hex(0x181513),
    surface_bg: hex(0x201C19),
    block_alt_bg: hex(0x2D2722),
    block_separator: hex(0x3D352E),
    text: hex(0xDFD7CE),
    text_muted: hex(0xA59B90),
    text_dim: hex(0x736A60),
    gutter_text: hex(0x5A5249),
    gutter_text_current: hex(0xB9AEA2),
    accent: hex(0xE3A468),
    accent_fill: hex(0xB86D38),
    selection: hex(0x4A3626),
    error: hex(0xE57A72),
    warning: hex(0xE5BE6C),
    syntax: [
        hex(0xDFD7CE), // text
        hex(0xE08B64), // keyword
        hex(0x78C9BA), // builtin / type
        hex(0x9BC278), // string
        hex(0xD49AC8), // number / escape
        hex(0x887E73), // comment
        hex(0x7EB4E2), // function / link
        hex(0xE8C872), // decorator / heading
        hex(0xEBA49A), // property / variable / attribute
    ],
});

/// Cool high-contrast slate blue dark theme ("深蓝").
pub(crate) static WISP_SLATE: Palette = Palette::from_tokens(ThemeTokens {
    dark: true,
    frame_bg: hex(0x161B24),
    surface_bg: hex(0x1D2430),
    block_alt_bg: hex(0x273244),
    block_separator: hex(0x354359),
    text: hex(0xDCE4F0),
    text_muted: hex(0x96A4B8),
    text_dim: hex(0x637186),
    gutter_text: hex(0x4E5B70),
    gutter_text_current: hex(0xAFBDD0),
    accent: hex(0x7DC4F5),
    accent_fill: hex(0x3B7BC2),
    selection: hex(0x2A476B),
    error: hex(0xF27D88),
    warning: hex(0xECC474),
    syntax: [
        hex(0xDCE4F0), // text
        hex(0x82AEE6), // keyword
        hex(0x6FD6CF), // builtin / type
        hex(0x8CC78A), // string
        hex(0xC59CE0), // number / escape
        hex(0x73849C), // comment
        hex(0x79C8F2), // function / link
        hex(0xE8CE78), // decorator / heading
        hex(0xE89B7A), // property / variable / attribute
    ],
});

/// Default crisp neutral light theme ("浅色").
pub(crate) static WISP_DAY: Palette = Palette::from_tokens(ThemeTokens {
    dark: false,
    frame_bg: hex(0xE9EBEF),
    surface_bg: hex(0xFBFBFC),
    block_alt_bg: hex(0xEDF3F0),
    block_separator: hex(0xD4DAD7),
    text: hex(0x24272E),
    text_muted: hex(0x5C6370),
    text_dim: hex(0x9AA0AB),
    gutter_text: hex(0xA4AAB5),
    gutter_text_current: hex(0x5A606B),
    accent: hex(0x2B66D2),
    accent_fill: hex(0x2B66D2),
    selection: hex(0xC9DCFA),
    error: hex(0xC2373A),
    warning: hex(0x9A6200),
    syntax: [
        hex(0x24272E), // text
        hex(0xA43E3A), // keyword
        hex(0x156686), // builtin / type
        hex(0x1D691A), // string
        hex(0x58309D), // number / escape
        hex(0x6B717D), // comment
        hex(0x0A59CA), // function / link
        hex(0x574504), // decorator / heading
        hex(0x7E2166), // property / variable / attribute
    ],
});

/// Warm paper light theme for comfortable long-form notes ("暖纸").
pub(crate) static WISP_PAPER: Palette = Palette::from_tokens(ThemeTokens {
    dark: false,
    frame_bg: hex(0xE8E1D3),
    surface_bg: hex(0xF7F2E7),
    block_alt_bg: hex(0xEBE2D0),
    block_separator: hex(0xD3C7B2),
    text: hex(0x2D261F),
    text_muted: hex(0x665B4F),
    text_dim: hex(0x9B8F80),
    gutter_text: hex(0xA69B8C),
    gutter_text_current: hex(0x63584B),
    accent: hex(0xA65424),
    accent_fill: hex(0xA65424),
    selection: hex(0xE7D3B5),
    error: hex(0xB83630),
    warning: hex(0x996008),
    syntax: [
        hex(0x2D261F), // text
        hex(0xA33E2C), // keyword
        hex(0x1B6B6B), // builtin / type
        hex(0x3B6E2A), // string
        hex(0x7A3D82), // number / escape
        hex(0x827769), // comment
        hex(0x255B9E), // function / link
        hex(0x8A5A10), // decorator / heading
        hex(0x8C3258), // property / variable / attribute
    ],
});

/// Soft low-glare cool gray light theme ("薄雾").
pub(crate) static WISP_MIST: Palette = Palette::from_tokens(ThemeTokens {
    dark: false,
    frame_bg: hex(0xDDE3EB),
    surface_bg: hex(0xEEF2F6),
    block_alt_bg: hex(0xE0E7F0),
    block_separator: hex(0xC4CEDC),
    text: hex(0x222A35),
    text_muted: hex(0x566273),
    text_dim: hex(0x8E9AA9),
    gutter_text: hex(0x97A3B2),
    gutter_text_current: hex(0x526072),
    accent: hex(0x2F66B5),
    accent_fill: hex(0x2F66B5),
    selection: hex(0xC5D8F2),
    error: hex(0xBE3844),
    warning: hex(0x945E0A),
    syntax: [
        hex(0x222A35), // text
        hex(0x9A3B48), // keyword
        hex(0x16687A), // builtin / type
        hex(0x246A3C), // string
        hex(0x623B96), // number / escape
        hex(0x6A7687), // comment
        hex(0x1A59B5), // function / link
        hex(0x7A530B), // decorator / heading
        hex(0x7E2E68), // property / variable / attribute
    ],
});
