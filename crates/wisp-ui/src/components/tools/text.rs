// SPDX-License-Identifier: Apache-2.0

//! Dual-pane Text Workbench UI (cleaning, deduplication, sorting, case, and joining).

use super::workbench::{draw_dual_pane_body, draw_tool_pill, DualPaneBody};
use crate::backend::Painter;
use crate::components::DrawOutput;
use crate::layout::Layout;
use crate::theme::Palette;
use crate::{
    HitTarget, Rect, ShellState, TextCaseKind, TextJoinKind, TextSortKind, TextToolAction, UiModel,
};

pub(super) fn draw_text_tool(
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

    let view = model.text_tool_view();
    let toolbar_h = metrics.scale(72.0);
    let toolbar = Rect::new(area.x, area.y, area.w, toolbar_h);
    frame.rect(toolbar, palette.editor_bg);
    frame.rect(
        Rect::new(toolbar.x, toolbar.bottom() - 1.0, toolbar.w, 1.0),
        palette.border,
    );

    let pad_x = metrics.scale(14.0);
    let pill_h = metrics.scale(24.0);
    let gap = metrics.scale(6.0);
    let group_gap = metrics.scale(14.0);

    // Row 1: Cleaning toggles + Sort order + Reset
    let row1_y = toolbar.y + metrics.scale(10.0);
    let mut x = toolbar.x + pad_x;
    x = draw_tool_pill(
        frame,
        x,
        row1_y,
        pill_h,
        "去首尾空白",
        view.trim_lines,
        HitTarget::TextTool(TextToolAction::ToggleTrim),
        toolbar,
        layout,
        state,
        palette,
        output,
    ) + gap;
    x = draw_tool_pill(
        frame,
        x,
        row1_y,
        pill_h,
        "去空行",
        view.remove_empty,
        HitTarget::TextTool(TextToolAction::ToggleRemoveEmpty),
        toolbar,
        layout,
        state,
        palette,
        output,
    ) + gap;
    x = draw_tool_pill(
        frame,
        x,
        row1_y,
        pill_h,
        "行去重",
        view.dedupe,
        HitTarget::TextTool(TextToolAction::ToggleDedupe),
        toolbar,
        layout,
        state,
        palette,
        output,
    ) + group_gap;

    for (label, sort) in [
        ("升序 A→Z", TextSortKind::Asc),
        ("降序 Z→A", TextSortKind::Desc),
        ("反转行序", TextSortKind::Reverse),
    ] {
        let next = if view.sort == sort {
            TextSortKind::None
        } else {
            sort
        };
        x = draw_tool_pill(
            frame,
            x,
            row1_y,
            pill_h,
            label,
            view.sort == sort,
            HitTarget::TextTool(TextToolAction::SetSort(next)),
            toolbar,
            layout,
            state,
            palette,
            output,
        ) + gap;
    }

    // Row 2: Case conversion + Join / Output format + Reset
    let row2_y = row1_y + pill_h + metrics.scale(8.0);
    let mut x = toolbar.x + pad_x;
    for (label, case) in [("大写", TextCaseKind::Upper), ("小写", TextCaseKind::Lower)] {
        let next = if view.case == case {
            TextCaseKind::Original
        } else {
            case
        };
        x = draw_tool_pill(
            frame,
            x,
            row2_y,
            pill_h,
            label,
            view.case == case,
            HitTarget::TextTool(TextToolAction::SetCase(next)),
            toolbar,
            layout,
            state,
            palette,
            output,
        ) + gap;
    }
    x += group_gap - gap;

    for (label, join) in [
        ("按行输出", TextJoinKind::Lines),
        ("逗号拼接", TextJoinKind::Comma),
        ("SQL 单引号", TextJoinKind::SqlSingleQuote),
        ("JSON 数组", TextJoinKind::JsonArray),
    ] {
        x = draw_tool_pill(
            frame,
            x,
            row2_y,
            pill_h,
            label,
            view.join == join,
            HitTarget::TextTool(TextToolAction::SetJoin(join)),
            toolbar,
            layout,
            state,
            palette,
            output,
        ) + gap;
    }
    x += group_gap - gap;
    let _ = draw_tool_pill(
        frame,
        x,
        row2_y,
        pill_h,
        "重置选项",
        false,
        HitTarget::TextTool(TextToolAction::ResetOptions),
        toolbar,
        layout,
        state,
        palette,
        output,
    );

    let left_stats = format!(
        "{} 行 · {} 字符",
        view.input_line_count, view.input_char_count
    );
    let right_stats = if view.removed_duplicates > 0 {
        format!(
            "{} 行 · 已去重 {} 行",
            view.output_line_count, view.removed_duplicates
        )
    } else {
        format!(
            "{} 行 · {} 字符",
            view.output_line_count, view.output_char_count
        )
    };

    let body = Rect::new(
        area.x,
        toolbar.bottom(),
        area.w,
        (area.h - toolbar_h).max(0.0),
    );
    let get_line = |idx: usize| model.text_tool_output_line(idx);
    draw_dual_pane_body(
        frame,
        layout,
        model,
        state,
        palette,
        output,
        DualPaneBody {
            body,
            left_title: "输入原文",
            left_stats: &left_stats,
            left_placeholder: "在此粘贴或输入多行文本，上方可自由叠加清洗、去重、排序与拼接…",
            left_lines: model.text_tool_input_lines(),
            left_selection: view.input_selection,
            left_focused: true,
            left_highlights: &[],
            left_paste_target: HitTarget::TextTool(TextToolAction::PasteInput),
            left_clear_target: HitTarget::TextTool(TextToolAction::ClearInput),
            right_title: "处理结果",
            right_stats: &right_stats,
            right_placeholder: "实时处理结果将显示在这里",
            right_error: None,
            right_copy_target: HitTarget::TextTool(TextToolAction::CopyOutput),
            right_extra_btn: Some((
                "回填左侧",
                HitTarget::TextTool(TextToolAction::ApplyOutputToInput),
            )),
            right_output_count: model.text_tool_output_line_count(),
            right_output_line: &get_line,
            right_hashes: None,
            hash_copy_target: None,
        },
    );
}
