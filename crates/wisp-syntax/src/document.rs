//! Bounded whole-block syntax highlighting powered by MIT `limn-hl`.
//!
//! Wisp notes are organized into small, focused blocks where whole-block
//! lexical analysis handles multi-line comments, raw strings, and template
//! literals with full document context. Oversized blocks exceeding
//! [`DOCUMENT_HIGHLIGHT_MAX_BYTES`] or [`DOCUMENT_HIGHLIGHT_MAX_LINES`] return
//! `None` so callers fall back to lazy line-by-line highlighting without
//! reading or allocating the entire document.

use crate::highlighter::{token_kind, Token, TokenKind, MAX_LINE_CHARS};
use crate::languages::Language;
use crate::limn_backend;

/// Maximum UTF-8 byte length eligible for whole-block `limn-hl` highlighting.
pub const DOCUMENT_HIGHLIGHT_MAX_BYTES: usize = 256 * 1024;

/// Maximum logical line count eligible for whole-block `limn-hl` highlighting.
pub const DOCUMENT_HIGHLIGHT_MAX_LINES: usize = 4_096;

/// One rainbow bracket highlight on a logical line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BracketHighlight {
    /// Line-local Unicode scalar (`char`) column of the bracket.
    pub col: usize,
    /// Zero-based nesting depth (`0` = outermost pair).
    pub level: u32,
    /// Whether this bracket has a matching partner in the block.
    pub paired: bool,
}

/// Pre-highlighted semantic tokens for every logical line of one block.
///
/// Token `start`/`end` offsets are line-local Unicode scalar (`char`) indexes,
/// matching [`crate::highlight_line`] and the editor cursor model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocumentHighlight {
    lines: Vec<Vec<Token>>,
    brackets: Vec<Vec<BracketHighlight>>,
}

impl DocumentHighlight {
    /// Semantic tokens for `line`, or an empty slice if out of bounds.
    pub fn line_tokens(&self, line: usize) -> &[Token] {
        self.lines.get(line).map_or(&[], Vec::as_slice)
    }

    /// Rainbow bracket entries for `line` (sorted by column), or empty if out of bounds.
    pub fn line_brackets(&self, line: usize) -> &[BracketHighlight] {
        self.brackets.get(line).map_or(&[], Vec::as_slice)
    }

    /// Number of logical lines represented by this highlight table.
    pub fn line_count(&self) -> usize {
        self.lines.len()
    }

    /// Estimated heap memory occupied by the token vectors, for bounded caches.
    pub fn estimated_bytes(&self) -> usize {
        let outer = self
            .lines
            .capacity()
            .saturating_mul(std::mem::size_of::<Vec<Token>>())
            .saturating_add(
                self.brackets
                    .capacity()
                    .saturating_mul(std::mem::size_of::<Vec<BracketHighlight>>()),
            );
        let inner_tokens: usize = self
            .lines
            .iter()
            .map(|line| line.capacity().saturating_mul(std::mem::size_of::<Token>()))
            .sum();
        let inner_brackets: usize = self
            .brackets
            .iter()
            .map(|line| {
                line.capacity()
                    .saturating_mul(std::mem::size_of::<BracketHighlight>())
            })
            .sum();
        outer
            .saturating_add(inner_tokens)
            .saturating_add(inner_brackets)
    }
}

/// Whether `language` is supported by the whole-block syntax engine.
pub fn supports_document_highlight(language: Language) -> bool {
    if matches!(
        language,
        Language::Csv | Language::Tsv | Language::Text | Language::Unknown
    ) {
        return false;
    }
    limn_backend::supports(language) || language.rule().is_some()
}

#[derive(Debug, Clone, Copy)]
struct LineSpan {
    /// Start byte offset in the block text.
    start: usize,
    /// Exclusive end byte offset of the line content (excluding `\n` and CRLF `\r`).
    content_end: usize,
    /// Exclusive end byte offset including the line terminator (`\n`), if any.
    raw_end: usize,
    /// Whether the line exceeds [`MAX_LINE_CHARS`] and should omit tokens.
    too_long: bool,
    /// Whether the line content is pure ASCII (enables O(1) byte-to-char mapping).
    is_ascii: bool,
}

