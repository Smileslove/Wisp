// SPDX-License-Identifier: GPL-3.0-or-later
//! Markdown clipboard conversion (HTML -> Markdown, RGBA screenshot -> Base64 PNG Data URI)
//! and smart Enter list/quote continuation.
//!
//! HTML-to-Markdown conversion and entity decoding are adapted from WinC
//! (<https://github.com/DEEIX-AI/Winc>) under GPL-3.0-or-later.

mod from_html;

use anyhow::{Context, Result};
pub use from_html::{from_html, Converted};

/// Maximum edge length (pixels) when downscaling clipboard screenshots into inline Data URIs.
const MAX_CLIPBOARD_IMAGE_EDGE: usize = 1200;

/// Maximum PNG payload size (bytes) accepted for inline Markdown Base64 images (4 MiB).
const MAX_CLIPBOARD_PNG_BYTES: usize = 4 * 1024 * 1024;

/// Convert clipboard HTML to Markdown when the HTML contains genuine rich structure
/// (headings, lists, links, emphasis, tables, code, images, or blockquotes) and
/// matches the plain-text clipboard representation (when present).
pub fn html_to_markdown_if_rich(html: &str, plain_text: Option<&str>) -> Option<String> {
    let trimmed = html.trim();
    if trimmed.is_empty() {
        return None;
    }
    let converted = from_html(trimmed);
    if !converted.rich || converted.text.trim().is_empty() {
        return None;
    }
    if let Some(plain) = plain_text {
        let plain_compact: String = plain.chars().filter(|c| !c.is_whitespace()).collect();
        // If the HTML's visible text diverges substantially from the plain-text clipboard
        // entry (e.g., an IDE copied syntax-colored code spans), prefer plain text.
        if !plain_compact.is_empty()
            && !converted.plain.is_empty()
            && converted.plain != plain_compact
        {
            return None;
        }
    }
    Some(converted.text)
}

/// Encode an RGBA8 clipboard image as a bounded PNG Base64 Markdown image tag.
///
/// Large Retina screenshots are downscaled with box/bilinear sampling so the
/// resulting note stays responsive while remaining sharp on HiDPI displays.
pub fn rgba_image_to_markdown_data_uri(width: usize, height: usize, rgba: &[u8]) -> Result<String> {
    if width == 0 || height == 0 {
        anyhow::bail!("clipboard image has zero dimension");
    }
    let expected = width
        .checked_mul(height)
        .and_then(|pixels| pixels.checked_mul(4))
        .context("clipboard image dimensions overflow")?;
    if rgba.len() < expected {
        anyhow::bail!("clipboard image buffer is shorter than expected RGBA size");
    }

    let (out_w, out_h, pixels) = downscale_rgba_if_needed(width, height, &rgba[..expected]);
    let mut png_bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut png_bytes, out_w as u32, out_h as u32);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::Fast);
        let mut writer = encoder
            .write_header()
            .context("failed to write PNG header for clipboard image")?;
        writer
            .write_image_data(&pixels)
            .context("failed to encode PNG pixels for clipboard image")?;
    }
    if png_bytes.len() > MAX_CLIPBOARD_PNG_BYTES {
        anyhow::bail!("clipboard image exceeds inline size limit (4 MiB)");
    }
    let encoded = base64_encode(&png_bytes);
    Ok(format!("![image](data:image/png;base64,{encoded})"))
}

fn downscale_rgba_if_needed(width: usize, height: usize, rgba: &[u8]) -> (usize, usize, Vec<u8>) {
    let max_edge = width.max(height);
    if max_edge <= MAX_CLIPBOARD_IMAGE_EDGE {
        return (width, height, rgba.to_vec());
    }
    let scale = MAX_CLIPBOARD_IMAGE_EDGE as f64 / max_edge as f64;
    let dst_w = ((width as f64 * scale).round() as usize).max(1);
    let dst_h = ((height as f64 * scale).round() as usize).max(1);
    let mut out = vec![0u8; dst_w * dst_h * 4];

    for dy in 0..dst_h {
        let sy0 = (dy * height) / dst_h;
        let sy1 = (((dy + 1) * height) / dst_h).max(sy0 + 1).min(height);
        for dx in 0..dst_w {
            let sx0 = (dx * width) / dst_w;
            let sx1 = (((dx + 1) * width) / dst_w).max(sx0 + 1).min(width);
            let mut sum = [0u64; 4];
            let mut count = 0u64;
            for sy in sy0..sy1 {
                for sx in sx0..sx1 {
                    let idx = (sy * width + sx) * 4;
                    for c in 0..4 {
                        sum[c] += rgba[idx + c] as u64;
                    }
                    count += 1;
                }
            }
            let out_idx = (dy * dst_w + dx) * 4;
            for c in 0..4 {
                out[out_idx + c] = ((sum[c] + count / 2) / count) as u8;
            }
        }
    }
    (dst_w, dst_h, out)
}

fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3f) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

/// Outcome of pressing Enter inside a Markdown list item or blockquote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SmartEnterAction {
    /// Insert `\n<prefix>` at the cursor (continuing the list or quote).
    Continue(String),
    /// The current list/quote item has no content; clear the line prefix to exit.
    ExitPrefix {
        /// Number of Unicode scalar characters to delete from the start of the line.
        clear_chars: usize,
    },
}

/// Compute smart Enter behavior for a Markdown logical line at `cursor_col` (Unicode scalar index).
///
/// Returns `None` when the cursor is inside a fenced code block, before the marker prefix,
/// or on an ordinary paragraph line.
pub fn markdown_smart_enter(
    line: &str,
    cursor_col: usize,
    in_code_fence: bool,
) -> Option<SmartEnterAction> {
    if in_code_fence {
        return None;
    }

    // Separate leading indentation (spaces/tabs).
    let indent_bytes = line
        .bytes()
        .take_while(|&b| b == b' ' || b == b'\t')
        .count();
    let indent = &line[..indent_bytes];
    let rest = &line[indent_bytes..];

    // 1. Blockquote: `> ` or `>` (possibly nested like `> > `).
    if rest.starts_with('>') {
        let mut prefix_end = 0usize;
        let bytes = rest.as_bytes();
        while prefix_end < bytes.len() && bytes[prefix_end] == b'>' {
            prefix_end += 1;
            if prefix_end < bytes.len() && bytes[prefix_end] == b' ' {
                prefix_end += 1;
            }
        }
        let full_prefix_bytes = indent_bytes + prefix_end;
        let full_prefix_chars = line[..full_prefix_bytes].chars().count();
        if cursor_col < full_prefix_chars {
            return None;
        }
        let body = &line[full_prefix_bytes..];
        if body.trim().is_empty() && cursor_col >= full_prefix_chars {
            return Some(SmartEnterAction::ExitPrefix {
                clear_chars: line.chars().count(),
            });
        }
        let mut next_prefix = line[..full_prefix_bytes].to_owned();
        if !next_prefix.ends_with(' ') {
            next_prefix.push(' ');
        }
        return Some(SmartEnterAction::Continue(format!("\n{next_prefix}")));
    }

    // 2. Task list: `- [ ] `, `- [x] `, `- [X] `, `* [ ] `, `+ [ ] `
    if let Some(marker) = rest
        .chars()
        .next()
        .filter(|&c| matches!(c, '-' | '*' | '+'))
    {
        let after_marker = &rest[1..];
        if let Some(after_task) = after_marker
            .strip_prefix(" [ ] ")
            .or_else(|| after_marker.strip_prefix(" [x] "))
            .or_else(|| after_marker.strip_prefix(" [X] "))
        {
            let prefix_chars = indent.chars().count() + 6;
            if cursor_col < prefix_chars {
                return None;
            }
            if after_task.trim().is_empty() {
                return Some(SmartEnterAction::ExitPrefix {
                    clear_chars: line.chars().count(),
                });
            }
            return Some(SmartEnterAction::Continue(format!(
                "\n{indent}{marker} [ ] "
            )));
        }

        // 3. Unordered list: `- `, `* `, `+ `
        if let Some(after_bullet) = after_marker.strip_prefix(' ') {
            // Avoid matching horizontal rules like `- - -` or `* * *`.
            let trimmed_rest = rest.trim();
            if trimmed_rest.len() >= 3
                && trimmed_rest
                    .chars()
                    .all(|c| c == marker || c.is_whitespace())
                && trimmed_rest.chars().filter(|&c| c == marker).count() >= 3
            {
                return None;
            }
            let prefix_chars = indent.chars().count() + 2;
            if cursor_col < prefix_chars {
                return None;
            }
            if after_bullet.trim().is_empty() {
                return Some(SmartEnterAction::ExitPrefix {
                    clear_chars: line.chars().count(),
                });
            }
            return Some(SmartEnterAction::Continue(format!("\n{indent}{marker} ")));
        }
    }

    // 4. Ordered list: `1. ` or `1) `
    let digit_bytes = rest.bytes().take_while(|b| b.is_ascii_digit()).count();
    if digit_bytes > 0 && digit_bytes <= 9 {
        let after_digits = &rest[digit_bytes..];
        let delim = after_digits
            .bytes()
            .next()
            .filter(|&b| b == b'.' || b == b')');
        if let Some(delim) = delim {
            if let Some(after_space) = after_digits[1..].strip_prefix(' ') {
                let prefix_chars = indent.chars().count() + digit_bytes + 2;
                if cursor_col < prefix_chars {
                    return None;
                }
                if after_space.trim().is_empty() {
                    return Some(SmartEnterAction::ExitPrefix {
                        clear_chars: line.chars().count(),
                    });
                }
                let number: u64 = rest[..digit_bytes].parse().ok()?;
                let next_num = number.saturating_add(1);
                return Some(SmartEnterAction::Continue(format!(
                    "\n{indent}{next_num}{} ",
                    delim as char
                )));
            }
        }
    }

    None
}

