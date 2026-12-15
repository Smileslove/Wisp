// SPDX-License-Identifier: GPL-3.0-or-later

//! Unified developer Tools workspace rendered inside the right main island.

mod codec;
mod diff;
mod json_tool;
mod jwt;
mod regex_tool;
mod text;
mod time;
mod url_tool;
mod workbench;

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
        ToolKind::Json => json_tool::draw_json_tool(frame, layout, model, state, palette, output),
        ToolKind::Text => text::draw_text_tool(frame, layout, model, state, palette, output),
        ToolKind::Codec => codec::draw_codec_tool(frame, layout, model, state, palette, output),
        ToolKind::Time => time::draw_time_tool(frame, layout, model, state, palette, output),
        ToolKind::Jwt => jwt::draw_jwt_tool(frame, layout, model, state, palette, output),
        ToolKind::Url => url_tool::draw_url_tool(frame, layout, model, state, palette, output),
        ToolKind::Regex => {
            regex_tool::draw_regex_tool(frame, layout, model, state, palette, output)
        }
    }
}
