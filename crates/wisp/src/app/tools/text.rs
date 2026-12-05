//! Text Workbench tool controller: owns editable input, composable pipeline
//! options, and live computed output.

use super::{
    editor_selection, handle_single_editor_key, set_editor_text, ToolKeyContext, ToolKeyOutcome,
};
use crate::shortcuts::Command;
use winit::keyboard::Key;
use wisp_editor::Editor;
use wisp_tools::text::{self, TextCaseMode, TextJoinMode, TextOptions, TextResult, TextSortOrder};
use wisp_ui::{
    DiffPaneSelection, TextCaseKind, TextJoinKind, TextSortKind, TextToolAction, TextToolView,
};

pub(in crate::app) struct TextController {
    pub(in crate::app) input_editor: Editor,
    pub(in crate::app) options: TextOptions,
    pub(in crate::app) result: TextResult,
}

impl TextController {
    pub(in crate::app) fn new() -> Self {
        let mut controller = Self {
            input_editor: Editor::new(),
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
        let input = self.input_editor.get_content();
        self.result = text::process_text(&input, self.options);
    }

    pub(in crate::app) fn selection(&self) -> DiffPaneSelection {
        editor_selection(&self.input_editor)
    }

    pub(in crate::app) fn view(&self) -> TextToolView {
        TextToolView {
            trim_lines: self.options.trim_lines,
            remove_empty: self.options.remove_empty,
            dedupe: self.options.dedupe,
            sort: match self.options.sort {
                TextSortOrder::None => TextSortKind::None,
                TextSortOrder::Asc => TextSortKind::Asc,
                TextSortOrder::Desc => TextSortKind::Desc,
                TextSortOrder::Reverse => TextSortKind::Reverse,
            },
            case: match self.options.case {
                TextCaseMode::Original => TextCaseKind::Original,
                TextCaseMode::Upper => TextCaseKind::Upper,
                TextCaseMode::Lower => TextCaseKind::Lower,
            },
            join: match self.options.join {
                TextJoinMode::Lines => TextJoinKind::Lines,
                TextJoinMode::Comma => TextJoinKind::Comma,
                TextJoinMode::SqlSingleQuote => TextJoinKind::SqlSingleQuote,
                TextJoinMode::JsonArray => TextJoinKind::JsonArray,
            },
            input_line_count: self.result.input_line_count,
            input_char_count: self.result.input_char_count,
            output_line_count: self.result.output_line_count,
            output_char_count: self.result.output_char_count,
            removed_duplicates: self.result.removed_duplicates,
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
            TextToolAction::ToggleDedupe => {
                self.options.dedupe = !self.options.dedupe;
                self.recompute();
            }
            TextToolAction::SetSort(sort) => {
                self.options.sort = match sort {
                    TextSortKind::None => TextSortOrder::None,
                    TextSortKind::Asc => TextSortOrder::Asc,
                    TextSortKind::Desc => TextSortOrder::Desc,
                    TextSortKind::Reverse => TextSortOrder::Reverse,
                };
                self.recompute();
            }
            TextToolAction::SetCase(case) => {
                self.options.case = match case {
                    TextCaseKind::Original => TextCaseMode::Original,
                    TextCaseKind::Upper => TextCaseMode::Upper,
                    TextCaseKind::Lower => TextCaseMode::Lower,
                };
                self.recompute();
            }
            TextToolAction::SetJoin(join) => {
                self.options.join = match join {
                    TextJoinKind::Lines => TextJoinMode::Lines,
                    TextJoinKind::Comma => TextJoinMode::Comma,
                    TextJoinKind::SqlSingleQuote => TextJoinMode::SqlSingleQuote,
                    TextJoinKind::JsonArray => TextJoinMode::JsonArray,
                };
                self.recompute();
            }
            TextToolAction::PasteInput => {
                if let Some(text) = clipboard_text {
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
                outcome.status_message = Some("已复制处理结果".to_owned());
            }
            TextToolAction::ApplyOutputToInput => {
                let next = self.result.output.clone();
                self.options = TextOptions::default();
                self.set_input_text(next);
                outcome.reset_caret = true;
                outcome.status_message = Some("已将结果回填到左侧并重置选项".to_owned());
            }
            TextToolAction::ResetOptions => {
                self.options = TextOptions::default();
                self.recompute();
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
        let (outcome, mutated) =
            handle_single_editor_key(&mut self.input_editor, ctx, logical_key, command, text);
        if mutated {
            self.recompute();
        }
        outcome
    }
}
