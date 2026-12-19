// SPDX-License-Identifier: GPL-3.0-or-later

//! Open tab lifecycle: pinning, closing, reopening, and tab/sidebar reordering.

use anyhow::{Context, Result};
use std::collections::HashSet;

use super::AppModel;

impl AppModel {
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

    /// Pin or unpin a document tab, keeping pinned tabs grouped at the left of the tab strip.
    pub fn toggle_pin_document(&mut self, index: usize) -> Result<bool> {
        let Some(doc) = self.workspace.documents.get_mut(index) else {
            return Ok(false);
        };
        doc.pinned = !doc.pinned;
        let doc_id = doc.id.clone();
        if !self.open_document_ids.iter().any(|id| id == &doc_id) {
            self.open_document_ids.push(doc_id);
        }
        self.sort_pinned_open_tabs();
        self.revision += 1;
        Ok(true)
    }

    fn sort_pinned_open_tabs(&mut self) {
        let mut pinned = Vec::new();
        let mut unpinned = Vec::new();
        for id in self.open_document_ids.drain(..) {
            let is_pinned = self
                .workspace
                .documents
                .iter()
                .find(|d| d.id == id)
                .is_some_and(|d| d.pinned);
            if is_pinned {
                pinned.push(id);
            } else {
                unpinned.push(id);
            }
        }
        self.open_document_ids.extend(pinned);
        self.open_document_ids.extend(unpinned);
    }

    /// Close every open tab except `keep_index` (and any pinned tabs), preserving closed tabs for reopen.
    pub fn close_other_documents(&mut self, keep_index: usize) -> Result<bool> {
        let Some(keep_id) = self
            .workspace
            .documents
            .get(keep_index)
            .map(|doc| doc.id.clone())
        else {
            return Ok(false);
        };
        let pinned_ids: std::collections::HashSet<String> = self
            .workspace
            .documents
            .iter()
            .filter(|d| d.pinned)
            .map(|d| d.id.clone())
            .collect();
        let is_protected = |id: &str| id == keep_id || pinned_ids.contains(id);
        if !self.open_document_ids.iter().any(|id| !is_protected(id)) {
            return Ok(false);
        }
        self.sync_active_block()?;
        let closing: Vec<String> = self
            .open_document_ids
            .iter()
            .filter(|id| !is_protected(id))
            .cloned()
            .collect();
        self.open_document_ids.retain(|id| is_protected(id));
        for id in closing {
            self.closed_document_ids.retain(|closed| closed != &id);
            self.closed_document_ids.push(id);
        }
        if self.workspace.current_document_index != keep_index {
            self.select_document(keep_index)?;
        }
        Ok(true)
    }

    /// Close every open unpinned tab to the right of `index` in the tab strip.
    pub fn close_documents_to_right(&mut self, index: usize) -> Result<bool> {
        let Some(anchor_id) = self
            .workspace
            .documents
            .get(index)
            .map(|doc| doc.id.clone())
        else {
            return Ok(false);
        };
        let Some(anchor_pos) = self
            .open_document_ids
            .iter()
            .position(|id| id == &anchor_id)
        else {
            return Ok(false);
        };
        if anchor_pos + 1 >= self.open_document_ids.len() {
            return Ok(false);
        }
        self.sync_active_block()?;
        let mut kept_right = Vec::new();
        let mut closing = Vec::new();
        for id in self.open_document_ids.drain((anchor_pos + 1)..) {
            let is_pinned = self
                .workspace
                .documents
                .iter()
                .find(|d| d.id == id)
                .is_some_and(|d| d.pinned);
            if is_pinned {
                kept_right.push(id);
            } else {
                closing.push(id);
            }
        }
        self.open_document_ids.extend(kept_right);
        if closing.is_empty() {
            return Ok(false);
        }
        let active_was_closed = self
            .workspace
            .current_document()
            .is_some_and(|doc| closing.iter().any(|id| id == &doc.id));
        for id in closing {
            self.closed_document_ids.retain(|closed| closed != &id);
            self.closed_document_ids.push(id);
        }
        if active_was_closed {
            self.select_document(index)?;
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

    /// Reorder a note in the sidebar list without changing top tab bar order.
    pub fn reorder_sidebar_document(&mut self, from: usize, to: usize) -> Result<()> {
        let len = self.workspace.documents.len();
        if from >= len || to >= len {
            anyhow::bail!("sidebar drag index out of range");
        }
        if from == to {
            return Ok(());
        }
        let active_id = self.workspace.current_document().map(|doc| doc.id.clone());
        let document = self.workspace.documents.remove(from);
        self.workspace.documents.insert(to, document);
        self.rebuild_indices();
        if let Some(active_id) = active_id {
            if let Some(&new_index) = self.document_indices.get(&active_id) {
                self.workspace.current_document_index = new_index;
            }
        }
        self.revision += 1;
        Ok(())
    }
}
