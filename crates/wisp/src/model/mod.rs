//! Application state and persistence orchestration.
//!
//! Dependencies: `wisp-core::{Block, Document, Workspace, Storage, Config}` and
//! `wisp-editor::Editor`. Core owns the on-disk format; this module keeps one editor
//! (including undo history and selection) per block and synchronizes it before storage.

mod editing;
mod language;
mod search;
mod session;
mod tabs;

pub use search::SearchResult;
pub use session::PersistentSession;

use crate::save::SaveToken;
use anyhow::{Context, Result};
use std::collections::{BTreeSet, HashMap, HashSet};
use wisp_core::{Block, Document, LanguageMode, Workspace};
use wisp_editor::{EditBatch, Editor, Selection};
use wisp_syntax::Detection;

/// The default first-run window size in logical pixels.
pub const DEFAULT_WINDOW_SIZE: (u32, u32) = (1100, 740);

/// Newline convention owned by the application model.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum LineEnding {
    /// Unix line feeds.
    #[default]
    Lf,
    /// Windows carriage-return/line-feed pairs.
    CrLf,
}

/// Application-wide indentation preference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IndentStyle {
    /// Insert a literal tab.
    Tabs,
    /// Insert this many spaces.
    Spaces(u8),
}

const MAX_DELETED_DOCUMENT_HISTORY: usize = 20;

/// Snapshot of a deleted note kept in memory for lightweight one-step undo.
#[derive(Debug, Clone)]
struct DeletedDocumentSnapshot {
    document: Document,
    workspace_index: usize,
    tab_position: Option<usize>,
    was_active: bool,
}

/// In-memory note and editor state.
///
/// Editors are keyed by stable block IDs so switching notes or blocks preserves each
/// block's cursor, selection, undo stack, and redo stack for the process lifetime.
pub struct AppModel {
    workspace: Workspace,
    editors: HashMap<String, Editor>,
    revision: u64,
    saved_revision: u64,
    block_revisions: HashMap<String, u64>,
    dirty_blocks: HashMap<String, u64>,
    dirty_documents: HashMap<String, u64>,
    dirty_document_ids: HashSet<String>,
    removed_block_ids: HashSet<String>,
    active_unsynced: bool,
    open_document_ids: Vec<String>,
    document_indices: HashMap<String, usize>,
    block_indices: HashMap<String, (usize, usize)>,
    closed_document_ids: Vec<String>,
    deleted_documents: Vec<DeletedDocumentSnapshot>,
    line_endings: HashMap<String, LineEnding>,
    content_revision: u64,
    search_revision: u64,
    search_query: String,
    search_results: Vec<SearchResult>,
    detected_languages: HashMap<String, Detection>,
    pending_language_detections: BTreeSet<String>,
    language_detection_revision: u64,
}

impl AppModel {
    /// Create application state around a workspace, adding only the minimum empty note
    /// or block needed to make it editable.
    pub fn from_workspace(mut workspace: Workspace) -> Result<Self> {
        let normalized = normalize_workspace(&mut workspace);
        let block = workspace
            .current_document()
            .and_then(Document::current_block)
            .context("workspace has no active block after normalization")?;
        let block_id = block.id.clone();
        let editor = Editor::from_block(block);
        let mut editors = HashMap::new();
        editors.insert(block_id, editor);
        let open_document_ids = workspace
            .documents
            .iter()
            .map(|document| document.id.clone())
            .collect();
        let document_indices = workspace
            .documents
            .iter()
            .enumerate()
            .map(|(index, document)| (document.id.clone(), index))
            .collect();
        let block_indices = workspace
            .documents
            .iter()
            .enumerate()
            .flat_map(|(document_index, document)| {
                document
                    .blocks
                    .iter()
                    .enumerate()
                    .map(move |(block_index, block)| {
                        (block.id.clone(), (document_index, block_index))
                    })
            })
            .collect();
        let line_endings = workspace
            .documents
            .iter()
            .flat_map(|document| &document.blocks)
            .map(|block| {
                (
                    block.id.clone(),
                    detect_line_ending(&block.content).unwrap_or(LineEnding::Lf),
                )
            })
            .collect();
        let pending_language_detections = workspace
            .current_document()
            .into_iter()
            .flat_map(|document| &document.blocks)
            .filter(|block| block.language_mode == LanguageMode::Auto)
            .map(|block| block.id.clone())
            .collect();
        let mut model = Self {
            workspace,
            editors,
            revision: 0,
            saved_revision: 0,
            block_revisions: HashMap::new(),
            dirty_blocks: HashMap::new(),
            dirty_documents: HashMap::new(),
            dirty_document_ids: HashSet::new(),
            removed_block_ids: HashSet::new(),
            active_unsynced: false,
            open_document_ids,
            document_indices,
            block_indices,
            closed_document_ids: Vec::new(),
            deleted_documents: Vec::new(),
            line_endings,
            content_revision: 0,
            search_revision: u64::MAX,
            search_query: String::new(),
            search_results: Vec::new(),
            detected_languages: HashMap::new(),
            pending_language_detections,
            language_detection_revision: 0,
        };
        if normalized {
            model.mark_all_dirty();
        }
        Ok(model)
    }

    /// Create the empty, useful first-run state: one untitled note with one Auto block.
    pub fn empty() -> Result<Self> {
        let mut workspace = Workspace::new("Notes");
        let mut document = Document::new("Untitled");
        document.add_block(Block::new_auto());
        workspace.add_document(document);
        let mut model = Self::from_workspace(workspace)?;
        model.mark_all_dirty();
        Ok(model)
    }

