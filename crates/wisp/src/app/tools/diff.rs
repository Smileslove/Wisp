//! Diff tool controller: owns both side-by-side editors, options, computed diff
//! state, hunk navigation, and pure keyboard handling for the Diff workspace.

use super::{ToolKeyContext, ToolKeyOutcome};
use crate::shortcuts::{self, Command};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use winit::keyboard::{Key, NamedKey};
use wisp_editor::{CharSelection as EditorCharSelection, EditBatch, Editor, TextEdit};
use wisp_format::{
    CancellationToken, CharSelection as FormatSelection, FormatOutcome, FormatRequest, FormatScope,
    FormatStyle, FormatterRegistry, IndentStyle, LanguageOrigin, LineEnding,
};
use wisp_syntax::Language;
use wisp_tools::diff::{
    self, DiffFileKind, DiffImageBuffer, DiffOptions, DiffResult, FolderDiffResult, ImageDiffResult,
};
use wisp_ui::{DiffPane, DiffPaneSelection, TextPosition};

/// Self-contained state and operations for the side-by-side Diff tool.
pub(in crate::app) struct DiffController {
    pub(in crate::app) left_editor: Editor,
    pub(in crate::app) right_editor: Editor,
    pub(in crate::app) left_label: Option<String>,
    pub(in crate::app) right_label: Option<String>,
    pub(in crate::app) left_path: Option<PathBuf>,
    pub(in crate::app) right_path: Option<PathBuf>,
    pub(in crate::app) left_image: Option<DiffImageBuffer>,
    pub(in crate::app) right_image: Option<DiffImageBuffer>,
    pub(in crate::app) image_diff: Option<ImageDiffResult>,
    pub(in crate::app) left_dir: Option<PathBuf>,
    pub(in crate::app) right_dir: Option<PathBuf>,
    pub(in crate::app) folder_diff: Option<FolderDiffResult>,
    pub(in crate::app) folder_drilldown_active: bool,
    pub(in crate::app) options: DiffOptions,
    pub(in crate::app) expanded_folds: BTreeSet<usize>,
    pub(in crate::app) manual_language: Option<&'static str>,
    pub(in crate::app) result: DiffResult,
    pub(in crate::app) active_hunk: Option<usize>,
    folder_bg_gen: u64,
    folder_bg_rx: Option<std::sync::mpsc::Receiver<(u64, Option<FolderDiffResult>)>>,
}

impl DiffController {
    pub(in crate::app) fn new() -> Self {
        Self {
            left_editor: Editor::new(),
            right_editor: Editor::new(),
            left_label: None,
            right_label: None,
            left_path: None,
            right_path: None,
            left_image: None,
            right_image: None,
            image_diff: None,
            left_dir: None,
            right_dir: None,
            folder_diff: None,
            folder_drilldown_active: false,
            options: DiffOptions::default(),
            expanded_folds: BTreeSet::new(),
            manual_language: None,
            result: DiffResult::default(),
            active_hunk: None,
            folder_bg_gen: 0,
            folder_bg_rx: None,
        }
    }

    pub(in crate::app) fn editor(&self, pane: DiffPane) -> &Editor {
        match pane {
            DiffPane::Left => &self.left_editor,
            DiffPane::Right => &self.right_editor,
        }
    }

    pub(in crate::app) fn editor_mut(&mut self, pane: DiffPane) -> &mut Editor {
        match pane {
            DiffPane::Left => &mut self.left_editor,
            DiffPane::Right => &mut self.right_editor,
        }
    }

    pub(in crate::app) fn pane_selection(&self, pane: DiffPane) -> DiffPaneSelection {
        let editor = self.editor(pane);
        DiffPaneSelection {
            anchor: TextPosition {
                line: editor.selection.start.0,
                column: editor.selection.start.1,
            },
            caret: TextPosition {
                line: editor.selection.end.0,
                column: editor.selection.end.1,
            },
        }
    }

