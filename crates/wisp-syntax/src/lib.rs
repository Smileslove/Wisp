//! # Wisp Syntax
//!
//! Bounded language detection and pinned WinC syntax adaptation for Wisp.
//!
//! ## Architecture
//!
//! - `highlighter.rs` - Theme-independent, stateful semantic line API
//! - `languages.rs` - Stable identities for WinC's 71-rule language catalog
//! - `detector.rs` - Bounded, conservative content detection

pub mod detector;
pub mod document;
pub mod highlighter;
pub mod languages;
mod limn_backend;

pub use detector::{
    detect_content, Detection, LanguageDetector, DETECTION_MAX_BYTES, DETECTION_MAX_LINES,
};
pub use document::{
    highlight_document, supports_document_highlight, BracketHighlight, DocumentHighlight,
    DOCUMENT_HIGHLIGHT_MAX_BYTES, DOCUMENT_HIGHLIGHT_MAX_LINES,
};
pub use highlighter::{
    highlight_line, start_state, LineHighlight, LineState, Token, TokenKind, MAX_LINE_CHARS,
};
pub use languages::{
    auto_pair_rules_for_hint, comment_syntax_for_hint, indent_syntax_for_hint, CommentSyntax,
    IndentSyntax, Language,
};
