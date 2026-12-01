//! # Jotray Syntax
//!
//! Bounded language detection and lightweight syntax highlighting for Jotray.
//!
//! ## Architecture
//!
//! - `highlighter.rs` - Core highlighting engine
//! - `languages.rs` - Language definitions and canonical identifiers
//! - `detector.rs` - Bounded, conservative content detection
//! - `theme.rs` - Color themes
//! - `colors.rs` - Color definitions

pub mod colors;
pub mod detector;
pub mod highlighter;
pub mod languages;
pub mod theme;

pub use detector::{
    detect_content, Detection, LanguageDetector, DETECTION_MAX_BYTES, DETECTION_MAX_LINES,
};
pub use highlighter::{Highlight, HighlightLine, Highlighter};
pub use languages::Language;
pub use theme::{Theme, ThemeColors};
