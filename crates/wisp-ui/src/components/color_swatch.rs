// SPDX-License-Identifier: GPL-3.0-or-later

//! Bounded per-line color literal scanner for inline color swatch previews.

use crate::backend::Color;

/// Maximum line length (in bytes) scanned for inline color swatches.
const MAX_SCAN_BYTES: usize = 4096;
/// Maximum number of swatches collected per logical line.
const MAX_SWATCHES_PER_LINE: usize = 32;

/// Preferred textual output format when writing a picked color back to source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorFormat {
    /// `#rrggbb` (or `#rrggbbaa` when alpha < 255).
    Hex,
    /// `rgb(r, g, b)`.
    Rgb,
    /// `rgba(r, g, b, a)`.
    Rgba,
}

/// One parsed color literal span on a line, measured in Unicode scalar columns.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct ColorSwatch {
    pub(super) char_start: usize,
    pub(super) char_end: usize,
    pub(super) color: Color,
    pub(super) rgba: [u8; 4],
    pub(super) is_rgb_fn: bool,
}

/// Convert `sRGB` `(r, g, b)` channels (`0..=255`) into `(hue 0..360, sat 0..=1, val 0..=1)`.
pub(crate) fn rgba_to_hsv(rgba: [u8; 4]) -> (f32, f32, f32) {
    let r = rgba[0] as f32 / 255.0;
    let g = rgba[1] as f32 / 255.0;
    let b = rgba[2] as f32 / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let delta = max - min;
    let hue = if delta <= 1e-6 {
        0.0
    } else if (max - r).abs() <= 1e-6 {
        60.0 * (((g - b) / delta).rem_euclid(6.0))
    } else if (max - g).abs() <= 1e-6 {
        60.0 * (((b - r) / delta) + 2.0)
    } else {
        60.0 * (((r - g) / delta) + 4.0)
    };
    let sat = if max <= 1e-6 { 0.0 } else { delta / max };
    (
        hue.rem_euclid(360.0),
        sat.clamp(0.0, 1.0),
        max.clamp(0.0, 1.0),
    )
}

