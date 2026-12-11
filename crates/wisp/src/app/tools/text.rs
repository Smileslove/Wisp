//! Text Workbench tool controller: owns editable input, inline filter/find/replace
//! fields, composable pipeline options, and live computed output.

use super::regex_tool::{handle_inline_input_key, InlineInput};
use super::{
    editor_selection, handle_single_editor_key, set_editor_text, ToolKeyContext, ToolKeyOutcome,
};
use crate::shortcuts::Command;
use winit::keyboard::{Key, NamedKey};
use wisp_editor::Editor;
use wisp_tools::text::{
    self, TextCaseMode, TextDedupeMode, TextFilterMode, TextOptions, TextResult, TextSortOrder,
};
use wisp_ui::{
    DiffPaneSelection, TextCaseKind, TextDedupeKind, TextFilterKind, TextSortKind, TextToolAction,
    TextToolFocus, TextToolView,
};

pub(in crate::app) struct TextController {
    pub(in crate::app) input_editor: Editor,
    pub(in crate::app) filter_input: InlineInput,
    pub(in crate::app) find_input: InlineInput,
    pub(in crate::app) replace_input: InlineInput,
    pub(in crate::app) focus: TextToolFocus,
    pub(in crate::app) options: TextOptions,
    pub(in crate::app) result: TextResult,
}

impl TextController {
    pub(in crate::app) fn new() -> Self {
        let mut controller = Self {
            input_editor: Editor::new(),
            filter_input: InlineInput::default(),
            find_input: InlineInput::default(),
            replace_input: InlineInput::default(),
            focus: TextToolFocus::Input,
            options: TextOptions::default(),
            result: TextResult::default(),
        };
        controller.recompute();
        controller
    }

    pub(in crate::app) fn set_input_text(&mut self, text: String) {
        set_editor_text(&mut self.input_editor, text);
        self.recompute();
    }

    pub(in crate::app) fn recompute(&mut self) {
        self.options.filter_query = self.filter_input.text.clone();
        self.options.find_query = self.find_input.text.clone();
        self.options.replace_with = self.replace_input.text.clone();
        let input = self.input_editor.get_content();
        self.result = text::process_text(&input, &self.options);
    }

    pub(in crate::app) fn insert_ime(&mut self, text: String) {
        match self.focus {
            TextToolFocus::Input => self.input_editor.insert(text),
            TextToolFocus::Filter => {
                self.filter_input.insert_str(&text);
                if !self.filter_input.text.is_empty()
                    && matches!(self.options.filter_mode, TextFilterMode::Off)
                {
                    self.options.filter_mode = TextFilterMode::Include;
                }
            }
            TextToolFocus::Find => self.find_input.insert_str(&text),
            TextToolFocus::Replace => self.replace_input.insert_str(&text),
        }
        self.recompute();
    }

    pub(in crate::app) fn selection(&self) -> DiffPaneSelection {
        editor_selection(&self.input_editor)
    }

