// SPDX-License-Identifier: Apache-2.0

//! Unified developer Tools workspace rendered inside the right main island.

mod diff;

use crate::backend::Painter;
use crate::layout::Layout;
use crate::theme::Palette;
use crate::{ShellState, ToolKind, UiModel};

use super::DrawOutput;

pub(super) fn draw_tools_workspace(
    frame: &mut Painter<'_, '_>,
    layout: &Layout,
    model: &dyn UiModel,
    state: &ShellState,
    palette: &Palette,
    output: &mut DrawOutput,
) {
    match state.active_tool {
        ToolKind::Diff => diff::draw_diff_tool(frame, layout, model, state, palette, output),
    }
}
