//! Timestamp & Cron tool controller.

use super::{
    editor_selection, handle_single_editor_key, set_editor_text, ToolKeyContext, ToolKeyOutcome,
};
use crate::shortcuts::Command;
use winit::keyboard::Key;
use wisp_editor::Editor;
use wisp_tools::time::{self, TimeMode, TimeResult};
use wisp_tools::transforms;
use wisp_ui::{DiffPaneSelection, TimeToolAction, TimeToolMode, TimeToolView};

pub(in crate::app) struct TimeController {
    pub(in crate::app) input_editor: Editor,
    pub(in crate::app) mode: TimeMode,
    pub(in crate::app) result: TimeResult,
}

impl TimeController {
    pub(in crate::app) fn new() -> Self {
        let mut controller = Self {
            input_editor: Editor::new(),
            mode: TimeMode::Timestamp,
            result: TimeResult::default(),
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
        self.result = time::run_time_tool(&input, self.mode);
    }

    pub(in crate::app) fn selection(&self) -> DiffPaneSelection {
        editor_selection(&self.input_editor)
    }

    pub(in crate::app) fn view(&self) -> TimeToolView<'_> {
        let mode = match self.mode {
            TimeMode::Timestamp => TimeToolMode::Timestamp,
            TimeMode::Cron => TimeToolMode::Cron,
        };
        TimeToolView {
            mode,
            summary: self.result.summary.as_str(),
            error: self.result.error.as_deref(),
            input_char_count: self.input_editor.content.len_chars(),
            input_selection: self.selection(),
        }
    }

    pub(in crate::app) fn apply_action(
        &mut self,
        action: TimeToolAction,
        clipboard_text: Option<String>,
    ) -> ToolKeyOutcome {
        let mut outcome = ToolKeyOutcome::default();
        match action {
            TimeToolAction::SetMode(mode) => {
                self.mode = match mode {
                    TimeToolMode::Timestamp => TimeMode::Timestamp,
                    TimeToolMode::Cron => TimeMode::Cron,
                };
                self.recompute();
            }
            TimeToolAction::FillNowSecs => {
                self.mode = TimeMode::Timestamp;
                self.set_input_text(transforms::now_timestamp_secs());
                outcome.reset_caret = true;
            }
            TimeToolAction::FillNowMillis => {
                self.mode = TimeMode::Timestamp;
                self.set_input_text(transforms::now_timestamp_millis());
                outcome.reset_caret = true;
            }
            TimeToolAction::FillCronPreset(idx) => {
                self.mode = TimeMode::Cron;
                let expr = match idx {
                    0 => "*/5 * * * *",
                    1 => "0 9 * * 1-5",
                    _ => "0 0 1 * *",
                };
                self.set_input_text(expr.to_owned());
                outcome.reset_caret = true;
            }
            TimeToolAction::PasteInput => {
                if let Some(text) = clipboard_text {
                    self.set_input_text(text);
                    outcome.reset_caret = true;
                }
            }
            TimeToolAction::ClearInput => {
                self.set_input_text(String::new());
                outcome.reset_caret = true;
            }
            TimeToolAction::CopyOutput => {
                outcome.copy_to_clipboard = Some(self.result.output.clone());
                outcome.status_message = Some("已复制时间解析结果".to_owned());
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
