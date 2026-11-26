//! # Editor state and operations

use fleek_core::Block;
use crate::operations::EditOperation;
use crate::selection::Selection;
use crate::undo::UndoStack;

/// Main editor state and interface
pub struct Editor {
    /// Current content being edited
    pub content: String,

    /// Current selection/cursor position
    pub selection: Selection,

    /// Undo/redo stack
    pub undo_stack: UndoStack,
}

impl Editor {
    /// Create a new empty editor
    pub fn new() -> Self {
        Self {
            content: String::new(),
            selection: Selection::cursor((0, 0)),
            undo_stack: UndoStack::new(),
        }
    }

    /// Create editor with initial content from a block
    pub fn from_block(block: &Block) -> Self {
        Self {
            content: block.content.clone(),
            selection: Selection::cursor((0, 0)),
            undo_stack: UndoStack::new(),
        }
    }

    /// Insert text at current cursor position
    pub fn insert(&mut self, text: impl Into<String>) {
        let text = text.into();
        let pos = self.selection.start;

        let op = EditOperation::Insert {
            pos,
            text: text.clone(),
        };

        self.content.insert_str(self._pos_to_offset(pos), &text);
        self.undo_stack.push(op);

        // Move cursor after inserted text
        let new_line = pos.0;
        let new_col = pos.1 + text.len();
        self.selection = Selection::cursor((new_line, new_col));
    }

    /// Delete selected text or character at cursor
    pub fn delete(&mut self) -> Option<String> {
        if self.selection.is_cursor() {
            // Delete character at cursor
            let offset = self._pos_to_offset(self.selection.start);
            if offset < self.content.len() {
                let deleted = self.content.remove(offset).to_string();

                let op = EditOperation::Delete {
                    selection: self.selection,
                    deleted_text: deleted.clone(),
                };
                self.undo_stack.push(op);

                return Some(deleted);
            }
        } else {
            // Delete selection
            let (start, end) = self.selection.range();
            let start_offset = self._pos_to_offset(start);
            let end_offset = self._pos_to_offset(end);

            let deleted_text = self.content.drain(start_offset..end_offset).collect::<String>();

            let op = EditOperation::Delete {
                selection: self.selection,
                deleted_text: deleted_text.clone(),
            };
            self.undo_stack.push(op);

            self.selection = Selection::cursor(start);
            return Some(deleted_text);
        }

        None
    }

    /// Undo last operation
    pub fn undo(&mut self) -> bool {
        if let Some(_op) = self.undo_stack.undo() {
            // Apply inverse operation - would need proper implementation
            // This is a placeholder
            true
        } else {
            false
        }
    }

    /// Redo last undone operation
    pub fn redo(&mut self) -> bool {
        if let Some(_op) = self.undo_stack.redo() {
            // Apply operation - would need proper implementation
            true
        } else {
            false
        }
    }

    /// Get content as lines
    pub fn lines(&self) -> Vec<&str> {
        self.content.lines().collect()
    }

    /// Get line count
    pub fn line_count(&self) -> usize {
        self.content.lines().count().max(1)
    }

    /// Convert (line, column) position to byte offset
    fn _pos_to_offset(&self, _pos: (usize, usize)) -> usize {
        // Simplified - in real implementation would use Ropey
        0
    }
}

impl Default for Editor {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_editor_creation() {
        let editor = Editor::new();
        assert!(editor.content.is_empty());
        assert!(editor.selection.is_cursor());
    }

    #[test]
    fn test_undo_available() {
        let mut editor = Editor::new();
        assert!(!editor.undo_stack.can_undo());

        editor.insert("test");
        assert!(editor.undo_stack.can_undo());
    }
}