fn compute_line_spans(text: &str) -> Option<Vec<LineSpan>> {
    let bytes = text.as_bytes();
    let mut spans = Vec::with_capacity(bytes.iter().filter(|&&b| b == b'\n').count() + 1);
    let mut start = 0;

    for (index, &byte) in bytes.iter().enumerate() {
        if byte == b'\n' {
            if spans.len() + 1 >= DOCUMENT_HIGHLIGHT_MAX_LINES {
                return None;
            }
            let content_end = if index > start && bytes[index - 1] == b'\r' {
                index - 1
            } else {
                index
            };
            let slice = &text[start..content_end];
            let is_ascii = slice.is_ascii();
            let too_long = if is_ascii {
                slice.len() > MAX_LINE_CHARS
            } else {
                slice.chars().nth(MAX_LINE_CHARS).is_some()
            };
            spans.push(LineSpan {
                start,
                content_end,
                raw_end: index + 1,
                too_long,
                is_ascii,
            });
            start = index + 1;
        }
    }

    let slice = &text[start..];
    let is_ascii = slice.is_ascii();
    let too_long = if is_ascii {
        slice.len() > MAX_LINE_CHARS
    } else {
        slice.chars().nth(MAX_LINE_CHARS).is_some()
    };
    spans.push(LineSpan {
        start,
        content_end: text.len(),
        raw_end: text.len(),
        too_long,
        is_ascii,
    });

    if spans.len() > DOCUMENT_HIGHLIGHT_MAX_LINES {
        return None;
    }
    Some(spans)
}

/// Monotonic byte-to-char cursor for one logical line.
struct LineCharCursor {
    line_index: usize,
    byte_offset: usize,
    char_offset: usize,
}

impl LineCharCursor {
    const fn new() -> Self {
        Self {
            line_index: usize::MAX,
            byte_offset: 0,
            char_offset: 0,
        }
    }

    fn map(&mut self, line_index: usize, span: LineSpan, text: &str, abs_byte: usize) -> usize {
        let mut local_byte = abs_byte
            .saturating_sub(span.start)
            .min(span.content_end - span.start);
        if span.is_ascii {
            return local_byte;
        }
        while local_byte > 0 && !text.is_char_boundary(span.start + local_byte) {
            local_byte -= 1;
        }
        if self.line_index != line_index || local_byte < self.byte_offset {
            self.line_index = line_index;
            self.byte_offset = 0;
            self.char_offset = 0;
        }
        if local_byte > self.byte_offset {
            let slice = &text[span.start + self.byte_offset..span.start + local_byte];
            self.char_offset += slice.chars().count();
            self.byte_offset = local_byte;
        }
        self.char_offset
    }
}

fn bracket_kind(ch: char) -> Option<(u8, bool)> {
    match ch {
        '(' => Some((0, true)),
        ')' => Some((0, false)),
        '[' => Some((1, true)),
        ']' => Some((1, false)),
        '{' => Some((2, true)),
        '}' => Some((2, false)),
        _ => None,
    }
}

fn supports_rainbow_brackets(language: Language) -> bool {
    !matches!(
        language,
        Language::Markdown
            | Language::Diff
            | Language::Log
            | Language::Csv
            | Language::Tsv
            | Language::Text
            | Language::Unknown
    )
}

fn compute_rainbow_brackets(
    language: Language,
    text: &str,
    spans: &[LineSpan],
    lines: &[Vec<Token>],
) -> Vec<Vec<BracketHighlight>> {
    let mut brackets = vec![Vec::new(); spans.len()];
    if !supports_rainbow_brackets(language) {
        return brackets;
    }

    // Stack of (bracket_type, line_index, entry_index_in_line, level).
    let mut stack: Vec<(u8, usize, usize, u32)> = Vec::new();
    for (line_idx, span) in spans.iter().enumerate() {
        if span.too_long {
            continue;
        }
        let line_text = &text[span.start..span.content_end];
        let line_tokens = &lines[line_idx];
        let mut tok_idx = 0usize;

        for (col, ch) in line_text.chars().enumerate() {
            let Some((kind, is_open)) = bracket_kind(ch) else {
                continue;
            };
            while tok_idx < line_tokens.len() && line_tokens[tok_idx].end <= col {
                tok_idx += 1;
            }
            if let Some(tok) = line_tokens.get(tok_idx) {
                if tok.start <= col
                    && col < tok.end
                    && matches!(
                        tok.kind,
                        TokenKind::Comment | TokenKind::String | TokenKind::Escape
                    )
                {
                    continue;
                }
            }

            if is_open {
                let level = stack.len() as u32;
                let entry_idx = brackets[line_idx].len();
                brackets[line_idx].push(BracketHighlight {
                    col,
                    level,
                    paired: false,
                });
                stack.push((kind, line_idx, entry_idx, level));
            } else if let Some(pos) = stack
                .iter()
                .rposition(|&(open_kind, _, _, _)| open_kind == kind)
            {
                let (_, open_line, open_entry, level) = stack[pos];
                stack.truncate(pos);
                brackets[open_line][open_entry].paired = true;
                brackets[line_idx].push(BracketHighlight {
                    col,
                    level,
                    paired: true,
                });
            } else {
                brackets[line_idx].push(BracketHighlight {
                    col,
                    level: 0,
                    paired: false,
                });
            }
        }
    }

    brackets
}

