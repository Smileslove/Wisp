//! # Editor state and operations

use crate::operations::EditOperation;
use crate::selection::Selection;
use crate::transaction::{CharSelection, EditBatch, EditError, TextEdit};
use crate::undo::UndoStack;
use ropey::Rope;
use winc_core::edit::{self as winc_edit, EditOptions as WincEditOptions};
use winc_core::movement as winc_movement;
use winc_core::text::Lines as WincLines;
use winc_core::transform::{self as winc_transform, Case as WincCase};
use winc_core::Selection as WincSelection;
use wisp_core::Block;

/// Language-specific indentation rules passed into smart newline and Tab indentation.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct IndentRules<'a> {
    /// Characters before the caret that trigger an extra indent level on Enter.
    /// When empty (e.g. plain text / Markdown), only existing line indentation is preserved.
    pub indent_after: &'a [char],
    /// Whether an unclosed HTML/XML opening tag triggers an extra indent level on Enter.
    pub tag_indent: bool,
    /// Line comment prefix so unclosed brackets inside comments are ignored.
    pub line_comment: Option<&'a str>,
    /// Whether single quotes delimit strings when scanning for unclosed brackets.
    pub single_quote_string: bool,
}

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
    /// Remembered visual column for consecutive vertical cursor moves.
    goal_cell: Option<usize>,
}

impl Editor {
    /// Create a new empty editor.
    pub fn new() -> Self {
        Self {
            content: Rope::new(),
            selection: Selection::cursor((0, 0)),
            undo_stack: UndoStack::new(),
            goal_cell: None,
        }
    }

    /// Create an editor with initial content from a block.
    pub fn from_block(block: &Block) -> Self {
        let mut editor = Self {
            content: Rope::from(block.content.as_str()),
            selection: Selection::cursor((0, 0)),
            undo_stack: UndoStack::new(),
            goal_cell: None,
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
            self.goal_cell = None;
            self.apply_operation(&operation);
            true
        } else {
            false
        }
    }

