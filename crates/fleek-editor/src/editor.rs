//! # Editor state and operations

use fleek_core::Block;
use crate::operations::EditOperation;
use crate::selection::Selection;
use crate::undo::UndoStack;
use ropey::Rope;

/// Main editor state and interface
pub struct Editor {
    /// Current content being edited (using Ropey for efficient operations)
    pub content: Rope,

    /// Current selection/cursor position
    pub selection: Selection,

    /// Undo/redo stack
    pub undo_stack: UndoStack,
}

impl Editor {
    /// Create a new empty editor
    pub fn new() -> Self {
        Self {
            content: Rope::new(),
            selection: Selection::cursor((0, 0)),
            undo_stack: UndoStack::new(),
        }
    }

    /// Create editor with initial content from a block
    pub fn from_block(block: &Block) -> Self {
        Self {
            content: Rope::from(&block.content[..]),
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

        let offset = self._pos_to_offset(pos);
        self.content.insert(offset, &text);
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
            if offset < self.content.len_bytes() {
                // Find the length of the character at this offset
                let ch = self.content.char(offset);
                let char_len = ch.len_utf8();
                let deleted = ch.to_string();

                let op = EditOperation::Delete {
                    selection: self.selection,
                    deleted_text: deleted.clone(),
                };
                self.undo_stack.push(op);

                self.content.remove(offset..offset + char_len);
                return Some(deleted);
            }
        } else {
            // Delete selection
            let (start, end) = self.selection.range();
            let start_offset = self._pos_to_offset(start);
            let end_offset = self._pos_to_offset(end);

            let deleted_text = self.content.byte_slice(start_offset..end_offset).to_string();

            let op = EditOperation::Delete {
                selection: self.selection,
                deleted_text: deleted_text.clone(),
            };
            self.undo_stack.push(op);

            self.content.remove(start_offset..end_offset);
            self.selection = Selection::cursor(start);
            return Some(deleted_text);
        }

        None
    }

    /// Undo last operation
    pub fn undo(&mut self) -> bool {
        if let Some(op) = self.undo_stack.undo() {
            self._apply_inverse_operation(&op);
            true
        } else {
            false
        }
    }

    /// Redo last undone operation
    pub fn redo(&mut self) -> bool {
        if let Some(op) = self.undo_stack.redo() {
            self._apply_operation(&op);
            true
        } else {
            false
        }
    }

    /// Get content as string
    pub fn get_content(&self) -> String {
        self.content.to_string()
    }

    /// Get content as lines
    pub fn lines(&self) -> Vec<String> {
        self.content.lines().map(|line| line.to_string()).collect()
    }

    /// Get line count
    pub fn line_count(&self) -> usize {
        self.content.len_lines().max(1)
    }

    /// Convert (line, column) position to byte offset
    fn _pos_to_offset(&self, pos: (usize, usize)) -> usize {
        let (line, col) = pos;

        if line >= self.content.len_lines() {
            return self.content.len_bytes();
        }

        // Get the line
        let line_text = self.content.line(line);

        // Find the byte offset within the line
        let byte_offset_in_line = line_text
            .chars()
            .take(col)
            .map(|c| c.len_utf8())
            .sum::<usize>();

        // Find the absolute byte offset
        let mut offset = 0;
        for i in 0..line {
            offset += self.content.line(i).len_bytes();
        }
        offset + byte_offset_in_line
    }

    /// Apply an operation
    fn _apply_operation(&mut self, op: &EditOperation) {
        match op {
            EditOperation::Insert { pos, text } => {
                let offset = self._pos_to_offset(*pos);
                self.content.insert(offset, text);
            }
            EditOperation::Delete { selection, deleted_text: _ } => {
                let (start, end) = selection.range();
                let start_offset = self._pos_to_offset(start);
                let end_offset = self._pos_to_offset(end);
                self.content.remove(start_offset..end_offset);
            }
            EditOperation::Replace { selection, old_text: _, new_text } => {
                let (start, end) = selection.range();
                let start_offset = self._pos_to_offset(start);
                let end_offset = self._pos_to_offset(end);
                self.content.remove(start_offset..end_offset);
                self.content.insert(start_offset, new_text);
            }
            _ => {}
        }
    }

    /// Apply the inverse of an operation
    fn _apply_inverse_operation(&mut self, op: &EditOperation) {
        self._apply_operation(&op.inverse());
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
        assert_eq!(editor.content.len_bytes(), 0);
        assert!(editor.selection.is_cursor());
    }

    #[test]
    fn test_editor_insert() {
        let mut editor = Editor::new();
        editor.insert("hello");
        assert_eq!(editor.get_content(), "hello");
    }

    #[test]
    fn test_undo_available() {
        let mut editor = Editor::new();
        assert!(!editor.undo_stack.can_undo());

        editor.insert("test");
        assert!(editor.undo_stack.can_undo());
    }

    #[test]
    fn test_line_count() {
        let mut editor = Editor::new();
        editor.insert("line1\nline2\nline3");
        assert_eq!(editor.line_count(), 3);
    }
}