    /// Borrow the last-synchronized workspace without permitting index-map invalidation.
    pub fn workspace(&self) -> &Workspace {
        &self.workspace
    }

    /// Return the active editor.
    pub fn editor(&self) -> Result<&Editor> {
        let id = self.active_block_id()?;
        self.editors
            .get(id)
            .context("active block is missing its editor state")
    }

    /// Return the active editor mutably.
    pub fn editor_mut(&mut self) -> Result<&mut Editor> {
        let id = self.active_block_id()?.to_owned();
        self.editors
            .get_mut(&id)
            .context("active block is missing its editor state")
    }

    /// Whether content, ordering, or the current selection target needs persistence.
    pub fn is_dirty(&self) -> bool {
        self.revision != self.saved_revision
    }

    /// Monotonic Auto-block edit revision used to debounce derived detection.
    pub(crate) const fn language_detection_revision(&self) -> u64 {
        self.language_detection_revision
    }

    /// Synchronize the active editor's text into the active core block.
    pub fn sync_active_block(&mut self) -> Result<bool> {
        if !self.active_unsynced {
            return Ok(false);
        }
        let content = self.editor()?.get_content();
        let block = self
            .workspace
            .current_document_mut()
            .and_then(Document::current_block_mut)
            .context("workspace has no active block to synchronize")?;
        self.active_unsynced = false;
        if block.content == content {
            return Ok(false);
        }
        block.set_content(content);
        Ok(true)
    }

    /// Add and select a new empty note.
    pub fn new_document(&mut self) -> Result<usize> {
        self.sync_active_block()?;
        let number = self.workspace.document_count() + 1;
        let name = if number == 1 {
            "Untitled".to_owned()
        } else {
            format!("Untitled {number}")
        };
        let mut document = Document::new(name);
        let block_index = document.add_block(Block::new_auto());
        let block_id = document.blocks[block_index].id.clone();
        let document_id = document.id.clone();
        let index = self.workspace.add_document(document);
        self.document_indices.insert(document_id, index);
        self.block_indices.insert(block_id, (index, block_index));
        self.workspace
            .set_current_document(index)
            .context("failed to select the new note")?;
        self.ensure_current_editor()?;
        self.ensure_open_current();
        self.mark_content_changed()?;
        Ok(index)
    }

    /// Insert and select `block` at `index` in the active note.
    fn insert_block_at(&mut self, index: usize, block: Block) -> Result<usize> {
        self.sync_active_block()?;
        let document = self
            .workspace
            .current_document_mut()
            .context("workspace has no active note")?;
        let inserted = document.insert_block(index, block);
        document
            .set_current_block(inserted)
            .context("failed to select the new block")?;
        self.rebuild_indices();
        self.active_unsynced = false;
        self.ensure_current_editor()?;
        self.ensure_open_current();
        self.mark_content_changed()?;
        Ok(inserted)
    }

    /// Add and select a new empty block at the end of the active note.
    pub fn new_block(&mut self) -> Result<usize> {
        self.new_block_at_end()
    }

    /// Add and select a new empty block after the currently active block.
    pub fn new_block_after_current(&mut self) -> Result<usize> {
        let next_index = self
            .workspace
            .current_document()
            .context("workspace has no active note")?
            .current_block_index
            + 1;
        self.insert_block_at(next_index, Block::new_auto())
    }

    /// Add and select a new empty block before the currently active block.
    pub fn new_block_before_current(&mut self) -> Result<usize> {
        let current_index = self
            .workspace
            .current_document()
            .context("workspace has no active note")?
            .current_block_index;
        self.insert_block_at(current_index, Block::new_auto())
    }

    /// Add and select a new empty block at the start of the active note.
    pub fn new_block_at_start(&mut self) -> Result<usize> {
        self.insert_block_at(0, Block::new_auto())
    }

    /// Add and select a new empty block at the end of the active note.
    pub fn new_block_at_end(&mut self) -> Result<usize> {
        let len = self
            .workspace
            .current_document()
            .context("workspace has no active note")?
            .blocks
            .len();
        self.insert_block_at(len, Block::new_auto())
    }

    /// Add and select a new structured todo block at the end of the active note.
    pub fn new_todo_block(&mut self) -> Result<usize> {
        let len = self
            .workspace
            .current_document()
            .context("workspace has no active note")?
            .blocks
            .len();
        self.insert_block_at(len, Block::new(wisp_core::TODO_LANGUAGE_HINT))
    }

    /// Parse a structured todo list for `(document_index, block_index)` if that block uses
    /// the `"todo"` language mode.
    pub fn todo_list_for_block(
        &self,
        document_index: usize,
        block_index: usize,
    ) -> Option<wisp_core::TodoList> {
        let document = self.workspace.documents.get(document_index)?;
        let block = document.blocks.get(block_index)?;
        if !wisp_core::is_todo_language(&block.language) {
            return None;
        }
        let is_active = self.workspace.current_document_index == document_index
            && document.current_block_index == block_index;
        if is_active && self.active_unsynced {
            if let Ok(editor) = self.editor() {
                return Some(wisp_core::TodoList::from_storage_str(&editor.get_content()));
            }
        }
        Some(wisp_core::TodoList::from_storage_str(&block.content))
    }