/// Check whether `target_line` (0-based) is inside an open fenced code block (``` or ~~~).
pub fn is_line_inside_markdown_code_fence<'a>(
    lines: impl IntoIterator<Item = &'a str>,
    target_line: usize,
) -> bool {
    let mut fence: Option<(char, usize)> = None;
    for (idx, line) in lines.into_iter().enumerate() {
        if idx >= target_line {
            break;
        }
        let trimmed = line.trim_start_matches([' ', '\t']);
        let first = trimmed.chars().next();
        if let Some(ch @ ('`' | '~')) = first {
            let count = trimmed.chars().take_while(|&c| c == ch).count();
            if count >= 3 {
                match fence {
                    None => fence = Some((ch, count)),
                    Some((open_ch, open_count))
                        if open_ch == ch
                            && count >= open_count
                            && trimmed[count..].trim().is_empty() =>
                    {
                        fence = None;
                    }
                    _ => {}
                }
            }
        }
    }
    fence.is_some()
}

/// Link target escaping helper shared with `from_html.rs` (adapted from WinC `convert.rs`).
pub(super) fn link_target(url: &str) -> String {
    url.chars()
        .filter(|c| *c != '\n' && *c != '\r')
        .map(|c| match c {
            '<' => "%3C".to_owned(),
            '>' => "%3E".to_owned(),
            ' ' => "%20".to_owned(),
            c => c.to_string(),
        })
        .collect()
}

/// Markdown link/image destination formatter shared with `from_html.rs` (adapted from WinC `convert.rs`).
pub(super) fn destination(url: &str) -> String {
    let url = url.trim().replace('\\', "\\\\");
    if url.contains(|c: char| c.is_whitespace() || matches!(c, '(' | ')' | '<' | '>')) {
        format!("<{}>", link_target(&url))
    } else {
        url
    }
}

/// Extract an HTML attribute value (adapted from WinC `html.rs`).
pub(super) fn attribute(tag: &str, key: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let mut from = 0;
    while let Some(i) = lower[from..].find(key) {
        let at = from + i;
        from = at + key.len();
        if !lower[..at].ends_with(|c: char| c.is_whitespace()) {
            continue;
        }
        let Some(value) = tag[from..].trim_start().strip_prefix('=') else {
            continue;
        };
        let value = value.trim_start();
        let value = match value.chars().next() {
            Some(quote @ ('"' | '\'')) => value[1..].split(quote).next().unwrap_or_default(),
            _ => value
                .split(|c: char| c.is_whitespace() || c == '/')
                .next()
                .unwrap_or_default(),
        };
        return Some(decode_entities(value));
    }
    None
}

