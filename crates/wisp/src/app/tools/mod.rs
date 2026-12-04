//! Tool workspace controllers mounted on `WispApp`.
//!
//! Each developer tool owns its own controller struct here (e.g. `DiffController`,
//! and future `RegexController`, `JwtController`, `CronController`) rather than
//! flattening per-tool fields directly onto `WispApp` or coupling tools back to
//! `WispApp` / OS clipboard handles.

pub(super) mod diff;

pub(super) use diff::DiffController;

use crate::shortcuts::Command;
use winit::keyboard::{Key, ModifiersState};
use wisp_ui::{ShellState, ToolKind};

/// Minimal host context passed into a tool controller when handling a key event.
pub(super) struct ToolKeyContext<'a> {
    pub(super) shell: &'a mut ShellState,
    pub(super) modifiers: ModifiersState,
    pub(super) indent_spaces: u8,
    pub(super) ui_font_size: u32,
    pub(super) clipboard_text: Option<String>,
}

/// Side-effect requests returned by a tool controller to `WispApp`.
#[derive(Default)]
pub(super) struct ToolKeyOutcome {
    pub(super) reset_caret: bool,
    pub(super) copy_to_clipboard: Option<String>,
    pub(super) status_message: Option<String>,
}

/// Aggregates all interactive tool controllers in the Tools workspace.
pub(super) struct ToolsController {
    pub(super) diff: DiffController,
}

impl ToolsController {
    pub(super) fn new() -> Self {
        Self {
            diff: DiffController::new(),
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
        }
    }
}
