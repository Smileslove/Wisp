//! Semantic, stateful line highlighting adapted from pinned `winc-syntax`.
//!
//! [`highlight_line`] is the preferred API. Its token offsets are Unicode scalar
//! (`char`) indexes, matching WinC and the editor's cursor model. Theme and color
//! selection deliberately live outside this module.

use crate::languages::Language;

/// Maximum number of characters analyzed in one line.
pub const MAX_LINE_CHARS: usize = winc_syntax::MAX_LINE_CHARS;

/// Opaque lexical state carried from one line to the next.
///
/// Retained for API compatibility with line-oriented callers; whole-block
/// highlighting via [`crate::highlight_document`] carries full multi-line
/// lexical state automatically.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct LineState(());

impl LineState {
    /// Whether the line begins in ordinary code/text rather than a carried span.
    pub fn is_normal(self) -> bool {
        true
    }

    /// Whether the state is inside a carried string, comment, tag, or embedded block.
    pub fn is_quoted(self) -> bool {
        false
    }

    /// Language of embedded code at this state, if any.
    pub fn embedded_language(self) -> Option<Language> {
        None
    }
}

/// Semantic token categories. Themes may map multiple categories to one color.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TokenKind {
    Text,
    Keyword,
    Builtin,
    Type,
    String,
    Escape,
    Number,
    Comment,
    Function,
    Decorator,
    Property,
    Variable,
    Tag,
    Attribute,
    Heading,
    Emphasis,
    Strong,
    Link,
    Inserted,
    Deleted,
    Warning,
    Separator,
}

pub(crate) fn token_kind(kind: winc_syntax::TokenKind) -> TokenKind {
    match kind {
        winc_syntax::TokenKind::Text => TokenKind::Text,
        winc_syntax::TokenKind::Keyword | winc_syntax::TokenKind::Operator => TokenKind::Keyword,
        winc_syntax::TokenKind::Builtin => TokenKind::Builtin,
        winc_syntax::TokenKind::Type | winc_syntax::TokenKind::Namespace => TokenKind::Type,
        winc_syntax::TokenKind::String => TokenKind::String,
        winc_syntax::TokenKind::Escape | winc_syntax::TokenKind::Interpolation => TokenKind::Escape,
        winc_syntax::TokenKind::Number
        | winc_syntax::TokenKind::Constant
        | winc_syntax::TokenKind::Variant => TokenKind::Number,
        winc_syntax::TokenKind::Comment => TokenKind::Comment,
        winc_syntax::TokenKind::Function | winc_syntax::TokenKind::Macro => TokenKind::Function,
        winc_syntax::TokenKind::Decorator => TokenKind::Decorator,
        winc_syntax::TokenKind::Property => TokenKind::Property,
        winc_syntax::TokenKind::Variable | winc_syntax::TokenKind::Parameter => TokenKind::Variable,
        winc_syntax::TokenKind::Tag => TokenKind::Tag,
        winc_syntax::TokenKind::Attribute => TokenKind::Attribute,
        winc_syntax::TokenKind::Heading => TokenKind::Heading,
        winc_syntax::TokenKind::Emphasis => TokenKind::Emphasis,
        winc_syntax::TokenKind::Strong => TokenKind::Strong,
        winc_syntax::TokenKind::Link => TokenKind::Link,
        winc_syntax::TokenKind::Inserted => TokenKind::Inserted,
        winc_syntax::TokenKind::Deleted => TokenKind::Deleted,
        winc_syntax::TokenKind::Warning => TokenKind::Warning,
        winc_syntax::TokenKind::Separator => TokenKind::Separator,
    }
}

/// One semantic span. `start` and `end` are line-local character offsets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Token {
    /// Inclusive character offset.
    pub start: usize,
    /// Exclusive character offset.
    pub end: usize,
    /// Semantic category, independent of any color theme.
    pub kind: TokenKind,
}

/// Result of highlighting one logical line (without its newline).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineHighlight {
    /// Sorted semantic tokens using character offsets.
    pub tokens: Vec<Token>,
    /// State to pass to the next logical line.
    pub next_state: LineState,
    /// True when the line exceeded [`MAX_LINE_CHARS`] and was deliberately skipped.
    pub truncated: bool,
}

/// Initial state for a document in `language`.
pub fn start_state(_language: Language) -> LineState {
    LineState(())
}

