//! Block data model - the smallest unit of content in Jotray

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// A Block represents a single editable unit of content
/// Each block has its own language, content, and metadata
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Block {
    /// Unique identifier for this block
    pub id: String,

    /// Programming language for syntax highlighting
    /// Examples: "javascript", "python", "sql", "json", etc.
    pub language: String,

    /// The actual content of the block (plain text)
    pub content: String,

    /// When this block was created
    pub created_at: DateTime<Utc>,

    /// When this block was last modified
    pub modified_at: DateTime<Utc>,
}

impl Block {
    /// Create a new block with the given language
    pub fn new(language: impl Into<String>) -> Self {
        let now = Utc::now();
        Self {
            id: Uuid::new_v4().to_string(),
            language: language.into(),
            content: String::new(),
            created_at: now,
            modified_at: now,
        }
    }

    /// Create a block with specific ID (for deserialization)
    pub fn with_id(id: String, language: impl Into<String>) -> Self {
        let now = Utc::now();
        Self {
            id,
            language: language.into(),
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

    /// Change the language for this block
    pub fn set_language(&mut self, language: impl Into<String>) {
        self.language = language.into();
        self.modified_at = Utc::now();
    }

    /// Get the number of lines in this block
    pub fn line_count(&self) -> usize {
        self.content.lines().count().max(1)
    }

    /// Get the number of characters in this block
    pub fn char_count(&self) -> usize {
        self.content.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_block_creation() {
        let block = Block::new("javascript");
        assert_eq!(block.language, "javascript");
        assert!(block.content.is_empty());
        assert!(!block.id.is_empty());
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
