// SPDX-License-Identifier: GPL-3.0-or-later
//! GFM `:emoji:` shortcode lookup adapted from WinC
//! (<https://github.com/DEEIX-AI/Winc>) using the MIT-licensed gemoji table.

use std::sync::OnceLock;

const TABLE: &str = include_str!("emoji.txt");

/// Look up a GFM shortcode name (without surrounding colons) and return its Unicode emoji.
pub(crate) fn lookup(name: &str) -> Option<&'static str> {
    static STARTS: OnceLock<Vec<u32>> = OnceLock::new();
    let starts = STARTS.get_or_init(|| {
        std::iter::once(0)
            .chain(TABLE.match_indices('\n').map(|(i, _)| i as u32 + 1))
            .filter(|&i| (i as usize) < TABLE.len())
            .collect()
    });
    let idx = starts
        .binary_search_by(|&s| {
            let from = s as usize;
            let rest = &TABLE[from..];
            rest[..rest.find('\t').unwrap_or(rest.len())].cmp(name)
        })
        .ok()?;
    let from = starts[idx] as usize;
    let line = TABLE[from..].split('\n').next().unwrap_or_default();
    line.split_once('\t').map(|(_, emoji)| emoji)
}

fn is_name_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '+' | '-')
}

/// Split `text` into segments, replacing recognized `:name:` shortcodes with Unicode emoji.
///
/// Each yielded tuple is `(display_slice, local_source_start_byte, local_source_end_byte)`,
/// allowing the caller to preserve exact source-byte attribution for cursor hit-testing.
pub(crate) fn expand_shortcodes(text: &str) -> Vec<(&str, usize, usize)> {
    if !text.contains(':') {
        return vec![(text, 0, text.len())];
    }
    let mut out = Vec::new();
    let mut cursor = 0usize;
    let mut rest = text;
    while let Some(open) = rest.find(':') {
        let after = &rest[open + 1..];
        let len = after
            .find(|c: char| !is_name_char(c))
            .unwrap_or(after.len());
        let found = (len > 0 && after[len..].starts_with(':'))
            .then(|| lookup(&after[..len]))
            .flatten();
        match found {
            Some(emoji) => {
                if open > 0 {
                    out.push((&rest[..open], cursor, cursor + open));
                }
                let start = cursor + open;
                let end = start + len + 2;
                out.push((emoji, start, end));
                cursor = end;
                rest = &after[len + 1..];
            }
            None => {
                let next_end = cursor + open + 1;
                out.push((&rest[..=open], cursor, next_end));
                cursor = next_end;
                rest = after;
            }
        }
    }
    if !rest.is_empty() {
        out.push((rest, cursor, text.len()));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_common_gfm_shortcodes() {
        assert_eq!(lookup("rocket"), Some("🚀"));
        assert_eq!(lookup("tada"), Some("🎉"));
        assert_eq!(lookup("not_a_real_emoji_xyz"), None);
    }

    #[test]
    fn expands_shortcodes_while_preserving_source_byte_ranges() {
        let input = "ship :rocket: now :unknown: :tada:!";
        let parts = expand_shortcodes(input);
        let rendered: String = parts.iter().map(|(s, _, _)| *s).collect();
        assert_eq!(rendered, "ship 🚀 now :unknown: 🎉!");
        assert_eq!(parts.first().map(|p| p.1), Some(0));
        assert_eq!(parts.last().map(|p| p.2), Some(input.len()));
    }
}
