//! Tool workspace controllers mounted on `WispApp`.
//!
//! Each developer tool owns its own controller struct here (`DiffController`,
//! `TextController`, `CodecController`, and future tools) rather than
//! flattening per-tool fields directly onto `WispApp` or coupling tools back to
//! `WispApp` / OS clipboard handles.

pub(super) mod codec;
pub(super) mod diff;
pub(super) mod json_tool;
pub(super) mod jwt;
pub(super) mod regex_tool;
pub(super) mod text;
pub(super) mod time;
pub(super) mod url_tool;

pub(super) use codec::CodecController;
pub(super) use diff::DiffController;
pub(super) use json_tool::JsonController;
pub(super) use jwt::JwtController;
pub(super) use regex_tool::RegexController;
pub(super) use text::TextController;
pub(super) use time::TimeController;
pub(super) use url_tool::UrlController;

use crate::shortcuts::{self, Command};
use winit::keyboard::{Key, NamedKey};
use wisp_editor::{CharSelection as EditorCharSelection, EditBatch, Editor, TextEdit};
use wisp_ui::{
    DiffPaneSelection, JsonToolFocus, RegexToolFocus, ShellState, TextPosition, TextToolFocus,
    ToolKind,
};

/// Minimal host context passed into a tool controller when handling a key event.
pub(super) struct ToolKeyContext<'a> {
    pub(super) shell: &'a mut ShellState,
    pub(super) modifiers: ModifiersState,
    pub(super) indent_spaces: u8,
    pub(super) ui_font_size: u32,
    pub(super) clipboard_text: Option<String>,
}

use winit::keyboard::ModifiersState;

/// Side-effect requests returned by a tool controller to `WispApp`.
#[derive(Default)]
pub(super) struct ToolKeyOutcome {
    pub(super) reset_caret: bool,
    pub(super) copy_to_clipboard: Option<String>,
}

/// Aggregates all interactive tool controllers in the Tools workspace.
pub(super) struct ToolsController {
    pub(super) diff: DiffController,
    pub(super) json: JsonController,
    pub(super) text: TextController,
    pub(super) codec: CodecController,
    pub(super) time: TimeController,
    pub(super) jwt: JwtController,
    pub(super) url: UrlController,
    pub(super) regex: RegexController,
}

impl ToolsController {
    pub(super) fn new() -> Self {
        Self {
            diff: DiffController::new(),
            json: JsonController::new(),
            text: TextController::new(),
            codec: CodecController::new(),
            time: TimeController::new(),
            jwt: JwtController::new(),
            url: UrlController::new(),
            regex: RegexController::new(),
        }
    }

    /// Dispatch a tool-local keyboard event to the active tool controller.
    pub(super) fn handle_key(
        &mut self,
        ctx: &mut ToolKeyContext<'_>,
        logical_key: &Key,
        command: Option<Command>,
        text: Option<&str>,
    ) -> ToolKeyOutcome {
        match ctx.shell.active_tool {
            ToolKind::Diff => self.diff.handle_key(ctx, logical_key, command, text),
            ToolKind::Json => self.json.handle_key(ctx, logical_key, command, text),
            ToolKind::Text => self.text.handle_key(ctx, logical_key, command, text),
            ToolKind::Codec => self.codec.handle_key(ctx, logical_key, command, text),
            ToolKind::Time => self.time.handle_key(ctx, logical_key, command, text),
            ToolKind::Jwt => self.jwt.handle_key(ctx, logical_key, command, text),
            ToolKind::Url => self.url.handle_key(ctx, logical_key, command, text),
            ToolKind::Regex => self.regex.handle_key(ctx, logical_key, command, text),
        }
    }

    /// Insert committed IME text into whichever tool input editor is active.
    pub(super) fn handle_ime_commit(&mut self, shell: &ShellState, text: String) {
        match shell.active_tool {
            ToolKind::Diff => {
                let pane = shell.diff_focused_pane;
                self.diff.editor_mut(pane).insert(text);
                self.diff.recompute();
            }
            ToolKind::Json => {
                self.json.insert_ime(text);
            }
            ToolKind::Text => {
                self.text.insert_ime(text);
            }
            ToolKind::Codec => {
                self.codec.input_editor.insert(text);
                self.codec.recompute();
            }
            ToolKind::Time => {
                self.time.input_editor.insert(text);
                self.time.recompute();
            }
            ToolKind::Jwt => {
                self.jwt.input_editor.insert(text);
                self.jwt.recompute();
            }
            ToolKind::Url => {
                self.url.input_editor.insert(text);
                self.url.recompute();
            }
            ToolKind::Regex => {
                self.regex.insert_ime(text);
            }
        }
    }

    /// Position the caret in the active single-input workbench tool.
    pub(super) fn position_input_caret(
        &mut self,
        active_tool: ToolKind,
        line: usize,
        column: usize,
    ) {
        match active_tool {
            ToolKind::Json => {
                self.json.focus = JsonToolFocus::Input;
                self.json.input_editor.move_cursor_to((line, column));
            }
            ToolKind::Text => {
                self.text.focus = TextToolFocus::Input;
                self.text.input_editor.move_cursor_to((line, column));
            }
            ToolKind::Codec => self.codec.input_editor.move_cursor_to((line, column)),
            ToolKind::Time => self.time.input_editor.move_cursor_to((line, column)),
            ToolKind::Jwt => self.jwt.input_editor.move_cursor_to((line, column)),
            ToolKind::Url => self.url.input_editor.move_cursor_to((line, column)),
            ToolKind::Regex => {
                self.regex.focus = RegexToolFocus::Input;
                self.regex.input_editor.move_cursor_to((line, column));
            }
            ToolKind::Diff => {}
        }
    }
}

