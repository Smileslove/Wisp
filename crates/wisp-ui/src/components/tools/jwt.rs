// SPDX-License-Identifier: GPL-3.0-or-later

//! Dual-pane offline JWT Inspector UI.

use super::workbench::{draw_dual_pane_body, draw_tool_pill, DualPaneBody};
use crate::backend::Painter;
use crate::components::DrawOutput;
use crate::layout::Layout;
use crate::theme::Palette;
use crate::{HitTarget, JwtToolAction, Rect, ShellState, UiModel};

pub(super) fn draw_jwt_tool(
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

    let view = model.jwt_tool_view();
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

    let mut x = toolbar.x + pad_x;
    x = draw_tool_pill(
        frame,
        x,
        pill_y,
        pill_h,
        "填入示例",
        false,
        HitTarget::JwtTool(JwtToolAction::FillSample),
        toolbar,
        layout,
        state,
        palette,
        output,
    ) + gap;
    if view.has_header {
        x = draw_tool_pill(
            frame,
            x,
            pill_y,
            pill_h,
            "复制 Header",
            false,
            HitTarget::JwtTool(JwtToolAction::CopyHeader),
            toolbar,
            layout,
            state,
            palette,
            output,
        ) + gap;
    }
    if view.has_payload {
        let _ = draw_tool_pill(
            frame,
            x,
            pill_y,
            pill_h,
            "复制 Payload",
            false,
            HitTarget::JwtTool(JwtToolAction::CopyPayload),
            toolbar,
            layout,
            state,
            palette,
            output,
        );
    }

    let left_stats = format!("{} 字符 · 纯本地离线", view.input_char_count);
    let body = Rect::new(
        area.x,
        toolbar.bottom(),
        area.w,
        (area.h - toolbar_h).max(0.0),
    );
    let get_line = |idx: usize| model.jwt_tool_output_line(idx);
    draw_dual_pane_body(
        frame,
        layout,
        model,
        state,
        palette,
        output,
        DualPaneBody {
            body,
            left_title: "JWT Token",
            left_stats: &left_stats,
            left_placeholder: "在此粘贴 JWT（自动忽略 Bearer 前缀与引号，全离线解码不上传网络）…",
            left_lines: model.jwt_tool_input_lines(),
            left_selection: view.input_selection,
            left_focused: true,
            left_highlights: &[],
            left_paste_target: HitTarget::JwtTool(JwtToolAction::PasteInput),
            left_clear_target: HitTarget::JwtTool(JwtToolAction::ClearInput),
            right_title: "解码详情",
            right_stats: view.summary,
            right_placeholder: "Header / Payload 与过期时间分析将显示在这里",
            right_error: view.error,
            right_copy_target: HitTarget::JwtTool(JwtToolAction::CopyOutput),
            right_extra_btn: None,
            right_output_count: model.jwt_tool_output_line_count(),
            right_output_line: &get_line,
            right_hashes: None,
            hash_copy_target: None,
        },
    );
}
