// SPDX-License-Identifier: GPL-3.0-or-later

//! Active-block editor forwarding, selection/movement, and line/comment/case transforms.

use anyhow::{Context, Result};
use wisp_core::Block;
use wisp_editor::{EditBatch, Editor, Selection};

use super::{position_to_offset, AppModel, LineEnding};

impl AppModel {
    /// Apply an optional undoable range replacement followed by an explicit
    /// `(start, end)` cursor/selection update in logical `(line, column)` coordinates.
    ///
    /// Uses a single atomic `EditBatch` so `Cmd+Z` / `Ctrl+Z` restores the exact
    /// pre-edit cursor/selection in one step without leaving synthetic selections.
    pub fn apply_range_edit(
        &mut self,
        replace: Option<((usize, usize), (usize, usize))>,
        replacement_text: &str,
        selection_start: (usize, usize),
        selection_end: (usize, usize),
    ) -> Result<()> {
        if let Some((start, end)) = replace {
            let (before_selection, start_off, end_off, removed, after_selection) = {
                let editor = self.editor()?;
                let before_selection = editor.selection_offsets();
                let a = editor.position_to_offset(start);
                let b = editor.position_to_offset(end);
                let (start_off, end_off) = if a <= b { (a, b) } else { (b, a) };
                if start_off == end_off && replacement_text.is_empty() {
                    (
                        before_selection,
                        start_off,
                        end_off,
                        String::new(),
                        before_selection,
                    )
                } else {
                    let removed = editor.content.slice(start_off..end_off).to_string();
                    let mut preview = editor.content.clone();
                    preview.remove(start_off..end_off);
                    preview.insert(start_off, replacement_text);
                    let mut preview_editor = Editor::new();
                    preview_editor.content = preview;
                    let after_start = preview_editor.position_to_offset(selection_start);
                    let after_end = preview_editor.position_to_offset(selection_end);
                    (
                        before_selection,
                        start_off,
                        end_off,
                        removed,
                        wisp_editor::CharSelection::new(after_start, after_end),
                    )
                }
            };
            if start_off != end_off || !replacement_text.is_empty() {
                let batch = EditBatch::new(
                    vec![wisp_editor::TextEdit {
                        start: start_off,
                        end: end_off,
                        removed,
                        inserted: replacement_text.to_owned(),
                    }],
                    before_selection,
                    after_selection,
                );
                self.editor_mut()?
                    .apply_batch(batch)
                    .context("range edit produced an invalid edit transaction")?;
                self.mark_content_changed()?;
                return Ok(());
            }
        }
        self.move_cursor_to(selection_start.0, selection_start.1)?;
        if selection_end != selection_start {
            self.extend_selection_to(selection_end.0, selection_end.1)?;
        }
        Ok(())
    }

    /// Replace a character column range on `line` in the active block as a single
    /// atomic undoable edit while preserving the user's current cursor/selection.
    pub fn replace_char_range_keep_cursor(
        &mut self,
        line: usize,
        start_col: usize,
        end_col: usize,
        replacement: &str,
    ) -> Result<bool> {
        let (before_selection, start_off, end_off, removed) = {
            let editor = self.editor()?;
            if line >= editor.content.len_lines() {
                return Ok(false);
            }
            let before_selection = editor.selection_offsets();
            let a = editor.position_to_offset((line, start_col));
            let b = editor.position_to_offset((line, end_col));
            let (start_off, end_off) = if a <= b { (a, b) } else { (b, a) };
            let removed = editor.content.slice(start_off..end_off).to_string();
            (before_selection, start_off, end_off, removed)
        };
        if removed == replacement {
            return Ok(false);
        }
        let delta_added = replacement.chars().count() as isize;
        let delta_removed = (end_off - start_off) as isize;
        let shift = delta_added - delta_removed;
        let adjust = |off: usize| -> usize {
            if off <= start_off {
                off
            } else if off >= end_off {
                (off as isize + shift).max(0) as usize
            } else {
                start_off + replacement.chars().count()
            }
        };
        let after_selection = wisp_editor::CharSelection::new(
            adjust(before_selection.anchor),
            adjust(before_selection.head),
        );
        let batch = EditBatch::new(
            vec![wisp_editor::TextEdit {
                start: start_off,
                end: end_off,
                removed,
                inserted: replacement.to_owned(),
            }],
            before_selection,
            after_selection,
        );
        self.editor_mut()?
            .apply_batch(batch)
            .context("single-line range replacement failed")?;
        self.mark_content_changed()?;
        Ok(true)
    }

    /// Read one logical line (without trailing line ending) from `block_index`,
    /// selecting that block first.
    pub fn block_line_text(&mut self, block_index: usize, line: usize) -> Result<Option<String>> {
        self.select_block(block_index)?;
        let editor = self.editor_mut()?;
        if line >= editor.content.len_lines() {
            return Ok(None);
        }
        let slice = editor.content.line(line).to_string();
        Ok(Some(
            slice
                .trim_end_matches('\n')
                .trim_end_matches('\r')
                .to_owned(),
        ))
    }