/// Highlight one logical line using and returning explicit lexical state.
///
/// Lines longer than [`MAX_LINE_CHARS`] return no tokens and preserve `state`
/// unchanged. This avoids inventing a carried string/comment state from a
/// truncated prefix. CSV and TSV use WinC's quote-aware column tokenizer.
pub fn highlight_line(language: Language, content: &str, state: LineState) -> LineHighlight {
    if content.chars().nth(MAX_LINE_CHARS).is_some() {
        return LineHighlight {
            tokens: Vec::new(),
            next_state: state,
            truncated: true,
        };
    }

    let Some(rule) = language.rule() else {
        // Fallback to `limn-hl` for extended languages not handled by `winc-syntax`.
        let Some(grammar) = crate::limn_backend::grammar(language) else {
            return LineHighlight {
                tokens: Vec::new(),
                next_state: state,
                truncated: false,
            };
        };
        let mut tokens = Vec::new();
        let mut cur_byte = 0usize;
        let mut cur_char = 0usize;
        for raw in crate::limn_backend::tokenize(grammar, content) {
            let Some(kind) = crate::limn_backend::map_token_kind(raw.kind) else {
                continue;
            };
            let s = (raw.start as usize).min(content.len());
            let e = (raw.end as usize).min(content.len());
            if s >= e || !content.is_char_boundary(s) || !content.is_char_boundary(e) {
                continue;
            }
            if s >= cur_byte {
                cur_char += content[cur_byte..s].chars().count();
            } else {
                cur_char = content[..s].chars().count();
            }
            let start = cur_char;
            let len = content[s..e].chars().count();
            cur_char += len;
            cur_byte = e;
            tokens.push(Token {
                start,
                end: start + len,
                kind,
            });
        }
        return LineHighlight {
            tokens,
            next_state: state,
            truncated: false,
        };
    };

    let mut upstream_tokens = Vec::new();
    match language {
        Language::Csv => {
            let chars = content.chars().collect::<Vec<_>>();
            winc_syntax::columns::column_tokens(&chars, ',', None, &mut upstream_tokens);
        }
        Language::Tsv => {
            let chars = content.chars().collect::<Vec<_>>();
            winc_syntax::columns::column_tokens(&chars, '\t', None, &mut upstream_tokens);
        }
        _ => {
            if let Some(first_line) = winc_syntax::highlight_block(rule, content)
                .into_iter()
                .next()
            {
                upstream_tokens = first_line;
            }
        }
    }
    LineHighlight {
        tokens: upstream_tokens
            .into_iter()
            .map(|token| Token {
                start: token.start,
                end: token.end,
                kind: token_kind(token.kind),
            })
            .collect(),
        next_state: LineState(()),
        truncated: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn has_kind(line: &LineHighlight, kind: TokenKind) -> bool {
        line.tokens.iter().any(|token| token.kind == kind)
    }

    #[test]
    fn highlights_single_line_comments_and_strings() {
        let first = highlight_line(
            Language::C,
            "int value; /* comment */",
            start_state(Language::C),
        );
        assert!(has_kind(&first, TokenKind::Comment));

        let string = highlight_line(
            Language::Python,
            "value = \"hello\"",
            start_state(Language::Python),
        );
        assert!(has_kind(&string, TokenKind::String));
    }

    #[test]
    fn highlights_rust_keywords_and_numbers() {
        let code = highlight_line(
            Language::Rust,
            "fn main() { let x = 42; }",
            start_state(Language::Rust),
        );
        assert!(has_kind(&code, TokenKind::Keyword));
        assert!(has_kind(&code, TokenKind::Number));
    }

    #[test]
    fn unicode_tokens_use_character_boundaries() {
        let source = "let 变量 = \"é\";";
        let highlighted = highlight_line(Language::Rust, source, start_state(Language::Rust));
        let chars = source.chars().collect::<Vec<_>>();
        let string = highlighted
            .tokens
            .iter()
            .find(|token| token.kind == TokenKind::String)
            .expect("string token");
        assert_eq!(
            chars[string.start..string.end].iter().collect::<String>(),
            "\"é\""
        );
        assert!(highlighted
            .tokens
            .iter()
            .all(|token| token.start <= token.end && token.end <= chars.len()));
    }

    #[test]
    fn csv_and_tsv_use_quote_aware_column_tokens() {
        let csv = highlight_line(Language::Csv, "α,\"b,c\",3", start_state(Language::Csv));
        assert_eq!(
            csv.tokens
                .iter()
                .filter(|token| token.kind == TokenKind::Separator)
                .count(),
            2
        );
        assert!(has_kind(&csv, TokenKind::Keyword));
        assert!(has_kind(&csv, TokenKind::String));

        let tsv = highlight_line(Language::Tsv, "a\tb\tc", start_state(Language::Tsv));
        assert_eq!(
            tsv.tokens
                .iter()
                .filter(|token| token.kind == TokenKind::Separator)
                .count(),
            2
        );
    }

    #[test]
    fn overlong_lines_emit_no_tokens_and_preserve_input_state() {
        let comment = highlight_line(Language::C, "/* open", start_state(Language::C)).next_state;
        let long = "x".repeat(MAX_LINE_CHARS + 1);
        let highlighted = highlight_line(Language::C, &long, comment);
        assert!(highlighted.truncated);
        assert!(highlighted.tokens.is_empty());
        assert_eq!(highlighted.next_state, comment);
    }

    #[test]
    fn semantic_highlighting_is_deterministic_without_theme_input() {
        let state = start_state(Language::Rust);
        let first = highlight_line(Language::Rust, "let value = 1;", state);
        let second = highlight_line(Language::Rust, "let value = 1;", state);
        assert_eq!(first, second);
        assert!(has_kind(&first, TokenKind::Keyword));
        assert!(has_kind(&first, TokenKind::Number));
    }
}