    pub(in crate::app) fn set_pane_text(&mut self, pane: DiffPane, text: String) {
        let editor = self.editor_mut(pane);
        let before = editor.selection_offsets();
        let len_chars = editor.content.len_chars();
        let removed = editor.content.to_string();
        if removed == text {
            editor.move_to_end();
            return;
        }
        let after = EditorCharSelection::cursor(text.chars().count());
        let batch = EditBatch::new(
            vec![TextEdit::new(0..len_chars, removed, text)],
            before,
            after,
        );
        if editor.apply_batch(batch).is_err() {
            *editor = Editor::new();
        }
    }

    pub(in crate::app) fn selected_text(&self, pane: DiffPane) -> String {
        let editor = self.editor(pane);
        let range = editor.selection_offsets().range();
        if range.is_empty() {
            editor.get_content()
        } else {
            editor.content.slice(range).to_string()
        }
    }

    pub(in crate::app) fn select_all(&mut self, pane: DiffPane) {
        let editor = self.editor_mut(pane);
        let len = editor.content.len_chars();
        let _ = editor.set_selection_offsets(EditorCharSelection::new(0, len));
    }

    pub(in crate::app) fn select_word_at(
        &mut self,
        pane: DiffPane,
        line: usize,
        column: usize,
    ) -> (usize, usize) {
        self.editor_mut(pane).select_word_at((line, column))
    }

    pub(in crate::app) fn select_line_at(&mut self, pane: DiffPane, line: usize) -> (usize, usize) {
        self.editor_mut(pane).select_line_at(line)
    }

    pub(in crate::app) fn drag_select_chars(
        &mut self,
        pane: DiffPane,
        anchor_offset: usize,
        line: usize,
        column: usize,
    ) {
        let editor = self.editor_mut(pane);
        let head = editor.position_to_offset((line, column));
        let len = editor.content.len_chars();
        let _ = editor.set_selection_offsets(EditorCharSelection::new(
            anchor_offset.min(len),
            head.min(len),
        ));
    }

    pub(in crate::app) fn drag_select_words(
        &mut self,
        pane: DiffPane,
        origin: (usize, usize),
        line: usize,
        column: usize,
    ) {
        let editor = self.editor_mut(pane);
        let pos = editor.position_to_offset((line, column));
        let (word_start, word_end) = editor.word_range_at((line, column));
        let len = editor.content.len_chars();
        let (anchor, head) = if pos < origin.0 {
            (origin.1.min(len), word_start.min(len))
        } else {
            (origin.0.min(len), word_end.min(len))
        };
        let _ = editor.set_selection_offsets(EditorCharSelection::new(anchor, head));
    }

    pub(in crate::app) fn drag_select_lines(
        &mut self,
        pane: DiffPane,
        anchor_line: usize,
        line: usize,
    ) {
        let editor = self.editor_mut(pane);
        let (anchor_start, anchor_end) = editor.line_span_offsets(anchor_line);
        let (target_start, target_end) = editor.line_span_offsets(line);
        let (anchor, head) = if line < anchor_line {
            (anchor_end, target_start)
        } else {
            (anchor_start, target_end)
        };
        let _ = editor.set_selection_offsets(EditorCharSelection::new(anchor, head));
    }

    /// Read the active selection, or the current logical line when there is no selection,
    /// without mutating the pane. Used to write to the clipboard before deleting on Cut.
    pub(in crate::app) fn peek_selection_or_line(&self, pane: DiffPane) -> Option<String> {
        let editor = self.editor(pane);
        if editor.content.len_chars() == 0 {
            return None;
        }
        let range = editor.selection_offsets().range();
        if !range.is_empty() {
            Some(editor.content.slice(range).to_string())
        } else {
            let line = editor.selection.end.0;
            let (start, end) = editor.line_span_offsets(line);
            (start < end).then(|| editor.content.slice(start..end).to_string())
        }
    }