/// Highlight an entire block with `limn-hl` / `winc-syntax` when supported and within bounds.
///
/// Returns `None` if `language` uses the line-by-line backend or if `text`
/// exceeds [`DOCUMENT_HIGHLIGHT_MAX_BYTES`] or [`DOCUMENT_HIGHLIGHT_MAX_LINES`].
pub fn highlight_document(language: Language, text: &str) -> Option<DocumentHighlight> {
    if text.len() > DOCUMENT_HIGHLIGHT_MAX_BYTES || !supports_document_highlight(language) {
        return None;
    }
    let spans = compute_line_spans(text)?;

    let mut lines: Vec<Vec<Token>> = vec![Vec::new(); spans.len()];
    if let Some(grammar) = limn_backend::grammar(language) {
        let raw_tokens = limn_backend::tokenize(grammar, text);
        let mut line_index = 0usize;
        let mut cursor = LineCharCursor::new();

        for raw in raw_tokens {
            let Some(kind) = limn_backend::map_token_kind(raw.kind) else {
                continue;
            };
            let tok_start = (raw.start as usize).min(text.len());
            let tok_end = (raw.end as usize).min(text.len());
            if tok_start >= tok_end {
                continue;
            }

            while line_index + 1 < spans.len() && spans[line_index].raw_end <= tok_start {
                line_index += 1;
            }

            let mut scan_line = line_index;
            while scan_line < spans.len() {
                let span = spans[scan_line];
                if span.start >= tok_end {
                    break;
                }
                if !span.too_long {
                    let seg_start = tok_start.max(span.start);
                    let seg_end = tok_end.min(span.content_end);
                    if seg_start < seg_end {
                        let char_start = cursor.map(scan_line, span, text, seg_start);
                        let char_end = cursor.map(scan_line, span, text, seg_end);
                        if char_start < char_end {
                            lines[scan_line].push(Token {
                                start: char_start,
                                end: char_end,
                                kind,
                            });
                        }
                    }
                }
                if tok_end <= span.raw_end {
                    break;
                }
                scan_line += 1;
            }
        }
    } else {
        let rule = language.rule()?;
        let block_lines = winc_syntax::highlight_block(rule, text);
        for (line_idx, upstream_tokens) in block_lines.into_iter().enumerate() {
            if line_idx >= spans.len() || spans[line_idx].too_long {
                continue;
            }
            lines[line_idx] = upstream_tokens
                .into_iter()
                .map(|token| Token {
                    start: token.start,
                    end: token.end,
                    kind: token_kind(token.kind),
                })
                .collect();
        }
    }

    let brackets = compute_rainbow_brackets(language, text, &spans, &lines);
    Some(DocumentHighlight { lines, brackets })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::highlighter::TokenKind;

    fn has_kind(tokens: &[Token], kind: TokenKind) -> bool {
        tokens.iter().any(|token| token.kind == kind)
    }

    #[test]
    fn highlights_multiline_block_comments_and_python_docstrings() {
        let c_doc = "int a = 1; /* open\nstill comment\nclose */ return a;";
        let highlighted = highlight_document(Language::C, c_doc).expect("C uses limn");
        assert_eq!(highlighted.line_count(), 3);
        assert!(has_kind(highlighted.line_tokens(0), TokenKind::Type));
        assert!(has_kind(highlighted.line_tokens(0), TokenKind::Comment));
        assert!(has_kind(highlighted.line_tokens(1), TokenKind::Comment));
        assert!(has_kind(highlighted.line_tokens(2), TokenKind::Comment));
        assert!(has_kind(highlighted.line_tokens(2), TokenKind::Keyword));

        let py_doc = "value = \"\"\"open\nmiddle line\nclose\"\"\"\nprint(value)";
        let py = highlight_document(Language::Python, py_doc).expect("Python uses limn");
        assert_eq!(py.line_count(), 4);
        assert!(has_kind(py.line_tokens(0), TokenKind::String));
        assert!(has_kind(py.line_tokens(1), TokenKind::String));
        assert!(has_kind(py.line_tokens(2), TokenKind::String));
    }

    #[test]
    fn preserves_unicode_char_offsets_and_crlf_line_boundaries() {
        let source = "const 标签 = \"🚀中文\"; // 注释\r\nlet 数量 = 42;\r\n";
        let highlighted =
            highlight_document(Language::TypeScript, source).expect("TypeScript uses limn");
        assert_eq!(highlighted.line_count(), 3);

        let line0 = "const 标签 = \"🚀中文\"; // 注释";
        let chars0: Vec<char> = line0.chars().collect();
        let string = highlighted
            .line_tokens(0)
            .iter()
            .find(|token| token.kind == TokenKind::String)
            .expect("string token");
        assert_eq!(
            chars0[string.start..string.end].iter().collect::<String>(),
            "\"🚀中文\""
        );
        let comment = highlighted
            .line_tokens(0)
            .iter()
            .find(|token| token.kind == TokenKind::Comment)
            .expect("comment token");
        assert_eq!(
            chars0[comment.start..comment.end]
                .iter()
                .collect::<String>(),
            "// 注释"
        );
        assert!(has_kind(highlighted.line_tokens(1), TokenKind::Number));
        assert!(highlighted.line_tokens(2).is_empty());
    }

    #[test]
    fn skips_overlong_lines_and_rejects_oversized_documents() {
        let long_line = format!(
            "let a = \"{}\";\nlet b = 2;",
            "x".repeat(MAX_LINE_CHARS + 5)
        );
        let highlighted = highlight_document(Language::Rust, &long_line).expect("within doc limit");
        assert!(highlighted.line_tokens(0).is_empty());
        assert!(has_kind(highlighted.line_tokens(1), TokenKind::Keyword));

        let oversized_bytes = "a".repeat(DOCUMENT_HIGHLIGHT_MAX_BYTES + 1);
        assert!(highlight_document(Language::Rust, &oversized_bytes).is_none());

        let oversized_lines = "\n".repeat(DOCUMENT_HIGHLIGHT_MAX_LINES);
        assert!(highlight_document(Language::Rust, &oversized_lines).is_none());
    }

    #[test]
    fn specialized_languages_remain_on_line_backend() {
        for language in [
            Language::Csv,
            Language::Tsv,
            Language::Text,
            Language::Unknown,
        ] {
            assert!(!supports_document_highlight(language));
            assert!(highlight_document(language, "sample").is_none());
        }
    }

    #[test]
    fn rainbow_brackets_pair_nested_levels_and_ignore_strings_comments() {
        let src = "fn f(a: [i32; 1]) {\n    let s = \"([{\"; // )\n    let x = (1 + 2);\n}";
        let doc = highlight_document(Language::Rust, src).expect("Rust document highlight");
        let l0 = doc.line_brackets(0);
        // '(' level 0, '[' level 1, ']' level 1, ')' level 0, '{' level 0
        assert_eq!(l0.len(), 5);
        assert_eq!((l0[0].level, l0[0].paired), (0, true));
        assert_eq!((l0[1].level, l0[1].paired), (1, true));
        assert_eq!((l0[2].level, l0[2].paired), (1, true));
        assert_eq!((l0[3].level, l0[3].paired), (0, true));
        assert_eq!((l0[4].level, l0[4].paired), (0, true));
        // Line 1 brackets are inside string & comment -> ignored
        assert!(doc.line_brackets(1).is_empty());
        // Line 2 '(' and ')' are inside '{' -> level 1
        let l2 = doc.line_brackets(2);
        assert_eq!(l2.len(), 2);
        assert_eq!((l2[0].level, l2[0].paired), (1, true));
        assert_eq!((l2[1].level, l2[1].paired), (1, true));
        // Line 3 '}' closes '{' -> level 0
        let l3 = doc.line_brackets(3);
        assert_eq!(l3.len(), 1);
        assert_eq!((l3[0].level, l3[0].paired), (0, true));
    }

    #[test]
    fn all_limn_supported_languages_produce_valid_char_spans() {
        let sample = "fn main() {\n    /* 中文 🚀 */\n    let x = \"ok\";\n}";
        let sample_lines: Vec<usize> = sample.split('\n').map(|l| l.chars().count()).collect();
        for &language in Language::SUPPORTED {
            if !supports_document_highlight(language) {
                continue;
            }
            let doc = highlight_document(language, sample).expect("supported language");
            assert_eq!(doc.line_count(), sample_lines.len());
            for (index, &char_len) in sample_lines.iter().enumerate() {
                assert!(doc
                    .line_tokens(index)
                    .iter()
                    .all(|token| token.start < token.end && token.end <= char_len));
            }
        }
    }
}