    /// Mutate a structured todo block in the active document and mark it dirty for incremental save.
    pub fn mutate_todo_block<F>(&mut self, block_index: usize, mutate: F) -> Result<bool>
    where
        F: FnOnce(&mut wisp_core::TodoList) -> bool,
    {
        let current_block_index = self
            .workspace
            .current_document()
            .context("workspace has no active note")?
            .current_block_index;
        if current_block_index == block_index {
            self.sync_active_block()?;
        }
        let (block_id, raw_content) = {
            let block = self
                .workspace
                .current_document()
                .and_then(|doc| doc.blocks.get(block_index))
                .context("todo block index out of range")?;
            if !wisp_core::is_todo_language(&block.language) {
                return Ok(false);
            }
            (block.id.clone(), block.content.clone())
        };
        let mut list = wisp_core::TodoList::from_storage_str(&raw_content);
        if !mutate(&mut list) {
            return Ok(false);
        }
        let serialized = list.to_storage_string();
        let updated_editor = if let Some(block) = self
            .workspace
            .current_document_mut()
            .and_then(|doc| doc.blocks.get_mut(block_index))
        {
            block.set_content(&serialized);
            (current_block_index == block_index).then(|| Editor::from_block(block))
        } else {
            None
        };
        if let Some(editor) = updated_editor {
            self.editors.insert(block_id.clone(), editor);
            self.active_unsynced = false;
        } else {
            self.editors.remove(&block_id);
        }
        self.mark_metadata_changed();
        self.content_revision += 1;
        self.block_revisions.insert(block_id.clone(), self.revision);
        self.dirty_blocks.insert(block_id, self.revision);
        Ok(true)
    }

    /// Split the active block at the current cursor position. Content before the cursor
    /// stays in the original block; content after the cursor moves into a newly inserted
    /// block immediately below (inheriting language settings), with cursor at `(0, 0)`.
    pub fn split_current_block_at_cursor(&mut self) -> Result<usize> {
        self.sync_active_block()?;
        let cursor_char = {
            let editor = self.editor()?;
            editor.position_to_offset(editor.selection.end)
        };
        let (current_index, old_id, old_lang, old_mode, before, after) = {
            let document = self
                .workspace
                .current_document()
                .context("workspace has no active note")?;
            let index = document.current_block_index;
            let block = document
                .blocks
                .get(index)
                .context("active note has no current block")?;
            let byte_pos = block
                .content
                .char_indices()
                .nth(cursor_char)
                .map_or(block.content.len(), |(byte, _)| byte);
            let before = block.content[..byte_pos].to_owned();
            let raw_after = &block.content[byte_pos..];
            let after = raw_after
                .strip_prefix("\r\n")
                .or_else(|| raw_after.strip_prefix('\n'))
                .unwrap_or(raw_after)
                .to_owned();
            (
                index,
                block.id.clone(),
                block.language.clone(),
                block.language_mode,
                before,
                after,
            )
        };

        // Update original block with the prefix and mark it dirty for incremental saves.
        if let Some(block) = self
            .workspace
            .current_document_mut()
            .and_then(|doc| doc.blocks.get_mut(current_index))
        {
            block.set_content(before);
        }
        self.editors.remove(&old_id);
        self.mark_metadata_changed();
        self.block_revisions.insert(old_id.clone(), self.revision);
        self.dirty_blocks.insert(old_id.clone(), self.revision);
        if old_mode == LanguageMode::Auto {
            self.pending_language_detections.insert(old_id);
            self.language_detection_revision += 1;
        }

        let mut new_block = match old_mode {
            LanguageMode::Auto => Block::new_auto(),
            LanguageMode::Manual => Block::new(old_lang),
        };
        new_block.set_content(after);

        let inserted = self.insert_block_at(current_index + 1, new_block)?;
        self.editor_mut()?.move_cursor_to((0, 0));
        Ok(inserted)
    }

    /// Merge the active block into the immediately preceding block and delete the active
    /// block. Keeps the previous block's language and places the cursor at the join point.
    pub fn merge_current_block_with_previous(&mut self) -> Result<bool> {
        let current_index = {
            let Some(document) = self.workspace.current_document() else {
                return Ok(false);
            };
            document.current_block_index
        };
        if current_index == 0 {
            return Ok(false);
        }
        self.sync_active_block()?;

        let prev_index = current_index - 1;
        let (prev_id, prev_mode, merged_content, join_char_offset) = {
            let document = self
                .workspace
                .current_document()
                .context("workspace has no active note")?;
            let prev = &document.blocks[prev_index];
            let curr = &document.blocks[current_index];
            let prev_chars = prev.content.chars().count();
            let (merged, join_offset) = match (prev.content.is_empty(), curr.content.is_empty()) {
                (false, false) => (
                    format!("{}\n{}", prev.content, curr.content),
                    prev_chars + 1,
                ),
                (true, _) => (curr.content.clone(), 0),
                (false, true) => (prev.content.clone(), prev_chars),
            };
            (prev.id.clone(), prev.language_mode, merged, join_offset)
        };

        let removed = {
            let document = self
                .workspace
                .current_document_mut()
                .context("workspace has no active note")?;
            document.blocks[prev_index].set_content(merged_content);
            let removed = document
                .remove_block(current_index)
                .with_context(|| format!("failed to remove merged block {current_index}"))?;
            document
                .set_current_block(prev_index)
                .context("failed to select previous block after merge")?;
            removed
        };

        self.purge_block_state(&removed.id);
        self.removed_block_ids.insert(removed.id);
        self.editors.remove(&prev_id);
        self.rebuild_indices();
        self.active_unsynced = false;
        self.ensure_current_editor()?;
        let _ = self
            .editor_mut()?
            .set_selection_offsets(wisp_editor::CharSelection::cursor(join_char_offset));
        self.mark_content_changed()?;
        if prev_mode == LanguageMode::Auto {
            self.queue_active_language_detection();
        }
        Ok(true)
    }