    /// Cut the active selection, or the current logical line when there is no selection.
    pub(in crate::app) fn cut_selection_or_line(&mut self, pane: DiffPane) -> Option<String> {
        let editor = self.editor_mut(pane);
        if editor.content.len_chars() == 0 {
            return None;
        }
        let range = editor.selection_offsets().range();
        let text = if !range.is_empty() {
            let cut = editor.content.slice(range).to_string();
            editor.backspace();
            cut
        } else {
            let line = editor.selection.end.0;
            let (start, end) = editor.line_span_offsets(line);
            if start >= end {
                return None;
            }
            let cut = editor.content.slice(start..end).to_string();
            let _ = editor.set_selection_offsets(EditorCharSelection::new(start, end));
            editor.backspace();
            cut
        };
        self.recompute();
        Some(text)
    }

    /// Delete the active selection, or the current logical line when there is no selection.
    pub(in crate::app) fn delete_selection_or_line(&mut self, pane: DiffPane) -> bool {
        let editor = self.editor_mut(pane);
        if editor.content.len_chars() == 0 {
            return false;
        }
        let range = editor.selection_offsets().range();
        if !range.is_empty() {
            editor.backspace();
        } else {
            let line = editor.selection.end.0;
            let (start, end) = editor.line_span_offsets(line);
            if start >= end {
                return false;
            }
            let _ = editor.set_selection_offsets(EditorCharSelection::new(start, end));
            editor.backspace();
        }
        self.recompute();
        true
    }

