//! Document model - a collection of blocks

use crate::block::Block;
use crate::error::Result;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// A Document is a container for multiple blocks
/// Represents a single work session or project
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Document {
    /// Unique identifier for this document
    pub id: String,

    /// Human-readable name for the document
    pub name: String,

    /// All blocks in this document, ordered by creation
    pub blocks: Vec<Block>,

    /// Index of the currently active/selected block
    pub current_block_index: usize,

    /// When this document was created
    pub created_at: DateTime<Utc>,

    /// When this document was last modified
    pub modified_at: DateTime<Utc>,

    /// Whether this document tab is pinned to the left side of the tab bar
    #[serde(default)]
    pub pinned: bool,
}

impl Document {
    /// Create a new empty document with the given name
    pub fn new(name: impl Into<String>) -> Self {
        let now = Utc::now();
        Self {
            id: Uuid::new_v4().to_string(),
            name: name.into(),
            blocks: Vec::new(),
            current_block_index: 0,
            created_at: now,
            modified_at: now,
            pinned: false,
        }
    }

    /// Create a document with a specific ID (for deserialization)
    pub fn with_id(id: String, name: impl Into<String>) -> Self {
        let now = Utc::now();
        Self {
            id,
            name: name.into(),
            blocks: Vec::new(),
            current_block_index: 0,
            created_at: now,
            modified_at: now,
            pinned: false,
        }
    }

    /// Add a new block to the end of this document
    pub fn add_block(&mut self, block: Block) -> usize {
        self.blocks.push(block);
        self.modified_at = Utc::now();
        self.blocks.len() - 1
    }

    /// Insert a new block at `index` (clamped to `self.blocks.len()`), keeping
    /// `current_block_index` pointing to the previously active block when needed.
    pub fn insert_block(&mut self, index: usize, block: Block) -> usize {
        let insert_at = index.min(self.blocks.len());
        let had_blocks = !self.blocks.is_empty();
        self.blocks.insert(insert_at, block);
        if had_blocks && insert_at <= self.current_block_index {
            self.current_block_index += 1;
        }
        self.modified_at = Utc::now();
        insert_at
    }

    /// Add a new block with a specific language
    pub fn add_block_with_language(&mut self, language: impl Into<String>) -> usize {
        let block = Block::new(language);
        self.add_block(block)
    }

    /// Remove a block by index
    pub fn remove_block(&mut self, index: usize) -> Result<Block> {
        if index >= self.blocks.len() {
            return Err(crate::error::Error::Other(format!(
                "Block index {} out of bounds",
                index
            )));
        }

        let block = self.blocks.remove(index);
        self.modified_at = Utc::now();

        // Adjust current block index so removing an earlier block keeps the same active block.
        if index < self.current_block_index {
            self.current_block_index -= 1;
        }
        if self.current_block_index >= self.blocks.len() && !self.blocks.is_empty() {
            self.current_block_index = self.blocks.len() - 1;
        }

        Ok(block)
    }

    /// Move a block from `from` to `to`, keeping the active block selection attached
    /// to the same logical block.
    pub fn move_block(&mut self, from: usize, to: usize) -> Result<bool> {
        if from >= self.blocks.len() || to >= self.blocks.len() {
            return Err(crate::error::Error::Other(format!(
                "Block move indices ({from} -> {to}) out of bounds"
            )));
        }
        if from == to {
            return Ok(false);
        }

        let active_id = self
            .blocks
            .get(self.current_block_index)
            .map(|block| block.id.clone());
        let block = self.blocks.remove(from);
        self.blocks.insert(to, block);
        if let Some(active_id) = active_id {
            if let Some(new_idx) = self.blocks.iter().position(|b| b.id == active_id) {
                self.current_block_index = new_idx;
            }
        }
        self.modified_at = Utc::now();
        Ok(true)
    }

    /// Get the currently active block
    pub fn current_block(&self) -> Option<&Block> {
        self.blocks.get(self.current_block_index)
    }

    /// Get a mutable reference to the currently active block
    pub fn current_block_mut(&mut self) -> Option<&mut Block> {
        self.blocks.get_mut(self.current_block_index)
    }

