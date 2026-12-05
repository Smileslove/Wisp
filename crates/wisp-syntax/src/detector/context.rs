//! Shared single-pass sample context and lightweight lexical helpers.
//!
//! Built once per [`super::LanguageDetector::detect`] call and borrowed by L1
//! deterministic rules, L2 feature scorers, and L3 abstention guardrails.

/// Pre-scanned ASCII word flags queried in O(1) across L2 scorers.
pub(super) const KW_THEN: u64 = 1 << 0;
pub(super) const KW_FI: u64 = 1 << 1;
pub(super) const KW_DO: u64 = 1 << 2;
pub(super) const KW_DONE: u64 = 1 << 3;
pub(super) const KW_ESAC: u64 = 1 << 4;
pub(super) const KW_ELIF: u64 = 1 << 5;
pub(super) const KW_LAMBDA: u64 = 1 << 6;
pub(super) const KW_FUNCTION: u64 = 1 << 7;
pub(super) const KW_RETURN: u64 = 1 << 8;
pub(super) const KW_CONST: u64 = 1 << 9;

/// Single-pass pre-scanned view of a bounded sample shared by L1/L2/L3.
pub(super) struct SampleContext<'a> {
    pub(super) trimmed: &'a str,
    pub(super) lower: String,
    pub(super) lines: Vec<&'a str>,
    pub(super) trimmed_lines: Vec<&'a str>,
    pub(super) first_line: &'a str,
    pub(super) complete: bool,
    pub(super) visible_chars: usize,
    pub(super) cjk_chars: usize,
    pub(super) has_braces: bool,
    pub(super) has_semicolon: bool,
    pub(super) has_angle: bool,
    pub(super) has_colon: bool,
    pub(super) has_equals: bool,
    pub(super) kw_flags: u64,
}

impl<'a> SampleContext<'a> {
    pub(super) fn new(trimmed: &'a str, complete: bool) -> Self {
        let lower = trimmed.to_ascii_lowercase();
        let lines: Vec<&'a str> = trimmed.lines().collect();
        let trimmed_lines: Vec<&'a str> = lines.iter().map(|line| line.trim_start()).collect();
        let first_line = lines.first().copied().unwrap_or("").trim();

        let mut visible_chars = 0usize;
        let mut cjk_chars = 0usize;
        let mut has_braces = false;
        let mut has_semicolon = false;
        let mut has_angle = false;
        let mut has_colon = false;
        let mut has_equals = false;

        for ch in trimmed.chars() {
            if !ch.is_whitespace() {
                visible_chars += 1;
                if is_cjk_char(ch) {
                    cjk_chars += 1;
                }
            }
            match ch {
                '{' | '}' => has_braces = true,
                ';' => has_semicolon = true,
                '<' | '>' => has_angle = true,
                ':' => has_colon = true,
                '=' => has_equals = true,
                _ => {}
            }
        }

        let mut kw_flags = 0u64;
        for word in lower.split(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '_')) {
            match word {
                "then" => kw_flags |= KW_THEN,
                "fi" => kw_flags |= KW_FI,
                "do" => kw_flags |= KW_DO,
                "done" => kw_flags |= KW_DONE,
                "esac" => kw_flags |= KW_ESAC,
                "elif" => kw_flags |= KW_ELIF,
                "lambda" => kw_flags |= KW_LAMBDA,
                "function" => kw_flags |= KW_FUNCTION,
                "return" => kw_flags |= KW_RETURN,
                "const" => kw_flags |= KW_CONST,
                _ => {}
            }
        }

        Self {
            trimmed,
            lower,
            lines,
            trimmed_lines,
            first_line,
            complete,
            visible_chars,
            cjk_chars,
            has_braces,
            has_semicolon,
            has_angle,
            has_colon,
            has_equals,
            kw_flags,
        }
    }

    #[inline]
    pub(super) fn has_kw(&self, flag: u64) -> bool {
        (self.kw_flags & flag) != 0
    }

    pub(super) fn first_line_lower(&self) -> &str {
        self.lower.lines().next().unwrap_or("").trim()
    }
}

fn is_cjk_char(ch: char) -> bool {
    matches!(
        ch as u32,
        0x4E00..=0x9FFF | 0x3400..=0x4DBF | 0x3000..=0x303F | 0xFF00..=0xFFEF
    )
}

pub(super) fn contains_word(content: &str, word: &str) -> bool {
    content
        .split(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '_'))
        .any(|candidate| candidate == word)
}

pub(super) fn starts_with_word(content: &str, word: &str) -> bool {
    let content = content.trim_start();
    content.strip_prefix(word).is_some_and(|rest| {
        rest.chars()
            .next()
            .is_none_or(|ch| !(ch.is_ascii_alphanumeric() || ch == '_'))
    })
}