    /// Delete a block in the active note. When only one block remains, clear
    /// its text (preserving undo) so the note always stays editable.
    pub fn delete_block(&mut self, index: usize) -> Result<bool> {
        let Some(document) = self.workspace.current_document() else {
            return Ok(false);
        };
        if index >= document.blocks.len() {
            return Ok(false);
        }
        if document.blocks.len() <= 1 {
            self.select_block(0)?;
            let is_empty = self.editor()?.get_content().is_empty();
            if is_empty {
                return Ok(false);
            }
            self.select_all()?;
            return self.backspace();
        }
        self.sync_active_block()?;
        let removed = self
            .workspace
            .current_document_mut()
            .context("workspace has no active note")?
            .remove_block(index)
            .with_context(|| format!("failed to remove block {index}"))?;
        self.purge_block_state(&removed.id);
        self.removed_block_ids.insert(removed.id);
        self.rebuild_indices();
        self.active_unsynced = false;
        self.ensure_current_editor()?;
        self.queue_active_language_detection();
        self.content_revision += 1;
        self.mark_metadata_changed();
        Ok(true)
    }

    /// Delete the currently selected block in the active note.
    pub fn delete_current_block(&mut self) -> Result<bool> {
        let Some(index) = self
            .workspace
            .current_document()
            .map(|document| document.current_block_index)
        else {
            return Ok(false);
        };
        self.delete_block(index)
    }

    /// Delete the active block when it is completely empty and the note has
    /// another block to fall back to.
    ///
    /// When `focus_previous` is true (Backspace), focus moves to the end of
    /// the preceding block when one exists; otherwise focus stays at the start
    /// of the next block (or the end of the preceding block if the deleted
    /// block was last).
    pub fn delete_empty_current_block(&mut self, focus_previous: bool) -> Result<bool> {
        let Some((current_index, block_count)) = self
            .workspace
            .current_document()
            .map(|document| (document.current_block_index, document.blocks.len()))
        else {
            return Ok(false);
        };
        if block_count <= 1 || self.editor()?.content.len_chars() != 0 {
            return Ok(false);
        }
        if !self.delete_block(current_index)? {
            return Ok(false);
        }
        let new_len = self
            .workspace
            .current_document()
            .map(|document| document.blocks.len())
            .unwrap_or(0);
        if new_len == 0 {
            return Ok(true);
        }
        if focus_previous && current_index > 0 {
            self.select_block(current_index - 1)?;
            self.move_doc_end(false)?;
        } else if current_index >= new_len {
            self.move_doc_end(false)?;
        } else {
            self.move_doc_start(false)?;
        }
        Ok(true)
    }

    /// Move a block within the active note from `from` to `to`, preserving active block
    /// identity and syncing any unsaved edits first.
    pub fn move_block(&mut self, from: usize, to: usize) -> Result<bool> {
        let Some(document) = self.workspace.current_document() else {
            return Ok(false);
        };
        if from >= document.blocks.len() || to >= document.blocks.len() || from == to {
            return Ok(false);
        }
        self.sync_active_block()?;
        let moved = self
            .workspace
            .current_document_mut()
            .context("workspace has no active note")?
            .move_block(from, to)
            .with_context(|| format!("failed to move block {from} -> {to}"))?;
        if moved {
            self.rebuild_indices();
            self.active_unsynced = false;
            self.ensure_current_editor()?;
            self.content_revision += 1;
            self.mark_metadata_changed();
        }
        Ok(moved)
    }

    /// Return the full up-to-date text of `block_index` in the active note
    /// (reading the live editor Rope when `block_index` is active).
    pub fn block_text(&self, block_index: usize) -> Result<Option<String>> {
        let Some(document) = self.workspace.current_document() else {
            return Ok(None);
        };
        if block_index >= document.blocks.len() {
            return Ok(None);
        }
        if block_index == document.current_block_index {
            return Ok(Some(self.editor()?.get_content()));
        }
        Ok(document
            .blocks
            .get(block_index)
            .map(|block| block.content.clone()))
    }

    /// Rename a note in the workspace.
    pub fn rename_document(&mut self, index: usize, name: impl Into<String>) -> Result<bool> {
        let trimmed = name.into().trim().to_owned();
        if trimmed.is_empty() {
            return Ok(false);
        }
        let Some(document) = self.workspace.documents.get_mut(index) else {
            return Ok(false);
        };
        if document.name == trimmed {
            return Ok(false);
        }
        let document_id = document.id.clone();
        document.set_name(trimmed);
        self.revision += 1;
        self.content_revision += 1;
        self.dirty_documents
            .insert(document_id.clone(), self.revision);
        self.dirty_document_ids.insert(document_id);
        Ok(true)
    }

