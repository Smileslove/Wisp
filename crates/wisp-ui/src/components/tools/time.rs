// SPDX-License-Identifier: GPL-3.0-or-later

//! Dual-pane Timestamp & Cron workbench UI.

use super::workbench::{draw_dual_pane_body, draw_tool_pill, DualPaneBody};
use crate::backend::Painter;
use crate::components::DrawOutput;
use crate::layout::Layout;
use crate::theme::Palette;
use crate::{HitTarget, Rect, ShellState, TimeToolAction, TimeToolMode, UiModel};

pub(super) fn draw_time_tool(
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

    let view = model.time_tool_view();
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
        "时间戳转换",
        view.mode == TimeToolMode::Timestamp,
        HitTarget::TimeTool(TimeToolAction::SetMode(TimeToolMode::Timestamp)),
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
        "Cron 表达式",
        view.mode == TimeToolMode::Cron,
        HitTarget::TimeTool(TimeToolAction::SetMode(TimeToolMode::Cron)),
        toolbar,
        layout,
        state,
        palette,
        output,
    ) + group_gap;

    match view.mode {
        TimeToolMode::Timestamp => {
            x = draw_tool_pill(
                frame,
                x,
                pill_y,
                pill_h,
                "当前秒级",
                false,
                HitTarget::TimeTool(TimeToolAction::FillNowSecs),
                toolbar,
                layout,
                state,
                palette,
                output,
            ) + gap;
            let _ = draw_tool_pill(
                frame,
                x,
                pill_y,
                pill_h,
                "当前毫秒",
                false,
                HitTarget::TimeTool(TimeToolAction::FillNowMillis),
                toolbar,
                layout,
                state,
                palette,
                output,
            );
        }
        TimeToolMode::Cron => {
            for (idx, label) in [(0, "每 5 分钟"), (1, "工作日 09:00"), (2, "每月 1 日")] {
                x = draw_tool_pill(
                    frame,
                    x,
                    pill_y,
                    pill_h,
                    label,
                    false,
                    HitTarget::TimeTool(TimeToolAction::FillCronPreset(idx)),
                    toolbar,
                    layout,
                    state,
                    palette,
                    output,
                ) + gap;
            }
        }
    }

    let left_stats = format!("{} 字符", view.input_char_count);
    let (left_title, left_placeholder, right_title) = match view.mode {
        TimeToolMode::Timestamp => (
            "输入时间戳或日期",
            "输入 Unix 秒/毫秒/微秒，或 YYYY-MM-DD HH:MM:SS（支持多行批量转换；留空显示当前时间）…",
            "解析结果",
        ),
        TimeToolMode::Cron => (
            "Cron 表达式",
            "输入 5 段 Cron（分 时 日 月 周），如 */5 * * * * 或 0 9 * * 1-5…",
            "触发时间预览",
        ),
    };

    let body = Rect::new(
        area.x,
        toolbar.bottom(),
        area.w,
        (area.h - toolbar_h).max(0.0),
    );
    let get_line = |idx: usize| model.time_tool_output_line(idx);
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
            left_lines: model.time_tool_input_lines(),
            left_selection: view.input_selection,
            left_focused: true,
            left_highlights: &[],
            left_paste_target: HitTarget::TimeTool(TimeToolAction::PasteInput),
            left_clear_target: HitTarget::TimeTool(TimeToolAction::ClearInput),
            right_title,
            right_stats: view.summary,
            right_placeholder: "实时解析结果将显示在这里",
            right_error: view.error,
            right_copy_target: HitTarget::TimeTool(TimeToolAction::CopyOutput),
            right_extra_btn: None,
            right_output_count: model.time_tool_output_line_count(),
            right_output_line: &get_line,
            right_hashes: None,
            hash_copy_target: None,
        },
    );
}
