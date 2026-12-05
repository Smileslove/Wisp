//! Codec & Hash tool controller: owns editable input, selected algorithm &
//! direction, and live computed output or hash digests.

use super::{
    editor_selection, handle_single_editor_key, set_editor_text, ToolKeyContext, ToolKeyOutcome,
};
use crate::shortcuts::Command;
use winit::keyboard::Key;
use wisp_editor::Editor;
use wisp_tools::codec::{self, CodecDirection, CodecKind, CodecResult};
use wisp_ui::{CodecToolAction, CodecToolKind, CodecToolView, DiffPaneSelection};

pub(in crate::app) struct CodecController {
    pub(in crate::app) input_editor: Editor,
    pub(in crate::app) kind: CodecKind,
    pub(in crate::app) direction: CodecDirection,
    pub(in crate::app) result: CodecResult,
}

impl CodecController {
    pub(in crate::app) fn new() -> Self {
        let mut controller = Self {
            input_editor: Editor::new(),
            kind: CodecKind::Base64,
            direction: CodecDirection::Encode,
            result: CodecResult::default(),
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
        self.result = codec::run_codec(&input, self.kind, self.direction);
    }

    pub(in crate::app) fn selection(&self) -> DiffPaneSelection {
        editor_selection(&self.input_editor)
    }

    pub(in crate::app) fn view(&self) -> CodecToolView<'_> {
        let kind = match self.kind {
            CodecKind::Base64 => CodecToolKind::Base64,
            CodecKind::Url => CodecToolKind::Url,
            CodecKind::Unicode => CodecToolKind::Unicode,
            CodecKind::JsonEscape => CodecToolKind::JsonEscape,
            CodecKind::Hex => CodecToolKind::Hex,
            CodecKind::Hash => CodecToolKind::Hash,
        };
        let hashes = self.result.hashes.as_ref().map(|h| {
            [
                ("MD5", h.md5.as_str()),
                ("SHA-1", h.sha1.as_str()),
                ("SHA-256", h.sha256.as_str()),
                ("SHA-512", h.sha512.as_str()),
            ]
        });
        CodecToolView {
            kind,
            decode: self.direction == CodecDirection::Decode,
            error: self.result.error.as_deref(),
            hashes,
            input_char_count: self.input_editor.content.len_chars(),
            output_char_count: self.result.output.chars().count(),
            input_selection: self.selection(),
        }
    }

    pub(in crate::app) fn apply_action(
        &mut self,
        action: CodecToolAction,
        clipboard_text: Option<String>,
    ) -> ToolKeyOutcome {
        let mut outcome = ToolKeyOutcome::default();
        match action {
            CodecToolAction::SelectKind(kind) => {
                self.kind = match kind {
                    CodecToolKind::Base64 => CodecKind::Base64,
                    CodecToolKind::Url => CodecKind::Url,
                    CodecToolKind::Unicode => CodecKind::Unicode,
                    CodecToolKind::JsonEscape => CodecKind::JsonEscape,
                    CodecToolKind::Hex => CodecKind::Hex,
                    CodecToolKind::Hash => CodecKind::Hash,
                };
                self.recompute();
            }
            CodecToolAction::SetDecode(decode) => {
                self.direction = if decode {
                    CodecDirection::Decode
                } else {
                    CodecDirection::Encode
                };
                self.recompute();
            }
            CodecToolAction::Swap => {
                if self.kind != CodecKind::Hash && self.result.error.is_none() {
                    let next = self.result.output.clone();
                    self.direction = match self.direction {
                        CodecDirection::Encode => CodecDirection::Decode,
                        CodecDirection::Decode => CodecDirection::Encode,
                    };
                    self.set_input_text(next);
                    outcome.reset_caret = true;
                }
            }
            CodecToolAction::PasteInput => {
                if let Some(text) = clipboard_text {
                    self.set_input_text(text);
                    outcome.reset_caret = true;
                }
            }
            CodecToolAction::ClearInput => {
                self.set_input_text(String::new());
                outcome.reset_caret = true;
            }
            CodecToolAction::CopyOutput => {
                outcome.copy_to_clipboard = Some(self.result.output.clone());
                outcome.status_message = Some("已复制转换结果".to_owned());
            }
            CodecToolAction::CopyHash(idx) => {
                if let Some(ref hashes) = self.result.hashes {
                    let (name, value) = match idx {
                        0 => ("MD5", hashes.md5.clone()),
                        1 => ("SHA-1", hashes.sha1.clone()),
                        2 => ("SHA-256", hashes.sha256.clone()),
                        _ => ("SHA-512", hashes.sha512.clone()),
                    };
                    outcome.copy_to_clipboard = Some(value);
                    outcome.status_message = Some(format!("已复制 {name}"));
                }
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
