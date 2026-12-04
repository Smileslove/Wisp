//! Tool workspace controllers mounted on `WispApp`.
//!
//! Each developer tool owns its own controller struct here (e.g. `DiffController`,
//! and future `RegexController`, `JwtController`, `CronController`) rather than
//! flattening per-tool fields directly onto `WispApp`.

pub(crate) mod diff;

pub(crate) use diff::DiffController;

/// Aggregates all interactive tool controllers in the Tools workspace.
pub(crate) struct ToolsController {
    pub(crate) diff: DiffController,
}

impl ToolsController {
    pub(crate) fn new() -> Self {
        Self {
            diff: DiffController::new(),
        }
    }
}
