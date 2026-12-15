// SPDX-License-Identifier: GPL-3.0-or-later

//! Dual-pane URL & Query Inspector / Builder UI.

use super::workbench::{draw_dual_pane_body, draw_tool_pill, DualPaneBody};
use crate::backend::Painter;
use crate::components::DrawOutput;
use crate::layout::Layout;
use crate::theme::Palette;
use crate::{HitTarget, Rect, ShellState, UiModel, UrlToolAction, UrlToolMode};

pub(super) fn draw_url_tool(
    frame: &mut Painter<'_, '_>,
    layout: &Layout,
    model: &dyn UiModel,
    state: &ShellState,
    palette: &Palette,
    output: &mut DrawOutput,
) {
    let metrics = layout.metrics;
    let area = layout.editor_viewport;
    if area.w <= 0.0 || area.h <= 0.0 {
        return;
    }

    let view = model.url_tool_view();
    let toolbar_h = metrics.scale(44.0);
    let toolbar = Rect::new(area.x, area.y, area.w, toolbar_h);
    frame.rect(toolbar, palette.editor_bg);
    frame.rect(
        Rect::new(toolbar.x, toolbar.bottom() - 1.0, toolbar.w, 1.0),
        palette.border,
    );

    let pad_x = metrics.scale(14.0);
    let pill_h = metrics.scale(24.0);
    let pill_y = toolbar.y + (toolbar_h - pill_h) * 0.5;
    let gap = metrics.scale(6.0);
    let group_gap = metrics.scale(14.0);

    let mut x = toolbar.x + pad_x;
    x = draw_tool_pill(
        frame,
        x,
        pill_y,
        pill_h,
        "解析 URL",
        view.mode == UrlToolMode::Parse,
        HitTarget::UrlTool(UrlToolAction::SetMode(UrlToolMode::Parse)),
        toolbar,
        layout,
        state,
        palette,
        output,
    ) + gap;
    x = draw_tool_pill(
        frame,
        x,
        pill_y,
        pill_h,
        "拼装 URL",
        view.mode == UrlToolMode::Build,
        HitTarget::UrlTool(UrlToolAction::SetMode(UrlToolMode::Build)),
        toolbar,
        layout,
        state,
        palette,
        output,
    ) + group_gap;

    if view.mode == UrlToolMode::Parse {
        x = draw_tool_pill(
            frame,
            x,
            pill_y,
            pill_h,
            "输出 Query JSON",
            view.as_json,
            HitTarget::UrlTool(UrlToolAction::ToggleJsonOutput),
            toolbar,
            layout,
            state,
            palette,
            output,
        ) + gap;
    }
    let _ = draw_tool_pill(
        frame,
        x,
        pill_y,
        pill_h,
        "填入示例",
        false,
        HitTarget::UrlTool(UrlToolAction::FillSample),
        toolbar,
        layout,
        state,
        palette,
        output,
    );

    let left_stats = format!("{} 字符", view.input_char_count);
    let (left_title, left_placeholder, right_title) = match view.mode {
        UrlToolMode::Parse => (
            "输入 URL 或 Query",
            "粘贴完整 URL（https://...）或纯 Query 字符串（a=1&b=2）…",
            if view.as_json {
                "Query JSON"
            } else {
                "拆解结果"
            },
        ),
        UrlToolMode::Build => (
            "基础地址与参数",
            "首行可写 https://...，后续每行 key=value；或直接粘贴 JSON 对象…",
            "拼装后的 URL",
        ),
    };

    let body = Rect::new(
        area.x,
        toolbar.bottom(),
        area.w,
        (area.h - toolbar_h).max(0.0),
    );
    let get_line = |idx: usize| model.url_tool_output_line(idx);
    draw_dual_pane_body(
        frame,
        layout,
        model,
        state,
        palette,
        output,
        DualPaneBody {
            body,
            left_title,
            left_stats: &left_stats,
            left_placeholder,
            left_lines: model.url_tool_input_lines(),
            left_selection: view.input_selection,
            left_focused: true,
            left_highlights: &[],
            left_paste_target: HitTarget::UrlTool(UrlToolAction::PasteInput),
            left_clear_target: HitTarget::UrlTool(UrlToolAction::ClearInput),
            right_title,
            right_stats: view.summary,
            right_placeholder: "实时结果将显示在这里",
            right_error: view.error,
            right_copy_target: HitTarget::UrlTool(UrlToolAction::CopyOutput),
            right_extra_btn: None,
            right_output_count: model.url_tool_output_line_count(),
            right_output_line: &get_line,
            right_hashes: None,
            hash_copy_target: None,
        },
    );
}
