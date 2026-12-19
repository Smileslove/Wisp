//! Storage layer for persisting documents and workspaces to disk

mod location;

use crate::block::{Block, LanguageMode};
use crate::document::Document;
use crate::error::{Error, Result};
use crate::workspace::Workspace;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use tempfile::NamedTempFile;

/// Metadata about a block (without the full content)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BlockMetadata {
    pub id: String,
    pub language: String,
    /// Persisted language-selection preference; legacy entries default to manual.
    #[serde(default)]
    pub language_mode: LanguageMode,
    pub file_name: String,
    pub created_at: String,
    pub modified_at: String,
    #[serde(default)]
    pub document_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct DocumentMetadata {
    id: String,
    name: String,
    #[serde(default)]
    current_block_index: usize,
    #[serde(default)]
    pinned: bool,
}

fn validate_single_component(id: &str) -> Result<()> {
    let path = Path::new(id);
    let valid = !id.is_empty()
        && id != "."
        && id != ".."
        && !id.contains(['/', '\\', '\0'])
        && path.file_name().and_then(|n| n.to_str()) == Some(id);
    if !valid {
        return Err(Error::InvalidPath(path.to_path_buf()));
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize)]
struct WorkspaceMetadata {
    id: String,
    name: String,
    created_at: String,
    modified_at: String,
    current_document_index: usize,
    documents: Vec<DocumentMetadata>,
}

#[derive(Debug, Clone)]
struct BlockContentSave {
    file_name: String,
    content: String,
}

/// An owned workspace snapshot ready to be written from another thread.
///
/// The snapshot contains complete workspace and block metadata, but clones the
/// text of only the block IDs passed to [`Storage::prepare_save`].
#[derive(Debug, Clone)]
pub struct WorkspaceSave {
    workspace_id: String,
    workspace_metadata: Vec<u8>,
    blocks_metadata: Vec<u8>,
    dirty_blocks: Vec<BlockContentSave>,
    removed_block_files: Vec<String>,
}

/// Statistics for one successfully written workspace snapshot.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SaveStats {
    /// Number of block content files replaced.
    pub blocks_written: usize,
    /// Total bytes written, including workspace and block metadata.
    pub bytes_written: usize,
}

/// Storage handler for Wisp data
#[derive(Debug, Clone)]
pub struct Storage {
    base_path: PathBuf,
}

pub(crate) fn atomic_write(path: &Path, content: &[u8]) -> Result<()> {
    atomic_write_with(path, content, |temporary, target| {
        temporary
            .persist(target)
            .map(|_| ())
            .map_err(|error| Error::Io(error.error))
    })
}

fn sync_file_tolerant(file: &std::fs::File) -> std::io::Result<()> {
    match file.sync_all() {
        Ok(()) => Ok(()),
        Err(error) if is_ignorable_sync_error(&error) => Ok(()),
        Err(error) => Err(error),
    }
}

/// Some external volumes, FUSE mounts, and network shares reject `fsync` with
/// `EINVAL` or `ENOTSUP`/`EOPNOTSUPP` even though writes and atomic renames
/// succeed. Treat only those unsupported-sync errors as non-fatal.
fn is_ignorable_sync_error(error: &std::io::Error) -> bool {
    if matches!(
        error.kind(),
        std::io::ErrorKind::Unsupported | std::io::ErrorKind::InvalidInput
    ) {
        return true;
    }
    #[cfg(unix)]
    {
        // EINVAL (22), ENOTSUP/EOPNOTSUPP (macOS: 45/102, Linux: 95)
        if matches!(error.raw_os_error(), Some(22 | 45 | 95 | 102)) {
            return true;
        }
    }
    false
}

