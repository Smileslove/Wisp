//! # Jotray Syntax
//!
//! Syntax highlighting engine for Jotray, powered by tree-sitter.
//!
//! ## Architecture
//!
//! - `highlighter.rs` - Core highlighting engine
//! - `languages.rs` - Language definitions and grammar bindings
//! - `theme.rs` - Color themes
//! - `colors.rs` - Color definitions

pub mod colors;
pub mod highlighter;
pub mod languages;
pub mod theme;

pub use highlighter::{Highlight, HighlightLine, Highlighter};
pub use languages::Language;
pub use theme::{Theme, ThemeColors};
