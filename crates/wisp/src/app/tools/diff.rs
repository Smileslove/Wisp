//! Diff tool controller: owns both side-by-side editors, options, computed diff
//! state, hunk navigation, and keyboard handling for the Diff workspace.

use super::super::WispApp;
use crate::shortcuts::{self, Command};
use anyhow::{Context, Result};
use winit::keyboard::{Key, NamedKey};
use wisp_editor::{CharSelection as EditorCharSelection, EditBatch, Editor, TextEdit};
use wisp_tools::diff::{self, DiffOptions, DiffResult};
use wisp_ui::{DiffPane, DiffPaneSelection, TextPosition, UiAction};

/// Self-contained state and operations for the side-by-side Diff tool.
pub(crate) struct DiffController {
    pub(crate) left_editor: Editor,
    pub(crate) right_editor: Editor,
    pub(crate) options: DiffOptions,
    pub(crate) result: DiffResult,
    pub(crate) active_hunk: Option<usize>,
}

impl DiffController {
    pub(crate) fn new() -> Self {
        Self {
            left_editor: Editor::new(),
            right_editor: Editor::new(),
            options: DiffOptions::default(),
            result: DiffResult::default(),
            active_hunk: None,
        }
    }

    pub(crate) fn editor(&self, pane: DiffPane) -> &Editor {
        match pane {
            DiffPane::Left => &self.left_editor,
            DiffPane::Right => &self.right_editor,
        }
    }

    pub(crate) fn editor_mut(&mut self, pane: DiffPane) -> &mut Editor {
        match pane {
            DiffPane::Left => &mut self.left_editor,
            DiffPane::Right => &mut self.right_editor,
        }
    }

