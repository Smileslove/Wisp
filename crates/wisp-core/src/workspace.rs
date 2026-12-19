//! Workspace model - manages multiple documents

use crate::document::Document;
use crate::error::{Error, Result};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// A Workspace is a container for multiple documents
/// Each workspace represents a project or work session context
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Workspace {
    /// Unique identifier for this workspace
    pub id: String,

    /// Human-readable name for the workspace
    pub name: String,

    /// All documents in this workspace
    pub documents: Vec<Document>,

    /// Index of the currently active document
    pub current_document_index: usize,

    /// When this workspace was created
    pub created_at: DateTime<Utc>,

    /// When this workspace was last modified
    pub modified_at: DateTime<Utc>,
}

impl Workspace {
    /// Create a new workspace with the given name
    pub fn new(name: impl Into<String>) -> Self {
        let now = Utc::now();
        Self {
            id: Uuid::new_v4().to_string(),
            name: name.into(),
            documents: Vec::new(),
            current_document_index: 0,
            created_at: now,
            modified_at: now,
        }
    }

    /// Create a workspace with a specific ID (for deserialization)
    pub fn with_id(id: String, name: impl Into<String>) -> Self {
        let now = Utc::now();
        Self {
            id,
            name: name.into(),
            documents: Vec::new(),
            current_document_index: 0,
            created_at: now,
            modified_at: now,
        }
    }

    /// Add a new document to this workspace
    pub fn add_document(&mut self, doc: Document) -> usize {
        self.documents.push(doc);
        self.modified_at = Utc::now();
        self.documents.len() - 1
    }

    /// Add a new document with a name
    pub fn add_document_with_name(&mut self, name: impl Into<String>) -> usize {
        let doc = Document::new(name);
        self.add_document(doc)
    }

    /// Remove a document by index
    pub fn remove_document(&mut self, index: usize) -> Result<Document> {
        if index >= self.documents.len() {
            return Err(Error::Other(format!(
                "Document index {} out of bounds",
                index
            )));
        }

        let doc = self.documents.remove(index);
        self.modified_at = Utc::now();

        // Adjust current document index so removing an earlier document keeps the same active one.
        if index < self.current_document_index {
            self.current_document_index -= 1;
        }
        if self.current_document_index >= self.documents.len() && !self.documents.is_empty() {
            self.current_document_index = self.documents.len() - 1;
        }

        Ok(doc)
    }

    /// Get the currently active document
    pub fn current_document(&self) -> Option<&Document> {
        self.documents.get(self.current_document_index)
    }

    /// Get a mutable reference to the currently active document
    pub fn current_document_mut(&mut self) -> Option<&mut Document> {
        self.documents.get_mut(self.current_document_index)
    }

    /// Set the active document by index
    pub fn set_current_document(&mut self, index: usize) -> Result<()> {
        if index >= self.documents.len() {
            return Err(Error::Other(format!(
                "Document index {} out of bounds",
                index
            )));
        }
        self.current_document_index = index;
        self.modified_at = Utc::now();
        Ok(())
    }

    /// Get a document by ID
    pub fn get_document_by_id(&self, id: &str) -> Option<&Document> {
        self.documents.iter().find(|d| d.id == id)
    }

    /// Get a mutable document by ID
    pub fn get_document_by_id_mut(&mut self, id: &str) -> Option<&mut Document> {
        self.documents.iter_mut().find(|d| d.id == id)
    }

    /// Find the index of a document by ID
    pub fn find_document_index(&self, id: &str) -> Option<usize> {
        self.documents.iter().position(|d| d.id == id)
    }

    /// Get total number of documents
    pub fn document_count(&self) -> usize {
        self.documents.len()
    }

    /// Update the workspace name
    pub fn set_name(&mut self, name: impl Into<String>) {
        self.name = name.into();
        self.modified_at = Utc::now();
    }

    /// Get total number of blocks across all documents
    pub fn total_block_count(&self) -> usize {
        self.documents.iter().map(|d| d.block_count()).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_workspace_creation() {
        let ws = Workspace::new("My Workspace");
        assert_eq!(ws.name, "My Workspace");
        assert!(ws.documents.is_empty());
        assert_eq!(ws.document_count(), 0);
    }

    #[test]
    fn test_add_document() {
        let mut ws = Workspace::new("Test");
        let idx = ws.add_document_with_name("Doc 1");
        assert_eq!(idx, 0);
        assert_eq!(ws.document_count(), 1);
    }

    #[test]
    fn test_remove_document() {
        let mut ws = Workspace::new("Test");
        ws.add_document_with_name("Doc 1");
        ws.add_document_with_name("Doc 2");

        let removed = ws.remove_document(0).unwrap();
        assert_eq!(removed.name, "Doc 1");
        assert_eq!(ws.document_count(), 1);
    }

    #[test]
    fn test_current_document() {
        let mut ws = Workspace::new("Test");
        ws.add_document_with_name("Doc 1");
        ws.add_document_with_name("Doc 2");

        assert_eq!(ws.current_document().unwrap().name, "Doc 1");
        ws.set_current_document(1).unwrap();
        assert_eq!(ws.current_document().unwrap().name, "Doc 2");
    }

    #[test]
    fn test_total_block_count() {
        let mut ws = Workspace::new("Test");
        let mut doc1 = Document::new("Doc 1");
        doc1.add_block_with_language("javascript");
        doc1.add_block_with_language("python");

        let mut doc2 = Document::new("Doc 2");
        doc2.add_block_with_language("sql");

        ws.add_document(doc1);
        ws.add_document(doc2);

        assert_eq!(ws.total_block_count(), 3);
    }
}