fn atomic_write_with<F>(path: &Path, content: &[u8], persist: F) -> Result<()>
where
    F: FnOnce(NamedTempFile, &Path) -> Result<()>,
{
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut temporary = NamedTempFile::new_in(parent)?;
    temporary.write_all(content)?;
    temporary.flush()?;
    sync_file_tolerant(temporary.as_file())?;
    persist(temporary, path)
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

    /// Get Wisp's platform-local default storage path without creating it.
    pub fn default_path() -> Result<PathBuf> {
        location::default_path()
    }

    /// Create storage at Wisp's platform-local default location.
    #[allow(clippy::should_implement_trait)] // Resolving the data directory can fail, so this constructor is fallible.
    pub fn default() -> Result<Self> {
        let path = Self::default_path()?;
        Self::new(&path)
    }

    /// Prepare an owned save snapshot.
    ///
    /// `dirty_block_ids` is the exact set of block content files that must be
    /// replaced. Metadata for every document and block is always included. A
    /// requested ID that is absent from `workspace` returns
    /// [`Error::BlockNotFound`] so callers cannot silently lose a dirty edit.
    pub fn prepare_save(
        &self,
        workspace: &Workspace,
        dirty_block_ids: &HashSet<String>,
    ) -> Result<WorkspaceSave> {
        let empty = HashSet::new();
        self.prepare_save_with_removals(workspace, dirty_block_ids, &empty)
    }

    /// Prepare an owned save snapshot that also removes deleted block files
    /// after workspace and block metadata are updated.
    pub fn prepare_save_with_removals(
        &self,
        workspace: &Workspace,
        dirty_block_ids: &HashSet<String>,
        removed_block_ids: &HashSet<String>,
    ) -> Result<WorkspaceSave> {
        let workspace_metadata = WorkspaceMetadata {
            id: workspace.id.clone(),
            name: workspace.name.clone(),
            created_at: workspace.created_at.to_rfc3339(),
            modified_at: workspace.modified_at.to_rfc3339(),
            current_document_index: workspace.current_document_index,
            documents: workspace
                .documents
                .iter()
                .map(|document| DocumentMetadata {
                    id: document.id.clone(),
                    name: document.name.clone(),
                    current_block_index: document.current_block_index,
                    pinned: document.pinned,
                })
                .collect(),
        };

        let mut blocks_metadata = Vec::new();
        let mut dirty_blocks = Vec::with_capacity(dirty_block_ids.len());
        let mut missing_dirty_ids = dirty_block_ids.clone();

        for document in &workspace.documents {
            for block in &document.blocks {
                let file_name = format!("block_{}.txt", block.id);
                blocks_metadata.push(BlockMetadata {
                    id: block.id.clone(),
                    language: block.language.clone(),
                    language_mode: block.language_mode,
                    file_name: file_name.clone(),
                    created_at: block.created_at.to_rfc3339(),
                    modified_at: block.modified_at.to_rfc3339(),
                    document_id: Some(document.id.clone()),
                });

                if dirty_block_ids.contains(&block.id) {
                    dirty_blocks.push(BlockContentSave {
                        file_name,
                        content: block.content.clone(),
                    });
                    missing_dirty_ids.remove(&block.id);
                }
            }
        }

        if !missing_dirty_ids.is_empty() {
            let mut missing_dirty_ids = missing_dirty_ids.into_iter().collect::<Vec<_>>();
            missing_dirty_ids.sort();
            return Err(Error::BlockNotFound(missing_dirty_ids.remove(0)));
        }

        let live_block_ids: HashSet<&str> = workspace
            .documents
            .iter()
            .flat_map(|document| document.blocks.iter())
            .map(|block| block.id.as_str())
            .collect();
        let mut removed_block_files = removed_block_ids
            .iter()
            .filter(|id| !live_block_ids.contains(id.as_str()))
            .map(|id| format!("block_{id}.txt"))
            .collect::<Vec<_>>();
        removed_block_files.sort();

        Ok(WorkspaceSave {
            workspace_id: workspace.id.clone(),
            workspace_metadata: serde_json::to_vec_pretty(&workspace_metadata)?,
            blocks_metadata: serde_json::to_vec_pretty(&blocks_metadata)?,
            dirty_blocks,
            removed_block_files,
        })
    }

    /// Write a prepared snapshot using one atomic replacement per file.
    ///
    /// Block contents are written first, followed by `workspace.json` and then
    /// `blocks.json`. Atomic replacement prevents partially written individual
    /// files; this does not promise power-loss durability or a multi-file transaction.
    pub fn write_save(&self, save: &WorkspaceSave) -> Result<SaveStats> {
        validate_single_component(&save.workspace_id)?;
        let workspace_dir = self.base_path.join("workspaces").join(&save.workspace_id);
        std::fs::create_dir_all(&workspace_dir)?;

        let mut stats = SaveStats::default();
        for block in &save.dirty_blocks {
            let content = block.content.as_bytes();
            atomic_write(&workspace_dir.join(&block.file_name), content)?;
            stats.blocks_written += 1;
            stats.bytes_written += content.len();
        }

        atomic_write(
            &workspace_dir.join("workspace.json"),
            &save.workspace_metadata,
        )?;
        stats.bytes_written += save.workspace_metadata.len();

        atomic_write(&workspace_dir.join("blocks.json"), &save.blocks_metadata)?;
        stats.bytes_written += save.blocks_metadata.len();

        for file_name in &save.removed_block_files {
            let path = workspace_dir.join(file_name);
            match std::fs::remove_file(&path) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(Error::Io(error)),
            }
        }

        Ok(stats)
    }

    /// Save a workspace to disk, replacing every block content file.
    ///
    /// This compatibility API prepares all block IDs as dirty. Call
    /// [`Storage::prepare_save`] and [`Storage::write_save`] directly for an
    /// incremental save.
    pub fn save_workspace(&self, workspace: &Workspace) -> Result<()> {
        let dirty_block_ids = workspace
            .documents
            .iter()
            .flat_map(|document| document.blocks.iter())
            .map(|block| block.id.clone())
            .collect();
        let save = self.prepare_save(workspace, &dirty_block_ids)?;
        self.write_save(&save)?;
        Ok(())
    }

    /// Load a workspace from disk
    pub fn load_workspace(&self, workspace_id: &str) -> Result<Workspace> {
        validate_single_component(workspace_id)?;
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
        if let Some(ts) = metadata["created_at"]
            .as_str()
            .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
        {
            workspace.created_at = ts.with_timezone(&chrono::Utc);
        }
        if let Some(ts) = metadata["modified_at"]
            .as_str()
            .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
        {
            workspace.modified_at = ts.with_timezone(&chrono::Utc);
        }
        let has_document_metadata = metadata.get("documents").is_some();
        let document_metadata = match metadata.get("documents") {
            Some(value) => serde_json::from_value::<Vec<DocumentMetadata>>(value.clone())?,
            None => vec![DocumentMetadata {
                id: format!("{}_default_doc", workspace_id),
                name: "Default Document".to_string(),
                current_block_index: 0,
                pinned: false,
            }],
        };
        workspace.documents = document_metadata
            .iter()
            .map(|metadata| {
                let mut document = Document::with_id(metadata.id.clone(), metadata.name.clone());
                document.current_block_index = metadata.current_block_index;
                document.pinned = metadata.pinned;
                document
            })
            .collect();
        workspace.current_document_index = metadata["current_document_index"]
            .as_u64()
            .map_or(0, |index| index as usize);

        let blocks_path = ws_dir.join("blocks.json");
        if blocks_path.exists() {
            let blocks_content = std::fs::read_to_string(&blocks_path)?;
            let blocks_meta: Vec<BlockMetadata> = serde_json::from_str(&blocks_content)?;
            if workspace.documents.is_empty() && !blocks_meta.is_empty() && !has_document_metadata {
                workspace.documents.push(Document::with_id(
                    format!("{}_default_doc", workspace_id),
                    "Default Document",
                ));
            }

            for block_meta in blocks_meta {
                let file_path = Path::new(&block_meta.file_name);
                if file_path.file_name().and_then(|name| name.to_str())
                    != Some(&block_meta.file_name)
                {
                    return Err(Error::InvalidPath(file_path.to_path_buf()));
                }
                let block_path = ws_dir.join(file_path);
                let content = std::fs::read_to_string(&block_path)?;
                let document_index = match block_meta.document_id.as_deref() {
                    Some(document_id) => workspace
                        .documents
                        .iter()
                        .position(|document| document.id == document_id)
                        .ok_or_else(|| Error::DocumentNotFound(document_id.to_string()))?,
                    None => 0,
                };
                let document = workspace
                    .documents
                    .get_mut(document_index)
                    .ok_or_else(|| Error::DocumentNotFound(document_index.to_string()))?;
                let mut block = Block::with_id_and_language_mode(
                    block_meta.id,
                    block_meta.language,
                    block_meta.language_mode,
                );
                if let Ok(ts) = chrono::DateTime::parse_from_rfc3339(&block_meta.created_at) {
                    block.created_at = ts.with_timezone(&chrono::Utc);
                }
                if let Ok(ts) = chrono::DateTime::parse_from_rfc3339(&block_meta.modified_at) {
                    block.modified_at = ts.with_timezone(&chrono::Utc);
                }
                block.content = content;
                document.add_block(block);
            }
        }

        for document in &mut workspace.documents {
            if document.current_block_index >= document.blocks.len() {
                document.current_block_index = document.blocks.len().saturating_sub(1);
            }
        }
        if workspace.current_document_index >= workspace.documents.len() {
            workspace.current_document_index = workspace.documents.len().saturating_sub(1);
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
        validate_single_component(workspace_id)?;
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
        assert_eq!(block.language_mode, LanguageMode::Manual);
        assert_eq!(block.content, "console.log('hello');");

        Ok(())
    }

    #[test]
    fn test_save_and_load_auto_mode_preserves_persisted_language_hint() -> Result<()> {
        let temp_dir = TempDir::new()?;
        let storage = Storage::new(temp_dir.path())?;
        let mut workspace = Workspace::new("Workspace");
        let mut document = Document::new("Document");
        let mut block = Block::new("my-custom-language");
        block.enable_auto_language();
        document.add_block(block);
        workspace.add_document(document);

        storage.save_workspace(&workspace)?;

        let workspace_dir = storage.base_path().join("workspaces").join(&workspace.id);
        let metadata: Vec<BlockMetadata> =
            serde_json::from_slice(&std::fs::read(workspace_dir.join("blocks.json"))?)?;
        assert_eq!(metadata[0].language, "my-custom-language");
        assert_eq!(metadata[0].language_mode, LanguageMode::Auto);

        let loaded = storage.load_workspace(&workspace.id)?;
        let loaded_block = &loaded.documents[0].blocks[0];
        assert_eq!(loaded_block.language, "my-custom-language");
        assert_eq!(loaded_block.language_mode, LanguageMode::Auto);
        Ok(())
    }

    #[test]
    fn test_save_and_load_preserves_documents_and_selection() -> Result<()> {
        let temp_dir = TempDir::new()?;
        let storage = Storage::new(temp_dir.path())?;
        let mut workspace = Workspace::new("Workspace");
        let mut notes = Document::new("Quick notes");
        notes.add_block_with_language("text");
        let mut snippets = Document::new("Code snippets");
        snippets.add_block_with_language("text");
        snippets.add_block_with_language("rust");
        snippets.set_current_block(1)?;
        workspace.add_document(notes);
        workspace.add_document(snippets);
        workspace.set_current_document(1)?;

        storage.save_workspace(&workspace)?;
        let loaded = storage.load_workspace(&workspace.id)?;

        assert_eq!(
            loaded
                .documents
                .iter()
                .map(|doc| doc.name.as_str())
                .collect::<Vec<_>>(),
            vec!["Quick notes", "Code snippets"]
        );
        assert_eq!(loaded.current_document_index, 1);
        assert_eq!(loaded.current_document().unwrap().current_block_index, 1);
        assert_eq!(
            loaded
                .current_document()
                .unwrap()
                .current_block()
                .unwrap()
                .language,
            "rust"
        );
        Ok(())
    }

    #[test]
    fn test_load_legacy_workspace_without_document_metadata() -> Result<()> {
        let temp_dir = TempDir::new()?;
        let storage = Storage::new(temp_dir.path())?;
        let workspace_dir = storage.base_path().join("workspaces").join("legacy");
        std::fs::create_dir_all(&workspace_dir)?;
        std::fs::write(
            workspace_dir.join("workspace.json"),
            r#"{
  "id": "legacy",
  "name": "Legacy Workspace",
  "created_at": "2026-01-01T00:00:00Z",
  "modified_at": "2026-01-01T00:00:00Z"
}"#,
        )?;
        std::fs::write(workspace_dir.join("block_legacy-block.txt"), "legacy body")?;
        std::fs::write(
            workspace_dir.join("blocks.json"),
            r#"[
  {
    "id": "legacy-block",
    "language": "my-custom-language",
    "file_name": "block_legacy-block.txt",
    "created_at": "2026-01-01T00:00:00Z",
    "modified_at": "2026-01-01T00:00:00Z"
  }
]"#,
        )?;

        let loaded = storage.load_workspace("legacy")?;

        assert_eq!(loaded.name, "Legacy Workspace");
        assert_eq!(loaded.document_count(), 1);
        assert_eq!(loaded.documents[0].blocks[0].id, "legacy-block");
        assert_eq!(loaded.documents[0].blocks[0].language, "my-custom-language");
        assert_eq!(
            loaded.documents[0].blocks[0].language_mode,
            LanguageMode::Manual
        );
        assert_eq!(loaded.documents[0].blocks[0].content, "legacy body");

        storage.save_workspace(&loaded)?;
        let migrated: Vec<BlockMetadata> =
            serde_json::from_slice(&std::fs::read(workspace_dir.join("blocks.json"))?)?;
        assert_eq!(migrated[0].language, "my-custom-language");
        assert_eq!(migrated[0].language_mode, LanguageMode::Manual);
        Ok(())
    }

    #[test]
    fn test_incremental_save_writes_only_dirty_block_content() -> Result<()> {
        let temp_dir = TempDir::new()?;
        let storage = Storage::new(temp_dir.path())?;
        let mut workspace = Workspace::new("Workspace");
        let mut document = Document::new("Document");
        let mut dirty_block = Block::new("text");
        dirty_block.set_content("before dirty");
        let dirty_id = dirty_block.id.clone();
        let mut clean_block = Block::new("text");
        clean_block.set_content("keep me");
        let clean_id = clean_block.id.clone();
        document.add_block(dirty_block);
        document.add_block(clean_block);
        workspace.add_document(document);
        storage.save_workspace(&workspace)?;

        let workspace_dir = storage.base_path().join("workspaces").join(&workspace.id);
        let clean_path = workspace_dir.join(format!("block_{clean_id}.txt"));
        let clean_bytes = std::fs::read(&clean_path)?;
        let clean_modified = std::fs::metadata(&clean_path)?.modified()?;

        workspace.documents[0].blocks[0].set_content("after dirty");
        let save = storage.prepare_save(&workspace, &HashSet::from([dirty_id.clone()]))?;
        let stats = storage.write_save(&save)?;

        assert_eq!(stats.blocks_written, 1);
        assert!(stats.bytes_written >= "after dirty".len());
        assert_eq!(
            std::fs::read_to_string(workspace_dir.join(format!("block_{dirty_id}.txt")))?,
            "after dirty"
        );
        assert_eq!(std::fs::read(&clean_path)?, clean_bytes);
        assert_eq!(std::fs::metadata(&clean_path)?.modified()?, clean_modified);
        Ok(())
    }

    #[test]
    fn test_metadata_only_save_does_not_replace_block_content() -> Result<()> {
        let temp_dir = TempDir::new()?;
        let storage = Storage::new(temp_dir.path())?;
        let mut workspace = Workspace::new("Before");
        let mut document = Document::new("Document");
        let mut block = Block::new("text");
        block.set_content("unchanged body");
        let block_id = block.id.clone();
        document.add_block(block);
        workspace.add_document(document);
        storage.save_workspace(&workspace)?;

        let block_path = storage
            .base_path()
            .join("workspaces")
            .join(&workspace.id)
            .join(format!("block_{block_id}.txt"));
        let body_before = std::fs::read(&block_path)?;
        let modified_before = std::fs::metadata(&block_path)?.modified()?;

        workspace.set_name("After");
        let save = storage.prepare_save(&workspace, &HashSet::new())?;
        let stats = storage.write_save(&save)?;

        assert_eq!(stats.blocks_written, 0);
        assert_eq!(std::fs::read(&block_path)?, body_before);
        assert_eq!(std::fs::metadata(&block_path)?.modified()?, modified_before);
        assert_eq!(storage.load_workspace(&workspace.id)?.name, "After");
        Ok(())
    }

    #[test]
    fn test_prepare_save_rejects_missing_dirty_block() -> Result<()> {
        let temp_dir = TempDir::new()?;
        let storage = Storage::new(temp_dir.path())?;
        let workspace = Workspace::new("Workspace");

        let error = storage
            .prepare_save(&workspace, &HashSet::from(["missing".to_string()]))
            .unwrap_err();

        assert!(matches!(error, Error::BlockNotFound(id) if id == "missing"));
        Ok(())
    }

    #[test]
    fn test_atomic_write_failure_preserves_old_file_and_can_retry() -> Result<()> {
        let temp_dir = TempDir::new()?;
        let path = temp_dir.path().join("value.txt");
        std::fs::write(&path, "old")?;

        let error = atomic_write_with(&path, b"new", |temporary, _target| {
            drop(temporary);
            Err(Error::Other("injected write failure".to_string()))
        })
        .unwrap_err();

        assert!(matches!(error, Error::Other(message) if message == "injected write failure"));
        assert_eq!(std::fs::read_to_string(&path)?, "old");

        atomic_write(&path, b"new")?;
        assert_eq!(std::fs::read_to_string(&path)?, "new");
        Ok(())
    }

    #[test]
    fn test_workspace_save_is_send() {
        fn assert_send<T: Send>() {}
        assert_send::<WorkspaceSave>();
    }

    #[test]
    fn test_prepare_save_with_removals_deletes_only_unreferenced_block_files() -> Result<()> {
        let temp_dir = TempDir::new()?;
        let storage = Storage::new(temp_dir.path())?;

        let mut workspace = Workspace::new("Workspace");
        let mut doc = Document::new("Note");
        let mut kept = Block::new("text");
        kept.set_content("keep me");
        let mut removed = Block::new("text");
        removed.set_content("remove me");
        let kept_id = kept.id.clone();
        let removed_id = removed.id.clone();
        doc.add_block(kept);
        doc.add_block(removed);
        workspace.add_document(doc);
        storage.save_workspace(&workspace)?;

        let ws_dir = temp_dir.path().join("workspaces").join(&workspace.id);
        let kept_path = ws_dir.join(format!("block_{kept_id}.txt"));
        let removed_path = ws_dir.join(format!("block_{removed_id}.txt"));
        assert!(kept_path.exists());
        assert!(removed_path.exists());

        workspace.documents[0].remove_block(1)?;
        let removals = HashSet::from([
            kept_id.clone(),
            removed_id.clone(),
            "nonexistent-id".to_string(),
        ]);
        let save = storage.prepare_save_with_removals(&workspace, &HashSet::new(), &removals)?;
        storage.write_save(&save)?;

        assert!(kept_path.exists(), "live block file must never be removed");
        assert!(
            !removed_path.exists(),
            "deleted block file must be removed after metadata update"
        );
        let reloaded = storage.load_workspace(&workspace.id)?;
        assert_eq!(reloaded.documents[0].blocks.len(), 1);
        assert_eq!(reloaded.documents[0].blocks[0].content, "keep me");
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

    #[test]
    fn ignorable_sync_errors_tolerate_unsupported_volumes_only() {
        assert!(is_ignorable_sync_error(&std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "not supported"
        )));
        assert!(is_ignorable_sync_error(&std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "einval"
        )));
        assert!(!is_ignorable_sync_error(&std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "eacces"
        )));
        assert!(!is_ignorable_sync_error(&std::io::Error::other(
            "disk full"
        )));
    }
}