    pub(crate) fn pane_selection(&self, pane: DiffPane) -> DiffPaneSelection {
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

    pub(crate) fn set_pane_text(&mut self, pane: DiffPane, text: String) {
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

    pub(crate) fn selected_text(&self, pane: DiffPane) -> String {
        let editor = self.editor(pane);
        let range = editor.selection_offsets().range();
        if range.is_empty() {
            editor.get_content()
        } else {
            editor.content.slice(range).to_string()
        }
    }

    pub(crate) fn recompute(&mut self) {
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

    pub(crate) fn navigate_hunk(&mut self, forward: bool, ui_font_size: u32) -> Option<f32> {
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
}

impl WispApp {
    pub(crate) fn navigate_diff_hunk(&mut self, forward: bool) {
        if let Some(target_y) = self
            .tools
            .diff
            .navigate_hunk(forward, self.session.config.ui_font_size)
        {
            self.shell.tool_scroll_y = target_y;
        }
    }

    pub(crate) fn handle_tools_key(
        &mut self,
        logical_key: &Key,
        command: Option<Command>,
        text: Option<&str>,
    ) -> Result<()> {
        let pane = self.shell.diff_focused_pane;
        if let Some(command) = command {
            match command {
                Command::Palette => {
                    self.open_palette();
                    return Ok(());
                }
                Command::Settings => {
                    self.apply_ui_action(UiAction::ToggleSettingsMenu)?;
                    return Ok(());
                }
                Command::Sidebar => {
                    self.toggle_sidebar();
                    return Ok(());
                }
                Command::Quit => {
                    self.quit_requested = true;
                    return Ok(());
                }
                Command::Undo => {
                    if self.tools.diff.editor_mut(pane).undo() {
                        self.tools.diff.recompute();
                    }
                    self.reset_caret();
                    return Ok(());
                }
                Command::Redo => {
                    if self.tools.diff.editor_mut(pane).redo() {
                        self.tools.diff.recompute();
                    }
                    self.reset_caret();
                    return Ok(());
                }
                Command::SelectAll => {
                    let editor = self.tools.diff.editor_mut(pane);
                    let len = editor.content.len_chars();
                    let _ = editor.set_selection_offsets(EditorCharSelection::new(0, len));
                    self.reset_caret();
                    return Ok(());
                }
                Command::Copy => {
                    let copied = self.tools.diff.selected_text(pane);
                    if let Ok(cb) = self.clipboard_mut() {
                        let _ = cb.set_text(copied);
                    }
                    self.format_status = Some("已复制对比栏文本".to_owned());
                    return Ok(());
                }
                Command::Cut => {
                    let copied = self.tools.diff.selected_text(pane);
                    if let Ok(cb) = self.clipboard_mut() {
                        let _ = cb.set_text(copied);
                    }
                    let editor = self.tools.diff.editor_mut(pane);
                    if editor.selection_offsets().range().is_empty() {
                        self.tools.diff.set_pane_text(pane, String::new());
                    } else {
                        editor.backspace();
                    }
                    self.tools.diff.recompute();
                    self.reset_caret();
                    return Ok(());
                }
                Command::Paste => {
                    if let Ok(pasted) = self
                        .clipboard_mut()
                        .and_then(|cb| cb.get_text().context("clipboard unavailable"))
                    {
                        self.tools.diff.editor_mut(pane).insert(pasted);
                        self.tools.diff.recompute();
                        self.reset_caret();
                    }
                    return Ok(());
                }
                _ => return Ok(()),
            }
        }

        let primary = shortcuts::primary_pressed(self.modifiers);
        let shift = self.modifiers.shift_key();
        let word = if cfg!(target_os = "macos") {
            self.modifiers.alt_key()
        } else {
            self.modifiers.control_key()
        };
        let tab_width = usize::from(self.session.config.indent_spaces.max(1));

        match logical_key {
            Key::Named(NamedKey::Escape) => {
                self.apply_ui_action(UiAction::ShowNotes)?;
                return Ok(());
            }
            Key::Named(NamedKey::Tab) if !primary => {
                self.shell.diff_focused_pane = match self.shell.diff_focused_pane {
                    DiffPane::Left => DiffPane::Right,
                    DiffPane::Right => DiffPane::Left,
                };
                self.reset_caret();
                return Ok(());
            }
            Key::Named(NamedKey::ArrowLeft) => {
                let editor = self.tools.diff.editor_mut(pane);
                if cfg!(target_os = "macos") && primary {
                    editor.move_line_start(shift);
                } else {
                    editor.move_left_ext(word, shift);
                }
                self.reset_caret();
                return Ok(());
            }
            Key::Named(NamedKey::ArrowRight) => {
                let editor = self.tools.diff.editor_mut(pane);
                if cfg!(target_os = "macos") && primary {
                    editor.move_line_end(shift);
                } else {
                    editor.move_right_ext(word, shift);
                }
                self.reset_caret();
                return Ok(());
            }
            Key::Named(NamedKey::F7) if !primary => {
                self.navigate_diff_hunk(!shift);
                return Ok(());
            }
            Key::Named(NamedKey::ArrowUp) if self.modifiers.alt_key() && !primary => {
                self.navigate_diff_hunk(false);
                return Ok(());
            }
            Key::Named(NamedKey::ArrowDown) if self.modifiers.alt_key() && !primary => {
                self.navigate_diff_hunk(true);
                return Ok(());
            }
            Key::Named(NamedKey::ArrowUp) => {
                let editor = self.tools.diff.editor_mut(pane);
                if cfg!(target_os = "macos") && primary {
                    editor.move_doc_start(shift);
                } else {
                    editor.move_vertical_by(-1, shift, tab_width);
                }
                self.reset_caret();
                return Ok(());
            }
            Key::Named(NamedKey::ArrowDown) => {
                let editor = self.tools.diff.editor_mut(pane);
                if cfg!(target_os = "macos") && primary {
                    editor.move_doc_end(shift);
                } else {
                    editor.move_vertical_by(1, shift, tab_width);
                }
                self.reset_caret();
                return Ok(());
            }
            Key::Named(NamedKey::Home) => {
                let editor = self.tools.diff.editor_mut(pane);
                if primary {
                    editor.move_doc_start(shift);
                } else {
                    editor.move_line_start(shift);
                }
                self.reset_caret();
                return Ok(());
            }
            Key::Named(NamedKey::End) => {
                let editor = self.tools.diff.editor_mut(pane);
                if primary {
                    editor.move_doc_end(shift);
                } else {
                    editor.move_line_end(shift);
                }
                self.reset_caret();
                return Ok(());
            }
            Key::Named(NamedKey::Backspace) => {
                let indent = self.session.config.indent_spaces;
                let editor = self.tools.diff.editor_mut(pane);
                let changed = if cfg!(target_os = "macos") && primary {
                    editor.delete_to_line_start()
                } else if word {
                    editor.backspace_word(indent)
                } else {
                    editor.backspace().is_some()
                };
                if changed {
                    self.tools.diff.recompute();
                }
                self.reset_caret();
                return Ok(());
            }
            Key::Named(NamedKey::Delete) => {
                let editor = self.tools.diff.editor_mut(pane);
                let changed = if word {
                    editor.delete_word()
                } else {
                    editor.delete().is_some()
                };
                if changed {
                    self.tools.diff.recompute();
                }
                self.reset_caret();
                return Ok(());
            }
            Key::Named(NamedKey::Enter) if !primary => {
                self.tools.diff.editor_mut(pane).insert("\n");
                self.tools.diff.recompute();
                self.reset_caret();
                return Ok(());
            }
            _ => {}
        }

        if primary || self.modifiers.alt_key() {
            return Ok(());
        }
        if let Some(text) =
            text.filter(|text| !text.is_empty() && !text.chars().any(char::is_control))
        {
            self.tools.diff.editor_mut(pane).insert(text);
            self.tools.diff.recompute();
            self.reset_caret();
        }
        Ok(())
    }
}