    /// Redo the most recently undone edit.
    pub fn redo(&mut self) -> bool {
        if let Some(operation) = self.undo_stack.redo() {
            self.goal_cell = None;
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
        self.goal_cell = None;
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
        self.goal_cell = None;
        let offset = self.clamped_pos_to_offset(pos);
        let snapped = winc_movement::snap_to_grapheme(&self.content, offset);
        self.selection = Selection::cursor(self.char_offset_to_pos(snapped));
    }

    /// Extend the current selection's head to a valid document position while keeping its anchor.
    pub fn extend_selection_to(&mut self, pos: (usize, usize)) {
        self.goal_cell = None;
        let anchor = self.pos_to_char_offset(self.selection.start);
        let offset = self.clamped_pos_to_offset(pos);
        let snapped = winc_movement::snap_to_grapheme(&self.content, offset);
        self.set_selection_offsets_unchecked(CharSelection::new(anchor, snapped));
    }

    /// Convert a `(line, column)` document position to a snapped character offset.
    pub fn position_to_offset(&self, pos: (usize, usize)) -> usize {
        let offset = self.clamped_pos_to_offset(pos);
        winc_movement::snap_to_grapheme(&self.content, offset)
    }

    /// Select the word (or punctuation/whitespace run) containing `pos` and return its
    /// `(start, end)` character offsets.
    pub fn select_word_at(&mut self, pos: (usize, usize)) -> (usize, usize) {
        self.goal_cell = None;
        let offset = self.clamped_pos_to_offset(pos);
        let (from, to) = crate::word::word_range(&self.content, offset);
        self.set_selection_offsets_unchecked(CharSelection::new(from, to));
        (from, to)
    }

    /// Return the `(start, end)` character offsets of the word run at `pos`.
    pub fn word_range_at(&self, pos: (usize, usize)) -> (usize, usize) {
        let offset = self.clamped_pos_to_offset(pos);
        crate::word::word_range(&self.content, offset)
    }

    /// Select an entire logical line (including its line ending if present) and return
    /// its `(start, end)` character offsets.
    pub fn select_line_at(&mut self, line: usize) -> (usize, usize) {
        self.goal_cell = None;
        let (from, to) = self.line_span_offsets(line);
        self.set_selection_offsets_unchecked(CharSelection::new(from, to));
        (from, to)
    }

    /// Return the `(start, end)` character offsets covering logical `line` (including its
    /// trailing newline when present).
    pub fn line_span_offsets(&self, line: usize) -> (usize, usize) {
        let last_line = self.content.line_count().saturating_sub(1);
        let line = line.min(last_line);
        let span = self.content.line_span(line);
        (span.start, span.end)
    }

    /// Return the text of the current line (including its trailing newline, or a synthetic `\n`
    /// for the last line) for whole-line copy/cut when no selection is active.
    pub fn current_line_text(&self) -> String {
        let line = self
            .selection
            .end
            .0
            .min(self.content.line_count().saturating_sub(1));
        let span = self.content.line_span(line);
        let mut text = self.content.substring(span.start, span.end);
        if !text.ends_with('\n') && !text.ends_with('\r') {
            text.push('\n');
        }
        text
    }

    /// Move the cursor to the start of the document.
    pub fn move_to_start(&mut self) {
        self.move_doc_start(false);
    }

    /// Move the cursor to the end of the document.
    pub fn move_to_end(&mut self) {
        self.move_doc_end(false);
    }

    /// Move to the start of the document, optionally extending the selection.
    pub fn move_doc_start(&mut self, extend: bool) {
        self.goal_cell = None;
        let next = self.winc_selection().moved_to(0, extend);
        self.set_winc_selection(next);
    }

    /// Move to the end of the document, optionally extending the selection.
    pub fn move_doc_end(&mut self, extend: bool) {
        self.goal_cell = None;
        let end = self.content.end_pos();
        let next = self.winc_selection().moved_to(end, extend);
        self.set_winc_selection(next);
    }

    /// Move one grapheme cluster to the left, collapsing an active selection to its start.
    pub fn move_left(&mut self) {
        self.move_left_ext(false, false);
    }

    /// Move left by one grapheme or word, optionally extending the selection.
    pub fn move_left_ext(&mut self, word: bool, extend: bool) {
        self.goal_cell = None;
        let sel = self.winc_selection();
        let next = if !extend && !word && !sel.is_empty() {
            WincSelection::point(sel.from())
        } else {
            let target = if word {
                crate::word::prev_word(&self.content, sel.head)
            } else {
                winc_movement::prev_grapheme(&self.content, sel.head)
            };
            sel.moved_to(target, extend)
        };
        self.set_winc_selection(next);
    }

    /// Move one grapheme cluster to the right, collapsing an active selection to its end.
    pub fn move_right(&mut self) {
        self.move_right_ext(false, false);
    }

    /// Move right by one grapheme or word, optionally extending the selection.
    pub fn move_right_ext(&mut self, word: bool, extend: bool) {
        self.goal_cell = None;
        let sel = self.winc_selection();
        let next = if !extend && !word && !sel.is_empty() {
            WincSelection::point(sel.to())
        } else {
            let target = if word {
                crate::word::next_word(&self.content, sel.head)
            } else {
                winc_movement::next_grapheme(&self.content, sel.head)
            };
            sel.moved_to(target, extend)
        };
        self.set_winc_selection(next);
    }

    /// Move the cursor one line up, preserving visual column where possible.
    pub fn move_up(&mut self) {
        self.move_vertical_by(-1, false, 4);
    }

    /// Move the cursor one line down, preserving visual column where possible.
    pub fn move_down(&mut self) {
        self.move_vertical_by(1, false, 4);
    }

    /// Move vertically by `delta` logical lines (negative = up, positive = down),
    /// preserving the remembered visual column across consecutive vertical moves.
    pub fn move_vertical_by(&mut self, delta: isize, extend: bool, tab_width: usize) {
        let sel = self.winc_selection();
        let base = if !extend && !sel.is_empty() {
            if delta < 0 {
                sel.from()
            } else {
                sel.to()
            }
        } else {
            sel.head
        };
        let (target, goal) =
            winc_movement::vertical(&self.content, base, delta, self.goal_cell, tab_width.max(1));
        self.goal_cell = Some(goal);
        let next = sel.moved_to(target, extend);
        self.set_winc_selection(next);
    }

    /// Move the cursor to column 0 of its line.
    pub fn move_home(&mut self) {
        self.move_line_start(false);
    }

    /// Move the cursor to the end of its line.
    pub fn move_end(&mut self) {
        self.move_line_end(false);
    }

    /// Move to column 0 of the active line, optionally extending the selection.
    pub fn move_line_start(&mut self, extend: bool) {
        self.goal_cell = None;
        let sel = self.winc_selection();
        let line = self.content.line_of(sel.head);
        let start = self.content.line_start(line);
        self.set_winc_selection(sel.moved_to(start, extend));
    }

    /// Move to the first non-whitespace character of the line, or column 0 if already there.
    pub fn move_smart_home(&mut self, extend: bool) {
        self.goal_cell = None;
        let sel = self.winc_selection();
        let target = winc_movement::smart_home(&self.content, sel.head);
        self.set_winc_selection(sel.moved_to(target, extend));
    }

    /// Move to the end of the active line, optionally extending the selection.
    pub fn move_line_end(&mut self, extend: bool) {
        self.goal_cell = None;
        let sel = self.winc_selection();
        let line = self.content.line_of(sel.head);
        let end = self.content.line_end(line);
        self.set_winc_selection(sel.moved_to(end, extend));
    }

    /// Move backward to the start of the current or previous paragraph,
    /// optionally extending the selection.
    pub fn move_paragraph_up(&mut self, extend: bool) {
        self.goal_cell = None;
        let sel = self.selection_offsets();
        let target = crate::word::prev_paragraph(&self.content, sel.head);
        let next = if extend {
            CharSelection::new(sel.anchor, target)
        } else {
            CharSelection::cursor(target)
        };
        self.set_selection_offsets_unchecked(next);
    }

    /// Move forward past the current paragraph to the following blank line
    /// (or end of block), optionally extending the selection.
    pub fn move_paragraph_down(&mut self, extend: bool) {
        self.goal_cell = None;
        let sel = self.selection_offsets();
        let target = crate::word::next_paragraph(&self.content, sel.head);
        let next = if extend {
            CharSelection::new(sel.anchor, target)
        } else {
            CharSelection::cursor(target)
        };
        self.set_selection_offsets_unchecked(next);
    }

    /// Return the `(open, close)` `(line, column)` positions of the bracket pair adjacent to
    /// the caret when there is no active selection, or `None` if no matching pair exists within
    /// the bounded scan budget.
    pub fn matching_bracket(&self) -> Option<((usize, usize), (usize, usize))> {
        const BRACKET_SCAN_LIMIT: usize = 20_000;
        if !self.selection.is_cursor() {
            return None;
        }
        let pos = self.pos_to_char_offset(self.selection.end);
        let (open, close) =
            winc_movement::matching_bracket(&self.content, pos, BRACKET_SCAN_LIMIT)?;
        Some((
            self.char_offset_to_pos(open),
            self.char_offset_to_pos(close),
        ))
    }

    /// Insert user-typed text with auto-pairing, selection wrapping, and closing-delimiter
    /// skip-over semantics. Programmatic inserts and clipboard pastes should use [`Self::insert`].
    pub fn insert_typed(&mut self, text: &str) -> bool {
        self.insert_typed_with_rules(text, true, true)
    }

    /// Insert user-typed text with language-aware single-quote and backtick auto-pairing rules.
    pub fn insert_typed_with_rules(
        &mut self,
        text: &str,
        auto_pair_single_quote: bool,
        auto_pair_backtick: bool,
    ) -> bool {
        if text.is_empty() {
            return false;
        }
        let mut chars = text.chars();
        let Some(ch) = chars.next() else {
            return false;
        };
        if chars.next().is_some() {
            self.insert(text.to_owned());
            return true;
        }

        let sel = self.selection_offsets();
        let pair = match ch {
            '(' => Some(('(', ')')),
            '[' => Some(('[', ']')),
            '{' => Some(('{', '}')),
            '"' => Some(('"', '"')),
            '\'' => Some(('\'', '\'')),
            '`' => Some(('`', '`')),
            _ => None,
        };

        // Non-empty selection: wrap selected text when typing an opening bracket or quote.
        if !sel.is_cursor() {
            if let Some((open, close)) = pair {
                let range = sel.range();
                let inner = self.content.slice(range.clone()).to_string();
                let mut wrapped = String::with_capacity(inner.len() + 2);
                wrapped.push(open);
                wrapped.push_str(&inner);
                wrapped.push(close);
                let after = CharSelection::new(sel.anchor + 1, sel.head + 1);
                let batch = EditBatch::new(vec![TextEdit::new(range, inner, wrapped)], sel, after);
                self.commit_batch(batch);
                return true;
            }
            self.insert(text.to_owned());
            return true;
        }

        let offset = sel.head;
        let next_char = (offset < self.content.len_chars()).then(|| self.content.char(offset));
        let prev_char = (offset > 0).then(|| self.content.char(offset - 1));

        // Skip over matching closing bracket or quote already immediately after the caret.
        if matches!(ch, ')' | ']' | '}' | '"' | '\'' | '`') && next_char == Some(ch) {
            self.goal_cell = None;
            self.set_selection_offsets_unchecked(CharSelection::cursor(offset + 1));
            return false;
        }

        // Auto-insert matching closing delimiter when followed by whitespace/delimiter/EOF.
        if let Some((open, close)) = pair {
            let allowed_by_language = match open {
                '\'' => auto_pair_single_quote,
                '`' => auto_pair_backtick,
                _ => true,
            };
            let right_ok = next_char.is_none_or(|c| {
                c.is_whitespace() || matches!(c, ')' | ']' | '}' | ',' | ';' | ':' | '.')
            });
            let is_quote = open == close;
            let left_ok = !is_quote
                || (prev_char != Some(open)
                    && (prev_char.is_none_or(|c| !c.is_alphanumeric() && c != '_')
                        || (matches!(open, '"' | '\'')
                            && is_string_literal_prefix(&self.content, offset))));
            if allowed_by_language && right_ok && left_ok {
                let mut inserted = String::with_capacity(2);
                inserted.push(open);
                inserted.push(close);
                let batch = EditBatch::new(
                    vec![TextEdit::new(offset..offset, "", inserted)],
                    sel,
                    CharSelection::cursor(offset + 1),
                );
                self.commit_batch(batch);
                return true;
            }
        }

        self.insert(text.to_owned());
        true
    }

    /// Backspace that deletes an empty bracket/quote pair together and respects space indentation.
    pub fn backspace_smart(&mut self, indent_spaces: u8) -> bool {
        let sel = self.winc_selection();
        if sel.is_empty() && sel.head > 0 && sel.head < self.content.len_chars() {
            let prev = self.content.char(sel.head - 1);
            let next = self.content.char(sel.head);
            let is_pair = matches!(
                (prev, next),
                ('(', ')') | ('[', ']') | ('{', '}') | ('"', '"') | ('\'', '\'') | ('`', '`')
            );
            if is_pair {
                if let Some(tx) = winc_edit::delete_pair(&self.content, sel) {
                    return self.commit_winc_transaction(tx);
                }
            }
        }
        let indent_unit = Self::indent_unit_string(indent_spaces);
        let opts = Self::winc_edit_options(&indent_unit, "\n", indent_spaces);
        let Some(tx) = winc_edit::backspace(&self.content, sel, false, &opts) else {
            return false;
        };
        self.commit_winc_transaction(tx)
    }

    fn replace_range(
        &mut self,
        start: usize,
        end: usize,
        inserted: String,
        after: CharSelection,
    ) -> bool {
        let before = self.selection_offsets();
        let removed = self.content.slice(start..end).to_string();
        let batch = EditBatch {
            edits: vec![TextEdit::new(start..end, removed, inserted)],
            before,
            after,
        };
        self.apply_batch(batch).is_ok()
    }

    /// Delete the selection or the previous word before the cursor.
    pub fn backspace_word(&mut self, _indent_spaces: u8) -> bool {
        let sel = self.selection_offsets();
        let (start, end) = if !sel.is_cursor() {
            let range = sel.range();
            (range.start, range.end)
        } else {
            let target = crate::word::prev_word(&self.content, sel.head);
            if target == sel.head {
                return false;
            }
            (target, sel.head)
        };
        self.replace_range(start, end, String::new(), CharSelection::cursor(start))
    }

    /// Delete the selection or the next word after the cursor.
    pub fn delete_word(&mut self) -> bool {
        let sel = self.selection_offsets();
        let (start, end) = if !sel.is_cursor() {
            let range = sel.range();
            (range.start, range.end)
        } else {
            let target = crate::word::next_word(&self.content, sel.head);
            if target == sel.head {
                return false;
            }
            (sel.head, target)
        };
        self.replace_range(start, end, String::new(), CharSelection::cursor(start))
    }

    /// Delete from the cursor to the start of the current line (or delete active selection).
    pub fn delete_to_line_start(&mut self) -> bool {
        let sel = self.winc_selection();
        let Some(tx) = winc_edit::delete_to_line_start(&self.content, sel) else {
            return false;
        };
        self.commit_winc_transaction(tx)
    }

    /// Delete from the cursor to the end of the current line (or delete active selection).
    pub fn delete_to_line_end(&mut self) -> bool {
        let sel = self.winc_selection();
        let Some(tx) = winc_edit::delete_to_line_end(&self.content, sel) else {
            return false;
        };
        self.commit_winc_transaction(tx)
    }

    /// Insert a newline preserving the current line's indentation, optionally expanding one level
    /// when `rules` indicate the line opens a syntactic block.
    pub fn insert_smart_newline(
        &mut self,
        line_ending: &str,
        indent_spaces: u8,
        rules: IndentRules<'_>,
    ) -> bool {
        let indent_unit = Self::indent_unit_string(indent_spaces);
        let opts =
            Self::winc_edit_options_with_rules(&indent_unit, line_ending, indent_spaces, rules);
        let tx = winc_edit::newline(&self.content, self.winc_selection(), &opts);
        self.commit_winc_transaction(tx)
    }

    /// Indent the cursor or all lines touched by a multi-line selection.
    ///
    /// When the cursor is on leading whitespace of a line without a selection,
    /// align directly to the contextual block indent of the nearest preceding
    /// non-blank line if that target indent is deeper than the cursor column.
    pub fn indent_selection(&mut self, indent_spaces: u8, rules: IndentRules<'_>) -> bool {
        let indent_unit = Self::indent_unit_string(indent_spaces);
        if self.selection.is_cursor() {
            if let Some(target_indent) =
                self.contextual_line_start_indent(&indent_unit, rules.indent_after)
            {
                let (line_idx, col) = self.selection.start;
                let line_start = self.content.line_to_char(line_idx);
                let cursor_offset = line_start + col;
                let existing = self.content.slice(line_start..cursor_offset).to_string();
                let target_chars = target_indent.chars().count();
                if target_chars > existing.chars().count() {
                    let after = CharSelection::cursor(line_start + target_chars);
                    return self.replace_range(line_start, cursor_offset, target_indent, after);
                }
            }
        }
        let opts = Self::winc_edit_options_with_rules(&indent_unit, "\n", indent_spaces, rules);
        let tx = winc_edit::indent(&self.content, self.winc_selection(), &opts);
        self.commit_winc_transaction(tx)
    }

    fn contextual_line_start_indent(
        &self,
        indent_unit: &str,
        indent_after: &[char],
    ) -> Option<String> {
        let (line_idx, col) = self.selection.start;
        if line_idx == 0 || line_idx >= self.content.len_lines() {
            return None;
        }
        let line_slice = self.content.line(line_idx);
        // Only apply contextual alignment when everything before the caret on this line is whitespace.
        if line_slice.chars().take(col).any(|c| c != ' ' && c != '\t') {
            return None;
        }
        let scan_start = line_idx.saturating_sub(128);
        for prev_idx in (scan_start..line_idx).rev() {
            let prev_line = self.content.line(prev_idx).to_string();
            let trimmed_end = prev_line.trim_end_matches(['\r', '\n', ' ', '\t']);
            if trimmed_end.is_empty() {
                continue;
            }
            let leading: String = prev_line
                .chars()
                .take_while(|&c| c == ' ' || c == '\t')
                .collect();
            let opens_block = !indent_after.is_empty()
                && trimmed_end
                    .chars()
                    .last()
                    .is_some_and(|c| indent_after.contains(&c));
            let mut target = leading;
            if opens_block {
                target.push_str(indent_unit);
            }
            return (!target.is_empty()).then_some(target);
        }
        None
    }

    /// Indent every non-blank line touched by the cursor or selection (e.g. `Cmd+]`).
    pub fn indent_lines(&mut self, indent_spaces: u8) -> bool {
        let indent_unit = Self::indent_unit_string(indent_spaces);
        let opts = Self::winc_edit_options(&indent_unit, "\n", indent_spaces);
        let tx = winc_edit::indent_lines(&self.content, self.winc_selection(), &opts);
        self.commit_winc_transaction(tx)
    }

    /// Outdent (Shift+Tab / `Cmd+[`) all lines touched by the current selection.
    pub fn outdent_selection(&mut self, indent_spaces: u8) -> bool {
        let indent_unit = Self::indent_unit_string(indent_spaces);
        let opts = Self::winc_edit_options(&indent_unit, "\n", indent_spaces);
        let Some(tx) = winc_edit::outdent(&self.content, self.winc_selection(), &opts) else {
            return false;
        };
        self.commit_winc_transaction(tx)
    }

    /// Toggle line comments (or fallback block comments) on the current line or selected lines.
    pub fn toggle_comment(
        &mut self,
        line_comment: Option<&str>,
        block_comment: Option<(&str, &str)>,
    ) -> bool {
        if line_comment.is_none() && block_comment.is_none() {
            return false;
        }
        let mut opts = Self::winc_edit_options("  ", "\n", 2);
        opts.line_comment = line_comment;
        opts.block_comment = block_comment;
        if let Some(tx) = winc_edit::toggle_comment(&self.content, self.winc_selection(), &opts) {
            return self.commit_winc_transaction(tx);
        }

        // Allow toggling a line comment on a single empty/whitespace-only line
        // so users can press Cmd+/ on a blank line and start typing a comment.
        let Some(prefix) = line_comment else {
            return false;
        };
        let sel = self.selection_offsets();
        if !sel.is_cursor() {
            return false;
        }
        let line_idx = self.content.char_to_line(sel.head);
        let line_text = self.content.line(line_idx).to_string();
        let trimmed = line_text.trim_end_matches(['\r', '\n']);
        if !trimmed.trim().is_empty() {
            return false;
        }
        let insert_at = self.content.line_to_char(line_idx) + trimmed.chars().count();
        let after = insert_at + prefix.chars().count();
        self.replace_range(
            insert_at,
            insert_at,
            prefix.to_owned(),
            CharSelection::cursor(after),
        )
    }

    /// Toggle a block comment (`open` ... `close`) around the current selection,
    /// or insert an empty block comment at the cursor and place the caret inside.
    pub fn toggle_block_comment(&mut self, open: &str, close: &str) -> bool {
        if open.is_empty() || close.is_empty() {
            return false;
        }
        let range = self.selection_offsets().range();
        let (start, end) = (range.start, range.end);
        let open_chars = open.chars().count();
        let close_chars = close.chars().count();

        if start == end {
            let inserted = format!("{open}  {close}");
            let caret = start + open_chars + 1;
            return self.replace_range(start, end, inserted, CharSelection::cursor(caret));
        }

        let selected = self.content.slice(start..end).to_string();
        // Case 1: selection itself starts with `open` and ends with `close`.
        if selected.starts_with(open)
            && selected.ends_with(close)
            && selected.len() >= open.len() + close.len()
        {
            let inner = &selected[open.len()..selected.len() - close.len()];
            let unwrapped = inner
                .strip_prefix(' ')
                .and_then(|rest| rest.strip_suffix(' '))
                .unwrap_or(inner);
            let after_end = start + unwrapped.chars().count();
            return self.replace_range(
                start,
                end,
                unwrapped.to_owned(),
                CharSelection::new(start, after_end),
            );
        }

        // Case 2: delimiters sit immediately outside the selection.
        let total_chars = self.content.len_chars();
        if start >= open_chars && end + close_chars <= total_chars {
            let before_matches = self.content.slice(start - open_chars..start) == open;
            let after_matches = self.content.slice(end..end + close_chars) == close;
            if before_matches && after_matches {
                let outer_start = start - open_chars;
                let outer_end = end + close_chars;
                let after_end = outer_start + selected.chars().count();
                return self.replace_range(
                    outer_start,
                    outer_end,
                    selected,
                    CharSelection::new(outer_start, after_end),
                );
            }
        }

        // Case 3: wrap the selection with `open` and `close`.
        let wrapped = format!("{open} {selected} {close}");
        let after_end = start + wrapped.chars().count();
        self.replace_range(start, end, wrapped, CharSelection::new(start, after_end))
    }

    /// Delete the current line or all lines covered by the selection.
    pub fn delete_lines(&mut self) -> bool {
        let Some(tx) = winc_edit::delete_lines(&self.content, self.winc_selection()) else {
            return false;
        };
        self.commit_winc_transaction(tx)
    }

    /// Swap the current line(s) with the adjacent line above (`down == false`) or below.
    pub fn move_lines(&mut self, down: bool) -> bool {
        let Some(tx) = winc_edit::move_lines(&self.content, self.winc_selection(), down) else {
            return false;
        };
        self.commit_winc_transaction(tx)
    }

    /// Duplicate the current line(s) above (`down == false`) or below.
    pub fn copy_lines(&mut self, down: bool, line_ending: &str, indent_spaces: u8) -> bool {
        let indent_unit = Self::indent_unit_string(indent_spaces);
        let opts = Self::winc_edit_options(&indent_unit, line_ending, indent_spaces);
        let tx = winc_edit::copy_lines(&self.content, self.winc_selection(), down, &opts);
        self.commit_winc_transaction(tx)
    }

    /// Insert whole-line text above the current line (matching whole-line copy/cut paste).
    pub fn insert_lines_above(&mut self, lines: &str) -> bool {
        if lines.is_empty() {
            return false;
        }
        let tx = winc_edit::insert_lines_above(&self.content, self.winc_selection(), lines);
        self.commit_winc_transaction(tx)
    }

    /// Toggle case of the selection or word at the caret (uppercase if any char is lowercase,
    /// otherwise lowercase).
    pub fn toggle_case(&mut self) -> bool {
        let Some(tx) =
            winc_transform::change_case(&self.content, self.winc_selection(), WincCase::Toggle)
        else {
            return false;
        };
        self.commit_winc_transaction(tx)
    }

    fn indent_unit_string(indent_spaces: u8) -> String {
        match indent_spaces {
            0 => "\t".to_owned(),
            width => " ".repeat(usize::from(width)),
        }
    }

    fn winc_edit_options<'a>(
        indent_unit: &'a str,
        line_ending: &'a str,
        indent_spaces: u8,
    ) -> WincEditOptions<'a> {
        Self::winc_edit_options_with_rules(
            indent_unit,
            line_ending,
            indent_spaces,
            IndentRules::default(),
        )
    }

    fn winc_edit_options_with_rules<'a>(
        indent_unit: &'a str,
        line_ending: &'a str,
        indent_spaces: u8,
        rules: IndentRules<'a>,
    ) -> WincEditOptions<'a> {
        WincEditOptions {
            tab_width: if indent_spaces == 0 {
                4
            } else {
                usize::from(indent_spaces)
            },
            indent_unit,
            line_ending,
            indent_after: rules.indent_after,
            tag_indent: rules.tag_indent,
            line_comment: rules.line_comment,
            block_comment: None,
            single_quote_string: rules.single_quote_string,
            brackets: None,
        }
    }

    fn winc_selection(&self) -> WincSelection {
        let offsets = self.selection_offsets();
        WincSelection::new(offsets.anchor, offsets.head)
    }

    fn set_winc_selection(&mut self, selection: WincSelection) {
        self.set_selection_offsets_unchecked(CharSelection::new(selection.anchor, selection.head));
    }

    fn clamped_pos_to_offset(&self, pos: (usize, usize)) -> usize {
        let line = pos.0.min(self.content.len_lines().saturating_sub(1));
        let col = pos.1.min(self.visible_line_len(line));
        self.pos_to_char_offset((line, col))
    }

    fn commit_winc_transaction(&mut self, tx: winc_edit::Transaction) -> bool {
        if tx.changes.is_empty() {
            return false;
        }
        let mut delta: isize = 0;
        let mut edits = Vec::with_capacity(tx.changes.len());
        for change in tx.changes {
            let orig_start = change.start.saturating_add_signed(-delta);
            let removed_len = change.removed.chars().count();
            let inserted_len = change.inserted.chars().count();
            edits.push(TextEdit::new(
                orig_start..orig_start + removed_len,
                change.removed,
                change.inserted,
            ));
            delta += inserted_len as isize - removed_len as isize;
        }
        let batch = EditBatch::new(
            edits,
            CharSelection::new(tx.before.anchor, tx.before.head),
            CharSelection::new(tx.after.anchor, tx.after.head),
        );
        self.goal_cell = None;
        self.commit_batch(batch);
        true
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
        self.goal_cell = None;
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
                let end_offset =
                    (start_offset + old_text.chars().count()).min(self.content.len_chars());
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

/// Returns `true` when `offset` is immediately preceded by a standalone 1- or
/// 2-character string literal prefix such as Python `f`, `r`, `b`, `u`, `rb`,
/// `br`, `rf`, `fr` (case-insensitive).
fn is_string_literal_prefix(rope: &Rope, offset: usize) -> bool {
    if offset == 0 {
        return false;
    }
    let last = rope.char(offset - 1).to_ascii_lowercase();
    let is_prefix_char = |c: char| matches!(c, 'f' | 'r' | 'b' | 'u');
    if !is_prefix_char(last) {
        return false;
    }
    let boundary_ok = |idx: usize| {
        idx == 0 || {
            let before = rope.char(idx - 1);
            !before.is_alphanumeric() && before != '_'
        }
    };
    if boundary_ok(offset - 1) {
        return true;
    }
    if offset >= 2 {
        let prev = rope.char(offset - 2).to_ascii_lowercase();
        let valid_pair = matches!(
            (prev, last),
            ('r', 'f') | ('f', 'r') | ('r', 'b') | ('b', 'r')
        );
        if valid_pair && boundary_ok(offset - 2) {
            return true;
        }
    }
    false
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

    #[test]
    fn word_selection_extension_and_collapse_preserve_direction() {
        let mut editor = Editor::new();
        editor.insert("alpha beta gamma");
        editor.move_cursor_to((0, 7));

        let word = editor.select_word_at((0, 7));
        assert_eq!(word, (6, 10));
        assert_eq!(editor.selection_offsets(), CharSelection::new(6, 10));

        // Left arrow without Shift collapses to selection start.
        editor.move_left_ext(false, false);
        assert_eq!(editor.selection_offsets(), CharSelection::cursor(6));

        // Shift+Word right stops at the end of the current word ("beta").
        editor.move_right_ext(true, true);
        assert_eq!(editor.selection_offsets(), CharSelection::new(6, 10));

        // Right arrow without Shift collapses to selection end.
        editor.move_right_ext(false, false);
        assert_eq!(editor.selection_offsets(), CharSelection::cursor(10));

        // Shift+Word left extends backward to word start.
        editor.move_left_ext(true, true);
        assert_eq!(editor.selection_offsets(), CharSelection::new(10, 6));
    }

    #[test]
    fn smart_home_and_vertical_goal_column_work_across_short_lines() {
        let mut editor = Editor::new();
        editor.insert("    abcdef\nx\n    012345");
        editor.move_cursor_to((0, 8));

        // Smart home stops at first non-whitespace, then toggles to column 0.
        editor.move_smart_home(false);
        assert_eq!(editor.selection.end, (0, 4));
        editor.move_smart_home(false);
        assert_eq!(editor.selection.end, (0, 0));

        // Vertical moves preserve visual goal column across a shorter middle line.
        editor.move_cursor_to((0, 8));
        editor.move_vertical_by(1, false, 4);
        assert_eq!(editor.selection.end, (1, 1));
        editor.move_vertical_by(1, false, 4);
        assert_eq!(editor.selection.end, (2, 8));
    }

    #[test]
    fn winc_word_delete_multiline_indent_outdent_and_line_ops_undo_cleanly() {
        let mut editor = Editor::new();
        editor.insert("  first line\n  second line\nthird");

        // Multi-line indent and outdent round-trip through undo.
        editor
            .set_selection_offsets(CharSelection::new(2, 20))
            .unwrap();
        assert!(editor.indent_selection(2, IndentRules::default()));
        assert_eq!(
            editor.get_content(),
            "    first line\n    second line\nthird"
        );
        assert!(editor.outdent_selection(2));
        assert_eq!(editor.get_content(), "  first line\n  second line\nthird");
        assert!(editor.undo());
        assert_eq!(
            editor.get_content(),
            "    first line\n    second line\nthird"
        );
        assert!(editor.undo());
        assert_eq!(editor.get_content(), "  first line\n  second line\nthird");

        // Move line down & duplicate line.
        editor.move_cursor_to((0, 2));
        assert!(editor.move_lines(true));
        assert_eq!(editor.get_content(), "  second line\n  first line\nthird");
        assert!(editor.copy_lines(true, "\n", 2));
        assert_eq!(
            editor.get_content(),
            "  second line\n  first line\n  first line\nthird"
        );
        assert!(editor.delete_lines());
        assert_eq!(editor.get_content(), "  second line\n  first line\nthird");

        // Word backspace & delete-to-line-start.
        editor.move_cursor_to((0, 13));
        assert!(editor.backspace_word(2));
        assert_eq!(editor.get_content(), "  second \n  first line\nthird");
        assert!(editor.delete_to_line_start());
        assert_eq!(editor.get_content(), "\n  first line\nthird");
    }

    #[test]
    fn smart_newline_preserves_indentation() {
        let mut editor = Editor::new();
        editor.insert("    hello");
        assert!(editor.insert_smart_newline("\n", 2, IndentRules::default()));
        assert_eq!(editor.get_content(), "    hello\n    ");
        assert!(editor.undo());
        assert_eq!(editor.get_content(), "    hello");
    }

    #[test]
    fn smart_newline_does_not_auto_indent_after_colon_in_plain_text() {
        let mut plain = Editor::new();
        plain.insert("可能需要风控的地方:");
        assert!(plain.insert_smart_newline("\n", 4, IndentRules::default()));
        assert_eq!(plain.get_content(), "可能需要风控的地方:\n");

        let mut python = Editor::new();
        python.insert("def check():");
        let py_rules = IndentRules {
            indent_after: &[':', '(', '[', '{'],
            ..IndentRules::default()
        };
        assert!(python.insert_smart_newline("\n", 4, py_rules));
        assert_eq!(python.get_content(), "def check():\n    ");
    }

    #[test]
    fn auto_pair_wrap_selection_skip_over_and_delete_pair() {
        let mut editor = Editor::new();
        // Auto-pair at EOF puts caret between delimiters.
        assert!(editor.insert_typed("("));
        assert_eq!(editor.get_content(), "()");
        assert_eq!(editor.selection_offsets(), CharSelection::cursor(1));

        // Typing closing paren skips over instead of duplicating.
        assert!(!editor.insert_typed(")"));
        assert_eq!(editor.get_content(), "()");
        assert_eq!(editor.selection_offsets(), CharSelection::cursor(2));

        // Move back inside empty pair and smart-backspace deletes both delimiters.
        editor.move_left();
        assert!(editor.backspace_smart(2));
        assert_eq!(editor.get_content(), "");

        // Non-empty selection wrapped by quote keeps inner text selected.
        editor.insert("hello");
        editor
            .set_selection_offsets(CharSelection::new(0, 5))
            .unwrap();
        assert!(editor.insert_typed("\""));
        assert_eq!(editor.get_content(), "\"hello\"");
        assert_eq!(editor.selection_offsets(), CharSelection::new(1, 6));
        assert!(editor.undo());
        assert_eq!(editor.get_content(), "hello");
    }

    #[test]
    fn toggle_case_switches_selection_and_word_at_caret_with_undo() {
        let mut editor = Editor::new();
        editor.insert("hello World");

        // No selection: caret inside "World" -> "WORLD", then -> "world".
        editor
            .set_selection_offsets(CharSelection::cursor(8))
            .unwrap();
        assert!(editor.toggle_case());
        assert_eq!(editor.get_content(), "hello WORLD");
        assert!(editor.toggle_case());
        assert_eq!(editor.get_content(), "hello world");

        // Selection spanning both words -> "HELLO WORLD".
        editor
            .set_selection_offsets(CharSelection::new(0, 11))
            .unwrap();
        assert!(editor.toggle_case());
        assert_eq!(editor.get_content(), "HELLO WORLD");
        assert_eq!(editor.selection_offsets(), CharSelection::new(0, 11));

        assert!(editor.undo());
        assert_eq!(editor.get_content(), "hello world");
    }

    #[test]
    fn toggle_comment_handles_line_block_multiline_and_undo() {
        let mut editor = Editor::new();
        editor.insert("  let a = 1;\n    let b = 2;\n\n  let c = 3;");
        editor
            .set_selection_offsets(CharSelection::new(2, 27))
            .unwrap();

        // Line comment aligns at minimum indentation across non-blank lines and skips blank lines.
        assert!(editor.toggle_comment(Some("// "), Some(("/*", "*/"))));
        assert_eq!(
            editor.get_content(),
            "  // let a = 1;\n  //   let b = 2;\n\n  let c = 3;"
        );

        // Toggling again removes the line comments cleanly.
        assert!(editor.toggle_comment(Some("// "), Some(("/*", "*/"))));
        assert_eq!(
            editor.get_content(),
            "  let a = 1;\n    let b = 2;\n\n  let c = 3;"
        );

        // Undo restores the commented state in a single step.
        assert!(editor.undo());
        assert_eq!(
            editor.get_content(),
            "  // let a = 1;\n  //   let b = 2;\n\n  let c = 3;"
        );

        // Block comment fallback for languages without line comments (e.g. HTML / CSS).
        let mut html = Editor::new();
        html.insert("  <div>hi</div>");
        html.move_cursor_to((0, 5));
        assert!(html.toggle_comment(None, Some(("<!--", "-->"))));
        assert_eq!(html.get_content(), "  <!-- <div>hi</div> -->");
        assert!(html.toggle_comment(None, Some(("<!--", "-->"))));
        assert_eq!(html.get_content(), "  <div>hi</div>");

        // Plain text (no comment syntax) is a no-op.
        assert!(!html.toggle_comment(None, None));
    }

    #[test]
    fn indent_lines_indents_current_line_regardless_of_cursor_column() {
        let mut editor = Editor::new();
        editor.insert("alpha\nbeta");
        editor.move_cursor_to((0, 3));
        assert!(editor.indent_lines(2));
        assert_eq!(editor.get_content(), "  alpha\nbeta");
        assert_eq!(editor.selection_offsets(), CharSelection::cursor(5));
        assert!(editor.outdent_selection(2));
        assert_eq!(editor.get_content(), "alpha\nbeta");
    }

    #[test]
    fn matching_bracket_finds_nested_pairs_for_single_caret_only() {
        let mut editor = Editor::new();
        editor.insert("fn f() {\n  let x = [1, (2 + 3)];\n}");

        // Caret right before `{` at (0, 7) matches `}` at (2, 0).
        editor.move_cursor_to((0, 7));
        assert_eq!(editor.matching_bracket(), Some(((0, 7), (2, 0))));

        // Caret right after `)` at (1, 21) matches `(` at (1, 14) and `)` at (1, 20).
        editor.move_cursor_to((1, 21));
        assert_eq!(editor.matching_bracket(), Some(((1, 14), (1, 20))));

        // Caret right after `]` at (1, 22) matches `[` at (1, 10) and `]` at (1, 21).
        editor.move_cursor_to((1, 22));
        assert_eq!(editor.matching_bracket(), Some(((1, 10), (1, 21))));

        // Non-empty selection suppresses bracket matching.
        editor
            .set_selection_offsets(CharSelection::new(7, 8))
            .unwrap();
        assert_eq!(editor.matching_bracket(), None);

        // Non-bracket position returns None.
        editor.move_cursor_to((0, 1));
        assert_eq!(editor.matching_bracket(), None);
    }

    #[test]
    fn toggle_comment_supports_empty_lines_and_block_comment_wraps_unwraps() {
        let mut blank = Editor::new();
        blank.insert("  ");
        blank.move_cursor_to((0, 2));
        assert!(blank.toggle_comment(Some("// "), Some(("/*", "*/"))));
        assert_eq!(blank.get_content(), "  // ");
        assert_eq!(blank.selection_offsets(), CharSelection::cursor(5));
        assert!(blank.undo());
        assert_eq!(blank.get_content(), "  ");

        let mut block = Editor::new();
        block.insert("let x = 1;");
        block
            .set_selection_offsets(CharSelection::new(4, 9))
            .unwrap();
        assert!(block.toggle_block_comment("/*", "*/"));
        assert_eq!(block.get_content(), "let /* x = 1 */;");
        // Calling again unwraps the selected block comment.
        assert!(block.toggle_block_comment("/*", "*/"));
        assert_eq!(block.get_content(), "let x = 1;");
        assert!(block.undo());
        assert_eq!(block.get_content(), "let /* x = 1 */;");

        // Empty caret inserts an empty block comment with caret centered inside.
        let mut empty = Editor::new();
        assert!(empty.toggle_block_comment("/*", "*/"));
        assert_eq!(empty.get_content(), "/*  */");
        assert_eq!(empty.selection_offsets(), CharSelection::cursor(3));
    }

    #[test]
    fn word_navigation_and_deletion_split_cjk_and_latin() {
        let mut editor = Editor::new();
        editor.insert("修复Bug问题");
        editor.move_cursor_to((0, 0));

        editor.move_right_ext(true, false);
        assert_eq!(editor.selection_offsets(), CharSelection::cursor(2));
        editor.move_right_ext(true, false);
        assert_eq!(editor.selection_offsets(), CharSelection::cursor(5));

        assert!(editor.backspace_word(2));
        assert_eq!(editor.get_content(), "修复问题");
        assert!(editor.delete_word());
        assert_eq!(editor.get_content(), "修复");
    }

    #[test]
    fn quote_autopair_supports_string_prefixes_and_avoids_contractions() {
        let mut editor = Editor::new();
        editor.insert("x = f");
        assert!(editor.insert_typed("\""));
        assert_eq!(editor.get_content(), "x = f\"\"");
        assert_eq!(editor.selection_offsets(), CharSelection::cursor(6));

        let mut raw_bytes = Editor::new();
        raw_bytes.insert("rb");
        assert!(raw_bytes.insert_typed("'"));
        assert_eq!(raw_bytes.get_content(), "rb''");
        assert_eq!(raw_bytes.selection_offsets(), CharSelection::cursor(3));

        let mut contraction = Editor::new();
        contraction.insert("don");
        assert!(contraction.insert_typed("'"));
        assert_eq!(contraction.get_content(), "don'");
    }

    #[test]
    fn paragraph_motion_moves_and_extends_selection() {
        let mut editor = Editor::new();
        editor.insert("first\nline\n\nsecond\nblock");
        editor.move_cursor_to((0, 0));

        editor.move_paragraph_down(true);
        let range = editor.selection_offsets().range();
        assert_eq!(editor.content.slice(range).to_string(), "first\nline\n");

        editor.move_paragraph_down(false);
        assert_eq!(
            editor.selection_offsets(),
            CharSelection::cursor(editor.get_content().chars().count())
        );

        editor.move_paragraph_up(false);
        assert_eq!(editor.selection.end, (3, 0));
    }

    #[test]
    fn tab_at_line_start_aligns_to_contextual_block_indent() {
        let mut editor = Editor::new();
        editor.insert("    if ready {\n\n}");
        editor.move_cursor_to((1, 0));
        let rust_rules = IndentRules {
            indent_after: &['{', '(', '['],
            ..IndentRules::default()
        };

        assert!(editor.indent_selection(2, rust_rules));
        // Previous non-blank line has 4 spaces and ends with `{`, so target is 6 spaces.
        assert_eq!(editor.get_content(), "    if ready {\n      \n}");
        assert_eq!(editor.selection.end, (1, 6));

        // Pressing Tab again once aligned indents by one normal unit.
        assert!(editor.indent_selection(2, rust_rules));
        assert_eq!(editor.get_content(), "    if ready {\n        \n}");
    }

    #[test]
    fn consecutive_backspaces_and_deletes_coalesce_into_single_undo_step() {
        let mut editor = Editor::new();
        editor.insert("abcdef");
        assert!(editor.backspace_smart(2));
        assert!(editor.backspace_smart(2));
        assert!(editor.backspace_smart(2));
        assert_eq!(editor.get_content(), "abc");

        // Single undo restores all three consecutive backspaces at once.
        assert!(editor.undo());
        assert_eq!(editor.get_content(), "abcdef");

        // Consecutive forward deletes also coalesce into one undo step.
        editor.move_cursor_to((0, 0));
        assert!(editor.delete().is_some());
        assert!(editor.delete().is_some());
        assert_eq!(editor.get_content(), "cdef");
        assert!(editor.undo());
        assert_eq!(editor.get_content(), "abcdef");
    }
}