    pub(in crate::app) fn effective_language(&self) -> &'static str {
        self.manual_language.unwrap_or(self.result.language_hint)
    }

    pub(in crate::app) fn set_manual_language(&mut self, lang_id: &'static str) {
        if lang_id == "auto" {
            self.manual_language = None;
        } else {
            self.manual_language = Some(lang_id);
        }
    }

    pub(in crate::app) fn expand_fold(&mut self, fold_id: usize) {
        if self.expanded_folds.insert(fold_id) {
            self.recompute();
        }
    }

    pub(in crate::app) fn apply_hunk(&mut self, hunk_index: usize, to_right: bool) -> bool {
        let Some(hunk) = self.result.hunks.get(hunk_index).copied() else {
            return false;
        };
        let left = self.left_editor.get_content();
        let right = self.right_editor.get_content();
        if to_right {
            let updated = diff::apply_hunk_left_to_right(&left, &right, &hunk);
            self.set_pane_text(DiffPane::Right, updated);
        } else {
            let updated = diff::apply_hunk_right_to_left(&left, &right, &hunk);
            self.set_pane_text(DiffPane::Left, updated);
        }
        self.expanded_folds.clear();
        self.recompute();
        true
    }

    pub(in crate::app) fn unified_patch(&self) -> String {
        let left = self.left_editor.get_content();
        let right = self.right_editor.get_content();
        diff::format_unified_patch(&left, &right, self.options)
    }

    pub(in crate::app) fn clear_pane_meta(&mut self, pane: DiffPane) {
        match pane {
            DiffPane::Left => {
                self.left_label = None;
                self.left_path = None;
                self.left_image = None;
                self.left_dir = None;
            }
            DiffPane::Right => {
                self.right_label = None;
                self.right_path = None;
                self.right_image = None;
                self.right_dir = None;
            }
        }
        self.folder_bg_gen = self.folder_bg_gen.wrapping_add(1);
        self.folder_bg_rx = None;
        self.folder_diff = None;
        self.folder_drilldown_active = false;
        self.recompute_image_diff();
    }

    pub(in crate::app) fn recompute_image_diff(&mut self) {
        self.image_diff = match (self.left_image.as_ref(), self.right_image.as_ref()) {
            (Some(l), Some(r)) => Some(diff::compute_image_pixel_diff(l, r)),
            _ => None,
        };
    }

    pub(in crate::app) fn recompute_folder_diff(&mut self) {
        self.folder_bg_gen = self.folder_bg_gen.wrapping_add(1);
        self.folder_bg_rx = None;
        self.folder_diff = match (self.left_dir.as_deref(), self.right_dir.as_deref()) {
            (Some(l), Some(r)) => diff::compute_folder_diff(l, r).ok(),
            _ => None,
        };
        if self.folder_diff.is_none() {
            self.folder_drilldown_active = false;
        }
    }

    /// Recompute folder diff asynchronously on a worker thread when a wakeup callback is
    /// available (falling back to synchronous computation in headless unit tests).
    pub(in crate::app) fn recompute_folder_diff_with_wake(
        &mut self,
        wake: Option<Box<dyn Fn() + Send>>,
    ) {
        let (Some(left_dir), Some(right_dir)) = (self.left_dir.clone(), self.right_dir.clone())
        else {
            self.folder_bg_gen = self.folder_bg_gen.wrapping_add(1);
            self.folder_bg_rx = None;
            self.folder_diff = None;
            self.folder_drilldown_active = false;
            return;
        };
        let Some(wake) = wake else {
            self.recompute_folder_diff();
            return;
        };
        self.folder_bg_gen = self.folder_bg_gen.wrapping_add(1);
        let gen_id = self.folder_bg_gen;
        let (tx, rx) = std::sync::mpsc::channel();
        self.folder_bg_rx = Some(rx);
        std::thread::spawn(move || {
            let result = diff::compute_folder_diff(&left_dir, &right_dir).ok();
            let _ = tx.send((gen_id, result));
            wake();
        });
    }

    /// Drain completed background folder diff results, dropping stale generations.
    pub(in crate::app) fn poll_background(&mut self) -> bool {
        let Some(rx) = self.folder_bg_rx.as_ref() else {
            return false;
        };
        let mut updated = false;
        let mut finished = false;
        while let Ok((gen_id, result)) = rx.try_recv() {
            finished = true;
            if gen_id == self.folder_bg_gen {
                self.folder_diff = result;
                if self.folder_diff.is_none() {
                    self.folder_drilldown_active = false;
                }
                updated = true;
            }
        }
        if finished {
            self.folder_bg_rx = None;
        }
        updated
    }

    pub(in crate::app) fn open_folder_entry(&mut self, entry_index: usize) -> bool {
        let Some(entry) = self
            .folder_diff
            .as_ref()
            .and_then(|f| f.entries.get(entry_index))
            .cloned()
        else {
            return false;
        };
        let (Some(left_dir), Some(right_dir)) = (self.left_dir.clone(), self.right_dir.clone())
        else {
            return false;
        };
        self.left_image = None;
        self.right_image = None;
        self.image_diff = None;
        self.manual_language = None;

        let rel = &entry.relative_path;
        let left_file = left_dir.join(rel);
        let right_file = right_dir.join(rel);

        if entry.left_size.is_some() && left_file.is_file() {
            if let Err(err) = self.load_single_file_for_drilldown(DiffPane::Left, &left_file, rel) {
                self.left_label = Some(format!("{rel}（读取失败）"));
                self.set_pane_text(DiffPane::Left, err);
            }
        } else {
            self.left_label = Some(format!("{rel}（左侧无此文件）"));
            self.set_pane_text(DiffPane::Left, String::new());
        }
        if entry.right_size.is_some() && right_file.is_file() {
            if let Err(err) = self.load_single_file_for_drilldown(DiffPane::Right, &right_file, rel)
            {
                self.right_label = Some(format!("{rel}（读取失败）"));
                self.set_pane_text(DiffPane::Right, err);
            }
        } else {
            self.right_label = Some(format!("{rel}（右侧无此文件）"));
            self.set_pane_text(DiffPane::Right, String::new());
        }
        self.recompute_image_diff();
        self.expanded_folds.clear();
        self.recompute();
        self.folder_drilldown_active = true;
        true
    }

    fn load_single_file_for_drilldown(
        &mut self,
        pane: DiffPane,
        path: &Path,
        rel_label: &str,
    ) -> Result<(), String> {
        let loaded = diff::load_path_for_diff(path)?;
        match pane {
            DiffPane::Left => {
                self.left_label = Some(rel_label.to_owned());
                self.left_image = if loaded.kind == DiffFileKind::Image {
                    decode_image_for_diff(path).ok()
                } else {
                    None
                };
            }
            DiffPane::Right => {
                self.right_label = Some(rel_label.to_owned());
                self.right_image = if loaded.kind == DiffFileKind::Image {
                    decode_image_for_diff(path).ok()
                } else {
                    None
                };
            }
        }
        if let Some(hint) = loaded.language_hint {
            if self.manual_language.is_none() {
                self.manual_language = Some(hint);
            }
        }
        self.set_pane_text(pane, loaded.text);
        Ok(())
    }

    pub(in crate::app) fn return_to_folder(&mut self) {
        self.left_image = None;
        self.right_image = None;
        self.image_diff = None;
        self.folder_drilldown_active = false;
    }

    pub(in crate::app) fn load_dropped_path(
        &mut self,
        pane: DiffPane,
        path: &Path,
        wake: Option<Box<dyn Fn() + Send>>,
    ) -> Result<DiffFileKind, String> {
        let loaded = diff::load_path_for_diff(path)?;
        let kind = loaded.kind;
        match pane {
            DiffPane::Left => {
                self.left_label = Some(loaded.display_name);
                self.left_path = Some(path.to_path_buf());
                self.left_image = if kind == DiffFileKind::Image {
                    decode_image_for_diff(path).ok()
                } else {
                    None
                };
                self.left_dir = if kind == DiffFileKind::Directory {
                    Some(path.to_path_buf())
                } else {
                    None
                };
            }
            DiffPane::Right => {
                self.right_label = Some(loaded.display_name);
                self.right_path = Some(path.to_path_buf());
                self.right_image = if kind == DiffFileKind::Image {
                    decode_image_for_diff(path).ok()
                } else {
                    None
                };
                self.right_dir = if kind == DiffFileKind::Directory {
                    Some(path.to_path_buf())
                } else {
                    None
                };
            }
        }
        self.folder_drilldown_active = false;
        self.recompute_folder_diff_with_wake(wake);
        self.recompute_image_diff();
        if let Some(hint) = loaded.language_hint {
            if self.manual_language.is_none() {
                self.manual_language = Some(hint);
            }
        } else if matches!(kind, DiffFileKind::Binary) {
            self.manual_language = Some("text");
        }
        self.set_pane_text(pane, loaded.text);
        self.expanded_folds.clear();
        self.recompute();
        Ok(kind)
    }

    pub(in crate::app) fn semantic_sort_both(&mut self) -> bool {
        let mut any_changed = false;
        for pane in [DiffPane::Left, DiffPane::Right] {
            let source = self.editor(pane).get_content();
            if source.trim().is_empty() {
                continue;
            }
            if let Ok(normalized) = diff::normalize_json_semantic(&source) {
                if normalized != source {
                    self.set_pane_text(pane, normalized);
                    any_changed = true;
                }
            }
        }
        if any_changed {
            self.recompute();
        }
        any_changed
    }

    pub(in crate::app) fn format_both(&mut self, indent_spaces: u8) -> bool {
        let lang_hint = self.effective_language();
        let language = Language::from_hint(lang_hint);
        if matches!(language, Language::Text | Language::Unknown) {
            return false;
        }
        let registry = FormatterRegistry::default();
        let cancel = CancellationToken::default();
        let origin = if self.manual_language.is_some() {
            LanguageOrigin::Manual
        } else {
            LanguageOrigin::Automatic
        };
        let style = FormatStyle {
            indent: IndentStyle::Spaces(indent_spaces.clamp(1, 8)),
            line_ending: LineEnding::Lf,
        };

        let mut any_changed = false;
        for pane in [DiffPane::Left, DiffPane::Right] {
            let source = self.editor(pane).get_content();
            if source.trim().is_empty() {
                continue;
            }
            let request = FormatRequest {
                language,
                language_origin: origin,
                raw_language_hint: Some(std::sync::Arc::from(lang_hint)),
                text: std::sync::Arc::from(source.as_str()),
                selection: FormatSelection::caret(0),
                scope: FormatScope::WholeBlock,
                style,
            };
            if let Ok(FormatOutcome::Changed { edits, .. }) = registry.format(&request, &cancel) {
                let mut chars: Vec<char> = source.chars().collect();
                for edit in edits.into_iter().rev() {
                    let start = edit.range.start.min(chars.len());
                    let end = edit.range.end.min(chars.len()).max(start);
                    chars.splice(start..end, edit.replacement.chars());
                }
                let formatted: String = chars.into_iter().collect();
                self.expanded_folds.clear();
                self.set_pane_text(pane, formatted);
                any_changed = true;
            }
        }
        if any_changed {
            self.recompute();
        }
        any_changed
    }

    pub(in crate::app) fn recompute(&mut self) {
        let left = self.left_editor.get_content();
        let right = self.right_editor.get_content();
        self.result =
            diff::compute_diff_with_expanded(&left, &right, self.options, &self.expanded_folds);
        let hunk_count = self.result.hunk_rows.len();
        if hunk_count == 0 {
            self.active_hunk = None;
        } else if let Some(active) = self.active_hunk {
            if active >= hunk_count {
                self.active_hunk = Some(hunk_count - 1);
            }
        }
    }

    pub(in crate::app) fn navigate_hunk(
        &mut self,
        forward: bool,
        ui_font_size: u32,
    ) -> Option<f32> {
        let count = self.result.hunk_rows.len();
        if count == 0 {
            self.active_hunk = None;
            return None;
        }
        let next = match (self.active_hunk, forward) {
            (None, true) => 0,
            (None, false) => count - 1,
            (Some(idx), true) => (idx + 1) % count,
            (Some(idx), false) => (idx + count - 1) % count,
        };
        self.active_hunk = Some(next);
        self.result.hunk_rows.get(next).map(|&(start_row, _)| {
            let row_h = 24.0 * (ui_font_size as f32 / 14.0).clamp(0.85, 1.5);
            (start_row as f32 * row_h - row_h * 3.0).max(0.0)
        })
    }

    pub(super) fn handle_key(
        &mut self,
        ctx: &mut ToolKeyContext<'_>,
        logical_key: &Key,
        command: Option<Command>,
        text: Option<&str>,
    ) -> ToolKeyOutcome {
        let mut outcome = ToolKeyOutcome::default();
        let pane = ctx.shell.diff_focused_pane;

        if matches!(command, Some(Command::Find)) {
            ctx.shell.open_diff_find();
            outcome.reset_caret = true;
            return outcome;
        }

        if ctx.shell.diff_find_focused {
            if let Some(cmd) = command {
                match cmd {
                    Command::Paste | Command::PastePlain => {
                        if let Some(pasted) = ctx.clipboard_text.take() {
                            let single = pasted.replace(['\r', '\n'], " ");
                            ctx.shell.diff_find_insert(&single);
                            outcome.reset_caret = true;
                        }
                    }
                    Command::Copy => {
                        if !ctx.shell.diff_find_query.is_empty() {
                            outcome.copy_to_clipboard = Some(ctx.shell.diff_find_query.clone());
                        }
                    }
                    Command::SelectAll => {}
                    _ => {}
                }
                return outcome;
            }
            let shift = ctx.modifiers.shift_key();
            let primary = shortcuts::primary_pressed(ctx.modifiers);
            match logical_key {
                Key::Named(NamedKey::Escape) => {
                    ctx.shell.close_diff_find();
                    return outcome;
                }
                Key::Named(NamedKey::Enter) => {
                    ctx.shell.step_diff_find(if shift { -1 } else { 1 });
                    return outcome;
                }
                Key::Named(NamedKey::Backspace) => {
                    if primary {
                        ctx.shell.diff_find_query.clear();
                        ctx.shell.diff_find_match_index = 0;
                    } else {
                        ctx.shell.diff_find_backspace();
                    }
                    outcome.reset_caret = true;
                    return outcome;
                }
                _ => {}
            }
            if !primary && !ctx.modifiers.alt_key() {
                if let Some(text) =
                    text.filter(|t| !t.is_empty() && !t.chars().any(char::is_control))
                {
                    ctx.shell.diff_find_insert(text);
                    outcome.reset_caret = true;
                }
            }
            return outcome;
        }

        if let Some(command) = command {
            match command {
                Command::Undo => {
                    if self.editor_mut(pane).undo() {
                        self.recompute();
                    }
                    outcome.reset_caret = true;
                }
                Command::Redo => {
                    if self.editor_mut(pane).redo() {
                        self.recompute();
                    }
                    outcome.reset_caret = true;
                }
                Command::SelectAll => {
                    let editor = self.editor_mut(pane);
                    let len = editor.content.len_chars();
                    let _ = editor.set_selection_offsets(EditorCharSelection::new(0, len));
                    outcome.reset_caret = true;
                }
                Command::Copy => {
                    outcome.copy_to_clipboard = Some(self.selected_text(pane));
                }
                Command::Cut => {
                    if let Some(cut) = self.cut_selection_or_line(pane) {
                        outcome.copy_to_clipboard = Some(cut);
                    }
                    outcome.reset_caret = true;
                }
                Command::Paste | Command::PastePlain => {
                    if let Some(pasted) = ctx.clipboard_text.take() {
                        self.editor_mut(pane).insert(pasted);
                        self.recompute();
                        outcome.reset_caret = true;
                    }
                }
                _ => {}
            }
            return outcome;
        }

        let primary = shortcuts::primary_pressed(ctx.modifiers);
        let shift = ctx.modifiers.shift_key();
        let word = if cfg!(target_os = "macos") {
            ctx.modifiers.alt_key()
        } else {
            ctx.modifiers.control_key()
        };
        let tab_width = usize::from(ctx.indent_spaces.max(1));

        match logical_key {
            Key::Named(NamedKey::Tab) if !primary => {
                ctx.shell.diff_focused_pane = match ctx.shell.diff_focused_pane {
                    DiffPane::Left => DiffPane::Right,
                    DiffPane::Right => DiffPane::Left,
                };
                outcome.reset_caret = true;
                return outcome;
            }
            Key::Named(NamedKey::ArrowLeft) => {
                let editor = self.editor_mut(pane);
                if cfg!(target_os = "macos") && primary {
                    editor.move_line_start(shift);
                } else {
                    editor.move_left_ext(word, shift);
                }
                outcome.reset_caret = true;
                return outcome;
            }
            Key::Named(NamedKey::ArrowRight) => {
                let editor = self.editor_mut(pane);
                if cfg!(target_os = "macos") && primary {
                    editor.move_line_end(shift);
                } else {
                    editor.move_right_ext(word, shift);
                }
                outcome.reset_caret = true;
                return outcome;
            }
            Key::Named(NamedKey::F7) if !primary => {
                if let Some(target_y) = self.navigate_hunk(!shift, ctx.ui_font_size) {
                    ctx.shell.tool_scroll_y = target_y;
                    ctx.shell.request_diff_reveal_hunk();
                }
                return outcome;
            }
            Key::Named(NamedKey::ArrowUp) if ctx.modifiers.alt_key() && !primary => {
                if let Some(target_y) = self.navigate_hunk(false, ctx.ui_font_size) {
                    ctx.shell.tool_scroll_y = target_y;
                    ctx.shell.request_diff_reveal_hunk();
                }
                return outcome;
            }
            Key::Named(NamedKey::ArrowDown) if ctx.modifiers.alt_key() && !primary => {
                if let Some(target_y) = self.navigate_hunk(true, ctx.ui_font_size) {
                    ctx.shell.tool_scroll_y = target_y;
                    ctx.shell.request_diff_reveal_hunk();
                }
                return outcome;
            }
            Key::Named(NamedKey::ArrowUp) => {
                let editor = self.editor_mut(pane);
                if cfg!(target_os = "macos") && primary {
                    editor.move_doc_start(shift);
                } else {
                    editor.move_vertical_by(-1, shift, tab_width);
                }
                outcome.reset_caret = true;
                return outcome;
            }
            Key::Named(NamedKey::ArrowDown) => {
                let editor = self.editor_mut(pane);
                if cfg!(target_os = "macos") && primary {
                    editor.move_doc_end(shift);
                } else {
                    editor.move_vertical_by(1, shift, tab_width);
                }
                outcome.reset_caret = true;
                return outcome;
            }
            Key::Named(NamedKey::Home) => {
                let editor = self.editor_mut(pane);
                if primary {
                    editor.move_doc_start(shift);
                } else {
                    editor.move_line_start(shift);
                }
                outcome.reset_caret = true;
                return outcome;
            }
            Key::Named(NamedKey::End) => {
                let editor = self.editor_mut(pane);
                if primary {
                    editor.move_doc_end(shift);
                } else {
                    editor.move_line_end(shift);
                }
                outcome.reset_caret = true;
                return outcome;
            }
            Key::Named(NamedKey::Backspace) => {
                let indent = ctx.indent_spaces;
                let editor = self.editor_mut(pane);
                let changed = if cfg!(target_os = "macos") && primary {
                    editor.delete_to_line_start()
                } else if word {
                    editor.backspace_word(indent)
                } else {
                    editor.backspace().is_some()
                };
                if changed {
                    self.recompute();
                }
                outcome.reset_caret = true;
                return outcome;
            }
            Key::Named(NamedKey::Delete) => {
                let editor = self.editor_mut(pane);
                let changed = if word {
                    editor.delete_word()
                } else {
                    editor.delete().is_some()
                };
                if changed {
                    self.recompute();
                }
                outcome.reset_caret = true;
                return outcome;
            }
            Key::Named(NamedKey::Enter) if !primary => {
                self.editor_mut(pane).insert("\n");
                self.recompute();
                outcome.reset_caret = true;
                return outcome;
            }
            _ => {}
        }

        if primary || ctx.modifiers.alt_key() {
            return outcome;
        }
        if let Some(text) =
            text.filter(|text| !text.is_empty() && !text.chars().any(char::is_control))
        {
            if self.editor_mut(pane).insert_typed(text) {
                self.recompute();
            }
            outcome.reset_caret = true;
        }
        outcome
    }
}

fn decode_image_for_diff(path: &Path) -> Result<DiffImageBuffer, String> {
    let file_size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    let format_label = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_uppercase())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "IMAGE".to_owned());
    let mut reader = image::ImageReader::open(path)
        .map_err(|e| format!("无法打开图片: {e}"))?
        .with_guessed_format()
        .map_err(|e| format!("无法识别图片格式: {e}"))?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(16_384);
    limits.max_image_height = Some(16_384);
    limits.max_alloc = Some(256 * 1024 * 1024);
    reader.limits(limits);
    let dynamic = reader.decode().map_err(|e| format!("图片解码失败: {e}"))?;
    let orig_width = dynamic.width();
    let orig_height = dynamic.height();
    const MAX_DIM: u32 = 1400;
    let preview = if orig_width > MAX_DIM || orig_height > MAX_DIM {
        dynamic.resize(MAX_DIM, MAX_DIM, image::imageops::FilterType::Triangle)
    } else {
        dynamic
    };
    let rgba_img = preview.to_rgba8();
    Ok(DiffImageBuffer {
        orig_width,
        orig_height,
        width: rgba_img.width(),
        height: rgba_img.height(),
        file_size,
        format_label,
        rgba: rgba_img.into_raw(),
    })
}
