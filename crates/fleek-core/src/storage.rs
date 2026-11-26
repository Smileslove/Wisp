//! Storage layer for persisting documents and workspaces to disk

use crate::block::Block;
use crate::document::Document;
use crate::error::{Error, Result};
use crate::workspace::Workspace;
use dirs::home_dir;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Metadata about a block (without the full content)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BlockMetadata {
    pub id: String,
    pub language: String,
    pub file_name: String,
    pub created_at: String,
    pub modified_at: String,
}

/// Storage handler for Fleek data
pub struct Storage {
    base_path: PathBuf,
}

impl Storage {
    /// Create a new storage handler with the given base path
    pub fn new(base_path: impl AsRef<Path>) -> Result<Self> {
        let path = base_path.as_ref().to_path_buf();

        // Ensure base directory exists
        if !path.exists() {
            std::fs::create_dir_all(&path)?;
        }

        // Create workspaces directory
        let workspaces_dir = path.join("workspaces");
        if !workspaces_dir.exists() {
            std::fs::create_dir_all(&workspaces_dir)?;
        }

        Ok(Self { base_path: path })
    }

    /// Get the default storage path (~/.fleek)
    pub fn default_path() -> Result<PathBuf> {
        let home = home_dir()
            .ok_or_else(|| Error::Other("Cannot determine home directory".to_string()))?;
        Ok(home.join(".fleek"))
    }

    /// Create storage at default location
    #[allow(clippy::should_implement_trait)] // Resolving the home directory can fail, so this constructor is fallible.
    pub fn default() -> Result<Self> {
        let path = Self::default_path()?;
        Self::new(path)
    }

    /// Save a workspace to disk
    pub fn save_workspace(&self, workspace: &Workspace) -> Result<()> {
        let ws_dir = self.base_path.join("workspaces").join(&workspace.id);
        std::fs::create_dir_all(&ws_dir)?;

        // Save workspace metadata
        let metadata = serde_json::json!({
            "id": workspace.id,
            "name": workspace.name,
            "created_at": workspace.created_at.to_rfc3339(),
            "modified_at": workspace.modified_at.to_rfc3339(),
        });
        let metadata_path = ws_dir.join("workspace.json");
        std::fs::write(&metadata_path, serde_json::to_string_pretty(&metadata)?)?;

        // Save blocks metadata and content
        let mut blocks_meta = Vec::new();
        for doc in &workspace.documents {
            for block in &doc.blocks {
                let block_file_name = format!("block_{}.txt", block.id);
                let block_path = ws_dir.join(&block_file_name);
                std::fs::write(&block_path, &block.content)?;

                blocks_meta.push(BlockMetadata {
                    id: block.id.clone(),
                    language: block.language.clone(),
                    file_name: block_file_name,
                    created_at: block.created_at.to_rfc3339(),
                    modified_at: block.modified_at.to_rfc3339(),
                });
            }
        }

        let blocks_path = ws_dir.join("blocks.json");
        std::fs::write(&blocks_path, serde_json::to_string_pretty(&blocks_meta)?)?;

        Ok(())
    }

    /// Load a workspace from disk
    pub fn load_workspace(&self, workspace_id: &str) -> Result<Workspace> {
        let ws_dir = self.base_path.join("workspaces").join(workspace_id);

        if !ws_dir.exists() {
            return Err(Error::WorkspaceNotFound(workspace_id.to_string()));
        }

        // Load workspace metadata
        let metadata_path = ws_dir.join("workspace.json");
        let metadata_content = std::fs::read_to_string(&metadata_path)?;
        let metadata: serde_json::Value = serde_json::from_str(&metadata_content)?;

        let name = metadata["name"]
            .as_str()
            .ok_or_else(|| Error::ConfigError("Invalid workspace name".to_string()))?;

        let mut workspace = Workspace::with_id(workspace_id.to_string(), name);

        // Load blocks metadata
        let blocks_path = ws_dir.join("blocks.json");
        if blocks_path.exists() {
            let blocks_content = std::fs::read_to_string(&blocks_path)?;
            let blocks_meta: Vec<BlockMetadata> = serde_json::from_str(&blocks_content)?;

            // Create a single document with all blocks
            let mut doc =
                Document::with_id(format!("{}_default_doc", workspace_id), "Default Document");

            for block_meta in blocks_meta {
                let block_path = ws_dir.join(&block_meta.file_name);
                let content = std::fs::read_to_string(&block_path)?;

                let mut block = Block::with_id(block_meta.id, block_meta.language);
                block.content = content;
                doc.add_block(block);
            }

            workspace.add_document(doc);
        }

        Ok(workspace)
    }

    /// List all workspace IDs
    pub fn list_workspaces(&self) -> Result<Vec<String>> {
        let workspaces_dir = self.base_path.join("workspaces");

        if !workspaces_dir.exists() {
            return Ok(Vec::new());
        }

        let mut workspace_ids = Vec::new();
        for entry in std::fs::read_dir(workspaces_dir)? {
            let entry = entry?;
            let path = entry.path();
            if path.is_dir() {
                if let Some(name) = path.file_name() {
                    if let Some(id) = name.to_str() {
                        workspace_ids.push(id.to_string());
                    }
                }
            }
        }

        Ok(workspace_ids)
    }

    /// Delete a workspace
    pub fn delete_workspace(&self, workspace_id: &str) -> Result<()> {
        let ws_dir = self.base_path.join("workspaces").join(workspace_id);

        if ws_dir.exists() {
            std::fs::remove_dir_all(&ws_dir)?;
        }

        Ok(())
    }

    /// Get the base storage path
    pub fn base_path(&self) -> &Path {
        &self.base_path
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn test_storage_creation() -> Result<()> {
        let temp_dir = TempDir::new()?;
        let storage = Storage::new(temp_dir.path())?;

        assert!(storage.base_path().exists());
        assert!(storage.base_path().join("workspaces").exists());

        Ok(())
    }

    #[test]
    fn test_save_and_load_workspace() -> Result<()> {
        let temp_dir = TempDir::new()?;
        let storage = Storage::new(temp_dir.path())?;

        // Create and save a workspace
        let mut workspace = Workspace::new("Test Workspace");
        let mut doc = Document::new("Test Doc");
        let mut block = Block::new("javascript");
        block.set_content("console.log('hello');");
        doc.add_block(block);
        workspace.add_document(doc);

        storage.save_workspace(&workspace)?;

        // Load the workspace back
        let loaded = storage.load_workspace(&workspace.id)?;
        assert_eq!(loaded.name, "Test Workspace");
        assert_eq!(loaded.document_count(), 1);

        let doc = loaded.current_document().unwrap();
        assert_eq!(doc.block_count(), 1);

        let block = doc.current_block().unwrap();
        assert_eq!(block.language, "javascript");
        assert_eq!(block.content, "console.log('hello');");

        Ok(())
    }

    #[test]
    fn test_list_workspaces() -> Result<()> {
        let temp_dir = TempDir::new()?;
        let storage = Storage::new(temp_dir.path())?;

        // Create multiple workspaces
        let ws1 = Workspace::new("Workspace 1");
        let ws2 = Workspace::new("Workspace 2");

        storage.save_workspace(&ws1)?;
        storage.save_workspace(&ws2)?;

        let workspaces = storage.list_workspaces()?;
        assert_eq!(workspaces.len(), 2);
        assert!(workspaces.contains(&ws1.id));
        assert!(workspaces.contains(&ws2.id));

        Ok(())
    }
}
