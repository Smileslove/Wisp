//! Interactive Regex Tester tool controller.

use super::{
    editor_selection, handle_single_editor_key, set_editor_text, ToolKeyContext, ToolKeyOutcome,
};
use crate::shortcuts::{self, Command};
use winit::keyboard::{Key, NamedKey};
use wisp_editor::Editor;
use wisp_tools::regex_tool::{self, RegexFlags, RegexMode, RegexResult};
use wisp_ui::{
    DiffPaneSelection, RegexHighlightView, RegexToolAction, RegexToolFocus, RegexToolMode,
    RegexToolView,
};

#[derive(Debug, Default)]
pub(in crate::app) struct InlineInput {
    pub(in crate::app) text: String,
    pub(in crate::app) cursor: usize,
    pub(in crate::app) selected_all: bool,
}

impl InlineInput {
    pub(in crate::app) fn set(&mut self, value: String) {
        self.cursor = value.chars().count();
        self.text = value;
        self.selected_all = false;
    }

    fn byte_index(&self, char_idx: usize) -> usize {
        self.text
            .char_indices()
            .nth(char_idx)
            .map_or(self.text.len(), |(idx, _)| idx)
    }

    pub(in crate::app) fn insert_str(&mut self, s: &str) {
        let clean: String = s.chars().filter(|&c| c != '\n' && c != '\r').collect();
        if clean.is_empty() {
            return;
        }
        if self.selected_all {
            self.text.clear();
            self.cursor = 0;
            self.selected_all = false;
        }
        let byte = self.byte_index(self.cursor);
        self.text.insert_str(byte, &clean);
        self.cursor += clean.chars().count();
    }

    fn backspace(&mut self, clear_all: bool) -> bool {
        if self.text.is_empty() {
            self.selected_all = false;
            return false;
        }
        if self.selected_all || clear_all {
            self.text.clear();
            self.cursor = 0;
            self.selected_all = false;
            return true;
        }
        if self.cursor == 0 {
            return false;
        }
        let start = self.byte_index(self.cursor - 1);
        let end = self.byte_index(self.cursor);
        self.text.drain(start..end);
        self.cursor -= 1;
        true
    }

    fn delete_forward(&mut self) -> bool {
        if self.text.is_empty() {
            self.selected_all = false;
            return false;
        }
        if self.selected_all {
            self.text.clear();
            self.cursor = 0;
            self.selected_all = false;
            return true;
        }
        let len = self.text.chars().count();
        if self.cursor >= len {
            return false;
        }
        let start = self.byte_index(self.cursor);
        let end = self.byte_index(self.cursor + 1);
        self.text.drain(start..end);
        true
    }
}

pub(in crate::app) struct RegexController {
    pub(in crate::app) pattern: InlineInput,
    pub(in crate::app) replacement: InlineInput,
    pub(in crate::app) input_editor: Editor,
    pub(in crate::app) flags: RegexFlags,
    pub(in crate::app) mode: RegexMode,
    pub(in crate::app) focus: RegexToolFocus,
    pub(in crate::app) result: RegexResult,
    pub(in crate::app) highlight_views: Vec<RegexHighlightView>,
}

impl RegexController {
    pub(in crate::app) fn new() -> Self {
        let mut controller = Self {
            pattern: InlineInput::default(),
            replacement: InlineInput::default(),
            input_editor: Editor::new(),
            flags: RegexFlags::default(),
            mode: RegexMode::Match,
            focus: RegexToolFocus::Pattern,
            result: RegexResult::default(),
            highlight_views: Vec::new(),
        };
        controller.recompute();
        controller
    }

    pub(in crate::app) fn set_input_text(&mut self, text: String) {
        set_editor_text(&mut self.input_editor, text);
        self.recompute();
    }

    pub(in crate::app) fn recompute(&mut self) {
        let input = self.input_editor.get_content();
        self.result = regex_tool::run_regex_tool(
            &self.pattern.text,
            &self.replacement.text,
            &input,
            self.flags,
            self.mode,
        );
        self.highlight_views = self
            .result
            .highlights
            .iter()
            .map(|h| RegexHighlightView {
                line: h.line,
                start_col: h.start_col,
                end_col: h.end_col,
            })
            .collect();
    }

