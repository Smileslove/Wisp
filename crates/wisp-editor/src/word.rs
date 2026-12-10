//! Unicode-aware word boundary navigation that separates CJK and Latin scripts.
//!
//! Standard `char::is_alphanumeric` merges adjacent Han/Kana/Hangul characters
//! with Latin identifiers (for example `"修复Bug"` becomes one word). Separating
//! script classes lets word navigation, word deletion, and double-click
//! selection stop cleanly at CJK/Latin transitions.

use ropey::Rope;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CharClass {
    Newline,
    Space,
    Cjk,
    Word,
    Punct,
}

fn is_cjk(ch: char) -> bool {
    matches!(
        ch as u32,
        0x3040..=0x30FF // Hiragana & Katakana
            | 0x3100..=0x312F // Bopomofo
            | 0x31F0..=0x31FF // Katakana Phonetic Extensions
            | 0x3400..=0x4DBF // CJK Unified Ideographs Extension A
            | 0x4E00..=0x9FFF // CJK Unified Ideographs
            | 0xAC00..=0xD7AF // Hangul Syllables
            | 0xF900..=0xFAFF // CJK Compatibility Ideographs
            | 0x20000..=0x2EBEF // CJK Extensions B..F
    )
}

fn classify(ch: char) -> CharClass {
    match ch {
        '\n' | '\r' => CharClass::Newline,
        c if c.is_whitespace() => CharClass::Space,
        c if is_cjk(c) => CharClass::Cjk,
        c if c.is_alphanumeric() || c == '_' => CharClass::Word,
        _ => CharClass::Punct,
    }
}

/// Move one word backward from `pos` (character offset), splitting CJK and Latin runs.
pub(crate) fn prev_word(rope: &Rope, pos: usize) -> usize {
    let len = rope.len_chars();
    let mut index = pos.min(len);
    if index == 0 {
        return 0;
    }

    // Step across at most one line break if immediately preceded by a newline.
    let before = rope.char(index - 1);
    if matches!(classify(before), CharClass::Newline) {
        index -= 1;
        if before == '\n' && index > 0 && rope.char(index - 1) == '\r' {
            index -= 1;
        }
        return index;
    }

    // Skip horizontal whitespace before the target run.
    while index > 0 && classify(rope.char(index - 1)) == CharClass::Space {
        index -= 1;
    }
    if index == 0 {
        return 0;
    }

    let target_class = classify(rope.char(index - 1));
    if target_class == CharClass::Newline {
        return index;
    }
    while index > 0 && classify(rope.char(index - 1)) == target_class {
        index -= 1;
    }
    index
}

/// Move one word forward from `pos` (character offset), stopping at word ends
/// and splitting CJK and Latin runs.
pub(crate) fn next_word(rope: &Rope, pos: usize) -> usize {
    let len = rope.len_chars();
    let mut index = pos.min(len);
    if index >= len {
        return len;
    }

    let current = rope.char(index);
    if matches!(classify(current), CharClass::Newline) {
        index += 1;
        if current == '\r' && index < len && rope.char(index) == '\n' {
            index += 1;
        }
        return index;
    }

    // Skip leading horizontal whitespace, then consume the following run.
    while index < len && classify(rope.char(index)) == CharClass::Space {
        index += 1;
    }
    if index >= len {
        return len;
    }

    let target_class = classify(rope.char(index));
    if target_class == CharClass::Newline {
        return index;
    }
    while index < len && classify(rope.char(index)) == target_class {
        index += 1;
    }
    index
}

/// Return the `(start, end)` character offsets of the word/run around `pos`.
pub(crate) fn word_range(rope: &Rope, pos: usize) -> (usize, usize) {
    let len = rope.len_chars();
    if len == 0 {
        return (0, 0);
    }
    let anchor = if pos < len {
        pos
    } else {
        len.saturating_sub(1)
    };
    let class = classify(rope.char(anchor));
    if class == CharClass::Newline {
        return (anchor, anchor);
    }
    let mut start = anchor;
    while start > 0 && classify(rope.char(start - 1)) == class {
        start -= 1;
    }
    let mut end = anchor + 1;
    while end < len && classify(rope.char(end)) == class {
        end += 1;
    }
    (start, end)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_cjk_and_latin_boundaries_in_both_directions() {
        let rope = Rope::from_str("修复Bug版本123");
        // "修复" (0..2), "Bug" (2..5), "版本" (5..7), "123" (7..10)
        assert_eq!(next_word(&rope, 0), 2);
        assert_eq!(next_word(&rope, 2), 5);
        assert_eq!(next_word(&rope, 5), 7);
        assert_eq!(next_word(&rope, 7), 10);

        assert_eq!(prev_word(&rope, 10), 7);
        assert_eq!(prev_word(&rope, 7), 5);
        assert_eq!(prev_word(&rope, 5), 2);
        assert_eq!(prev_word(&rope, 2), 0);
    }

    #[test]
    fn word_range_isolates_cjk_latin_and_punctuation() {
        let rope = Rope::from_str("hello_world世界!");
        assert_eq!(word_range(&rope, 2), (0, 11));
        assert_eq!(word_range(&rope, 11), (11, 13));
        assert_eq!(word_range(&rope, 13), (13, 14));
    }

    #[test]
    fn stops_at_newlines_without_skipping_blank_lines() {
        let rope = Rope::from_str("alpha\n\nbeta");
        assert_eq!(next_word(&rope, 0), 5);
        assert_eq!(next_word(&rope, 5), 6);
        assert_eq!(next_word(&rope, 6), 7);
        assert_eq!(next_word(&rope, 7), 11);

        assert_eq!(prev_word(&rope, 11), 7);
        assert_eq!(prev_word(&rope, 7), 6);
        assert_eq!(prev_word(&rope, 6), 5);
        assert_eq!(prev_word(&rope, 5), 0);
    }
}
