//! # Editor state and operations

use crate::operations::EditOperation;
use crate::selection::Selection;
use crate::undo::UndoStack;
use jotray_core::Block;
use ropey::Rope;

/// Main editor state and interface.
///
/// Cursor columns and operation positions count Unicode scalar values, matching Ropey's
/// character indices (not UTF-8 byte offsets or grapheme clusters).
pub struct Editor {
    /// Current content being edited.
    pub content: Rope,
    /// Current selection/cursor position.
    pub selection: Selection,
    /// Undo/redo stack.
    pub undo_stack: UndoStack,
}

impl Editor {
    /// Create a new empty editor.
    pub fn new() -> Self {
        Self {
            content: Rope::new(),
            selection: Selection::cursor((0, 0)),
            undo_stack: UndoStack::new(),
        }
    }

    /// Create an editor with initial content from a block.
    pub fn from_block(block: &Block) -> Self {
        let mut editor = Self {
            content: Rope::from(block.content.as_str()),
            selection: Selection::cursor((0, 0)),
            undo_stack: UndoStack::new(),
        };
        editor.move_to_end();
        editor
    }

    /// Insert text at the cursor, replacing any selected text.
    pub fn insert(&mut self, text: impl Into<String>) {
        let text = text.into();
        if text.is_empty() {
            return;
        }

        let pos = self.selection.start;
        let offset = self.pos_to_char_offset(pos);
        if !self.selection.is_cursor() {
            let (start, end) = self.selection.range();
            let start_offset = self.pos_to_char_offset(start);
            let end_offset = self.pos_to_char_offset(end);
            let old_text = self.content.slice(start_offset..end_offset).to_string();
            self.content.remove(start_offset..end_offset);
            self.content.insert(start_offset, &text);
            self.undo_stack.push(EditOperation::Replace {
                selection: Selection::new(start, end),
                old_text,
                new_text: text.clone(),
            });
            self.selection =
                Selection::cursor(self.char_offset_to_pos(start_offset + text.chars().count()));
        } else {
            self.content.insert(offset, &text);
            self.undo_stack.push(EditOperation::Insert {
                pos,
                text: text.clone(),
            });
            self.selection =
                Selection::cursor(self.char_offset_to_pos(offset + text.chars().count()));
        }
    }

    /// Delete the selection or the character at the cursor.
    pub fn delete(&mut self) -> Option<String> {
        if !self.selection.is_cursor() {
            let (start, end) = self.selection.range();
            return self.delete_range(start, end);
        }

        let offset = self.pos_to_char_offset(self.selection.start);
        if offset >= self.content.len_chars() {
            return None;
        }
        let width = if self.content.char(offset) == '\r'
            && offset + 1 < self.content.len_chars()
            && self.content.char(offset + 1) == '\n'
        {
            2
        } else {
            1
        };
        self.delete_range(
            self.char_offset_to_pos(offset),
            self.char_offset_to_pos(offset + width),
        )
    }

    /// Delete the selection or the character immediately before the cursor.
    pub fn backspace(&mut self) -> Option<String> {
        if !self.selection.is_cursor() {
            let (start, end) = self.selection.range();
            return self.delete_range(start, end);
        }

        let offset = self.pos_to_char_offset(self.selection.start);
        if offset == 0 {
            return None;
        }
        let width = if offset >= 2
            && self.content.char(offset - 1) == '\n'
            && self.content.char(offset - 2) == '\r'
        {
            2
        } else {
            1
        };
        self.delete_range(
            self.char_offset_to_pos(offset - width),
            self.char_offset_to_pos(offset),
        )
    }

    /// Undo the most recent edit.
    pub fn undo(&mut self) -> bool {
        if let Some(operation) = self.undo_stack.undo() {
            // UndoStack already returns the inverse operation.
            self.apply_operation(&operation);
            true
        } else {
            false
        }
    }

    /// Redo the most recently undone edit.
    pub fn redo(&mut self) -> bool {
        if let Some(operation) = self.undo_stack.redo() {
            self.apply_operation(&operation);
            true
        } else {
            false
        }
    }

    /// Get the entire document as a string.
    pub fn get_content(&self) -> String {
        self.content.to_string()
    }

