//! Interactive JSON Workbench tool controller.

use super::regex_tool::{handle_inline_input_key, InlineInput};
use super::{
    editor_selection, handle_single_editor_key, set_editor_text, ToolKeyContext, ToolKeyOutcome,
};
use crate::shortcuts::Command;
use winit::keyboard::{Key, NamedKey};
use wisp_editor::Editor;
use wisp_tools::json_tool::{
    self, JsonCodegenLang as CoreLang, JsonEscapeOp as CoreEscapeOp,
    JsonFormatStyle as CoreFormatStyle, JsonToolMode as CoreMode, JsonToolOptions, JsonToolResult,
};
use wisp_ui::{
    JsonCodegenLang, JsonEscapeOp, JsonFormatStyle, JsonToolAction, JsonToolFocus, JsonToolMode,
    JsonToolView,
};

pub(in crate::app) struct JsonController {
    pub(in crate::app) input_editor: Editor,
    pub(in crate::app) query: InlineInput,
    pub(in crate::app) root_name: InlineInput,
    pub(in crate::app) mode: CoreMode,
    pub(in crate::app) format_style: CoreFormatStyle,
    pub(in crate::app) sort_keys: bool,
    pub(in crate::app) tolerant_repair: bool,
    pub(in crate::app) escape_op: CoreEscapeOp,
    pub(in crate::app) codegen_lang: CoreLang,
    pub(in crate::app) focus: JsonToolFocus,
    pub(in crate::app) result: JsonToolResult,
    pub(in crate::app) output_lines: Vec<String>,
}

impl JsonController {
    pub(in crate::app) fn new() -> Self {
        let mut query = InlineInput::default();
        query.set("$.items[*].name".to_owned());
        let mut root_name = InlineInput::default();
        root_name.set("Root".to_owned());
        let mut controller = Self {
            input_editor: Editor::new(),
            query,
            root_name,
            mode: CoreMode::Format,
            format_style: CoreFormatStyle::Pretty2,
            sort_keys: false,
            tolerant_repair: false,
            escape_op: CoreEscapeOp::DeepUnescape,
            codegen_lang: CoreLang::TypeScript,
            focus: JsonToolFocus::Input,
            result: JsonToolResult::default(),
            output_lines: Vec::new(),
        };
        controller.recompute();
        controller
    }

    pub(in crate::app) fn recompute(&mut self) {
        let input = self.input_editor.content.to_string();
        let options = JsonToolOptions {
            mode: self.mode,
            format_style: self.format_style,
            sort_keys: self.sort_keys,
            tolerant_repair: self.tolerant_repair,
            escape_op: self.escape_op,
            query: self.query.text.clone(),
            codegen_lang: self.codegen_lang,
            root_name: self.root_name.text.clone(),
        };
        self.result = json_tool::evaluate(&input, &options);
        self.output_lines = if self.result.output.is_empty() {
            Vec::new()
        } else {
            self.result.output.lines().map(ToOwned::to_owned).collect()
        };
    }

    pub(in crate::app) fn set_input_text(&mut self, text: String) {
        set_editor_text(&mut self.input_editor, text);
        self.recompute();
    }

    pub(in crate::app) fn insert_ime(&mut self, text: String) {
        match self.focus {
            JsonToolFocus::Input => self.input_editor.insert(text),
            JsonToolFocus::Query => self.query.insert_str(&text),
            JsonToolFocus::RootName => self.root_name.insert_str(&text),
        }
        self.recompute();
    }