/// Convert `(hue 0..360, sat 0..=1, val 0..=1, alpha 0..=1)` into `RGBA` bytes.
pub(crate) fn hsv_to_rgba(hue: f32, sat: f32, val: f32, alpha: f32) -> [u8; 4] {
    let h = hue.rem_euclid(360.0);
    let s = sat.clamp(0.0, 1.0);
    let v = val.clamp(0.0, 1.0);
    let c = v * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = v - c;
    let (r1, g1, b1) = match h {
        h if h < 60.0 => (c, x, 0.0),
        h if h < 120.0 => (x, c, 0.0),
        h if h < 180.0 => (0.0, c, x),
        h if h < 240.0 => (0.0, x, c),
        h if h < 300.0 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    [
        ((r1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((g1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((b1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        (alpha.clamp(0.0, 1.0) * 255.0).round().clamp(0.0, 255.0) as u8,
    ]
}

/// Format an RGBA color into a CSS/code literal according to `format`.
pub(crate) fn format_color_literal(rgba: [u8; 4], format: ColorFormat) -> String {
    let [r, g, b, a] = rgba;
    match format {
        ColorFormat::Hex => {
            if a == 255 {
                format!("#{r:02x}{g:02x}{b:02x}")
            } else {
                format!("#{r:02x}{g:02x}{b:02x}{a:02x}")
            }
        }
        ColorFormat::Rgb => format!("rgb({r}, {g}, {b})"),
        ColorFormat::Rgba => {
            let alpha = (a as f32 / 255.0 * 100.0).round() / 100.0;
            if (alpha - 1.0).abs() < 1e-4 {
                format!("rgba({r}, {g}, {b}, 1)")
            } else if alpha.abs() < 1e-4 {
                format!("rgba({r}, {g}, {b}, 0)")
            } else {
                let s = format!("{alpha:.2}");
                let trimmed = s.trim_end_matches('0').trim_end_matches('.');
                format!("rgba({r}, {g}, {b}, {trimmed})")
            }
        }
    }
}

/// Find `#rgb`, `#rgba`, `#rrggbb`, `#rrggbbaa`, `rgb(...)`, and `rgba(...)`
/// literals in `line`.
pub(super) fn scan_line_colors(line: &str) -> Vec<ColorSwatch> {
    if line.len() > MAX_SCAN_BYTES || (!line.contains('#') && !line.contains('(')) {
        return Vec::new();
    }
    let bytes = line.as_bytes();
    let mut swatches = Vec::new();
    let mut byte_idx = 0usize;
    let mut char_idx = 0usize;

    while byte_idx < bytes.len() && swatches.len() < MAX_SWATCHES_PER_LINE {
        let ch = line[byte_idx..].chars().next().unwrap_or('\0');
        if ch == '#' && is_left_boundary(line, byte_idx) {
            if let Some((byte_len, color, rgba)) = parse_hex_color(&bytes[byte_idx..]) {
                let char_len = byte_len; // ASCII-only hex literal
                swatches.push(ColorSwatch {
                    char_start: char_idx,
                    char_end: char_idx + char_len,
                    color,
                    rgba,
                    is_rgb_fn: false,
                });
                byte_idx += byte_len;
                char_idx += char_len;
                continue;
            }
        } else if (ch == 'r' || ch == 'R') && is_left_boundary(line, byte_idx) {
            if let Some((byte_len, color, rgba)) = parse_rgb_fn(&line[byte_idx..]) {
                let char_len = line[byte_idx..byte_idx + byte_len].chars().count();
                swatches.push(ColorSwatch {
                    char_start: char_idx,
                    char_end: char_idx + char_len,
                    color,
                    rgba,
                    is_rgb_fn: true,
                });
                byte_idx += byte_len;
                char_idx += char_len;
                continue;
            }
        }
        byte_idx += ch.len_utf8();
        char_idx += 1;
    }

    swatches
}

fn is_left_boundary(line: &str, byte_idx: usize) -> bool {
    if byte_idx == 0 {
        return true;
    }
    line[..byte_idx]
        .chars()
        .next_back()
        .is_none_or(|prev| !prev.is_alphanumeric() && prev != '_')
}

fn is_right_hex_boundary(rest: &[u8], len: usize) -> bool {
    rest.get(len)
        .is_none_or(|&b| !b.is_ascii_alphanumeric() && b != b'_')
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn hex_byte(hi: u8, lo: u8) -> Option<u8> {
    Some((hex_nibble(hi)? << 4) | hex_nibble(lo)?)
}

fn parse_hex_color(rest: &[u8]) -> Option<(usize, Color, [u8; 4])> {
    if rest.first() != Some(&b'#') {
        return None;
    }
    let digits = rest[1..]
        .iter()
        .take_while(|&&b| b.is_ascii_hexdigit())
        .count();
    let total = 1 + digits;
    if !is_right_hex_boundary(rest, total) {
        return None;
    }
    let (r, g, b, a) = match digits {
        3 => {
            let r = hex_nibble(rest[1])? * 17;
            let g = hex_nibble(rest[2])? * 17;
            let b = hex_nibble(rest[3])? * 17;
            (r, g, b, 255u8)
        }
        4 => {
            let r = hex_nibble(rest[1])? * 17;
            let g = hex_nibble(rest[2])? * 17;
            let b = hex_nibble(rest[3])? * 17;
            let a = hex_nibble(rest[4])? * 17;
            (r, g, b, a)
        }
        6 => (
            hex_byte(rest[1], rest[2])?,
            hex_byte(rest[3], rest[4])?,
            hex_byte(rest[5], rest[6])?,
            255u8,
        ),
        8 => (
            hex_byte(rest[1], rest[2])?,
            hex_byte(rest[3], rest[4])?,
            hex_byte(rest[5], rest[6])?,
            hex_byte(rest[7], rest[8])?,
        ),
        _ => return None,
    };
    let rgb = ((r as u32) << 16) | ((g as u32) << 8) | (b as u32);
    let color = Color::hex(rgb).alpha(a as f32 / 255.0);
    Some((total, color, [r, g, b, a]))
}

fn parse_rgb_fn(rest: &str) -> Option<(usize, Color, [u8; 4])> {
    let bytes = rest.as_bytes();
    let prefix_len = if bytes.len() >= 5 && bytes[..5].eq_ignore_ascii_case(b"rgba(") {
        5
    } else if bytes.len() >= 4 && bytes[..4].eq_ignore_ascii_case(b"rgb(") {
        4
    } else {
        return None;
    };
    let close_rel = rest[prefix_len..].find(')')?;
    if close_rel > 48 {
        return None;
    }
    let inner = &rest[prefix_len..prefix_len + close_rel];
    let parts: Vec<&str> = inner
        .split([',', '/'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if parts.len() != 3 && parts.len() != 4 {
        return None;
    }
    let r = parse_u8_channel(parts[0])?;
    let g = parse_u8_channel(parts[1])?;
    let b = parse_u8_channel(parts[2])?;
    let alpha = if let Some(a_str) = parts.get(3) {
        parse_alpha(a_str)?
    } else {
        1.0
    };
    let rgb = ((r as u32) << 16) | ((g as u32) << 8) | (b as u32);
    let alpha_u8 = (alpha * 255.0).round().clamp(0.0, 255.0) as u8;
    Some((
        prefix_len + close_rel + 1,
        Color::hex(rgb).alpha(alpha),
        [r, g, b, alpha_u8],
    ))
}

fn parse_u8_channel(token: &str) -> Option<u8> {
    if let Some(pct) = token.strip_suffix('%') {
        let value: f32 = pct.parse().ok()?;
        if !(0.0..=100.0).contains(&value) {
            return None;
        }
        return Some((value * 2.55).round() as u8);
    }
    token.parse::<u8>().ok()
}

fn parse_alpha(token: &str) -> Option<f32> {
    if let Some(pct) = token.strip_suffix('%') {
        let value: f32 = pct.parse().ok()?;
        if !(0.0..=100.0).contains(&value) {
            return None;
        }
        return Some((value / 100.0).clamp(0.0, 1.0));
    }
    let value: f32 = token.parse().ok()?;
    if !(0.0..=1.0).contains(&value) {
        return None;
    }
    Some(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hex_and_rgb_literals_with_char_offsets() {
        let line = "颜色: #3b82f6, #f0a, rgba(255, 128, 0, 0.5) /* #1234567 */";
        let swatches = scan_line_colors(line);
        assert_eq!(swatches.len(), 3);

        // "颜色: " is 4 chars, "#3b82f6" is 7 chars -> 4..11
        assert_eq!((swatches[0].char_start, swatches[0].char_end), (4, 11));
        assert_eq!(swatches[0].color, Color::hex(0x3b82f6));

        // "#f0a" -> #ff00aa
        assert_eq!((swatches[1].char_start, swatches[1].char_end), (13, 17));
        assert_eq!(swatches[1].color, Color::hex(0xff00aa));

        // "rgba(255, 128, 0, 0.5)"
        assert_eq!((swatches[2].char_start, swatches[2].char_end), (19, 41));
        assert_eq!(swatches[2].color, Color::hex(0xff8000).alpha(0.5));
    }

    #[test]
    fn rejects_identifiers_and_invalid_channels() {
        assert!(scan_line_colors("foo#fff rgb(300, 0, 0) #12345").is_empty());
    }

    #[test]
    fn handles_multibyte_utf8_near_r_without_panicking() {
        let line = "rust的(测试) r的 rgb的(1,2,3) rgba(10, 20, 30, 1)";
        let swatches = scan_line_colors(line);
        assert_eq!(swatches.len(), 1);
        assert_eq!(swatches[0].color, Color::hex(0x0a141e));
    }
}