    /// Get content as lines.
    pub fn lines(&self) -> Vec<String> {
        self.content.lines().map(|line| line.to_string()).collect()
    }

    /// Get line count.
    pub fn line_count(&self) -> usize {
        self.content.len_lines().max(1)
    }

    /// Move the cursor to a valid document position and clear the selection.
    pub fn move_cursor_to(&mut self, pos: (usize, usize)) {
        let offset = self.pos_to_char_offset(pos);
        self.selection = Selection::cursor(self.char_offset_to_pos(offset));
    }

    /// Move the cursor to the start of the document.
    pub fn move_to_start(&mut self) {
        self.selection = Selection::cursor((0, 0));
    }

    /// Move the cursor to the end of the document.
    pub fn move_to_end(&mut self) {
        self.selection = Selection::cursor(self.char_offset_to_pos(self.content.len_chars()));
    }

    /// Move one Unicode scalar value to the left.
    pub fn move_left(&mut self) {
        let offset = self.pos_to_char_offset(self.selection.start);
        let width = if offset >= 2
            && self.content.char(offset - 1) == '\n'
            && self.content.char(offset - 2) == '\r'
        {
            2
        } else {
            1
        };
        self.selection = Selection::cursor(self.char_offset_to_pos(offset.saturating_sub(width)));
    }

    /// Move one Unicode scalar value to the right.
    pub fn move_right(&mut self) {
        let offset = self.pos_to_char_offset(self.selection.start);
        let width = if offset + 1 < self.content.len_chars()
            && self.content.char(offset) == '\r'
            && self.content.char(offset + 1) == '\n'
        {
            2
        } else {
            1
        };
        self.selection = Selection::cursor(
            self.char_offset_to_pos((offset + width).min(self.content.len_chars())),
        );
    }

    /// Move the cursor one line up, keeping its column where possible.
    pub fn move_up(&mut self) {
        let (line, column) = self.selection.start;
        if line > 0 {
            self.move_cursor_to((line - 1, column));
        }
    }

    /// Move the cursor one line down, keeping its column where possible.
    pub fn move_down(&mut self) {
        let (line, column) = self.selection.start;
        if line + 1 < self.content.len_lines() {
            self.move_cursor_to((line + 1, column));
        }
    }

    /// Move the cursor to the start of its line.
    pub fn move_home(&mut self) {
        self.selection = Selection::cursor((self.selection.start.0, 0));
    }

    /// Move the cursor to the end of its line.
    pub fn move_end(&mut self) {
        let line = self.selection.start.0.min(self.content.len_lines() - 1);
        self.selection = Selection::cursor((line, self.visible_line_len(line)));
    }

    fn delete_range(&mut self, start: (usize, usize), end: (usize, usize)) -> Option<String> {
        let (start, end) = Selection::new(start, end).range();
        let start_offset = self.pos_to_char_offset(start);
        let end_offset = self.pos_to_char_offset(end);
        if start_offset >= end_offset {
            self.selection = Selection::cursor(self.char_offset_to_pos(start_offset));
            return None;
        }

        let deleted_text = self.content.slice(start_offset..end_offset).to_string();
        self.undo_stack.push(EditOperation::Delete {
            selection: Selection::new(start, end),
            deleted_text: deleted_text.clone(),
        });
        self.content.remove(start_offset..end_offset);
        self.selection = Selection::cursor(self.char_offset_to_pos(start_offset));
        Some(deleted_text)
    }

    fn pos_to_char_offset(&self, (line, column): (usize, usize)) -> usize {
        let line = line.min(self.content.len_lines() - 1);
        let line_start = self.content.line_to_char(line);
        let line_len = self.visible_line_len(line);
        (line_start + column.min(line_len)).min(self.content.len_chars())
    }

    fn char_offset_to_pos(&self, offset: usize) -> (usize, usize) {
        let offset = offset.min(self.content.len_chars());
        let line = self.content.char_to_line(offset);
        (line, offset - self.content.line_to_char(line))
    }

    fn visible_line_len(&self, line_index: usize) -> usize {
        let line = self.content.line(line_index);
        let mut len = line.len_chars();
        if len > 0 && line.char(len - 1) == '\n' {
            len -= 1;
            if len > 0 && line.char(len - 1) == '\r' {
                len -= 1;
            }
        }
        len
    }