/// Decode common named and numeric HTML character entities (adapted from WinC `html.rs`).
pub(super) fn decode_entities(text: &str) -> String {
    if !text.contains('&') {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let end = rest.find(';').filter(|&e| e <= 10);
        let decoded = end.and_then(|e| {
            let name = &rest[1..e];
            let c = match name.strip_prefix('#') {
                None => named_entity(name)?,
                Some(number) => {
                    let code = match number.strip_prefix(['x', 'X']) {
                        Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                        None => number.parse().ok()?,
                    };
                    char::from_u32(code)?
                }
            };
            Some((c, e))
        });
        match decoded {
            Some((c, e)) => {
                out.push(c);
                rest = &rest[e + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn named_entity(name: &str) -> Option<char> {
    Some(match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => '\u{a0}',
        "ensp" => '\u{2002}',
        "emsp" => '\u{2003}',
        "thinsp" => '\u{2009}',
        "shy" => '\u{ad}',
        "zwnj" => '\u{200c}',
        "zwj" => '\u{200d}',
        "copy" => '©',
        "reg" => '®',
        "trade" => '™',
        "mdash" => '—',
        "ndash" => '–',
        "hellip" => '…',
        "lsquo" => '‘',
        "rsquo" => '’',
        "sbquo" => '‚',
        "ldquo" => '“',
        "rdquo" => '”',
        "bdquo" => '„',
        "laquo" => '«',
        "raquo" => '»',
        "lsaquo" => '‹',
        "rsaquo" => '›',
        "middot" => '·',
        "bull" => '•',
        "deg" => '°',
        "times" => '×',
        "divide" => '÷',
        "plusmn" => '±',
        "sect" => '§',
        "para" => '¶',
        "dagger" => '†',
        "Dagger" => '‡',
        "prime" => '′',
        "Prime" => '″',
        "euro" => '€',
        "pound" => '£',
        "yen" => '¥',
        "cent" => '¢',
        "iexcl" => '¡',
        "iquest" => '¿',
        "frac12" => '½',
        "frac14" => '¼',
        "frac34" => '¾',
        "larr" => '←',
        "rarr" => '→',
        "uarr" => '↑',
        "darr" => '↓',
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_rich_html_to_markdown_and_skips_plain_html() {
        let html = "<h2>Title</h2><p>Hello <strong>world</strong> &amp; <a href=\"https://example.com\">link</a></p>";
        let md = html_to_markdown_if_rich(html, Some("Title\nHello world & link"))
            .expect("rich HTML should convert");
        assert!(md.contains("## Title"));
        assert!(md.contains("**world**"));
        assert!(md.contains("[link](https://example.com)"));

        assert!(
            html_to_markdown_if_rich("<p>just plain text</p>", Some("just plain text")).is_none()
        );
    }

    #[test]
    fn encodes_clipboard_rgba_image_to_markdown_data_uri() {
        let rgba = vec![
            255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255,
        ];
        let uri = rgba_image_to_markdown_data_uri(2, 2, &rgba).expect("2x2 PNG encodes");
        assert!(uri.starts_with("![image](data:image/png;base64,"));
        assert!(uri.ends_with(')'));
    }

    #[test]
    fn smart_enter_continues_and_exits_lists_tasks_and_quotes() {
        assert_eq!(
            markdown_smart_enter("- item", 6, false),
            Some(SmartEnterAction::Continue("\n- ".to_owned()))
        );
        assert_eq!(
            markdown_smart_enter("- ", 2, false),
            Some(SmartEnterAction::ExitPrefix { clear_chars: 2 })
        );
        assert_eq!(
            markdown_smart_enter("  - [x] done", 12, false),
            Some(SmartEnterAction::Continue("\n  - [ ] ".to_owned()))
        );
        assert_eq!(
            markdown_smart_enter("  - [ ] ", 8, false),
            Some(SmartEnterAction::ExitPrefix { clear_chars: 8 })
        );
        assert_eq!(
            markdown_smart_enter("3. third", 8, false),
            Some(SmartEnterAction::Continue("\n4. ".to_owned()))
        );
        assert_eq!(
            markdown_smart_enter("1. ", 3, false),
            Some(SmartEnterAction::ExitPrefix { clear_chars: 3 })
        );
        assert_eq!(
            markdown_smart_enter("> quote", 7, false),
            Some(SmartEnterAction::Continue("\n> ".to_owned()))
        );
        assert_eq!(
            markdown_smart_enter("> ", 2, false),
            Some(SmartEnterAction::ExitPrefix { clear_chars: 2 })
        );
        assert_eq!(markdown_smart_enter("- item", 6, true), None);
    }

    #[test]
    fn detects_open_markdown_code_fence() {
        let lines = ["intro", "```rust", "fn main() {}", "```", "after"];
        assert!(!is_line_inside_markdown_code_fence(lines, 1));
        assert!(is_line_inside_markdown_code_fence(lines, 2));
        assert!(!is_line_inside_markdown_code_fence(lines, 4));
    }
}