    pub(in crate::app) fn view(&self) -> TextToolView<'_> {
        TextToolView {
            strip_ansi: self.options.strip_ansi,
            dedent: self.options.dedent,
            trim_lines: self.options.trim_lines,
            collapse_spaces: self.options.collapse_spaces,
            remove_empty: self.options.remove_empty,
            add_line_numbers: self.options.add_line_numbers,
            dedupe: match self.options.dedupe {
                TextDedupeMode::None => TextDedupeKind::None,
                TextDedupeMode::Unique => TextDedupeKind::Unique,
                TextDedupeMode::DuplicatesOnly => TextDedupeKind::DuplicatesOnly,
            },
            sort: match self.options.sort {
                TextSortOrder::None => TextSortKind::None,
                TextSortOrder::Asc => TextSortKind::Asc,
                TextSortOrder::Desc => TextSortKind::Desc,
                TextSortOrder::Natural => TextSortKind::Natural,
                TextSortOrder::Reverse => TextSortKind::Reverse,
            },
            case: match self.options.case {
                TextCaseMode::Original => TextCaseKind::Original,
                TextCaseMode::Upper => TextCaseKind::Upper,
                TextCaseMode::Lower => TextCaseKind::Lower,
                TextCaseMode::Camel => TextCaseKind::Camel,
                TextCaseMode::Snake => TextCaseKind::Snake,
                TextCaseMode::Pascal => TextCaseKind::Pascal,
                TextCaseMode::Kebab => TextCaseKind::Kebab,
                TextCaseMode::Constant => TextCaseKind::Constant,
            },
            filter_mode: match self.options.filter_mode {
                TextFilterMode::Off => TextFilterKind::Off,
                TextFilterMode::Include => TextFilterKind::Include,
                TextFilterMode::Exclude => TextFilterKind::Exclude,
            },
            filter_query: &self.filter_input.text,
            filter_cursor: self.filter_input.cursor,
            filter_selected_all: self.filter_input.selected_all,
            filter_case_sensitive: self.options.filter_case_sensitive,
            find_query: &self.find_input.text,
            find_cursor: self.find_input.cursor,
            find_selected_all: self.find_input.selected_all,
            replace_with: &self.replace_input.text,
            replace_cursor: self.replace_input.cursor,
            replace_selected_all: self.replace_input.selected_all,
            find_case_sensitive: self.options.find_case_sensitive,
            focus: self.focus,
            input_line_count: self.result.input_line_count,
            input_word_count: self.result.input_word_count,
            input_char_count: self.result.input_char_count,
            input_byte_count: self.result.input_byte_count,
            output_line_count: self.result.output_line_count,
            output_word_count: self.result.output_word_count,
            output_char_count: self.result.output_char_count,
            output_byte_count: self.result.output_byte_count,
            removed_duplicates: self.result.removed_duplicates,
            filtered_out_lines: self.result.filtered_out_lines,
            replace_count: self.result.replace_count,
            input_selection: self.selection(),
        }
    }

    pub(in crate::app) fn apply_action(
        &mut self,
        action: TextToolAction,
        clipboard_text: Option<String>,
    ) -> ToolKeyOutcome {
        let mut outcome = ToolKeyOutcome::default();
        match action {
            TextToolAction::ToggleTrim => {
                self.options.trim_lines = !self.options.trim_lines;
                self.recompute();
            }
            TextToolAction::ToggleRemoveEmpty => {
                self.options.remove_empty = !self.options.remove_empty;
                self.recompute();
            }
            TextToolAction::ToggleCollapseSpaces => {
                self.options.collapse_spaces = !self.options.collapse_spaces;
                self.recompute();
            }
            TextToolAction::ToggleStripAnsi => {
                self.options.strip_ansi = !self.options.strip_ansi;
                self.recompute();
            }
            TextToolAction::ToggleDedent => {
                self.options.dedent = !self.options.dedent;
                self.recompute();
            }
            TextToolAction::ToggleLineNumbers => {
                self.options.add_line_numbers = !self.options.add_line_numbers;
                self.recompute();
            }
            TextToolAction::SetDedupe(dedupe) => {
                self.options.dedupe = match dedupe {
                    TextDedupeKind::None => TextDedupeMode::None,
                    TextDedupeKind::Unique => TextDedupeMode::Unique,
                    TextDedupeKind::DuplicatesOnly => TextDedupeMode::DuplicatesOnly,
                };
                self.recompute();
            }
            TextToolAction::SetSort(sort) => {
                self.options.sort = match sort {
                    TextSortKind::None => TextSortOrder::None,
                    TextSortKind::Asc => TextSortOrder::Asc,
                    TextSortKind::Desc => TextSortOrder::Desc,
                    TextSortKind::Natural => TextSortOrder::Natural,
                    TextSortKind::Reverse => TextSortOrder::Reverse,
                };
                self.recompute();
            }
            TextToolAction::SetCase(case) => {
                self.options.case = match case {
                    TextCaseKind::Original => TextCaseMode::Original,
                    TextCaseKind::Upper => TextCaseMode::Upper,
                    TextCaseKind::Lower => TextCaseMode::Lower,
                    TextCaseKind::Camel => TextCaseMode::Camel,
                    TextCaseKind::Snake => TextCaseMode::Snake,
                    TextCaseKind::Pascal => TextCaseMode::Pascal,
                    TextCaseKind::Kebab => TextCaseMode::Kebab,
                    TextCaseKind::Constant => TextCaseMode::Constant,
                };
                self.recompute();
            }
            TextToolAction::SetFilterMode(mode) => {
                self.options.filter_mode = match mode {
                    TextFilterKind::Off => TextFilterMode::Off,
                    TextFilterKind::Include => TextFilterMode::Include,
                    TextFilterKind::Exclude => TextFilterMode::Exclude,
                };
                if !matches!(self.options.filter_mode, TextFilterMode::Off) {
                    self.focus = TextToolFocus::Filter;
                    outcome.reset_caret = true;
                }
                self.recompute();
            }
            TextToolAction::ToggleFilterCaseSensitive => {
                self.options.filter_case_sensitive = !self.options.filter_case_sensitive;
                self.recompute();
            }
            TextToolAction::ToggleFindCaseSensitive => {
                self.options.find_case_sensitive = !self.options.find_case_sensitive;
                self.recompute();
            }
            TextToolAction::Focus(target) => {
                self.focus = target;
                outcome.reset_caret = true;
            }
            TextToolAction::PasteInput => {
                if let Some(text) = clipboard_text {
                    self.focus = TextToolFocus::Input;
                    self.set_input_text(text);
                    outcome.reset_caret = true;
                }
            }
            TextToolAction::ClearInput => {
                self.set_input_text(String::new());
                outcome.reset_caret = true;
            }
            TextToolAction::CopyOutput => {
                outcome.copy_to_clipboard = Some(self.result.output.clone());
            }
            TextToolAction::ApplyOutputToInput => {
                let next = self.result.output.clone();
                self.reset_all_options();
                self.focus = TextToolFocus::Input;
                self.set_input_text(next);
                outcome.reset_caret = true;
            }
            TextToolAction::ResetOptions => {
                self.reset_all_options();
                self.recompute();
            }
        }
        outcome
    }

    fn reset_all_options(&mut self) {
        self.options = TextOptions::default();
        self.filter_input = InlineInput::default();
        self.find_input = InlineInput::default();
        self.replace_input = InlineInput::default();
    }

    pub(in crate::app) fn handle_key(
        &mut self,
        ctx: &mut ToolKeyContext<'_>,
        logical_key: &Key,
        command: Option<Command>,
        text: Option<&str>,
    ) -> ToolKeyOutcome {
        if self.focus != TextToolFocus::Input
            && matches!(logical_key, Key::Named(NamedKey::Tab))
            && !ctx.modifiers.control_key()
            && !ctx.modifiers.super_key()
            && !ctx.modifiers.alt_key()
        {
            self.focus = if ctx.modifiers.shift_key() {
                match self.focus {
                    TextToolFocus::Input => TextToolFocus::Input,
                    TextToolFocus::Filter => TextToolFocus::Input,
                    TextToolFocus::Find => TextToolFocus::Filter,
                    TextToolFocus::Replace => TextToolFocus::Find,
                }
            } else {
                match self.focus {
                    TextToolFocus::Input => TextToolFocus::Input,
                    TextToolFocus::Filter => TextToolFocus::Find,
                    TextToolFocus::Find => TextToolFocus::Replace,
                    TextToolFocus::Replace => TextToolFocus::Input,
                }
            };
            return ToolKeyOutcome {
                reset_caret: true,
                copy_to_clipboard: None,
            };
        }

        match self.focus {
            TextToolFocus::Input => {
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
            TextToolFocus::Filter => {
                let mut outcome = ToolKeyOutcome::default();
                let mutated = handle_inline_input_key(
                    &mut self.filter_input,
                    ctx,
                    logical_key,
                    command,
                    text,
                    &mut outcome,
                );
                if mutated {
                    if !self.filter_input.text.is_empty()
                        && matches!(self.options.filter_mode, TextFilterMode::Off)
                    {
                        self.options.filter_mode = TextFilterMode::Include;
                    }
                    self.recompute();
                }
                outcome
            }
            TextToolFocus::Find => {
                let mut outcome = ToolKeyOutcome::default();
                let mutated = handle_inline_input_key(
                    &mut self.find_input,
                    ctx,
                    logical_key,
                    command,
                    text,
                    &mut outcome,
                );
                if mutated {
                    self.recompute();
                }
                outcome
            }
            TextToolFocus::Replace => {
                let mut outcome = ToolKeyOutcome::default();
                let mutated = handle_inline_input_key(
                    &mut self.replace_input,
                    ctx,
                    logical_key,
                    command,
                    text,
                    &mut outcome,
                );
                if mutated {
                    self.recompute();
                }
                outcome
            }
        }
    }
}