    pub(in crate::app) fn output_language_hint(&self) -> &'static str {
        match self.mode {
            CoreMode::Format | CoreMode::Escape | CoreMode::Query => "json",
            CoreMode::Codegen => match self.codegen_lang {
                CoreLang::TypeScript => "typescript",
                CoreLang::Rust => "rust",
                CoreLang::Go => "go",
                CoreLang::Java => "java",
                CoreLang::Python => "python",
            },
        }
    }

    pub(in crate::app) fn view(&self) -> JsonToolView<'_> {
        JsonToolView {
            mode: match self.mode {
                CoreMode::Format => JsonToolMode::Format,
                CoreMode::Escape => JsonToolMode::Escape,
                CoreMode::Query => JsonToolMode::Query,
                CoreMode::Codegen => JsonToolMode::Codegen,
            },
            format_style: match self.format_style {
                CoreFormatStyle::Pretty2 => JsonFormatStyle::Pretty2,
                CoreFormatStyle::Pretty4 => JsonFormatStyle::Pretty4,
                CoreFormatStyle::PrettyTab => JsonFormatStyle::PrettyTab,
                CoreFormatStyle::Compact => JsonFormatStyle::Compact,
            },
            sort_keys: self.sort_keys,
            tolerant_repair: self.tolerant_repair,
            escape_op: match self.escape_op {
                CoreEscapeOp::DeepUnescape => JsonEscapeOp::DeepUnescape,
                CoreEscapeOp::Unescape => JsonEscapeOp::Unescape,
                CoreEscapeOp::Escape => JsonEscapeOp::Escape,
            },
            codegen_lang: match self.codegen_lang {
                CoreLang::TypeScript => JsonCodegenLang::TypeScript,
                CoreLang::Rust => JsonCodegenLang::Rust,
                CoreLang::Go => JsonCodegenLang::Go,
                CoreLang::Java => JsonCodegenLang::Java,
                CoreLang::Python => JsonCodegenLang::Python,
            },
            focus: self.focus,
            query: &self.query.text,
            query_cursor: self.query.cursor,
            query_selected_all: self.query.selected_all,
            root_name: &self.root_name.text,
            root_name_cursor: self.root_name.cursor,
            root_name_selected_all: self.root_name.selected_all,
            summary: &self.result.summary,
            error: self.result.error.as_deref(),
            input_char_count: self.input_editor.content.len_chars(),
            input_selection: editor_selection(&self.input_editor),
        }
    }

    pub(in crate::app) fn apply_action(
        &mut self,
        action: JsonToolAction,
        clipboard_text: Option<String>,
    ) -> ToolKeyOutcome {
        let mut outcome = ToolKeyOutcome {
            reset_caret: true,
            ..ToolKeyOutcome::default()
        };
        match action {
            JsonToolAction::SetMode(mode) => {
                self.mode = match mode {
                    JsonToolMode::Format => CoreMode::Format,
                    JsonToolMode::Escape => CoreMode::Escape,
                    JsonToolMode::Query => CoreMode::Query,
                    JsonToolMode::Codegen => CoreMode::Codegen,
                };
                match self.mode {
                    CoreMode::Query => self.focus = JsonToolFocus::Query,
                    CoreMode::Codegen => {
                        if self.focus == JsonToolFocus::Query {
                            self.focus = JsonToolFocus::Input;
                        }
                    }
                    CoreMode::Format | CoreMode::Escape => {
                        self.focus = JsonToolFocus::Input;
                    }
                }
                self.recompute();
            }
            JsonToolAction::SetFormatStyle(style) => {
                self.format_style = match style {
                    JsonFormatStyle::Pretty2 => CoreFormatStyle::Pretty2,
                    JsonFormatStyle::Pretty4 => CoreFormatStyle::Pretty4,
                    JsonFormatStyle::PrettyTab => CoreFormatStyle::PrettyTab,
                    JsonFormatStyle::Compact => CoreFormatStyle::Compact,
                };
                self.recompute();
            }
            JsonToolAction::ToggleSortKeys => {
                self.sort_keys = !self.sort_keys;
                self.recompute();
            }
            JsonToolAction::ToggleTolerantRepair => {
                self.tolerant_repair = !self.tolerant_repair;
                self.recompute();
            }
            JsonToolAction::SetEscapeOp(op) => {
                self.escape_op = match op {
                    JsonEscapeOp::DeepUnescape => CoreEscapeOp::DeepUnescape,
                    JsonEscapeOp::Unescape => CoreEscapeOp::Unescape,
                    JsonEscapeOp::Escape => CoreEscapeOp::Escape,
                };
                self.recompute();
            }
            JsonToolAction::SetCodegenLang(lang) => {
                self.codegen_lang = match lang {
                    JsonCodegenLang::TypeScript => CoreLang::TypeScript,
                    JsonCodegenLang::Rust => CoreLang::Rust,
                    JsonCodegenLang::Go => CoreLang::Go,
                    JsonCodegenLang::Java => CoreLang::Java,
                    JsonCodegenLang::Python => CoreLang::Python,
                };
                self.recompute();
            }
            JsonToolAction::Focus(target) => {
                if self.focus != target {
                    self.query.selected_all = false;
                    self.root_name.selected_all = false;
                }
                self.focus = target;
            }
            JsonToolAction::FillSample => {
                self.set_input_text(json_tool::SAMPLE_JSON.to_owned());
            }
            JsonToolAction::PasteInput => {
                if let Some(text) = clipboard_text {
                    self.focus = JsonToolFocus::Input;
                    self.set_input_text(text);
                }
            }
            JsonToolAction::ClearInput => {
                self.set_input_text(String::new());
            }
            JsonToolAction::CopyOutput => {
                if !self.result.output.is_empty() {
                    outcome.copy_to_clipboard = Some(self.result.output.clone());
                }
            }
            JsonToolAction::UseOutputAsInput => {
                if !self.result.output.is_empty() {
                    let next = self.result.output.clone();
                    self.focus = JsonToolFocus::Input;
                    self.set_input_text(next);
                }
            }
            JsonToolAction::SaveOutputAsNote => {
                // Handled directly in WispApp::apply_ui_action.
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
        if matches!(logical_key, Key::Named(NamedKey::Tab))
            && matches!(self.mode, CoreMode::Query | CoreMode::Codegen)
        {
            self.query.selected_all = false;
            self.root_name.selected_all = false;
            self.focus = match (self.focus, self.mode) {
                (JsonToolFocus::Input, CoreMode::Query) => JsonToolFocus::Query,
                (JsonToolFocus::Query, _) => JsonToolFocus::Input,
                (JsonToolFocus::Input, CoreMode::Codegen) => JsonToolFocus::RootName,
                (JsonToolFocus::RootName, _) => JsonToolFocus::Input,
                _ => JsonToolFocus::Input,
            };
            return ToolKeyOutcome {
                reset_caret: true,
                ..ToolKeyOutcome::default()
            };
        }

        match self.focus {
            JsonToolFocus::Query => {
                let mut outcome = ToolKeyOutcome::default();
                let mutated = handle_inline_input_key(
                    &mut self.query,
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
            JsonToolFocus::RootName => {
                let mut outcome = ToolKeyOutcome::default();
                let mutated = handle_inline_input_key(
                    &mut self.root_name,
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
            JsonToolFocus::Input => {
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
