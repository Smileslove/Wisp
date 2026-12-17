//! Diff tool controller: owns both side-by-side editors, options, computed diff
//! state, hunk navigation, and pure keyboard handling for the Diff workspace.

use super::{ToolKeyContext, ToolKeyOutcome};
use crate::shortcuts::{self, Command};
use winit::keyboard::{Key, NamedKey};
use wisp_editor::{CharSelection as EditorCharSelection, EditBatch, Editor, TextEdit};
use wisp_tools::diff::{self, DiffOptions, DiffResult};
use wisp_ui::{DiffPane, DiffPaneSelection, TextPosition};

/// Self-contained state and operations for the side-by-side Diff tool.
pub(in crate::app) struct DiffController {
    pub(in crate::app) left_editor: Editor,
    pub(in crate::app) right_editor: Editor,
    pub(in crate::app) options: DiffOptions,
    pub(in crate::app) result: DiffResult,
    pub(in crate::app) active_hunk: Option<usize>,
}

impl DiffController {
    pub(in crate::app) fn new() -> Self {
        Self {
            left_editor: Editor::new(),
            right_editor: Editor::new(),
            options: DiffOptions::default(),
            result: DiffResult::default(),
            active_hunk: None,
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

    pub(in crate::app) fn recompute(&mut self) {
        let left = self.left_editor.get_content();
        let right = self.right_editor.get_content();
        self.result = diff::compute_diff(&left, &right, self.options);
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
                    outcome.copy_to_clipboard = Some(self.selected_text(pane));
                    let editor = self.editor_mut(pane);
                    if editor.selection_offsets().range().is_empty() {
                        self.set_pane_text(pane, String::new());
                    } else {
                        editor.backspace();
                    }
                    self.recompute();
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