    /// Read a contiguous slice of logical lines (`start_line..start_line + line_count`)
    /// from `block_index` joined with `\n`, without mutating selection or active block.
    pub fn block_lines_text(
        &self,
        block_index: usize,
        start_line: usize,
        line_count: usize,
    ) -> Option<String> {
        let doc = self.workspace().current_document()?;
        let block = doc.blocks.get(block_index)?;
        let full = if self.active_block_id().ok() == Some(block.id.as_str()) {
            self.editor()
                .ok()
                .map(|e| e.get_content())
                .unwrap_or_else(|| block.content.clone())
        } else {
            block.content.clone()
        };
        if line_count == 0 {
            return Some(String::new());
        }
        let lines: Vec<&str> = full
            .split('\n')
            .map(|l| l.strip_suffix('\r').unwrap_or(l))
            .collect();
        let end = (start_line + line_count).min(lines.len());
        if start_line >= end {
            return Some(String::new());
        }
        Some(lines[start_line..end].join("\n"))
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
        let _ = editor.set_selection_offsets(wisp_editor::CharSelection::new(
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
        let _ = editor.set_selection_offsets(wisp_editor::CharSelection::new(anchor, head));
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
        let _ = editor.set_selection_offsets(wisp_editor::CharSelection::new(anchor, head));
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

    /// Move to the start of the current or previous paragraph.
    pub fn move_paragraph_up(&mut self, extend: bool) -> Result<()> {
        self.editor_mut()?.move_paragraph_up(extend);
        Ok(())
    }

    /// Move past the current paragraph to the next blank line or block end.
    pub fn move_paragraph_down(&mut self, extend: bool) -> Result<()> {
        self.editor_mut()?.move_paragraph_down(extend);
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

    /// Two-step jump toward the previous block (`⌘↑` / `Ctrl+Up`):
    /// - When extending selection (`Shift`), stays inside the active block (`move_doc_start(true)`).
    /// - Otherwise, if not already at `(0, 0)`, jumps to the start of the active block.
    /// - If already at `(0, 0)` and a previous block exists, switches to the previous block's start.
    ///
    /// Returns `true` when the active block changed.
    pub fn jump_previous_block(&mut self, extend: bool) -> Result<bool> {
        if extend {
            self.move_doc_start(true)?;
            return Ok(false);
        }
        let at_start = {
            let editor = self.editor()?;
            editor.selection.is_cursor() && editor.selection.end == (0, 0)
        };
        if !at_start {
            self.move_doc_start(false)?;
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
        self.editor_mut()?.move_cursor_to((0, 0));
        Ok(true)
    }

    /// Two-step jump toward the next block (`⌘↓` / `Ctrl+Down`):
    /// - When extending selection (`Shift`), stays inside the active block (`move_doc_end(true)`).
    /// - Otherwise, if not already at the end of the active block, jumps to its end.
    /// - If already at the end and a next block exists, switches to the next block's end.
    ///
    /// Returns `true` when the active block changed.
    pub fn jump_next_block(&mut self, extend: bool) -> Result<bool> {
        if extend {
            self.move_doc_end(true)?;
            return Ok(false);
        }
        let at_end = {
            let editor = self.editor()?;
            editor.selection.is_cursor()
                && editor.position_to_offset(editor.selection.end) == editor.content.len_chars()
        };
        if !at_end {
            self.move_doc_end(false)?;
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
        self.editor_mut()?.move_to_end();
        Ok(true)
    }

    /// Whether the active block's entire content is currently selected (or the block is empty).
    pub fn is_active_block_fully_selected(&self) -> Result<bool> {
        let editor = self.editor()?;
        let len = editor.content.len_chars();
        if len == 0 {
            return Ok(true);
        }
        let (start, end) = editor.selection.range();
        Ok(editor.position_to_offset(start) == 0 && editor.position_to_offset(end) == len)
    }

    /// Number of blocks in the active note (0 when no note is open).
    pub fn active_document_block_count(&self) -> usize {
        self.workspace
            .current_document()
            .map_or(0, |doc| doc.blocks.len())
    }

    /// Concatenate every block's up-to-date text in the active note, separated by blank lines.
    pub fn all_blocks_text(&mut self) -> Result<String> {
        self.sync_active_block()?;
        let Some(document) = self.workspace.current_document() else {
            return Ok(String::new());
        };
        Ok(document
            .blocks
            .iter()
            .map(|block| block.content.as_str())
            .collect::<Vec<_>>()
            .join("\n\n"))
    }

    /// Clear every block in the active note, leaving a single empty auto-detected block.
    pub fn clear_all_blocks(&mut self) -> Result<bool> {
        if self.workspace.current_document().is_none() {
            return Ok(false);
        }
        self.sync_active_block()?;
        let removed_ids: Vec<String> = {
            let document = self
                .workspace
                .current_document_mut()
                .context("workspace has no active note")?;
            let ids = document.blocks.iter().map(|b| b.id.clone()).collect();
            document.blocks.clear();
            document.add_block(Block::new_auto());
            document.current_block_index = 0;
            ids
        };
        for id in removed_ids {
            self.purge_block_state(&id);
            self.removed_block_ids.insert(id);
        }
        self.rebuild_indices();
        self.active_unsynced = false;
        self.ensure_current_editor()?;
        self.mark_content_changed()?;
        Ok(true)
    }

    /// Insert user-typed text with auto-pairing, selection wrapping, and closing-delimiter skip.
    pub fn insert_typed(&mut self, text: &str) -> Result<bool> {
        let (pair_single_quote, pair_backtick) = self
            .workspace
            .current_document()
            .and_then(|doc| doc.current_block())
            .map(|block| wisp_syntax::auto_pair_rules_for_hint(self.effective_language(block)))
            .unwrap_or((true, true));
        let changed =
            self.editor_mut()?
                .insert_typed_with_rules(text, pair_single_quote, pair_backtick);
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

    fn active_indent_rules(&self) -> Result<wisp_editor::IndentRules<'static>> {
        let block = self
            .workspace
            .current_document()
            .and_then(|doc| doc.current_block())
            .ok_or_else(|| anyhow::anyhow!("no active block"))?;
        let syntax = wisp_syntax::indent_syntax_for_hint(self.effective_language(block));
        Ok(wisp_editor::IndentRules {
            indent_after: syntax.indent_after,
            tag_indent: syntax.tag_indent,
            line_comment: syntax.line_comment,
            single_quote_string: syntax.single_quote_string,
        })
    }

    /// Insert a newline that preserves/expands indentation according to the active block's language.
    pub fn insert_smart_newline(&mut self, indent_spaces: u8) -> Result<bool> {
        let line_ending = match self.line_ending() {
            LineEnding::Lf => "\n",
            LineEnding::CrLf => "\r\n",
        };
        let rules = self.active_indent_rules()?;
        let changed = self
            .editor_mut()?
            .insert_smart_newline(line_ending, indent_spaces, rules);
        if changed {
            self.mark_content_changed()?;
        }
        Ok(changed)
    }

    /// Indent the cursor or all lines touched by a multi-line selection.
    pub fn indent_selection(&mut self, indent_spaces: u8) -> Result<bool> {
        let rules = self.active_indent_rules()?;
        let changed = self.editor_mut()?.indent_selection(indent_spaces, rules);
        if changed {
            self.mark_content_changed()?;
        }
        Ok(changed)
    }

    /// Indent all non-blank lines touched by the cursor or selection.
    pub fn indent_lines(&mut self, indent_spaces: u8) -> Result<bool> {
        let changed = self.editor_mut()?.indent_lines(indent_spaces);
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

    /// Toggle line (or fallback block) comments according to the active block's effective language.
    pub fn toggle_comment(&mut self) -> Result<bool> {
        let syntax = {
            let block = self
                .workspace
                .current_document()
                .and_then(|doc| doc.current_block())
                .ok_or_else(|| anyhow::anyhow!("no active block"))?;
            wisp_syntax::comment_syntax_for_hint(self.effective_language(block))
        };
        if syntax.is_empty() {
            return Ok(false);
        }
        let changed = self.editor_mut()?.toggle_comment(syntax.line, syntax.block);
        if changed {
            self.mark_content_changed()?;
        }
        Ok(changed)
    }

    /// Toggle block comments (`/* ... */`, `<!-- ... -->`, etc.) around the selection or caret.
    pub fn toggle_block_comment(&mut self) -> Result<bool> {
        let block_delimiters = {
            let block = self
                .workspace
                .current_document()
                .and_then(|doc| doc.current_block())
                .ok_or_else(|| anyhow::anyhow!("no active block"))?;
            wisp_syntax::comment_syntax_for_hint(self.effective_language(block)).block
        };
        let Some((open, close)) = block_delimiters else {
            return Ok(false);
        };
        let changed = self.editor_mut()?.toggle_block_comment(open, close);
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

    /// Toggle case of the current selection or word at the caret.
    pub fn toggle_case(&mut self) -> Result<bool> {
        let changed = self.editor_mut()?.toggle_case();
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

    /// Select the complete active block.
    pub fn select_all(&mut self) -> Result<()> {
        let editor = self.editor_mut()?;
        editor.move_to_end();
        let end = editor.selection.start;
        editor.selection = Selection::new((0, 0), end);
        Ok(())
    }

    /// Set the active block's selection to `(start, end)` without editing text.
    pub fn select_range(&mut self, start: (usize, usize), end: (usize, usize)) -> Result<()> {
        let editor = self.editor_mut()?;
        editor.selection = Selection::new(start, end);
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

    /// Return the word under the current caret when no text is selected, or `None` if the caret
    /// is on whitespace or punctuation.
    pub fn word_under_cursor(&self) -> Result<Option<String>> {
        let editor = self.editor()?;
        if !editor.selection.is_cursor() {
            return Ok(None);
        }
        let pos = editor.selection.end;
        let (start, end) = editor.word_range_at(pos);
        if start >= end {
            return Ok(None);
        }
        let word = editor.content.slice(start..end).to_string();
        let has_word_char = word
            .chars()
            .any(|ch| ch.is_alphanumeric() || ch == '_' || !ch.is_ascii());
        Ok((has_word_char && !word.contains('\n') && !word.contains('\r')).then_some(word))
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
}