    /// Delete a note and keep an in-memory snapshot for lightweight undo.
    pub fn delete_document(&mut self, index: usize) -> Result<Option<String>> {
        if index >= self.workspace.documents.len() {
            return Ok(None);
        }
        self.sync_active_block()?;
        let was_active = index == self.workspace.current_document_index;
        let removed_id = self.workspace.documents[index].id.clone();
        let tab_pos = self
            .open_document_ids
            .iter()
            .position(|open| open == &removed_id);
        let removed = self
            .workspace
            .remove_document(index)
            .with_context(|| format!("failed to delete note {index}"))?;
        let removed_name = removed.name.clone();
        self.open_document_ids.retain(|id| id != &removed.id);
        self.closed_document_ids.retain(|id| id != &removed.id);
        self.dirty_documents.remove(&removed.id);
        self.dirty_document_ids.remove(&removed.id);
        for block in &removed.blocks {
            self.purge_block_state(&block.id);
            self.removed_block_ids.insert(block.id.clone());
        }
        if self.deleted_documents.len() >= MAX_DELETED_DOCUMENT_HISTORY {
            self.deleted_documents.remove(0);
        }
        self.deleted_documents.push(DeletedDocumentSnapshot {
            document: removed,
            workspace_index: index,
            tab_position: tab_pos,
            was_active,
        });
        self.rebuild_indices();
        self.active_unsynced = false;
        if !self.workspace.documents.is_empty() {
            if let Some(pos) = tab_pos {
                if let Some(next_id) = self
                    .open_document_ids
                    .get(pos.min(self.open_document_ids.len().saturating_sub(1)))
                    .cloned()
                {
                    if let Some(&next_index) = self.document_indices.get(&next_id) {
                        self.workspace.current_document_index = next_index;
                    }
                }
            }
            if self.workspace.current_document_index >= self.workspace.documents.len() {
                self.workspace.current_document_index =
                    self.workspace.documents.len().saturating_sub(1);
            }
            if let Some(document) = self.workspace.current_document_mut() {
                if document.blocks.is_empty() {
                    document.add_block(Block::new_auto());
                    self.rebuild_indices();
                } else if document.current_block_index >= document.blocks.len() {
                    document.current_block_index = document.blocks.len().saturating_sub(1);
                }
            }
            self.ensure_current_editor()?;
            self.queue_current_document_auto_blocks();
        }
        self.revision += 1;
        self.content_revision += 1;
        Ok(Some(removed_name))
    }

    /// Whether at least one deleted note can be restored via undo.
    pub fn has_deleted_documents(&self) -> bool {
        !self.deleted_documents.is_empty()
    }

    /// Restore the most recently deleted note to its previous workspace and tab positions.
    pub fn undo_delete_document(&mut self) -> Result<Option<String>> {
        let Some(snapshot) = self.deleted_documents.pop() else {
            return Ok(None);
        };
        if !self.workspace.documents.is_empty() {
            self.sync_active_block()?;
        }
        let restored_name = snapshot.document.name.clone();
        let restored_id = snapshot.document.id.clone();
        let insert_at = snapshot.workspace_index.min(self.workspace.documents.len());
        self.revision += 1;
        self.content_revision += 1;
        let rev = self.revision;
        for block in &snapshot.document.blocks {
            self.removed_block_ids.remove(&block.id);
            self.dirty_blocks.insert(block.id.clone(), rev);
            self.block_revisions.insert(block.id.clone(), rev);
            self.line_endings.insert(
                block.id.clone(),
                detect_line_ending(&block.content).unwrap_or(LineEnding::Lf),
            );
        }
        self.dirty_documents.insert(restored_id.clone(), rev);
        self.dirty_document_ids.insert(restored_id.clone());
        self.workspace
            .documents
            .insert(insert_at, snapshot.document);
        if let Some(tab_pos) = snapshot.tab_position {
            let tab_at = tab_pos.min(self.open_document_ids.len());
            if !self.open_document_ids.contains(&restored_id) {
                self.open_document_ids.insert(tab_at, restored_id.clone());
            }
        } else if snapshot.was_active && !self.open_document_ids.contains(&restored_id) {
            self.open_document_ids.push(restored_id.clone());
        }
        self.rebuild_indices();
        self.workspace.current_document_index = insert_at;
        self.active_unsynced = false;
        self.ensure_current_editor()?;
        self.queue_current_document_auto_blocks();
        Ok(Some(restored_name))
    }

    /// Duplicate a note (all blocks, languages, and content) right after the source note.
    pub fn duplicate_document(&mut self, index: usize) -> Result<Option<usize>> {
        if index >= self.workspace.documents.len() {
            return Ok(None);
        }
        self.sync_active_block()?;
        let source = &self.workspace.documents[index];
        let source_id = source.id.clone();
        let mut copy = Document::new(format!("{} 副本", source.name));
        copy.blocks.clear();
        for src_block in &source.blocks {
            let mut block = match src_block.language_mode {
                LanguageMode::Auto => Block::new_auto(),
                LanguageMode::Manual => Block::new(&src_block.language),
            };
            block.content = src_block.content.clone();
            copy.blocks.push(block);
        }
        if copy.blocks.is_empty() {
            copy.blocks.push(Block::new_auto());
        }
        copy.current_block_index = source
            .current_block_index
            .min(copy.blocks.len().saturating_sub(1));

        let insert_at = (index + 1).min(self.workspace.documents.len());
        let copy_id = copy.id.clone();
        self.revision += 1;
        self.content_revision += 1;
        let rev = self.revision;
        for block in &copy.blocks {
            self.dirty_blocks.insert(block.id.clone(), rev);
            self.block_revisions.insert(block.id.clone(), rev);
            self.line_endings.insert(
                block.id.clone(),
                detect_line_ending(&block.content).unwrap_or(LineEnding::Lf),
            );
        }
        self.dirty_documents.insert(copy_id.clone(), rev);
        self.dirty_document_ids.insert(copy_id.clone());
        self.workspace.documents.insert(insert_at, copy);

        if let Some(tab_pos) = self
            .open_document_ids
            .iter()
            .position(|id| id == &source_id)
        {
            self.open_document_ids.insert(tab_pos + 1, copy_id);
        } else {
            self.open_document_ids.push(copy_id);
        }
        self.rebuild_indices();
        self.workspace.current_document_index = insert_at;
        self.active_unsynced = false;
        self.ensure_current_editor()?;
        self.queue_current_document_auto_blocks();
        Ok(Some(insert_at))
    }

