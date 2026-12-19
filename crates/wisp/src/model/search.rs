//! Workspace full-text search and in-block find/replace operations.

use super::AppModel;
use anyhow::{Context, Result};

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

impl AppModel {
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
            .set_selection_offsets(wisp_editor::CharSelection::new(from, to));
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
                wisp_editor::CharSelection::cursor(range.start + replacement.chars().count());
            let batch = wisp_editor::EditBatch::new(
                vec![wisp_editor::TextEdit::new(range, removed, replacement)],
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
            edits.push(wisp_editor::TextEdit::new(start..end, removed, replacement));
            let post_start = start.saturating_add_signed(delta);
            last_end = post_start + rep_chars;
            delta += rep_chars as isize - (end - start) as isize;
        }
        let batch = wisp_editor::EditBatch::new(
            edits,
            before,
            wisp_editor::CharSelection::cursor(last_end),
        );
        editor.apply_batch(batch)?;
        self.mark_content_changed()?;
        Ok(count)
    }

    /// Recompute literal, case-sensitive workspace results only after a query or text edit.
    /// The first 100 matching lines are retained, with bounded preview strings.
    pub fn refresh_search(&mut self, query: &str) -> Result<()> {
        if self.search_query == query && self.search_revision == self.content_revision {
            return Ok(());
        }
        let mut results = Vec::new();
        if !query.is_empty() {
            let active_id = self.active_block_id().ok();
            'documents: for (document_index, document) in
                self.workspace.documents.iter().enumerate()
            {
                for (block_index, block) in document.blocks.iter().enumerate() {
                    if wisp_core::is_todo_language(&block.language) {
                        let raw = if active_id.as_deref() == Some(block.id.as_str())
                            && self.active_unsynced
                        {
                            self.editor()?.get_content()
                        } else {
                            block.content.clone()
                        };
                        let todo = wisp_core::TodoList::from_storage_str(&raw);
                        for (line, text) in todo.searchable_lines().into_iter().enumerate() {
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
                        continue;
                    }
                    if active_id.as_deref() == Some(block.id.as_str()) {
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

    /// Cached search results for the current query/content revision.
    pub(crate) fn search_results(&self) -> &[SearchResult] {
        &self.search_results
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn find_char_matches_supports_multiline_and_tabs() {
        let text = "key:\tval\nnext\nkey:\tval\nnext";
        let matches = find_char_matches(text, "key:\tval\nnext", true);
        assert_eq!(matches, vec![(0, 13), (14, 27)]);

        let ci_matches = find_char_matches(text, "KEY:\tVAL\nNEXT", false);
        assert_eq!(ci_matches, vec![(0, 13), (14, 27)]);
    }
}