    pub(in crate::app) fn selection(&self) -> DiffPaneSelection {
        editor_selection(&self.input_editor)
    }

    pub(in crate::app) fn insert_ime(&mut self, text: String) {
        match self.focus {
            RegexToolFocus::Pattern => self.pattern.insert_str(&text),
            RegexToolFocus::Replacement => self.replacement.insert_str(&text),
            RegexToolFocus::Input => self.input_editor.insert(text),
        }
        self.recompute();
    }

    pub(in crate::app) fn view(&self) -> RegexToolView<'_> {
        let mode = match self.mode {
            RegexMode::Match => RegexToolMode::Match,
            RegexMode::Replace => RegexToolMode::Replace,
        };
        RegexToolView {
            mode,
            focus: self.focus,
            pattern: self.pattern.text.as_str(),
            pattern_cursor: self.pattern.cursor,
            pattern_selected_all: self.pattern.selected_all,
            replacement: self.replacement.text.as_str(),
            replacement_cursor: self.replacement.cursor,
            replacement_selected_all: self.replacement.selected_all,
            case_insensitive: self.flags.case_insensitive,
            multi_line: self.flags.multi_line,
            dot_all: self.flags.dot_matches_new_line,
            summary: self.result.summary.as_str(),
            error: self.result.error.as_deref(),
            input_char_count: self.input_editor.content.len_chars(),
            highlights: &self.highlight_views,
            input_selection: self.selection(),
        }
    }

    pub(in crate::app) fn apply_action(
        &mut self,
        action: RegexToolAction,
        clipboard_text: Option<String>,
    ) -> ToolKeyOutcome {
        let mut outcome = ToolKeyOutcome::default();
        match action {
            RegexToolAction::SetMode(mode) => {
                self.mode = match mode {
                    RegexToolMode::Match => RegexMode::Match,
                    RegexToolMode::Replace => RegexMode::Replace,
                };
                if self.mode == RegexMode::Match && self.focus == RegexToolFocus::Replacement {
                    self.focus = RegexToolFocus::Pattern;
                }
                self.recompute();
            }
            RegexToolAction::ToggleCaseInsensitive => {
                self.flags.case_insensitive = !self.flags.case_insensitive;
                self.recompute();
            }
            RegexToolAction::ToggleMultiLine => {
                self.flags.multi_line = !self.flags.multi_line;
                self.recompute();
            }
            RegexToolAction::ToggleDotAll => {
                self.flags.dot_matches_new_line = !self.flags.dot_matches_new_line;
                self.recompute();
            }
            RegexToolAction::Focus(target) => {
                self.focus = target;
                self.pattern.selected_all = false;
                self.replacement.selected_all = false;
                outcome.reset_caret = true;
            }
            RegexToolAction::FillSample => {
                self.pattern.set(regex_tool::SAMPLE_PATTERN.to_owned());
                if self.mode == RegexMode::Replace && self.replacement.text.is_empty() {
                    self.replacement.set("[$level] $mod -> $msg".to_owned());
                }
                self.set_input_text(regex_tool::SAMPLE_INPUT.to_owned());
                outcome.reset_caret = true;
            }
            RegexToolAction::PasteInput => {
                if let Some(text) = clipboard_text {
                    self.focus = RegexToolFocus::Input;
                    self.set_input_text(text);
                    outcome.reset_caret = true;
                }
            }
            RegexToolAction::ClearInput => {
                self.set_input_text(String::new());
                outcome.reset_caret = true;
            }
            RegexToolAction::CopyOutput => {
                outcome.copy_to_clipboard = Some(self.result.output.clone());
                outcome.status_message = Some("已复制正则结果".to_owned());
            }
        }
        outcome
    }

    pub(in crate::app) fn handle_key(
        &mut self,
        ctx: &mut ToolKeyContext<'_>,
        logical_key: &Key,
        command: Option<Command>,
        text: Option<&str>,
    ) -> ToolKeyOutcome {
        let primary = shortcuts::primary_pressed(ctx.modifiers);
        if matches!(logical_key, Key::Named(NamedKey::Tab)) && !primary {
            self.pattern.selected_all = false;
            self.replacement.selected_all = false;
            self.focus = match (self.focus, self.mode) {
                (RegexToolFocus::Pattern, RegexMode::Replace) => RegexToolFocus::Replacement,
                (RegexToolFocus::Pattern, RegexMode::Match) => RegexToolFocus::Input,
                (RegexToolFocus::Replacement, _) => RegexToolFocus::Input,
                (RegexToolFocus::Input, _) => RegexToolFocus::Pattern,
            };
            return ToolKeyOutcome {
                reset_caret: true,
                ..ToolKeyOutcome::default()
            };
        }

        match self.focus {
            RegexToolFocus::Pattern => {
                let mut outcome = ToolKeyOutcome::default();
                if handle_inline_input_key(
                    &mut self.pattern,
                    ctx,
                    logical_key,
                    command,
                    text,
                    &mut outcome,
                ) {
                    self.recompute();
                }
                outcome
            }
            RegexToolFocus::Replacement => {
                let mut outcome = ToolKeyOutcome::default();
                if handle_inline_input_key(
                    &mut self.replacement,
                    ctx,
                    logical_key,
                    command,
                    text,
                    &mut outcome,
                ) {
                    self.recompute();
                }
                outcome
            }
            RegexToolFocus::Input => {
                let (outcome, mutated) = handle_single_editor_key(
                    &mut self.input_editor,
                    ctx,
                    logical_key,
                    command,
                    text,
                );
                if mutated {
                    self.recompute();
                }
                outcome
            }
        }
    }
}

