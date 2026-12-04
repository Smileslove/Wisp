//! Application state and persistence orchestration.
//!
//! Dependencies: `jotray-core::{Block, Document, Workspace, Storage, Config}` and
//! `jotray-editor::Editor`. Core owns the on-disk format; this module keeps one editor
//! (including undo history and selection) per block and synchronizes it before storage.

use crate::save::{PendingSave, SaveCompletion, SaveToken};
use anyhow::{Context, Result};
use jotray_core::{Block, Config, Document, Error as CoreError, LanguageMode, Storage, Workspace};
use jotray_editor::{EditBatch, Editor, Selection};
use jotray_syntax::{detect_content, Detection, Language, DETECTION_MAX_BYTES};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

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

/// One cached, literal workspace search match.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchResult {
    /// Workspace document index containing the match.
    pub document_index: usize,
    /// Block index within the document.
    pub block_index: usize,
    /// Zero-based line index.
    pub line: usize,
    /// Zero-based Unicode-scalar column.
    pub column: usize,
    /// Bounded, single-line preview around the match.
    pub preview: String,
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

    /// Whether at least one automatic block is waiting for content detection.
    pub(crate) fn has_pending_language_detection(&self) -> bool {
        !self.pending_language_detections.is_empty()
    }

    /// Resolve a bounded number of queued Auto blocks on the caller's idle tick.
    ///
    /// Detection is derived presentation state: this never marks metadata or body
    /// content dirty. Returns whether an effective language changed.
    pub(crate) fn refresh_language_detections(&mut self, limit: usize) -> bool {
        if limit == 0 {
            return false;
        }
        let active_id = self.active_block_id().ok().map(str::to_owned);
        let mut ids = Vec::with_capacity(limit);
        if let Some(active_id) = active_id
            .as_ref()
            .filter(|id| self.pending_language_detections.remove(*id))
        {
            ids.push(active_id.clone());
        }
        while ids.len() < limit {
            let Some(id) = self.pending_language_detections.pop_first() else {
                break;
            };
            ids.push(id);
        }
        let mut changed = false;

        for id in ids {
            let auto = self
                .block_by_id(&id)
                .is_some_and(|block| block.language_mode == LanguageMode::Auto);
            if !auto {
                self.detected_languages.remove(&id);
                continue;
            }

            let detection = if active_id.as_deref() == Some(id.as_str()) {
                self.editors.get(&id).map_or_else(
                    || {
                        self.block_by_id(&id).map_or_else(
                            || detect_content(""),
                            |block| detect_content(&block.content),
                        )
                    },
                    |editor| detect_content(&language_detection_sample(editor)),
                )
            } else {
                self.block_by_id(&id).map_or_else(
                    || detect_content(""),
                    |block| detect_content(&block.content),
                )
            };
            let previous = self.detected_languages.insert(id, detection);
            let previous_language = previous.map_or(Language::Text, |value| value.language);
            changed |= previous_language != detection.language;
        }

        changed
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

    /// Add and select a block in the active note.
    pub fn new_block(&mut self) -> Result<usize> {
        self.sync_active_block()?;
        let document_index = self.workspace.current_document_index;
        let document = self
            .workspace
            .current_document_mut()
            .context("workspace has no active note")?;
        let index = document.add_block(Block::new_auto());
        let block_id = document.blocks[index].id.clone();
        document
            .set_current_block(index)
            .context("failed to select the new block")?;
        self.block_indices.insert(block_id, (document_index, index));
        self.ensure_current_editor()?;
        self.ensure_open_current();
        self.mark_content_changed()?;
        Ok(index)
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

    /// Permanently delete a note and schedule removal of its block files.
    pub fn delete_document(&mut self, index: usize) -> Result<bool> {
        if index >= self.workspace.documents.len() {
            return Ok(false);
        }
        self.sync_active_block()?;
        let removed_id = self.workspace.documents[index].id.clone();
        let tab_pos = self
            .open_document_ids
            .iter()
            .position(|open| open == &removed_id);
        let removed = self
            .workspace
            .remove_document(index)
            .with_context(|| format!("failed to delete note {index}"))?;
        self.open_document_ids.retain(|id| id != &removed.id);
        self.closed_document_ids.retain(|id| id != &removed.id);
        self.dirty_documents.remove(&removed.id);
        self.dirty_document_ids.remove(&removed.id);
        for block in &removed.blocks {
            self.purge_block_state(&block.id);
            self.removed_block_ids.insert(block.id.clone());
        }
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
        Ok(true)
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
            jotray_editor::CharSelection::new(start, start + new_chars)
        } else {
            jotray_editor::CharSelection::cursor(new_chars)
        };
        let batch = EditBatch::new(
            vec![jotray_editor::TextEdit {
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

    /// Extend the active editor selection's head to a line and character column.
    pub fn extend_selection_to(&mut self, line: usize, column: usize) -> Result<()> {
        self.editor_mut()?.extend_selection_to((line, column));
        Ok(())
    }

    /// Select the word at `(line, column)` and return its `(start, end)` character offsets.
    pub fn select_word_at(&mut self, line: usize, column: usize) -> Result<(usize, usize)> {
        Ok(self.editor_mut()?.select_word_at((line, column)))
    }

    /// Select the entire logical line and return its `(start, end)` character offsets.
    pub fn select_line_at(&mut self, line: usize) -> Result<(usize, usize)> {
        Ok(self.editor_mut()?.select_line_at(line))
    }

    /// Update a character-level drag selection from `anchor_offset` to `(line, column)`.
    pub fn drag_select_chars(
        &mut self,
        anchor_offset: usize,
        line: usize,
        column: usize,
    ) -> Result<()> {
        let editor = self.editor_mut()?;
        let head = editor.position_to_offset((line, column));
        let len = editor.content.len_chars();
        let _ = editor.set_selection_offsets(jotray_editor::CharSelection::new(
            anchor_offset.min(len),
            head.min(len),
        ));
        Ok(())
    }

    /// Update a word-level drag selection anchored on `origin` `(start, end)` offsets.
    pub fn drag_select_words(
        &mut self,
        origin: (usize, usize),
        line: usize,
        column: usize,
    ) -> Result<()> {
        let editor = self.editor_mut()?;
        let pos = editor.position_to_offset((line, column));
        let (word_start, word_end) = editor.word_range_at((line, column));
        let len = editor.content.len_chars();
        let (anchor, head) = if pos < origin.0 {
            (origin.1.min(len), word_start.min(len))
        } else {
            (origin.0.min(len), word_end.min(len))
        };
        let _ = editor.set_selection_offsets(jotray_editor::CharSelection::new(anchor, head));
        Ok(())
    }

    /// Update a line-level drag selection anchored on `anchor_line` to `line`.
    pub fn drag_select_lines(&mut self, anchor_line: usize, line: usize) -> Result<()> {
        let editor = self.editor_mut()?;
        let (anchor_start, anchor_end) = editor.line_span_offsets(anchor_line);
        let (target_start, target_end) = editor.line_span_offsets(line);
        let (anchor, head) = if line < anchor_line {
            (anchor_end, target_start)
        } else {
            (anchor_start, target_end)
        };
        let _ = editor.set_selection_offsets(jotray_editor::CharSelection::new(anchor, head));
        Ok(())
    }

    /// Move left by grapheme or word, optionally extending selection. Crosses to previous
    /// block when moving by single grapheme without extending from `(0, 0)`.
    pub fn move_left_ext(&mut self, word: bool, extend: bool) -> Result<bool> {
        if !word && !extend {
            return self.move_left_across_blocks();
        }
        self.editor_mut()?.move_left_ext(word, extend);
        Ok(false)
    }

    /// Move right by grapheme or word, optionally extending selection. Crosses to next
    /// block when moving by single grapheme without extending from block end.
    pub fn move_right_ext(&mut self, word: bool, extend: bool) -> Result<bool> {
        if !word && !extend {
            return self.move_right_across_blocks();
        }
        self.editor_mut()?.move_right_ext(word, extend);
        Ok(false)
    }

    /// Move vertically by `delta` lines, optionally extending selection. Single-line non-extending
    /// moves cross adjacent blocks when already on the first/last line.
    pub fn move_vertical_ext(
        &mut self,
        delta: isize,
        extend: bool,
        tab_width: usize,
    ) -> Result<bool> {
        if !extend && delta == -1 {
            return self.move_up_across_blocks();
        }
        if !extend && delta == 1 {
            return self.move_down_across_blocks();
        }
        self.editor_mut()?
            .move_vertical_by(delta, extend, tab_width);
        Ok(false)
    }

    /// Move to the first non-whitespace character of the line (or column 0 if already there).
    pub fn move_smart_home(&mut self, extend: bool) -> Result<()> {
        self.editor_mut()?.move_smart_home(extend);
        Ok(())
    }

    /// Move to column 0 of the active line.
    pub fn move_line_start(&mut self, extend: bool) -> Result<()> {
        self.editor_mut()?.move_line_start(extend);
        Ok(())
    }

    /// Move to the end of the active line.
    pub fn move_line_end(&mut self, extend: bool) -> Result<()> {
        self.editor_mut()?.move_line_end(extend);
        Ok(())
    }

    /// Move to the start of the active block.
    pub fn move_doc_start(&mut self, extend: bool) -> Result<()> {
        self.editor_mut()?.move_doc_start(extend);
        Ok(())
    }

    /// Move to the end of the active block.
    pub fn move_doc_end(&mut self, extend: bool) -> Result<()> {
        self.editor_mut()?.move_doc_end(extend);
        Ok(())
    }

    /// Insert user-typed text with auto-pairing, selection wrapping, and closing-delimiter skip.
    pub fn insert_typed(&mut self, text: &str) -> Result<bool> {
        let changed = self.editor_mut()?.insert_typed(text);
        if changed {
            self.mark_content_changed()?;
        }
        Ok(changed)
    }

    /// Smart backspace: deletes empty bracket/quote pairs together and aligns space indents.
    pub fn backspace_smart(&mut self, indent_spaces: u8) -> Result<bool> {
        let changed = self.editor_mut()?.backspace_smart(indent_spaces);
        if changed {
            self.mark_content_changed()?;
        }
        Ok(changed)
    }

    /// Delete selection or the previous word before the cursor.
    pub fn backspace_word(&mut self, indent_spaces: u8) -> Result<bool> {
        let changed = self.editor_mut()?.backspace_word(indent_spaces);
        if changed {
            self.mark_content_changed()?;
        }
        Ok(changed)
    }

    /// Delete selection or the next word after the cursor.
    pub fn delete_word(&mut self) -> Result<bool> {
        let changed = self.editor_mut()?.delete_word();
        if changed {
            self.mark_content_changed()?;
        }
        Ok(changed)
    }

    /// Delete from cursor to start of the current line (or active selection).
    pub fn delete_to_line_start(&mut self) -> Result<bool> {
        let changed = self.editor_mut()?.delete_to_line_start();
        if changed {
            self.mark_content_changed()?;
        }
        Ok(changed)
    }

    /// Delete from cursor to end of the current line (or active selection).
    pub fn delete_to_line_end(&mut self) -> Result<bool> {
        let changed = self.editor_mut()?.delete_to_line_end();
        if changed {
            self.mark_content_changed()?;
        }
        Ok(changed)
    }

    /// Insert a newline that preserves/expands indentation according to the active line.
    pub fn insert_smart_newline(&mut self, indent_spaces: u8) -> Result<bool> {
        let line_ending = match self.line_ending() {
            LineEnding::Lf => "\n",
            LineEnding::CrLf => "\r\n",
        };
        let changed = self
            .editor_mut()?
            .insert_smart_newline(line_ending, indent_spaces);
        if changed {
            self.mark_content_changed()?;
        }
        Ok(changed)
    }

    /// Indent the cursor or all lines touched by a multi-line selection.
    pub fn indent_selection(&mut self, indent_spaces: u8) -> Result<bool> {
        let changed = self.editor_mut()?.indent_selection(indent_spaces);
        if changed {
            self.mark_content_changed()?;
        }
        Ok(changed)
    }

    /// Outdent all lines touched by the current selection.
    pub fn outdent_selection(&mut self, indent_spaces: u8) -> Result<bool> {
        let changed = self.editor_mut()?.outdent_selection(indent_spaces);
        if changed {
            self.mark_content_changed()?;
        }
        Ok(changed)
    }

    /// Delete the current line or all lines covered by the selection.
    pub fn delete_lines(&mut self) -> Result<bool> {
        let changed = self.editor_mut()?.delete_lines();
        if changed {
            self.mark_content_changed()?;
        }
        Ok(changed)
    }

    /// Swap the current line(s) with the line above (`down == false`) or below.
    pub fn move_lines(&mut self, down: bool) -> Result<bool> {
        let changed = self.editor_mut()?.move_lines(down);
        if changed {
            self.mark_content_changed()?;
        }
        Ok(changed)
    }

    /// Duplicate the current line(s) above (`down == false`) or below.
    pub fn copy_lines(&mut self, down: bool, indent_spaces: u8) -> Result<bool> {
        let line_ending = match self.line_ending() {
            LineEnding::Lf => "\n",
            LineEnding::CrLf => "\r\n",
        };
        let changed = self
            .editor_mut()?
            .copy_lines(down, line_ending, indent_spaces);
        if changed {
            self.mark_content_changed()?;
        }
        Ok(changed)
    }

    /// Insert whole-line clipboard text above the current line.
    pub fn insert_lines_above(&mut self, lines: &str) -> Result<bool> {
        let changed = self.editor_mut()?.insert_lines_above(lines);
        if changed {
            self.mark_content_changed()?;
        }
        Ok(changed)
    }

    /// Return `(text, whole_line)` for copying: the active selection if non-empty, or the
    /// complete current line when only a caret is present.
    pub fn copy_selection_or_line(&self) -> Result<Option<(String, bool)>> {
        if let Some(selected) = self.selected_text()? {
            return Ok(Some((selected, false)));
        }
        let editor = self.editor()?;
        if editor.content.len_chars() == 0 {
            return Ok(None);
        }
        Ok(Some((editor.current_line_text(), true)))
    }

    /// Cut and return `(text, whole_line)`: removes the active selection if non-empty, or
    /// removes the complete current line when only a caret is present.
    pub fn cut_selection_or_line(&mut self) -> Result<Option<(String, bool)>> {
        if let Some(selected) = self.cut_selection()? {
            return Ok(Some((selected, false)));
        }
        let line_text = {
            let editor = self.editor()?;
            if editor.content.len_chars() == 0 {
                return Ok(None);
            }
            editor.current_line_text()
        };
        if self.delete_lines()? {
            Ok(Some((line_text, true)))
        } else {
            Ok(None)
        }
    }

    /// Find all non-overlapping `(start_char, end_char)` matches of `query` in the active block.
    pub fn find_matches_in_active_block(
        &self,
        query: &str,
        case_sensitive: bool,
    ) -> Result<Vec<(usize, usize)>> {
        if query.is_empty() {
            return Ok(Vec::new());
        }
        let editor = self.editor()?;
        let text = editor.get_content();
        Ok(find_char_matches(&text, query, case_sensitive))
    }

    /// Count matches in the active block and select the next (`forward == true`) or previous
    /// match relative to the current selection. Returns `(total_matches, current_0based_index)`.
    pub fn find_in_active_block(
        &mut self,
        query: &str,
        case_sensitive: bool,
        forward: bool,
        include_current: bool,
    ) -> Result<(usize, Option<usize>)> {
        let matches = self.find_matches_in_active_block(query, case_sensitive)?;
        if matches.is_empty() {
            return Ok((0, None));
        }
        let sel = self.editor()?.selection_offsets();
        let (sel_start, sel_end) = (sel.range().start, sel.range().end);
        let chosen = if forward {
            let start_after = if include_current { sel_start } else { sel_end };
            matches
                .iter()
                .position(|&(s, _)| s >= start_after)
                .unwrap_or(0)
        } else {
            let before = if include_current { sel_end } else { sel_start };
            matches
                .iter()
                .rposition(|&(s, _)| s < before)
                .unwrap_or(matches.len() - 1)
        };
        let (from, to) = matches[chosen];
        let _ = self
            .editor_mut()?
            .set_selection_offsets(jotray_editor::CharSelection::new(from, to));
        Ok((matches.len(), Some(chosen)))
    }

    /// Replace the currently selected match (if it matches `query`) with `replacement`, then
    /// advance to the next match. Returns `(replaced, total_matches, current_0based_index)`.
    pub fn replace_current_match(
        &mut self,
        query: &str,
        replacement: &str,
        case_sensitive: bool,
    ) -> Result<(bool, usize, Option<usize>)> {
        if query.is_empty() {
            return Ok((false, 0, None));
        }
        let selected_matches = self
            .selected_text()?
            .is_some_and(|sel| text_equals(&sel, query, case_sensitive));
        let replaced = if selected_matches {
            let editor = self.editor_mut()?;
            let before = editor.selection_offsets();
            let range = before.range();
            let removed = editor.content.slice(range.clone()).to_string();
            let after =
                jotray_editor::CharSelection::cursor(range.start + replacement.chars().count());
            let batch = jotray_editor::EditBatch::new(
                vec![jotray_editor::TextEdit::new(range, removed, replacement)],
                before,
                after,
            );
            editor.apply_batch(batch)?;
            self.mark_content_changed()?;
            true
        } else {
            false
        };
        let (total, current) = self.find_in_active_block(query, case_sensitive, true, true)?;
        Ok((replaced, total, current))
    }

    /// Atomically replace all non-overlapping matches of `query` in the active block with
    /// `replacement` as a single undoable edit batch. Returns the number of replacements made.
    pub fn replace_all_matches(
        &mut self,
        query: &str,
        replacement: &str,
        case_sensitive: bool,
    ) -> Result<usize> {
        let matches = self.find_matches_in_active_block(query, case_sensitive)?;
        if matches.is_empty() {
            return Ok(0);
        }
        let count = matches.len();
        let editor = self.editor_mut()?;
        let before = editor.selection_offsets();
        let rep_chars = replacement.chars().count();
        let mut edits = Vec::with_capacity(count);
        let mut delta: isize = 0;
        let mut last_end = 0usize;
        for (start, end) in matches {
            let removed = editor.content.slice(start..end).to_string();
            edits.push(jotray_editor::TextEdit::new(
                start..end,
                removed,
                replacement,
            ));
            let post_start = start.saturating_add_signed(delta);
            last_end = post_start + rep_chars;
            delta += rep_chars as isize - (end - start) as isize;
        }
        let batch = jotray_editor::EditBatch::new(
            edits,
            before,
            jotray_editor::CharSelection::cursor(last_end),
        );
        editor.apply_batch(batch)?;
        self.mark_content_changed()?;
        Ok(count)
    }

    /// Select the complete active block.
    pub fn select_all(&mut self) -> Result<()> {
        let editor = self.editor_mut()?;
        editor.move_to_end();
        let end = editor.selection.start;
        editor.selection = Selection::new((0, 0), end);
        Ok(())
    }

    /// Return selected text, or `None` for a caret-only selection.
    pub fn selected_text(&self) -> Result<Option<String>> {
        let editor = self.editor()?;
        if editor.selection.is_cursor() {
            return Ok(None);
        }
        let (start, end) = editor.selection.range();
        let start = position_to_offset(editor, start);
        let end = position_to_offset(editor, end);
        Ok((start < end).then(|| editor.content.slice(start..end).to_string()))
    }

    /// Remove and return the selected text.
    pub fn cut_selection(&mut self) -> Result<Option<String>> {
        let selected = self.selected_text()?;
        if selected.is_some() {
            let changed = self.editor_mut()?.delete().is_some();
            if changed {
                self.mark_content_changed()?;
            }
        }
        Ok(selected)
    }

    /// Whether a note is currently open in the editor pane.
    pub fn has_open_documents(&self) -> bool {
        !self.open_document_ids.is_empty()
    }

    /// Open tab IDs in display order; closing a tab never removes a document.
    pub fn open_document_ids(&self) -> &[String] {
        &self.open_document_ids
    }

    /// Restore previously persisted open tab IDs in display order, ignoring any
    /// deleted or duplicate IDs and ensuring the active document is an open tab.
    pub fn restore_open_document_ids(&mut self, saved_ids: &[String]) {
        if saved_ids.is_empty() {
            return;
        }
        let mut seen = HashSet::new();
        let mut valid = Vec::new();
        for id in saved_ids {
            if self.workspace.documents.iter().any(|doc| &doc.id == id) && seen.insert(id.as_str())
            {
                valid.push(id.clone());
            }
        }
        if valid.is_empty() {
            return;
        }
        self.open_document_ids = valid;
        let current_is_open = self
            .workspace
            .current_document()
            .is_some_and(|doc| self.open_document_ids.iter().any(|id| id == &doc.id));
        if !current_is_open {
            if let Some(first_id) = self.open_document_ids.first() {
                if let Some(index) = self
                    .workspace
                    .documents
                    .iter()
                    .position(|doc| &doc.id == first_id)
                {
                    let _ = self.select_document(index);
                }
            }
        }
    }

    /// Return the active editor caret `(line, column)`, or `(0, 0)` when unavailable.
    pub fn active_cursor_position(&self) -> (usize, usize) {
        self.editor()
            .map(|editor| editor.selection.end)
            .unwrap_or((0, 0))
    }

    /// Restore the active editor caret `(line, column)`, safely clamped to document bounds.
    pub fn restore_cursor_position(&mut self, line: usize, column: usize) {
        if let Ok(editor) = self.editor_mut() {
            let max_line = editor.content.len_lines().saturating_sub(1);
            let target_line = line.min(max_line);
            let line_len = editor
                .content
                .get_line(target_line)
                .map(|slice| {
                    let mut len = slice.len_chars();
                    if len > 0 && slice.char(len - 1) == '\n' {
                        len -= 1;
                        if len > 0 && slice.char(len - 1) == '\r' {
                            len -= 1;
                        }
                    }
                    len
                })
                .unwrap_or(0);
            editor.move_cursor_to((target_line, column.min(line_len)));
        }
    }

    /// Close a tab while retaining its content, selection, and undo history.
    pub fn close_document(&mut self, index: usize) -> Result<bool> {
        let id = self
            .workspace
            .documents
            .get(index)
            .context("note to close does not exist")?
            .id
            .clone();
        let Some(position) = self.open_document_ids.iter().position(|open| open == &id) else {
            return Ok(false);
        };
        self.sync_active_block()?;
        self.open_document_ids.remove(position);
        self.closed_document_ids.retain(|closed| closed != &id);
        self.closed_document_ids.push(id);
        if index == self.workspace.current_document_index {
            if let Some(next) = self
                .open_document_ids
                .get(position.min(self.open_document_ids.len().saturating_sub(1)))
            {
                let next_index = self
                    .document_indices
                    .get(next)
                    .copied()
                    .context("open tab has no document")?;
                self.select_document(next_index)?;
            }
        }
        Ok(true)
    }

    /// Reopen the most recently closed note without losing editor history.
    pub fn reopen_closed_document(&mut self) -> Result<bool> {
        while let Some(id) = self.closed_document_ids.pop() {
            if let Some(index) = self.document_indices.get(&id).copied() {
                self.select_document(index)?;
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Restore all existing documents to the tab strip.
    pub fn show_all_documents(&mut self) {
        for document in &self.workspace.documents {
            if !self.open_document_ids.contains(&document.id) {
                self.open_document_ids.push(document.id.clone());
            }
        }
        self.closed_document_ids.clear();
    }

    /// Move an open tab to another tab's position using stable document identities.
    pub fn reorder_document(&mut self, from: usize, to: usize) -> Result<()> {
        let from_id = &self
            .workspace
            .documents
            .get(from)
            .context("drag source note is missing")?
            .id;
        let to_id = &self
            .workspace
            .documents
            .get(to)
            .context("drag target note is missing")?
            .id;
        let from = self
            .open_document_ids
            .iter()
            .position(|id| id == from_id)
            .context("drag source is closed")?;
        let to = self
            .open_document_ids
            .iter()
            .position(|id| id == to_id)
            .context("drag target is closed")?;
        let id = self.open_document_ids.remove(from);
        self.open_document_ids.insert(to, id);
        Ok(())
    }

    /// Select an explicit syntax language without changing or rewriting block text.
    pub fn set_language(&mut self, language: &str) -> Result<()> {
        let changed_block = {
            let block = self
                .workspace
                .current_document_mut()
                .and_then(Document::current_block_mut)
                .context("no active block")?;
            if block.language == language && block.language_mode == LanguageMode::Manual {
                None
            } else {
                block.set_language(language);
                Some(block.id.clone())
            }
        };
        if let Some(block_id) = changed_block {
            self.detected_languages.remove(&block_id);
            self.pending_language_detections.remove(&block_id);
            self.mark_metadata_changed();
            self.block_revisions.insert(block_id, self.revision);
        }
        Ok(())
    }

    /// Enable automatic content-language detection for the active block.
    pub fn set_language_auto(&mut self) -> Result<()> {
        let changed_block = {
            let block = self
                .workspace
                .current_document_mut()
                .and_then(Document::current_block_mut)
                .context("no active block")?;
            if block.language_mode == LanguageMode::Auto {
                None
            } else {
                block.enable_auto_language();
                Some(block.id.clone())
            }
        };
        if let Some(block_id) = changed_block {
            self.mark_metadata_changed();
            self.block_revisions.insert(block_id.clone(), self.revision);
            self.pending_language_detections.insert(block_id);
        } else {
            self.queue_active_language_detection();
        }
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

    /// Recompute literal, case-sensitive workspace results only after a query or text edit.
    /// The first 100 matching lines are retained, with bounded preview strings.
    pub fn refresh_search(&mut self, query: &str) -> Result<()> {
        if self.search_query == query && self.search_revision == self.content_revision {
            return Ok(());
        }
        let mut results = Vec::new();
        if !query.is_empty() {
            let active_id = self.active_block_id()?;
            'documents: for (document_index, document) in
                self.workspace.documents.iter().enumerate()
            {
                for (block_index, block) in document.blocks.iter().enumerate() {
                    if block.id == active_id {
                        for (line, text) in self.editor()?.content.lines().enumerate() {
                            search_line(
                                &mut results,
                                query,
                                document_index,
                                block_index,
                                line,
                                &text.to_string(),
                            );
                            if results.len() == 100 {
                                break 'documents;
                            }
                        }
                    } else {
                        for (line, text) in block.content.split('\n').enumerate() {
                            search_line(
                                &mut results,
                                query,
                                document_index,
                                block_index,
                                line,
                                text,
                            );
                            if results.len() == 100 {
                                break 'documents;
                            }
                        }
                    }
                }
            }
        }
        self.search_query = query.to_owned();
        self.search_revision = self.content_revision;
        self.search_results = results;
        Ok(())
    }

    /// Select a cached workspace search result by character-based position.
    pub fn select_search_result(&mut self, index: usize) -> Result<()> {
        let result = self
            .search_results
            .get(index)
            .context("search result is no longer available")?;
        let (document, block, line, column) = (
            result.document_index,
            result.block_index,
            result.line,
            result.column,
        );
        self.select_document(document)?;
        self.select_block(block)?;
        self.move_cursor_to(line, column)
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

    /// Runtime language used to highlight a block without changing its persisted choice.
    pub(crate) fn effective_language<'a>(&'a self, block: &'a Block) -> &'a str {
        if block.language_mode == LanguageMode::Manual {
            &block.language
        } else {
            self.detected_languages
                .get(&block.id)
                .map(|detection| detection.language.canonical_id())
                .unwrap_or(Language::Text.canonical_id())
        }
    }

    /// Whether a document has unacknowledged metadata or body changes.
    pub(crate) fn document_is_dirty(&self, document_id: &str) -> bool {
        self.dirty_document_ids.contains(document_id)
    }

    /// Cached search results for the current query/content revision.
    pub(crate) fn search_results(&self) -> &[SearchResult] {
        &self.search_results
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

    fn queue_active_language_detection(&mut self) {
        if let Some(block) = self
            .workspace
            .current_document()
            .and_then(Document::current_block)
            .filter(|block| {
                block.language_mode == LanguageMode::Auto
                    && !self.detected_languages.contains_key(&block.id)
            })
        {
            self.pending_language_detections.insert(block.id.clone());
        }
    }

    fn queue_current_document_auto_blocks(&mut self) {
        let ids = self
            .workspace
            .current_document()
            .into_iter()
            .flat_map(|document| &document.blocks)
            .filter(|block| {
                block.language_mode == LanguageMode::Auto
                    && !self.detected_languages.contains_key(&block.id)
            })
            .map(|block| block.id.clone())
            .collect::<Vec<_>>();
        self.pending_language_detections.extend(ids);
    }
}

fn language_detection_sample(editor: &Editor) -> String {
    if editor.content.len_bytes() <= DETECTION_MAX_BYTES {
        return editor.content.to_string();
    }

    // Include one complete character beyond the detector budget. This lets the
    // detector know the sample is truncated (important for strict JSON parsing)
    // without materializing the rest of a very large Rope.
    let mut head = String::with_capacity(DETECTION_MAX_BYTES + 4);
    for character in editor.content.chars() {
        head.push(character);
        if head.len() > DETECTION_MAX_BYTES {
            break;
        }
    }
    head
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

fn normalize_char(c: char, case_sensitive: bool) -> char {
    if case_sensitive {
        c
    } else {
        c.to_lowercase().next().unwrap_or(c)
    }
}

fn text_equals(a: &str, b: &str, case_sensitive: bool) -> bool {
    if case_sensitive {
        a == b
    } else {
        let mut ca = a.chars();
        let mut cb = b.chars();
        loop {
            match (ca.next(), cb.next()) {
                (Some(x), Some(y)) => {
                    if normalize_char(x, false) != normalize_char(y, false) {
                        return false;
                    }
                }
                (None, None) => return true,
                _ => return false,
            }
        }
    }
}

fn find_char_matches(text: &str, query: &str, case_sensitive: bool) -> Vec<(usize, usize)> {
    let needle: Vec<char> = query
        .chars()
        .map(|c| normalize_char(c, case_sensitive))
        .collect();
    if needle.is_empty() {
        return Vec::new();
    }
    let haystack: Vec<char> = text
        .chars()
        .map(|c| normalize_char(c, case_sensitive))
        .collect();
    if haystack.len() < needle.len() {
        return Vec::new();
    }
    let mut matches = Vec::new();
    let mut index = 0usize;
    let limit = haystack.len() - needle.len();
    while index <= limit {
        if haystack[index..index + needle.len()] == needle[..] {
            matches.push((index, index + needle.len()));
            index += needle.len();
        } else {
            index += 1;
        }
    }
    matches
}

fn search_line(
    results: &mut Vec<SearchResult>,
    query: &str,
    document_index: usize,
    block_index: usize,
    line: usize,
    text: &str,
) {
    if let Some(byte_index) = text.find(query) {
        let column = text[..byte_index].chars().count();
        let start = column.saturating_sub(24);
        let preview: String = text
            .chars()
            .skip(start)
            .take(100)
            .filter(|ch| *ch != '\r' && *ch != '\n')
            .collect();
        results.push(SearchResult {
            document_index,
            block_index,
            line,
            column,
            preview,
        });
    }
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

/// Persistent configuration, storage, and application model.
pub struct PersistentSession {
    storage: Storage,
    config_path: PathBuf,
    /// User configuration loaded from the selected data directory.
    pub config: Config,
    /// In-memory workspace and per-block editor states.
    pub model: AppModel,
    config_revision: u64,
    saved_config_revision: u64,
}

impl PersistentSession {
    /// Load from an explicit directory, or Jotray's default directory when `None`.
    ///
    /// A missing config is a first run. Any other config or workspace error is returned;
    /// the caller must not replace unreadable user data with a fresh workspace.
    pub fn load(data_dir: Option<&Path>) -> Result<Self> {
        let storage = match data_dir {
            Some(path) => Storage::new(path).context("failed to initialize the data directory")?,
            None => {
                Storage::default().context("failed to initialize the default data directory")?
            }
        };
        let config_path = storage.base_path().join("config.toml");
        let (mut config, config_missing) = match Config::load_from_file(&config_path) {
            Ok(config) => (config, false),
            Err(CoreError::Io(error)) if error.kind() == std::io::ErrorKind::NotFound => {
                let mut config = Config::default();
                config.set_window_size(DEFAULT_WINDOW_SIZE.0, DEFAULT_WINDOW_SIZE.1);
                (config, true)
            }
            Err(error) => {
                return Err(error).with_context(|| {
                    format!("failed to load configuration at {}", config_path.display())
                });
            }
        };

        let (mut model, new_workspace) = match config.last_workspace_id.as_deref() {
            Some(id) => {
                let workspace = storage.load_workspace(id).with_context(|| {
                    format!(
                        "failed to load configured workspace {id}; existing data was not changed"
                    )
                })?;
                (AppModel::from_workspace(workspace)?, false)
            }
            None => (AppModel::empty()?, true),
        };
        if !new_workspace {
            model.restore_open_document_ids(&config.open_tab_ids);
            model.restore_cursor_position(config.last_cursor_line, config.last_cursor_column);
        }

        // Do not persist here. Merely diagnosing bad data must be non-destructive.
        let invalid_indent = ![0, 2, 4, 8].contains(&config.indent_spaces);
        if invalid_indent {
            config.indent_spaces = 4;
        }
        if config.window_width == 0 || config.window_height == 0 {
            config.set_window_size(DEFAULT_WINDOW_SIZE.0, DEFAULT_WINDOW_SIZE.1);
        }
        Ok(Self {
            storage,
            config_path,
            config,
            model,
            config_revision: u64::from(config_missing || new_workspace || invalid_indent),
            saved_config_revision: 0,
        })
    }

    /// The selected data directory.
    pub fn base_path(&self) -> &Path {
        self.storage.base_path()
    }

    /// Whether a successful save is still required.
    pub fn needs_save(&self) -> bool {
        self.config_revision != self.saved_config_revision || self.model.is_dirty()
    }

    /// Capture only changed block bodies and small metadata for a background save.
    /// The returned token is acknowledged only after every requested file succeeds.
    pub fn prepare_save(&mut self) -> Result<Option<PendingSave>> {
        self.model.sync_active_block()?;
        if !self.needs_save() {
            return Ok(None);
        }
        if self.config.last_workspace_id.as_deref() != Some(&self.model.workspace.id) {
            self.config
                .set_last_workspace(self.model.workspace.id.clone());
            self.config_revision += 1;
        }
        let workspace = if self.model.is_dirty() {
            let ids = self.model.dirty_blocks.keys().cloned().collect();
            Some(
                self.storage
                    .prepare_save_with_removals(
                        &self.model.workspace,
                        &ids,
                        &self.model.removed_block_ids,
                    )
                    .context("failed to prepare workspace save")?,
            )
        } else {
            None
        };
        let config = (self.config_revision != self.saved_config_revision)
            .then(|| (self.config.clone(), self.config_path.clone()));
        Ok(Some(PendingSave {
            storage: self.storage.clone(),
            workspace,
            config,
            token: SaveToken {
                model_revision: self.model.revision,
                config_revision: self.config_revision,
                block_revisions: self.model.dirty_blocks.clone(),
                document_revisions: self.model.dirty_documents.clone(),
                removed_block_ids: self.model.removed_block_ids.clone(),
            },
        }))
    }

    /// Accept completion without clearing edits made after the snapshot was captured.
    pub fn complete_save(&mut self, completion: &SaveCompletion) -> Result<()> {
        match &completion.result {
            Ok(_) => {
                self.model.acknowledge_save(&completion.token);
                self.saved_config_revision = self
                    .saved_config_revision
                    .max(completion.token.config_revision);
                Ok(())
            }
            Err(error) => anyhow::bail!("{error}"),
        }
    }

    /// Synchronously save when no background writer is active (CLI/tests/final shutdown).
    pub fn save(&mut self) -> Result<bool> {
        let Some(pending) = self.prepare_save()? else {
            return Ok(false);
        };
        let completion = pending.write();
        self.complete_save(&completion)?;
        Ok(true)
    }

    /// Persist the application-wide insertion/display indentation preference.
    pub fn set_indent(&mut self, indent: IndentStyle) {
        let spaces = match indent {
            IndentStyle::Tabs => 0,
            IndentStyle::Spaces(width) => {
                if [2, 4, 8].contains(&width) {
                    width
                } else {
                    4
                }
            }
        };
        if self.config.indent_spaces != spaces {
            self.config.indent_spaces = spaces;
            self.config_revision += 1;
        }
    }

    /// Store the active theme name for the next launch.
    pub fn set_theme(&mut self, theme: &str) {
        if self.config.theme != theme {
            self.config.set_theme(theme);
            self.config_revision += 1;
        }
    }

    /// Store the editor font size for the next launch.
    pub fn set_editor_font_size(&mut self, size: u32) {
        let previous = self.config.font_size;
        self.config.set_font_size(size);
        if self.config.font_size != previous {
            self.config_revision += 1;
        }
    }

    /// Store the editor family; an empty family restores the default.
    pub fn set_editor_font_family(&mut self, family: &str) {
        let family = family.trim();
        if self.config.editor_font_family != family {
            self.config.editor_font_family = family.to_owned();
            self.config_revision += 1;
        }
    }

    /// Store the interface family independently from the editor.
    pub fn set_ui_font_family(&mut self, family: &str) {
        let family = family.trim();
        if self.config.ui_font_family != family {
            self.config.ui_font_family = family.to_owned();
            self.config_revision += 1;
        }
    }

    /// Store the interface text size and matching shell geometry.
    pub fn set_ui_font_size(&mut self, size: u32) {
        let previous = self.config.ui_font_size;
        self.config.set_ui_font_size(size);
        if self.config.ui_font_size != previous {
            self.config_revision += 1;
        }
    }

    /// Store whether editor line numbers are shown.
    pub fn set_line_numbers(&mut self, visible: bool) {
        if self.config.show_line_numbers != visible {
            self.config.show_line_numbers = visible;
            self.config_revision += 1;
        }
    }

    /// Store whether the editor soft-wraps long lines.
    pub fn set_word_wrap(&mut self, enabled: bool) {
        if self.config.word_wrap != enabled {
            self.config.word_wrap = enabled;
            self.config_revision += 1;
        }
    }

    /// Store whether the sidebar is visible.
    pub fn set_sidebar_visible(&mut self, visible: bool) {
        if self.config.sidebar_visible != visible {
            self.config.sidebar_visible = visible;
            self.config_revision += 1;
        }
    }

    /// Store a logical window size for the next launch.
    pub fn set_window_size(&mut self, width: u32, height: u32) {
        let next = (width.max(400), height.max(300));
        if (self.config.window_width, self.config.window_height) != next {
            self.config.set_window_size(next.0, next.1);
            self.config_revision += 1;
        }
    }

    /// Store the physical outer window position for the next launch.
    pub fn set_window_position(&mut self, x: i32, y: i32) {
        if !self.config.remember_window_position {
            return;
        }
        if (self.config.window_x, self.config.window_y) != (Some(x), Some(y)) {
            self.config.set_window_position(x, y);
            self.config_revision += 1;
        }
    }

    /// Store the customized global toggle hotkey string (empty disables it).
    pub fn set_hotkey_toggle(&mut self, hotkey: impl Into<String>) {
        let next = hotkey.into();
        if self.config.hotkey_toggle != next {
            self.config.hotkey_toggle = next;
            self.config_revision += 1;
        }
    }

    /// Store whether the window stays floating above other applications.
    pub fn set_always_on_top(&mut self, always_on_top: bool) {
        if self.config.always_on_top != always_on_top {
            self.config.always_on_top = always_on_top;
            self.config_revision += 1;
        }
    }

    /// Store whether showing the window follows the display containing the mouse cursor.
    pub fn set_follow_cursor_screen(&mut self, follow: bool) {
        if self.config.follow_cursor_screen != follow {
            self.config.follow_cursor_screen = follow;
            self.config_revision += 1;
        }
    }

    /// Persist whether Jotray launches automatically at OS login.
    pub fn set_launch_at_login(&mut self, enabled: bool) {
        if self.config.launch_at_login != enabled {
            self.config.launch_at_login = enabled;
            self.config_revision += 1;
        }
    }

    /// Snapshot open tab order, active cursor position, and collapsed block IDs into config.
    pub fn sync_session_state(&mut self, collapsed_block_ids: Vec<String>) {
        let open_tabs = self.model.open_document_ids().to_vec();
        let (cursor_line, cursor_column) = self.model.active_cursor_position();
        if self.config.open_tab_ids != open_tabs
            || self.config.last_cursor_line != cursor_line
            || self.config.last_cursor_column != cursor_column
            || self.config.collapsed_block_ids != collapsed_block_ids
        {
            self.config.open_tab_ids = open_tabs;
            self.config.last_cursor_line = cursor_line;
            self.config.last_cursor_column = cursor_column;
            self.config.collapsed_block_ids = collapsed_block_ids;
            self.config_revision += 1;
        }
    }

    /// Configured autosave interval with a nonzero lower bound.
    pub fn auto_save_interval(&self) -> Duration {
        Duration::from_millis(u64::from(self.config.auto_save_ms.max(1)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn active_block(model: &AppModel) -> &Block {
        model
            .workspace()
            .current_document()
            .and_then(Document::current_block)
            .expect("test model has an active block")
    }

    #[test]
    fn first_run_and_new_blocks_default_to_auto_without_inheriting_manual_language() -> Result<()> {
        let mut model = AppModel::empty()?;
        assert_eq!(active_block(&model).language_mode, LanguageMode::Auto);

        model.set_language("rust")?;
        assert_eq!(active_block(&model).language_mode, LanguageMode::Manual);
        model.new_block()?;

        assert_eq!(active_block(&model).language, "text");
        assert_eq!(active_block(&model).language_mode, LanguageMode::Auto);
        Ok(())
    }

    #[test]
    fn auto_detection_changes_only_the_effective_runtime_language() -> Result<()> {
        let mut workspace = Workspace::new("Notes");
        let mut document = Document::new("Detected");
        let mut block = Block::new_auto();
        block.set_content("fn main() { println!(\"hello\"); }");
        document.add_block(block);
        workspace.add_document(document);
        let mut model = AppModel::from_workspace(workspace)?;

        assert!(!model.is_dirty());
        assert!(model.refresh_language_detections(1));
        let block = active_block(&model);
        assert_eq!(model.effective_language(block), "rust");
        assert_eq!(block.language, "text");
        assert_eq!(block.language_mode, LanguageMode::Auto);
        assert!(!model.is_dirty());
        Ok(())
    }

    #[test]
    fn first_text_detection_does_not_request_a_redundant_redraw() -> Result<()> {
        let mut model = AppModel::empty()?;

        assert!(model.has_pending_language_detection());
        assert!(!model.refresh_language_detections(1));
        assert_eq!(model.effective_language(active_block(&model)), "text");
        assert!(!model.has_pending_language_detection());
        Ok(())
    }

    #[test]
    fn manual_text_overrides_detection_until_auto_is_selected_again() -> Result<()> {
        let mut model = AppModel::empty()?;
        model.set_language("text")?;
        model.insert("fn main() { println!(\"hello\"); }")?;

        assert!(!model.has_pending_language_detection());
        assert_eq!(model.effective_language(active_block(&model)), "text");

        model.set_language_auto()?;
        assert!(model.has_pending_language_detection());
        assert!(model.refresh_language_detections(1));
        assert_eq!(model.effective_language(active_block(&model)), "rust");
        Ok(())
    }

    #[test]
    fn active_rope_detection_sample_is_bounded_without_splitting_unicode() {
        let mut editor = Editor::new();
        editor.insert("你".repeat(DETECTION_MAX_BYTES));

        let sample = language_detection_sample(&editor);

        assert!(sample.len() > DETECTION_MAX_BYTES);
        assert!(sample.is_char_boundary(sample.len()));
        assert!(sample.len() <= DETECTION_MAX_BYTES + 4);
    }

    #[test]
    fn manual_edits_do_not_delay_another_auto_blocks_pending_detection() -> Result<()> {
        let mut workspace = Workspace::new("Notes");
        let mut document = Document::new("Mixed");
        let mut automatic = Block::new_auto();
        automatic.set_content("fn main() { println!(\"hello\"); }");
        document.add_block(automatic);
        document.add_block(Block::new("text"));
        document.set_current_block(1)?;
        workspace.add_document(document);
        let mut model = AppModel::from_workspace(workspace)?;
        let before = model.language_detection_revision();

        model.insert("manual prose")?;

        assert_eq!(model.language_detection_revision(), before);
        assert!(model.has_pending_language_detection());
        Ok(())
    }

    #[test]
    fn detection_prioritizes_active_block_and_does_not_requeue_cached_document() -> Result<()> {
        let mut workspace = Workspace::new("Notes");
        let mut document = Document::new("Auto");
        let mut rust = Block::new_auto();
        rust.set_content("fn main() { println!(\"hello\"); }");
        document.add_block(rust);
        let mut json = Block::new_auto();
        json.set_content("{\"mode\":\"quick-note\",\"local\":true}");
        document.add_block(json);
        document.set_current_block(1)?;
        workspace.add_document(document);
        let mut model = AppModel::from_workspace(workspace)?;

        assert!(model.refresh_language_detections(1));
        assert_eq!(model.effective_language(active_block(&model)), "json");
        assert!(model.has_pending_language_detection());
        assert!(model.refresh_language_detections(8));
        assert!(!model.has_pending_language_detection());

        assert!(!model.select_document(0)?);
        assert!(!model.has_pending_language_detection());
        Ok(())
    }
}