/// Project an `Editor` selection into `DiffPaneSelection`.
pub(super) fn editor_selection(editor: &Editor) -> DiffPaneSelection {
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

/// Replace an `Editor`'s entire text as one undoable transaction.
pub(super) fn set_editor_text(editor: &mut Editor, text: String) {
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

/// Shared keyboard editing handler for single-input workbench tools (Text / Codec).
/// Returns `(outcome, content_mutated)`.
pub(super) fn handle_single_editor_key(
    editor: &mut Editor,
    ctx: &mut ToolKeyContext<'_>,
    logical_key: &Key,
    command: Option<Command>,
    text: Option<&str>,
) -> (ToolKeyOutcome, bool) {
    let mut outcome = ToolKeyOutcome::default();
    let mut mutated = false;

    if let Some(command) = command {
        match command {
            Command::Undo => {
                mutated = editor.undo();
                outcome.reset_caret = true;
            }
            Command::Redo => {
                mutated = editor.redo();
                outcome.reset_caret = true;
            }
            Command::SelectAll => {
                let len = editor.content.len_chars();
                let _ = editor.set_selection_offsets(EditorCharSelection::new(0, len));
                outcome.reset_caret = true;
            }
            Command::Copy => {
                let range = editor.selection_offsets().range();
                let copied = if range.is_empty() {
                    editor.get_content()
                } else {
                    editor.content.slice(range).to_string()
                };
                outcome.copy_to_clipboard = Some(copied);
            }
            Command::Cut => {
                let range = editor.selection_offsets().range();
                let copied = if range.is_empty() {
                    editor.get_content()
                } else {
                    editor.content.slice(range).to_string()
                };
                outcome.copy_to_clipboard = Some(copied);
                if editor.selection_offsets().range().is_empty() {
                    set_editor_text(editor, String::new());
                } else {
                    editor.backspace();
                }
                mutated = true;
                outcome.reset_caret = true;
            }
            Command::Paste | Command::PastePlain => {
                if let Some(pasted) = ctx.clipboard_text.take() {
                    editor.insert(pasted);
                    mutated = true;
                    outcome.reset_caret = true;
                }
            }
            Command::IndentLines => {
                mutated = editor.indent_lines(ctx.indent_spaces);
                outcome.reset_caret = true;
            }
            Command::OutdentLines => {
                mutated = editor.outdent_selection(ctx.indent_spaces);
                outcome.reset_caret = true;
            }
            _ => {}
        }
        return (outcome, mutated);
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
        Key::Named(NamedKey::ArrowLeft) => {
            if cfg!(target_os = "macos") && primary {
                editor.move_line_start(shift);
            } else {
                editor.move_left_ext(word, shift);
            }
            outcome.reset_caret = true;
        }
        Key::Named(NamedKey::ArrowRight) => {
            if cfg!(target_os = "macos") && primary {
                editor.move_line_end(shift);
            } else {
                editor.move_right_ext(word, shift);
            }
            outcome.reset_caret = true;
        }
        Key::Named(NamedKey::ArrowUp) => {
            if cfg!(target_os = "macos") && primary {
                editor.move_doc_start(shift);
            } else {
                editor.move_vertical_by(-1, shift, tab_width);
            }
            outcome.reset_caret = true;
        }
        Key::Named(NamedKey::ArrowDown) => {
            if cfg!(target_os = "macos") && primary {
                editor.move_doc_end(shift);
            } else {
                editor.move_vertical_by(1, shift, tab_width);
            }
            outcome.reset_caret = true;
        }
        Key::Named(NamedKey::Home) => {
            if primary {
                editor.move_doc_start(shift);
            } else {
                editor.move_line_start(shift);
            }
            outcome.reset_caret = true;
        }
        Key::Named(NamedKey::End) => {
            if primary {
                editor.move_doc_end(shift);
            } else {
                editor.move_line_end(shift);
            }
            outcome.reset_caret = true;
        }
        Key::Named(NamedKey::Backspace) => {
            editor.backspace();
            mutated = true;
            outcome.reset_caret = true;
        }
        Key::Named(NamedKey::Delete) => {
            editor.delete();
            mutated = true;
            outcome.reset_caret = true;
        }
        Key::Named(NamedKey::Enter) => {
            editor.insert("\n".to_owned());
            mutated = true;
            outcome.reset_caret = true;
        }
        Key::Named(NamedKey::Tab) if !primary => {
            mutated = if shift {
                editor.outdent_selection(ctx.indent_spaces)
            } else {
                editor.indent_selection(ctx.indent_spaces, wisp_editor::IndentRules::default())
            };
            outcome.reset_caret = true;
        }
        _ if !primary && !ctx.modifiers.alt_key() => {
            if let Some(ch) = text.filter(|t| !t.is_empty() && !t.chars().any(char::is_control)) {
                mutated = editor.insert_typed(ch);
                outcome.reset_caret = true;
            }
        }
        _ => {}
    }
    (outcome, mutated)
}