    fn apply_operation(&mut self, operation: &EditOperation) {
        match operation {
            EditOperation::Insert { pos, text } => {
                let offset = self.pos_to_char_offset(*pos);
                self.content.insert(offset, text);
                self.selection =
                    Selection::cursor(self.char_offset_to_pos(offset + text.chars().count()));
            }
            EditOperation::Delete { selection, .. } => {
                let (start, end) = selection.range();
                let start_offset = self.pos_to_char_offset(start);
                let end_offset = self.pos_to_char_offset(end);
                if start_offset < end_offset {
                    self.content.remove(start_offset..end_offset);
                }
                self.selection = Selection::cursor(self.char_offset_to_pos(start_offset));
            }
            EditOperation::Replace {
                selection,
                old_text,
                new_text,
            } => {
                let start_offset = self.pos_to_char_offset(selection.range().0);
                let end_offset = start_offset + old_text.chars().count();
                if start_offset < end_offset {
                    self.content.remove(start_offset..end_offset);
                }
                self.content.insert(start_offset, new_text);
                self.selection = Selection::cursor(
                    self.char_offset_to_pos(start_offset + new_text.chars().count()),
                );
            }
            EditOperation::Indent { .. } | EditOperation::Dedent { .. } => {}
        }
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
        assert_eq!(editor.content.len_chars(), 0);
        assert!(editor.selection.is_cursor());
    }

    #[test]
    fn test_insert_and_cursor_use_character_indices() {
        let mut editor = Editor::new();
        editor.insert("aé\n界");
        assert_eq!(editor.get_content(), "aé\n界");
        assert_eq!(editor.selection.start, (1, 1));
    }

    #[test]
    fn test_delete_and_backspace_unicode() {
        let mut editor = Editor::new();
        editor.insert("aé界");
        editor.move_cursor_to((0, 1));
        assert_eq!(editor.delete().as_deref(), Some("é"));
        assert_eq!(editor.get_content(), "a界");
        assert_eq!(editor.backspace().as_deref(), Some("a"));
        assert_eq!(editor.get_content(), "界");
    }

    #[test]
    fn test_selection_replace_and_undo_redo() {
        let mut editor = Editor::new();
        editor.insert("hello\n世界");
        editor.selection = Selection::new((0, 1), (1, 1));
        editor.insert("i");
        assert_eq!(editor.get_content(), "hi界");
        assert!(editor.undo());
        assert_eq!(editor.get_content(), "hello\n世界");
        assert!(editor.redo());
        assert_eq!(editor.get_content(), "hi界");
    }

    #[test]
    fn test_insert_undo_redo_multiline_unicode() {
        let mut editor = Editor::new();
        editor.insert("abc");
        editor.insert("é\n界");
        assert!(editor.undo());
        assert_eq!(editor.get_content(), "abc");
        assert!(editor.redo());
        assert_eq!(editor.get_content(), "abcé\n界");
    }

    #[test]
    fn test_delete_undo_redo_across_newline() {
        let mut editor = Editor::new();
        editor.insert("aé\n界");
        editor.move_cursor_to((0, 2));
        assert_eq!(editor.delete().as_deref(), Some("\n"));
        assert_eq!(editor.get_content(), "aé界");
        assert!(editor.undo());
        assert_eq!(editor.get_content(), "aé\n界");
        assert!(editor.redo());
        assert_eq!(editor.get_content(), "aé界");
    }

    #[test]
    fn test_from_block_starts_cursor_at_end() {
        let mut block = Block::new("text");
        block.set_content("first\n世界");
        let editor = Editor::from_block(&block);
        assert_eq!(editor.selection.start, (1, 2));
    }

    #[test]
    fn test_line_count_and_cursor_movement() {
        let mut editor = Editor::new();
        editor.insert("line1\nline2\nline3");
        assert_eq!(editor.line_count(), 3);
        editor.move_to_start();
        editor.move_down();
        assert_eq!(editor.selection.start, (1, 0));
        editor.move_end();
        assert_eq!(editor.selection.start, (1, 5));
    }
}
