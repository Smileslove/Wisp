//! Bounded whole-block syntax highlighting powered by MIT `limn-hl`.
//!
//! Wisp notes are organized into small, focused blocks where whole-block
//! lexical analysis handles multi-line comments, raw strings, and template
//! literals with full document context. Oversized blocks exceeding
//! [`DOCUMENT_HIGHLIGHT_MAX_BYTES`] or [`DOCUMENT_HIGHLIGHT_MAX_LINES`] return
//! `None` so callers fall back to lazy line-by-line highlighting without
//! reading or allocating the entire document.

use crate::highlighter::{Token, MAX_LINE_CHARS};
use crate::languages::Language;
use crate::limn_backend;

/// Maximum UTF-8 byte length eligible for whole-block `limn-hl` highlighting.
pub const DOCUMENT_HIGHLIGHT_MAX_BYTES: usize = 256 * 1024;

/// Maximum logical line count eligible for whole-block `limn-hl` highlighting.
pub const DOCUMENT_HIGHLIGHT_MAX_LINES: usize = 4_096;

/// Pre-highlighted semantic tokens for every logical line of one block.
///
/// Token `start`/`end` offsets are line-local Unicode scalar (`char`) indexes,
/// matching [`crate::highlight_line`] and the editor cursor model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocumentHighlight {
    lines: Vec<Vec<Token>>,
}

impl DocumentHighlight {
    /// Semantic tokens for `line`, or an empty slice if out of bounds.
    pub fn line_tokens(&self, line: usize) -> &[Token] {
        self.lines.get(line).map_or(&[], Vec::as_slice)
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
            .saturating_mul(std::mem::size_of::<Vec<Token>>());
        let inner: usize = self
            .lines
            .iter()
            .map(|line| line.capacity().saturating_mul(std::mem::size_of::<Token>()))
            .sum();
        outer.saturating_add(inner)
    }
}

/// Whether `language` is supported by the whole-block `limn-hl` engine.
pub fn supports_document_highlight(language: Language) -> bool {
    limn_backend::supports(language)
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

/// Highlight an entire block with `limn-hl` when supported and within bounds.
///
/// Returns `None` if `language` uses the line-by-line backend or if `text`
/// exceeds [`DOCUMENT_HIGHLIGHT_MAX_BYTES`] or [`DOCUMENT_HIGHLIGHT_MAX_LINES`].
pub fn highlight_document(language: Language, text: &str) -> Option<DocumentHighlight> {
    if text.len() > DOCUMENT_HIGHLIGHT_MAX_BYTES {
        return None;
    }
    let grammar = limn_backend::grammar(language)?;
    let spans = compute_line_spans(text)?;
    let raw_tokens = limn_backend::tokenize(grammar, text);

    let mut lines: Vec<Vec<Token>> = vec![Vec::new(); spans.len()];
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

    Some(DocumentHighlight { lines })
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
            Language::Markdown,
            Language::Astro,
            Language::Html,
            Language::Xml,
            Language::Csv,
            Language::Tsv,
            Language::Diff,
            Language::Log,
            Language::Text,
            Language::Unknown,
        ] {
            assert!(!supports_document_highlight(language));
            assert!(highlight_document(language, "sample").is_none());
        }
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
