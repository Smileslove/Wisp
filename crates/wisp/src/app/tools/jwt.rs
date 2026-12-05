//! Offline JWT Inspector tool controller.

use super::{
    editor_selection, handle_single_editor_key, set_editor_text, ToolKeyContext, ToolKeyOutcome,
};
use crate::shortcuts::Command;
use winit::keyboard::Key;
use wisp_editor::Editor;
use wisp_tools::jwt::{self, JwtResult};
use wisp_ui::{DiffPaneSelection, JwtToolAction, JwtToolView};

pub(in crate::app) struct JwtController {
    pub(in crate::app) input_editor: Editor,
    pub(in crate::app) result: JwtResult,
}

impl JwtController {
    pub(in crate::app) fn new() -> Self {
        let mut controller = Self {
            input_editor: Editor::new(),
            result: JwtResult::default(),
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
        self.result = jwt::inspect_jwt(&input);
    }

    pub(in crate::app) fn selection(&self) -> DiffPaneSelection {
        editor_selection(&self.input_editor)
    }

    pub(in crate::app) fn view(&self) -> JwtToolView<'_> {
        JwtToolView {
            summary: self.result.summary.as_str(),
            error: self.result.error.as_deref(),
            has_header: self.result.header_json.is_some(),
            has_payload: self.result.payload_json.is_some(),
            input_char_count: self.input_editor.content.len_chars(),
            input_selection: self.selection(),
        }
    }

    pub(in crate::app) fn apply_action(
        &mut self,
        action: JwtToolAction,
        clipboard_text: Option<String>,
    ) -> ToolKeyOutcome {
        let mut outcome = ToolKeyOutcome::default();
        match action {
            JwtToolAction::FillSample => {
                self.set_input_text(jwt::SAMPLE_JWT.to_owned());
                outcome.reset_caret = true;
            }
            JwtToolAction::CopyHeader => {
                if let Some(ref header) = self.result.header_json {
                    outcome.copy_to_clipboard = Some(header.clone());
                    outcome.status_message = Some("已复制 JWT Header".to_owned());
                }
            }
            JwtToolAction::CopyPayload => {
                if let Some(ref payload) = self.result.payload_json {
                    outcome.copy_to_clipboard = Some(payload.clone());
                    outcome.status_message = Some("已复制 JWT Payload".to_owned());
                }
            }
            JwtToolAction::PasteInput => {
                if let Some(text) = clipboard_text {
                    self.set_input_text(text);
                    outcome.reset_caret = true;
                }
            }
            JwtToolAction::ClearInput => {
                self.set_input_text(String::new());
                outcome.reset_caret = true;
            }
            JwtToolAction::CopyOutput => {
                outcome.copy_to_clipboard = Some(self.result.output.clone());
                outcome.status_message = Some("已复制 JWT 解码详情".to_owned());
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