    /// Move cursor up, crossing to the previous block's last line when at line 0.
    /// Returns `true` when the active block changed.
    pub fn move_up_across_blocks(&mut self) -> Result<bool> {
        let (is_cursor, line, column) = {
            let editor = self.editor()?;
            let (start, _) = editor.selection.range();
            (editor.selection.is_cursor(), start.0, start.1)
        };
        if !is_cursor || line > 0 {
            self.editor_mut()?.move_up();
            return Ok(false);
        }
        let current_block = self
            .workspace
            .current_document()
            .context("workspace has no active note")?
            .current_block_index;
        if current_block == 0 {
            return Ok(false);
        }
        self.select_block(current_block - 1)?;
        let last_line = self.editor()?.line_count().saturating_sub(1);
        self.editor_mut()?.move_cursor_to((last_line, column));
        Ok(true)
    }

    /// Move cursor down, crossing to the next block's first line when on the last line.
    /// Returns `true` when the active block changed.
    pub fn move_down_across_blocks(&mut self) -> Result<bool> {
        let (is_cursor, line, column, last_line) = {
            let editor = self.editor()?;
            let (_, end) = editor.selection.range();
            (
                editor.selection.is_cursor(),
                end.0,
                end.1,
                editor.line_count().saturating_sub(1),
            )
        };
        if !is_cursor || line < last_line {
            self.editor_mut()?.move_down();
            return Ok(false);
        }
        let (current_block, block_count) = {
            let document = self
                .workspace
                .current_document()
                .context("workspace has no active note")?;
            (document.current_block_index, document.blocks.len())
        };
        if current_block + 1 >= block_count {
            return Ok(false);
        }
        self.select_block(current_block + 1)?;
        self.editor_mut()?.move_cursor_to((0, column));
        Ok(true)
    }

    /// Move cursor left, crossing to the previous block's end when at `(0, 0)`.
    /// Returns `true` when the active block changed.
    pub fn move_left_across_blocks(&mut self) -> Result<bool> {
        let at_start = {
            let editor = self.editor()?;
            editor.selection.is_cursor() && editor.selection.end == (0, 0)
        };
        if !at_start {
            self.editor_mut()?.move_left();
            return Ok(false);
        }
        let current_block = self
            .workspace
            .current_document()
            .context("workspace has no active note")?
            .current_block_index;
        if current_block == 0 {
            return Ok(false);
        }
        self.select_block(current_block - 1)?;
        self.editor_mut()?.move_to_end();
        Ok(true)
    }

    /// Move cursor right, crossing to the next block's start when at the end of the block.
    /// Returns `true` when the active block changed.
    pub fn move_right_across_blocks(&mut self) -> Result<bool> {
        let before = {
            let editor = self.editor()?;
            (editor.selection.is_cursor(), editor.selection.end)
        };
        self.editor_mut()?.move_right();
        let after = self.editor()?.selection.end;
        if !before.0 || after != before.1 {
            return Ok(false);
        }
        let (current_block, block_count) = {
            let document = self
                .workspace
                .current_document()
                .context("workspace has no active note")?;
            (document.current_block_index, document.blocks.len())
        };
        if current_block + 1 >= block_count {
            return Ok(false);
        }
        self.select_block(current_block + 1)?;
        self.editor_mut()?.move_to_start();
        Ok(true)
    }

    /// Select a note and restore its active block's editor state.
    pub fn select_document(&mut self, index: usize) -> Result<bool> {
        if index == self.workspace.current_document_index {
            self.ensure_open_current();
            self.queue_current_document_auto_blocks();
            return Ok(false);
        }
        self.sync_active_block()?;
        self.workspace
            .set_current_document(index)
            .with_context(|| format!("failed to select note {index}"))?;
        let added_block = {
            let document = self
                .workspace
                .current_document_mut()
                .context("selected note is unavailable")?;
            let added = if document.blocks.is_empty() {
                let block_index = document.add_block(Block::new_auto());
                Some((document.blocks[block_index].id.clone(), block_index))
            } else {
                None
            };
            if document.current_block_index >= document.blocks.len() {
                document.current_block_index = document.blocks.len().saturating_sub(1);
            }
            added
        };
        if let Some((block_id, block_index)) = added_block {
            self.block_indices.insert(block_id, (index, block_index));
        }
        self.ensure_current_editor()?;
        self.ensure_open_current();
        self.queue_current_document_auto_blocks();
        self.mark_metadata_changed();
        Ok(true)
    }

    /// Select a block and restore its editor state.
    pub fn select_block(&mut self, index: usize) -> Result<bool> {
        let current = self
            .workspace
            .current_document()
            .context("workspace has no active note")?
            .current_block_index;
        if index == current {
            self.ensure_open_current();
            self.queue_active_language_detection();
            return Ok(false);
        }
        self.sync_active_block()?;
        self.workspace
            .current_document_mut()
            .context("workspace has no active note")?
            .set_current_block(index)
            .with_context(|| format!("failed to select block {index}"))?;
        self.ensure_current_editor()?;
        self.ensure_open_current();
        self.queue_active_language_detection();
        self.mark_metadata_changed();
        Ok(true)
    }

    /// Insert text into the active block.
    pub fn insert(&mut self, text: impl Into<String>) -> Result<bool> {
        let text = text.into();
        if text.is_empty() {
            return Ok(false);
        }
        self.editor_mut()?.insert(text);
        self.mark_content_changed()?;
        Ok(true)
    }

    /// Delete the character or selection before the cursor.
    pub fn backspace(&mut self) -> Result<bool> {
        let changed = self.editor_mut()?.backspace().is_some();
        if changed {
            self.mark_content_changed()?;
        }
        Ok(changed)
    }