fn handle_inline_input_key(
    target: &mut InlineInput,
    ctx: &mut ToolKeyContext<'_>,
    logical_key: &Key,
    command: Option<Command>,
    text: Option<&str>,
    outcome: &mut ToolKeyOutcome,
) -> bool {
    if let Some(command) = command {
        match command {
            Command::SelectAll => {
                target.selected_all = !target.text.is_empty();
                target.cursor = target.text.chars().count();
                outcome.reset_caret = true;
            }
            Command::Copy => {
                outcome.copy_to_clipboard = Some(target.text.clone());
                outcome.status_message = Some("已复制表达式".to_owned());
            }
            Command::Cut => {
                outcome.copy_to_clipboard = Some(std::mem::take(&mut target.text));
                target.cursor = 0;
                target.selected_all = false;
                outcome.reset_caret = true;
                return true;
            }
            Command::Paste => {
                if let Some(pasted) = ctx.clipboard_text.take() {
                    target.insert_str(&pasted);
                    outcome.reset_caret = true;
                    return true;
                }
            }
            _ => {}
        }
        return false;
    }

    let primary = shortcuts::primary_pressed(ctx.modifiers);
    let len = target.text.chars().count();
    match logical_key {
        Key::Named(NamedKey::ArrowLeft) => {
            target.selected_all = false;
            if primary {
                target.cursor = 0;
            } else {
                target.cursor = target.cursor.saturating_sub(1);
            }
            outcome.reset_caret = true;
            false
        }
        Key::Named(NamedKey::ArrowRight) => {
            target.selected_all = false;
            if primary {
                target.cursor = len;
            } else {
                target.cursor = (target.cursor + 1).min(len);
            }
            outcome.reset_caret = true;
            false
        }
        Key::Named(NamedKey::Home) => {
            target.selected_all = false;
            target.cursor = 0;
            outcome.reset_caret = true;
            false
        }
        Key::Named(NamedKey::End) => {
            target.selected_all = false;
            target.cursor = len;
            outcome.reset_caret = true;
            false
        }
        Key::Named(NamedKey::Backspace) => {
            let changed = target.backspace(primary);
            outcome.reset_caret = true;
            changed
        }
        Key::Named(NamedKey::Delete) => {
            let changed = target.delete_forward();
            outcome.reset_caret = true;
            changed
        }
        _ if !primary && !ctx.modifiers.alt_key() => {
            if let Some(ch) = text.filter(|t| !t.is_empty() && !t.chars().any(char::is_control)) {
                target.insert_str(ch);
                outcome.reset_caret = true;
                return true;
            }
            false
        }
        _ => false,
    }
}
