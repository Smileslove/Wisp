//! # Editor state and operations

use crate::operations::EditOperation;
use crate::selection::Selection;
use crate::transaction::{CharSelection, EditBatch, EditError, TextEdit};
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

        let before = self.selection_offsets();
        let range = before.range();
        let removed = self.content.slice(range.clone()).to_string();
        let after = CharSelection::cursor(range.start + text.chars().count());
        let batch = EditBatch::new(vec![TextEdit::new(range, removed, text)], before, after);
        self.commit_batch(batch);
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

    /// Return the current selection as direction-preserving character offsets.
    pub fn selection_offsets(&self) -> CharSelection {
        CharSelection::new(
            self.pos_to_char_offset(self.selection.start),
            self.pos_to_char_offset(self.selection.end),
        )
    }

    /// Set the current selection from direction-preserving character offsets.
    pub fn set_selection_offsets(&mut self, selection: CharSelection) -> Result<(), EditError> {
        let len_chars = self.content.len_chars();
        if !selection.is_within(len_chars) {
            return Err(EditError::SelectionOutOfBounds {
                selection,
                len_chars,
            });
        }
        self.set_selection_offsets_unchecked(selection);
        Ok(())
    }

    /// Validate and atomically apply one character-offset edit batch.
    ///
    /// All ranges refer to the document before any edit is applied. Validation
    /// checks the captured selection, every range, overlap, removed text, and
    /// the post-edit selection before mutating content or history.
    pub fn apply_batch(&mut self, batch: EditBatch) -> Result<(), EditError> {
        self.validate_batch(&batch)?;
        self.commit_batch(batch);
        Ok(())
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
        let line = pos.0.min(self.content.len_lines() - 1);
        self.selection = Selection::cursor((line, pos.1.min(self.visible_line_len(line))));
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
        let before = self.selection_offsets();
        let start_offset = self.pos_to_char_offset(start);
        let end_offset = self.pos_to_char_offset(end);
        let (start_offset, end_offset) = if start_offset <= end_offset {
            (start_offset, end_offset)
        } else {
            (end_offset, start_offset)
        };
        if start_offset >= end_offset {
            self.selection = Selection::cursor(self.char_offset_to_pos(start_offset));
            return None;
        }

        let deleted_text = self.content.slice(start_offset..end_offset).to_string();
        let batch = EditBatch::new(
            vec![TextEdit::new(
                start_offset..end_offset,
                deleted_text.clone(),
                "",
            )],
            before,
            CharSelection::cursor(start_offset),
        );
        self.commit_batch(batch);
        Some(deleted_text)
    }

    fn pos_to_char_offset(&self, (line, column): (usize, usize)) -> usize {
        let line = line.min(self.content.len_lines() - 1);
        let line_start = self.content.line_to_char(line);
        let line_len = self.addressable_line_len(line);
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

    fn addressable_line_len(&self, line_index: usize) -> usize {
        let line = self.content.line(line_index);
        let mut len = line.len_chars();
        if len > 0 && line.char(len - 1) == '\n' {
            len -= 1;
        }
        len
    }

    fn validate_batch(&self, batch: &EditBatch) -> Result<(), EditError> {
        let len_chars = self.content.len_chars();
        if !batch.before.is_within(len_chars) {
            return Err(EditError::BeforeSelectionOutOfBounds {
                selection: batch.before,
                len_chars,
            });
        }

        let current = self.selection_offsets();
        if batch.before != current {
            return Err(EditError::BeforeSelectionMismatch {
                current,
                batch: batch.before,
            });
        }

        for (edit_index, edit) in batch.edits.iter().enumerate() {
            if edit.start > edit.end || edit.end > len_chars {
                return Err(EditError::InvalidRange {
                    edit_index,
                    start: edit.start,
                    end: edit.end,
                    len_chars,
                });
            }
        }

        let order = batch.canonical_order();
        let mut occupied: Option<(usize, usize, usize)> = None;
        for &edit_index in &order {
            let edit = &batch.edits[edit_index];
            if let Some((previous_index, previous_start, previous_end)) = occupied {
                if edit.start < previous_end {
                    return Err(EditError::OverlappingEdits {
                        first: previous_index,
                        second: edit_index,
                    });
                }
                debug_assert!(edit.start >= previous_start);
            }
            if edit.start != edit.end {
                occupied = Some((edit_index, edit.start, edit.end));
            }
        }

        for (edit_index, edit) in batch.edits.iter().enumerate() {
            if !self
                .content
                .slice(edit.start..edit.end)
                .chars()
                .eq(edit.removed.chars())
            {
                return Err(EditError::RemovedTextMismatch { edit_index });
            }
        }

        let mut result_len = len_chars;
        for edit in &batch.edits {
            result_len = result_len
                .checked_sub(edit.end - edit.start)
                .and_then(|len| len.checked_add(edit.inserted_chars()))
                .ok_or(EditError::LengthOverflow)?;
        }
        if !batch.after.is_within(result_len) {
            return Err(EditError::AfterSelectionOutOfBounds {
                selection: batch.after,
                len_chars: result_len,
            });
        }

        Ok(())
    }

    fn commit_batch(&mut self, batch: EditBatch) {
        self.apply_batch_unrecorded(&batch);
        self.undo_stack.push(EditOperation::Batch(batch));
    }

    fn apply_batch_unrecorded(&mut self, batch: &EditBatch) {
        for index in batch.canonical_order().into_iter().rev() {
            let edit = &batch.edits[index];
            if edit.start != edit.end {
                self.content.remove(edit.start..edit.end);
            }
            if !edit.inserted.is_empty() {
                self.content.insert(edit.start, &edit.inserted);
            }
        }
        self.set_selection_offsets_unchecked(batch.after);
    }

    fn set_selection_offsets_unchecked(&mut self, selection: CharSelection) {
        self.selection = Selection::new(
            self.char_offset_to_pos(selection.anchor),
            self.char_offset_to_pos(selection.head),
        );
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
            EditOperation::Batch(batch) => self.apply_batch_unrecorded(batch),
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

    #[test]
    fn multi_edit_batch_handles_unicode_and_crlf_as_one_undo_unit() {
        let mut editor = Editor::new();
        editor.insert("aé\r\n界z");
        editor.undo_stack.clear();
        let before = editor.selection_offsets();

        editor
            .apply_batch(EditBatch::new(
                vec![
                    TextEdit::new(4..5, "界", "世界"),
                    TextEdit::new(1..2, "é", "E"),
                    TextEdit::new(2..4, "\r\n", "\n"),
                ],
                before,
                CharSelection::cursor(6),
            ))
            .expect("valid non-overlapping batch");

        assert_eq!(editor.get_content(), "aE\n世界z");
        assert_eq!(editor.undo_stack.undo_count(), 1);
        assert!(editor.undo());
        assert_eq!(editor.get_content(), "aé\r\n界z");
        assert_eq!(editor.selection_offsets(), before);
        assert!(!editor.undo());
        assert!(editor.redo());
        assert_eq!(editor.get_content(), "aE\n世界z");
        assert_eq!(editor.selection_offsets(), CharSelection::cursor(6));
        assert!(!editor.redo());
    }

    #[test]
    fn undo_and_redo_restore_backward_selections_exactly() {
        let mut editor = Editor::new();
        editor.insert("abcdef");
        editor.undo_stack.clear();
        let before = CharSelection::new(5, 2);
        let after = CharSelection::new(4, 1);
        editor
            .set_selection_offsets(before)
            .expect("selection is in bounds");

        editor
            .apply_batch(EditBatch::new(
                vec![TextEdit::new(2..5, "cde", "XY")],
                before,
                after,
            ))
            .expect("valid replacement batch");

        assert_eq!(editor.get_content(), "abXYf");
        assert_eq!(editor.selection_offsets(), after);
        assert!(editor.undo());
        assert_eq!(editor.get_content(), "abcdef");
        assert_eq!(editor.selection_offsets(), before);
        assert!(editor.redo());
        assert_eq!(editor.get_content(), "abXYf");
        assert_eq!(editor.selection_offsets(), after);
    }

    #[test]
    fn selection_offset_round_trip_includes_crlf_boundaries() {
        let mut editor = Editor::new();
        editor.insert("ab\r\n界");
        let selection = CharSelection::new(5, 3);

        editor
            .set_selection_offsets(selection)
            .expect("character offsets are in bounds");

        assert_eq!(editor.selection_offsets(), selection);
        assert_eq!(editor.selection.start, (1, 1));
        assert_eq!(editor.selection.end, (0, 3));
    }

    #[test]
    fn invalid_and_stale_batches_leave_text_selection_and_history_untouched() {
        let mut editor = Editor::new();
        editor.insert("abcdef");
        editor.undo_stack.clear();
        editor
            .set_selection_offsets(CharSelection::new(4, 1))
            .expect("selection is in bounds");
        let original_text = editor.get_content();
        let original_selection = editor.selection_offsets();

        let invalid_start = 5;
        let invalid_end = 3;
        let invalid = editor.apply_batch(EditBatch::new(
            vec![
                TextEdit::new(0..1, "a", "A"),
                TextEdit::new(invalid_start..invalid_end, "", "x"),
            ],
            original_selection,
            CharSelection::cursor(0),
        ));
        assert!(matches!(invalid, Err(EditError::InvalidRange { .. })));
        assert_eq!(editor.get_content(), original_text);
        assert_eq!(editor.selection_offsets(), original_selection);
        assert_eq!(editor.undo_stack.undo_count(), 0);

        let overlapping = editor.apply_batch(EditBatch::new(
            vec![
                TextEdit::new(0..3, "abc", "A"),
                TextEdit::new(2..4, "cd", "B"),
            ],
            original_selection,
            CharSelection::cursor(0),
        ));
        assert!(matches!(
            overlapping,
            Err(EditError::OverlappingEdits { .. })
        ));
        assert_eq!(editor.get_content(), original_text);
        assert_eq!(editor.selection_offsets(), original_selection);
        assert_eq!(editor.undo_stack.undo_count(), 0);

        let stale = editor.apply_batch(EditBatch::new(
            vec![TextEdit::new(1..2, "X", "B")],
            original_selection,
            CharSelection::cursor(2),
        ));
        assert!(matches!(
            stale,
            Err(EditError::RemovedTextMismatch { edit_index: 0 })
        ));
        assert_eq!(editor.get_content(), original_text);
        assert_eq!(editor.selection_offsets(), original_selection);
        assert_eq!(editor.undo_stack.undo_count(), 0);
    }

    #[test]
    fn batch_rejects_a_stale_captured_selection_without_modification() {
        let mut editor = Editor::new();
        editor.insert("abc");
        editor.undo_stack.clear();
        let batch = EditBatch::new(
            vec![TextEdit::new(1..2, "b", "B")],
            CharSelection::cursor(3),
            CharSelection::cursor(2),
        );
        editor
            .set_selection_offsets(CharSelection::cursor(0))
            .expect("selection is in bounds");

        assert!(matches!(
            editor.apply_batch(batch),
            Err(EditError::BeforeSelectionMismatch { .. })
        ));
        assert_eq!(editor.get_content(), "abc");
        assert_eq!(editor.selection_offsets(), CharSelection::cursor(0));
        assert_eq!(editor.undo_stack.undo_count(), 0);
    }

    #[test]
    fn insertions_at_one_offset_keep_input_order_through_undo_redo() {
        let mut editor = Editor::new();
        editor.insert("ab");
        editor.undo_stack.clear();
        let before = editor.selection_offsets();

        editor
            .apply_batch(EditBatch::new(
                vec![TextEdit::new(1..1, "", "x"), TextEdit::new(1..1, "", "y")],
                before,
                CharSelection::cursor(3),
            ))
            .expect("same-point insertions have a stable order");

        assert_eq!(editor.get_content(), "axyb");
        assert!(editor.undo());
        assert_eq!(editor.get_content(), "ab");
        assert!(editor.redo());
        assert_eq!(editor.get_content(), "axyb");
    }

    #[test]
    fn editor_history_budget_keeps_only_the_latest_oversized_edit() {
        let mut editor = Editor::new();
        editor.undo_stack = UndoStack::with_byte_budget(1);
        editor.insert("a");
        editor.insert("b");

        assert_eq!(editor.undo_stack.undo_count(), 1);
        assert!(editor.undo_stack.undo_bytes() > editor.undo_stack.byte_budget());
        assert!(editor.undo());
        assert_eq!(editor.get_content(), "a");
        assert!(!editor.undo());
    }
}