    /// Delete the character or selection after the cursor.
    pub fn delete(&mut self) -> Result<bool> {
        let changed = self.editor_mut()?.delete().is_some();
        if changed {
            self.mark_content_changed()?;
        }
        Ok(changed)
    }

    /// Undo in the active block only.
    pub fn undo(&mut self) -> Result<bool> {
        let changed = self.editor_mut()?.undo();
        if changed {
            self.mark_content_changed()?;
        }
        Ok(changed)
    }

    /// Redo in the active block only.
    pub fn redo(&mut self) -> Result<bool> {
        let changed = self.editor_mut()?.redo();
        if changed {
            self.mark_content_changed()?;
        }
        Ok(changed)
    }

    /// Apply a formatter transaction only while its captured block snapshot is current.
    ///
    /// The formatter works on an immutable background snapshot. Block identity, model
    /// revision, and exact source text are checked again on the event-loop thread before
    /// the editor records the batch as one undoable operation.
    pub(crate) fn apply_format_batch(
        &mut self,
        block_id: &str,
        expected_revision: u64,
        expected_source: &str,
        batch: EditBatch,
    ) -> Result<bool> {
        if self.active_block_id()? != block_id
            || self.block_revision(block_id) != expected_revision
            || self.editor()?.get_content() != expected_source
        {
            return Ok(false);
        }
        self.editor_mut()?
            .apply_batch(batch)
            .context("formatter returned an invalid edit transaction")?;
        self.mark_content_changed()?;
        Ok(true)
    }

    /// Transform the active selection (keeping the result selected), or the full active block
    /// when the selection is collapsed, as a single undoable edit transaction.
    pub fn transform_selection_or_block<F>(&mut self, transform: F) -> Result<bool>
    where
        F: FnOnce(&str) -> Result<String>,
    {
        let (has_selection, before_selection, start, end, source) = {
            let editor = self.editor()?;
            let selection = editor.selection_offsets();
            let range = selection.range();
            if range.start != range.end {
                (
                    true,
                    selection,
                    range.start,
                    range.end,
                    editor.content.slice(range.start..range.end).to_string(),
                )
            } else {
                let len = editor.content.len_chars();
                (false, selection, 0, len, editor.get_content())
            }
        };

        let output = transform(&source)?;
        if output == source {
            return Ok(false);
        }

        let new_chars = output.chars().count();
        let next_selection = if has_selection {
            wisp_editor::CharSelection::new(start, start + new_chars)
        } else {
            wisp_editor::CharSelection::cursor(new_chars)
        };
        let batch = EditBatch::new(
            vec![wisp_editor::TextEdit {
                start,
                end,
                removed: source,
                inserted: output,
            }],
            before_selection,
            next_selection,
        );
        self.editor_mut()?
            .apply_batch(batch)
            .context("transform produced an invalid edit transaction")?;
        self.mark_content_changed()?;
        Ok(true)
    }

    /// Move the active editor cursor to a line and character column.
    pub fn move_cursor_to(&mut self, line: usize, column: usize) -> Result<()> {
        self.editor_mut()?.move_cursor_to((line, column));
        Ok(())
    }

    /// Current block's preferred newline; text conversion and subsequent Enter share it.
    pub fn line_ending(&self) -> LineEnding {
        self.active_block_id()
            .ok()
            .and_then(|id| self.line_endings.get(id))
            .copied()
            .unwrap_or(LineEnding::Lf)
    }

    /// Convert all line endings as one undoable edit, preserving logical selection.
    pub fn set_line_ending(&mut self, ending: LineEnding) -> Result<bool> {
        let old = self.editor()?.get_content();
        let lf = old.replace("\r\n", "\n");
        let converted = match ending {
            LineEnding::Lf => lf,
            LineEnding::CrLf => lf.replace('\n', "\r\n"),
        };
        let changed = converted != old;
        if changed {
            let selection = self.editor()?.selection;
            self.select_all()?;
            self.editor_mut()?.insert(converted);
            let editor = self.editor_mut()?;
            editor.move_cursor_to(selection.start);
            let start = editor.selection.start;
            editor.move_cursor_to(selection.end);
            editor.selection = Selection::new(start, editor.selection.start);
            self.mark_content_changed()?;
        }
        let id = self.active_block_id()?.to_owned();
        self.line_endings.insert(id, ending);
        Ok(changed)
    }

    /// Insert the configured newline sequence.
    pub fn insert_newline(&mut self) -> Result<bool> {
        self.insert(match self.line_ending() {
            LineEnding::Lf => "\n",
            LineEnding::CrLf => "\r\n",
        })
    }

    /// Resolve an open tab to its stable workspace document index in constant time.
    pub(crate) fn open_document_index(&self, tab: usize) -> Option<usize> {
        let id = self.open_document_ids.get(tab)?;
        self.document_indices.get(id).copied()
    }

    /// Whether the selected document currently has an open tab.
    pub(crate) fn active_document_is_open(&self) -> bool {
        self.workspace.current_document().is_some_and(|document| {
            self.open_document_ids
                .iter()
                .any(|open| open == &document.id)
        })
    }

    /// Presentation revision for a stable block identity.
    pub(crate) fn block_revision(&self, block_id: &str) -> u64 {
        self.block_revisions.get(block_id).copied().unwrap_or(0)
    }

    /// Whether a document has unacknowledged metadata or body changes.
    pub(crate) fn document_is_dirty(&self, document_id: &str) -> bool {
        self.dirty_document_ids.contains(document_id)
    }

    fn ensure_open_current(&mut self) {
        if let Some(document) = self.workspace.current_document() {
            if !self.open_document_ids.contains(&document.id) {
                self.open_document_ids.push(document.id.clone());
            }
            self.closed_document_ids.retain(|id| id != &document.id);
        }
    }

