//! Block data model - the smallest unit of content in Wisp

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// How a block's syntax language is selected.
///
/// Automatic detection is intentionally performed outside `wisp-core` and
/// its result is not stored on [`Block`]. In [`LanguageMode::Auto`], the
/// block's `language` remains the last explicit language (or the default
/// `"text"` hint for [`Block::new_auto`]).
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum LanguageMode {
    /// Let the application derive a language from the block's current content.
    Auto,
    /// Use the language string stored on the block exactly as provided.
    #[default]
    Manual,
}

/// A Block represents a single editable unit of content
/// Each block has its own language, content, and metadata
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Block {
    /// Unique identifier for this block
    pub id: String,

    /// Programming language for syntax highlighting
    /// Examples: "javascript", "python", "sql", "json", etc.
    pub language: String,

    /// Whether `language` is used directly or the application detects a language.
    ///
    /// Missing values in data written before language modes were introduced
    /// deserialize as [`LanguageMode::Manual`].
    #[serde(default)]
    pub language_mode: LanguageMode,

    /// The actual content of the block (plain text)
    pub content: String,

    /// When this block was created
    pub created_at: DateTime<Utc>,

    /// When this block was last modified
    pub modified_at: DateTime<Utc>,
}

impl Block {
    /// Create a new block with an explicitly selected language.
    ///
    /// This constructor always uses [`LanguageMode::Manual`], including for
    /// custom language strings unknown to the syntax layer.
    pub fn new(language: impl Into<String>) -> Self {
        Self::new_with_mode(language, LanguageMode::Manual)
    }

    /// Create a new block whose language will be detected by the application.
    ///
    /// The persisted language hint starts as `"text"`. A detected language is
    /// transient application state and must not be written back to this field.
    pub fn new_auto() -> Self {
        Self::new_with_mode("text", LanguageMode::Auto)
    }

    fn new_with_mode(language: impl Into<String>, language_mode: LanguageMode) -> Self {
        let now = Utc::now();
        Self {
            id: Uuid::new_v4().to_string(),
            language: language.into(),
            language_mode,
            content: String::new(),
            created_at: now,
            modified_at: now,
        }
    }

    /// Create a block with specific ID (for deserialization)
    pub fn with_id(id: String, language: impl Into<String>) -> Self {
        Self::with_id_and_language_mode(id, language, LanguageMode::Manual)
    }

    pub(crate) fn with_id_and_language_mode(
        id: String,
        language: impl Into<String>,
        language_mode: LanguageMode,
    ) -> Self {
        let now = Utc::now();
        Self {
            id,
            language: language.into(),
            language_mode,
            content: String::new(),
            created_at: now,
            modified_at: now,
        }
    }

    /// Update the content and modification time
    pub fn set_content(&mut self, content: impl Into<String>) {
        self.content = content.into();
        self.modified_at = Utc::now();
    }

    /// Select a language explicitly and switch this block to manual mode.
    ///
    /// The string is preserved verbatim so callers can use custom languages
    /// that are not known to `wisp-core`.
    pub fn set_language(&mut self, language: impl Into<String>) {
        self.language = language.into();
        self.language_mode = LanguageMode::Manual;
        self.modified_at = Utc::now();
    }

    /// Switch to automatic language selection without persisting a detection result.
    ///
    /// The existing `language` string is retained so switching modes does not
    /// discard an explicit or custom language choice.
    pub fn enable_auto_language(&mut self) {
        self.language_mode = LanguageMode::Auto;
        self.modified_at = Utc::now();
    }

    /// Get the number of lines in this block (matching `Rope::len_lines()`).
    pub fn line_count(&self) -> usize {
        self.content.bytes().filter(|&b| b == b'\n').count() + 1
    }

    /// Get the number of Unicode scalar characters in this block.
    pub fn char_count(&self) -> usize {
        self.content.chars().count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_block_creation() {
        let block = Block::new("javascript");
        assert_eq!(block.language, "javascript");
        assert_eq!(block.language_mode, LanguageMode::Manual);
        assert!(block.content.is_empty());
        assert!(!block.id.is_empty());
    }

    #[test]
    fn test_auto_block_creation() {
        let block = Block::new_auto();

        assert_eq!(block.language, "text");
        assert_eq!(block.language_mode, LanguageMode::Auto);
    }

    #[test]
    fn test_set_language_switches_auto_block_to_manual() {
        let mut block = Block::new_auto();

        block.set_language("my-custom-language");

        assert_eq!(block.language, "my-custom-language");
        assert_eq!(block.language_mode, LanguageMode::Manual);
    }

    #[test]
    fn test_enable_auto_language_retains_custom_language() {
        let mut block = Block::new("my-custom-language");

        block.enable_auto_language();

        assert_eq!(block.language, "my-custom-language");
        assert_eq!(block.language_mode, LanguageMode::Auto);
    }

    #[test]
    fn test_missing_language_mode_deserializes_as_manual() -> serde_json::Result<()> {
        let block = Block::new("my-custom-language");
        let mut value = serde_json::to_value(block)?;
        if let Some(object) = value.as_object_mut() {
            object.remove("language_mode");
        }

        let loaded: Block = serde_json::from_value(value)?;

        assert_eq!(loaded.language, "my-custom-language");
        assert_eq!(loaded.language_mode, LanguageMode::Manual);
        Ok(())
    }

    #[test]
    fn test_block_set_content() {
        let mut block = Block::new("python");
        let initial_time = block.modified_at;

        // Add a small delay to ensure time difference
        std::thread::sleep(std::time::Duration::from_millis(10));

        block.set_content("print('hello')");
        assert_eq!(block.content, "print('hello')");
        assert!(block.modified_at > initial_time);
    }

    #[test]
    fn test_block_line_count() {
        let mut block = Block::new("text");
        block.set_content("line1\nline2\nline3");
        assert_eq!(block.line_count(), 3);
    }

    #[test]
    fn test_block_char_count() {
        let mut block = Block::new("text");
        block.set_content("hello");
        assert_eq!(block.char_count(), 5);
    }
}
