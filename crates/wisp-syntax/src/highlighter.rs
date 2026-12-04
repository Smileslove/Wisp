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
/// A state belongs to the language that created it. Start each document with
/// [`start_state`] and pass each [`LineHighlight::next_state`] into the next line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct LineState(winc_syntax::LineState);

impl LineState {
    /// Whether the line begins in ordinary code/text rather than a carried span.
    pub fn is_normal(self) -> bool {
        self.0 == winc_syntax::LineState::Normal
    }

    /// Whether the state is inside a carried string, comment, tag, or embedded block.
    pub fn is_quoted(self) -> bool {
        self.0.is_quoted()
    }

    /// Language of embedded code at this state, if any.
    pub fn embedded_language(self) -> Option<Language> {
        self.0
            .embedded_language()
            .and_then(|language| Language::from_winc_id(language.id))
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

fn token_kind(kind: winc_syntax::TokenKind) -> TokenKind {
    match kind {
        winc_syntax::TokenKind::Text => TokenKind::Text,
        winc_syntax::TokenKind::Keyword => TokenKind::Keyword,
        winc_syntax::TokenKind::Builtin => TokenKind::Builtin,
        winc_syntax::TokenKind::Type => TokenKind::Type,
        winc_syntax::TokenKind::String => TokenKind::String,
        winc_syntax::TokenKind::Escape => TokenKind::Escape,
        winc_syntax::TokenKind::Number => TokenKind::Number,
        winc_syntax::TokenKind::Comment => TokenKind::Comment,
        winc_syntax::TokenKind::Function => TokenKind::Function,
        winc_syntax::TokenKind::Decorator => TokenKind::Decorator,
        winc_syntax::TokenKind::Property => TokenKind::Property,
        winc_syntax::TokenKind::Variable => TokenKind::Variable,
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
///
/// Astro intentionally starts in a distinct state so a first-line `---` opens
/// frontmatter. Plain text and unknown hints start in the normal state.
pub fn start_state(language: Language) -> LineState {
    language
        .rule()
        .map_or_else(LineState::default, |rule| LineState(rule.start_state()))
}

/// Highlight one logical line using and returning explicit lexical state.
///
/// Lines longer than [`MAX_LINE_CHARS`] return no tokens and preserve `state`
/// unchanged. This avoids inventing a carried string/comment state from a
/// truncated prefix. CSV and TSV use WinC's quote-aware column tokenizer.
pub fn highlight_line(language: Language, content: &str, state: LineState) -> LineHighlight {
    let chars = content.chars().take(MAX_LINE_CHARS + 1).collect::<Vec<_>>();
    if chars.len() > MAX_LINE_CHARS {
        return LineHighlight {
            tokens: Vec::new(),
            next_state: state,
            truncated: true,
        };
    }

    let Some(rule) = language.rule() else {
        return LineHighlight {
            tokens: Vec::new(),
            next_state: state,
            truncated: false,
        };
    };

    let mut upstream_tokens = Vec::new();
    let next_state = match language {
        Language::Csv => {
            winc_syntax::columns::column_tokens(&chars, ',', &mut upstream_tokens);
            LineState::default()
        }
        Language::Tsv => {
            winc_syntax::columns::column_tokens(&chars, '\t', &mut upstream_tokens);
            LineState::default()
        }
        _ => LineState(winc_syntax::highlight_line(
            rule,
            &chars,
            state.0,
            &mut upstream_tokens,
        )),
    };
    LineHighlight {
        tokens: upstream_tokens
            .into_iter()
            .map(|token| Token {
                start: token.start,
                end: token.end,
                kind: token_kind(token.kind),
            })
            .collect(),
        next_state,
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
    fn carries_block_comments_and_multiline_strings() {
        let first = highlight_line(Language::C, "int value; /* open", start_state(Language::C));
        assert!(has_kind(&first, TokenKind::Comment));
        assert!(!first.next_state.is_normal());
        let second = highlight_line(Language::C, "still comment", first.next_state);
        assert!(has_kind(&second, TokenKind::Comment));
        let third = highlight_line(Language::C, "close */ int next;", second.next_state);
        assert!(third.next_state.is_normal());

        let string = highlight_line(
            Language::Python,
            "value = \"\"\"open",
            start_state(Language::Python),
        );
        assert!(!string.next_state.is_normal());
        let close = highlight_line(Language::Python, "close\"\"\"", string.next_state);
        assert!(has_kind(&close, TokenKind::String));
        assert!(close.next_state.is_normal());
    }

    #[test]
    fn markdown_fence_highlights_embedded_language() {
        let opening = highlight_line(
            Language::Markdown,
            "```rust",
            start_state(Language::Markdown),
        );
        assert_eq!(opening.next_state.embedded_language(), Some(Language::Rust));
        let code = highlight_line(Language::Markdown, "fn main() {}", opening.next_state);
        assert!(has_kind(&code, TokenKind::Keyword));
        assert_eq!(code.next_state.embedded_language(), Some(Language::Rust));
        let closing = highlight_line(Language::Markdown, "```", code.next_state);
        assert!(closing.next_state.is_normal());
    }

    #[test]
    fn astro_uses_start_state_for_frontmatter() {
        let start = start_state(Language::Astro);
        assert!(!start.is_normal());
        let opening = highlight_line(Language::Astro, "---", start);
        let code = highlight_line(Language::Astro, "const value = 1;", opening.next_state);
        assert_eq!(
            code.next_state.embedded_language(),
            Some(Language::TypeScript)
        );
        assert!(has_kind(&code, TokenKind::Keyword));
        let closing = highlight_line(Language::Astro, "---", code.next_state);
        assert!(closing.next_state.is_normal());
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