    /// Set the active block by index
    pub fn set_current_block(&mut self, index: usize) -> Result<()> {
        if index >= self.blocks.len() {
            return Err(crate::error::Error::Other(format!(
                "Block index {} out of bounds",
                index
            )));
        }
        self.current_block_index = index;
        Ok(())
    }

    /// Get a block by ID
    pub fn get_block_by_id(&self, id: &str) -> Option<&Block> {
        self.blocks.iter().find(|b| b.id == id)
    }

    /// Get a mutable block by ID
    pub fn get_block_by_id_mut(&mut self, id: &str) -> Option<&mut Block> {
        self.blocks.iter_mut().find(|b| b.id == id)
    }

    /// Get the index of a block by ID
    pub fn find_block_index(&self, id: &str) -> Option<usize> {
        self.blocks.iter().position(|b| b.id == id)
    }

    /// Move to the next block (circular)
    pub fn next_block(&mut self) -> Option<&Block> {
        if self.blocks.is_empty() {
            return None;
        }
        self.current_block_index = (self.current_block_index + 1) % self.blocks.len();
        self.current_block()
    }

    /// Move to the previous block (circular)
    pub fn prev_block(&mut self) -> Option<&Block> {
        if self.blocks.is_empty() {
            return None;
        }
        self.current_block_index = if self.current_block_index == 0 {
            self.blocks.len() - 1
        } else {
            self.current_block_index - 1
        };
        self.current_block()
    }

    /// Get total number of blocks
    pub fn block_count(&self) -> usize {
        self.blocks.len()
    }

    /// Update the document name
    pub fn set_name(&mut self, name: impl Into<String>) {
        self.name = name.into();
        self.modified_at = Utc::now();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_document_creation() {
        let doc = Document::new("Test Document");
        assert_eq!(doc.name, "Test Document");
        assert!(doc.blocks.is_empty());
        assert_eq!(doc.block_count(), 0);
    }

    #[test]
    fn test_add_block() {
        let mut doc = Document::new("Test");
        let idx = doc.add_block_with_language("javascript");
        assert_eq!(idx, 0);
        assert_eq!(doc.block_count(), 1);
    }

    #[test]
    fn test_remove_block() {
        let mut doc = Document::new("Test");
        doc.add_block_with_language("javascript");
        doc.add_block_with_language("python");

        let removed = doc.remove_block(0).unwrap();
        assert_eq!(removed.language, "javascript");
        assert_eq!(doc.block_count(), 1);
    }

    #[test]
    fn test_current_block() {
        let mut doc = Document::new("Test");
        let block1 = Block::new("javascript");
        let block2 = Block::new("python");
        doc.add_block(block1.clone());
        doc.add_block(block2.clone());

        assert_eq!(doc.current_block().unwrap().language, "javascript");
        doc.set_current_block(1).unwrap();
        assert_eq!(doc.current_block().unwrap().language, "python");
    }

    #[test]
    fn test_next_prev_block() {
        let mut doc = Document::new("Test");
        doc.add_block_with_language("javascript");
        doc.add_block_with_language("python");
        doc.add_block_with_language("sql");

        assert_eq!(doc.current_block_index, 0);
        doc.next_block();
        assert_eq!(doc.current_block_index, 1);
        doc.next_block();
        assert_eq!(doc.current_block_index, 2);
        doc.next_block(); // circular wrap
        assert_eq!(doc.current_block_index, 0);
    }

    #[test]
    fn test_insert_block_preserves_active_index() {
        let mut doc = Document::new("Test");
        doc.add_block_with_language("javascript");
        doc.add_block_with_language("python");
        doc.set_current_block(1).unwrap();

        let inserted = doc.insert_block(0, Block::new("rust"));
        assert_eq!(inserted, 0);
        assert_eq!(doc.current_block_index, 2);
        assert_eq!(doc.current_block().unwrap().language, "python");

        let inserted_after = doc.insert_block(3, Block::new("sql"));
        assert_eq!(inserted_after, 3);
        assert_eq!(doc.current_block_index, 2);
        assert_eq!(doc.block_count(), 4);
    }
}
