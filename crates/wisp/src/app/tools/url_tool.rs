//! URL & Query Inspector / Builder tool controller.

use super::{
    editor_selection, handle_single_editor_key, set_editor_text, ToolKeyContext, ToolKeyOutcome,
};
use crate::shortcuts::Command;
use winit::keyboard::Key;
use wisp_editor::Editor;
use wisp_tools::url_tool::{self, UrlMode, UrlResult};
use wisp_ui::{DiffPaneSelection, UrlToolAction, UrlToolMode, UrlToolView};

pub(in crate::app) struct UrlController {
    pub(in crate::app) input_editor: Editor,
    pub(in crate::app) mode: UrlMode,
    pub(in crate::app) as_json: bool,
    pub(in crate::app) result: UrlResult,
}

impl UrlController {
    pub(in crate::app) fn new() -> Self {
        let mut controller = Self {
            input_editor: Editor::new(),
            mode: UrlMode::Parse,
            as_json: false,
            result: UrlResult::default(),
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
        self.result = url_tool::run_url_tool(&input, self.mode, self.as_json);
    }

    pub(in crate::app) fn selection(&self) -> DiffPaneSelection {
        editor_selection(&self.input_editor)
    }

    pub(in crate::app) fn view(&self) -> UrlToolView<'_> {
        let mode = match self.mode {
            UrlMode::Parse => UrlToolMode::Parse,
            UrlMode::Build => UrlToolMode::Build,
        };
        UrlToolView {
            mode,
            as_json: self.as_json,
            summary: self.result.summary.as_str(),
            error: self.result.error.as_deref(),
            input_char_count: self.input_editor.content.len_chars(),
            input_selection: self.selection(),
        }
    }

    pub(in crate::app) fn apply_action(
        &mut self,
        action: UrlToolAction,
        clipboard_text: Option<String>,
    ) -> ToolKeyOutcome {
        let mut outcome = ToolKeyOutcome::default();
        match action {
            UrlToolAction::SetMode(mode) => {
                self.mode = match mode {
                    UrlToolMode::Parse => UrlMode::Parse,
                    UrlToolMode::Build => UrlMode::Build,
                };
                self.recompute();
            }
            UrlToolAction::ToggleJsonOutput => {
                self.as_json = !self.as_json;
                self.recompute();
            }
            UrlToolAction::FillSample => {
                let sample = match self.mode {
                    UrlMode::Parse => url_tool::SAMPLE_URL.to_owned(),
                    UrlMode::Build => {
                        "https://api.example.com/v2/search\nq = Wisp 工具箱\ntag = rust\npage = 1"
                            .to_owned()
                    }
                };
                self.set_input_text(sample);
                outcome.reset_caret = true;
            }
            UrlToolAction::PasteInput => {
                if let Some(text) = clipboard_text {
                    self.set_input_text(text);
                    outcome.reset_caret = true;
                }
            }
            UrlToolAction::ClearInput => {
                self.set_input_text(String::new());
                outcome.reset_caret = true;
            }
            UrlToolAction::CopyOutput => {
                outcome.copy_to_clipboard = Some(self.result.output.clone());
                outcome.status_message = Some("已复制 URL 解析结果".to_owned());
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