    fn mark_metadata_changed(&mut self) {
        self.revision += 1;
        if let Some(document) = self.workspace.current_document() {
            self.dirty_documents
                .insert(document.id.clone(), self.revision);
            self.dirty_document_ids.insert(document.id.clone());
        }
    }

    fn mark_content_changed(&mut self) -> Result<()> {
        self.mark_metadata_changed();
        self.content_revision += 1;
        let id = self.active_block_id()?.to_owned();
        self.block_revisions.insert(id.clone(), self.revision);
        self.dirty_blocks.insert(id.clone(), self.revision);
        if self
            .workspace
            .current_document()
            .and_then(Document::current_block)
            .is_some_and(|block| block.language_mode == LanguageMode::Auto)
        {
            self.pending_language_detections.insert(id);
            self.language_detection_revision += 1;
        }
        self.active_unsynced = true;
        self.refresh_line_ending()
    }

    fn mark_all_dirty(&mut self) {
        self.revision += 1;
        self.content_revision += 1;
        for document in &self.workspace.documents {
            self.dirty_documents
                .insert(document.id.clone(), self.revision);
            self.dirty_document_ids.insert(document.id.clone());
            for block in &document.blocks {
                self.dirty_blocks.insert(block.id.clone(), self.revision);
                self.block_revisions.insert(block.id.clone(), self.revision);
                if block.language_mode == LanguageMode::Auto {
                    self.pending_language_detections.insert(block.id.clone());
                }
            }
        }
    }

    fn refresh_line_ending(&mut self) -> Result<()> {
        // Rope indexes its lines. Inspect the first line's suffix instead of scanning
        // the whole block on each keystroke; preserve the preference if no LF remains.
        let editor = self.editor()?;
        let line = editor.content.line(0);
        let length = line.len_chars();
        let ending = (length > 0 && line.char(length - 1) == '\n').then(|| {
            if length > 1 && line.char(length - 2) == '\r' {
                LineEnding::CrLf
            } else {
                LineEnding::Lf
            }
        });
        if let Some(ending) = ending {
            let id = self.active_block_id()?.to_owned();
            self.line_endings.insert(id, ending);
        }
        Ok(())
    }

    fn purge_block_state(&mut self, block_id: &str) {
        self.editors.remove(block_id);
        self.block_revisions.remove(block_id);
        self.dirty_blocks.remove(block_id);
        self.line_endings.remove(block_id);
        self.detected_languages.remove(block_id);
        self.pending_language_detections.remove(block_id);
    }

    fn rebuild_indices(&mut self) {
        self.document_indices.clear();
        self.block_indices.clear();
        for (doc_index, document) in self.workspace.documents.iter().enumerate() {
            self.document_indices.insert(document.id.clone(), doc_index);
            for (block_index, block) in document.blocks.iter().enumerate() {
                self.block_indices
                    .insert(block.id.clone(), (doc_index, block_index));
            }
        }
    }

    fn acknowledge_save(&mut self, token: &SaveToken) {
        self.saved_revision = self.saved_revision.max(token.model_revision);
        self.dirty_blocks
            .retain(|id, revision| token.block_revisions.get(id) != Some(revision));
        self.dirty_documents
            .retain(|id, revision| token.document_revisions.get(id) != Some(revision));
        self.dirty_document_ids
            .retain(|id| self.dirty_documents.contains_key(id));
        self.removed_block_ids
            .retain(|id| !token.removed_block_ids.contains(id));
    }

    fn active_block_id(&self) -> Result<&str> {
        self.workspace
            .current_document()
            .and_then(Document::current_block)
            .map(|block| block.id.as_str())
            .context("workspace has no active block")
    }

    fn ensure_current_editor(&mut self) -> Result<()> {
        let block = self
            .workspace
            .current_document()
            .and_then(Document::current_block)
            .context("workspace has no active block")?;
        let id = block.id.clone();
        self.editors
            .entry(id)
            .or_insert_with(|| Editor::from_block(block));
        Ok(())
    }

    fn block_by_id(&self, id: &str) -> Option<&Block> {
        let &(document_index, block_index) = self.block_indices.get(id)?;
        self.workspace
            .documents
            .get(document_index)?
            .blocks
            .get(block_index)
    }
}

fn detect_line_ending(text: &str) -> Option<LineEnding> {
    text.find('\n').map(|index| {
        if index > 0 && text.as_bytes()[index - 1] == b'\r' {
            LineEnding::CrLf
        } else {
            LineEnding::Lf
        }
    })
}

fn normalize_workspace(workspace: &mut Workspace) -> bool {
    let mut changed = false;
    if workspace.documents.is_empty() {
        workspace.add_document(Document::new("Untitled"));
        changed = true;
    }
    if workspace.current_document_index >= workspace.documents.len() {
        workspace.current_document_index = workspace.documents.len().saturating_sub(1);
        changed = true;
    }
    for document in &mut workspace.documents {
        if document.blocks.is_empty() {
            document.add_block(Block::new_auto());
            changed = true;
        }
        if document.current_block_index >= document.blocks.len() {
            document.current_block_index = document.blocks.len().saturating_sub(1);
            changed = true;
        }
    }
    changed
}

fn position_to_offset(editor: &Editor, (line, column): (usize, usize)) -> usize {
    let line = line.min(editor.content.len_lines().saturating_sub(1));
    let line_start = editor.content.line_to_char(line);
    let line_len = editor.content.line(line).len_chars();
    (line_start + column.min(line_len)).min(editor.content.len_chars())
}
