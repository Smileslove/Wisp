// SPDX-License-Identifier: GPL-3.0-or-later

//! Dual-pane Text Workbench UI: cleaning, indentation & line numbers,
//! deduplication & sorting, case / identifier style conversion, line filtering,
//! literal find & replace, and live text statistics.

use super::regex_tool::draw_inline_input;
use super::workbench::{draw_dual_pane_body, draw_tool_pill, DualPaneBody};
use crate::backend::{FontKind, Painter};
use crate::components::common::centered_baseline;
use crate::components::DrawOutput;
use crate::layout::Layout;
use crate::theme::Palette;
use crate::{
    HitTarget, Rect, ShellState, TextCaseKind, TextDedupeKind, TextFilterKind, TextSortKind,
    TextToolAction, TextToolFocus, UiModel,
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
    let pad_x = metrics.scale(14.0);
    let pad_y = metrics.scale(8.0);
    let pill_h = metrics.scale(24.0);
    let input_h = metrics.scale(26.0);
    let row_gap = metrics.scale(6.0);
    let section_gap = metrics.scale(8.0);
    let gap = metrics.scale(6.0);
    let group_gap = metrics.scale(14.0);
    let label_w = metrics.scale(34.0);

    let toolbar_h = pad_y * 2.0 + pill_h * 3.0 + row_gap * 2.0 + section_gap + input_h;
    let toolbar = Rect::new(area.x, area.y, area.w, toolbar_h);
    frame.rect(toolbar, palette.editor_bg);
    frame.rect(
        Rect::new(toolbar.x, toolbar.bottom() - 1.0, toolbar.w, 1.0),
        palette.border,
    );

    // Row 1: Cleaning, indentation & line numbers + Reset
    let row1_y = toolbar.y + pad_y;
    let mut x = draw_row_label(
        frame,
        toolbar.x + pad_x,
        row1_y,
        label_w,
        pill_h,
        "清洗",
        toolbar,
        layout,
        palette,
    );
    for (label, active, action) in [
        ("去首尾空白", view.trim_lines, TextToolAction::ToggleTrim),
        (
            "去空行",
            view.remove_empty,
            TextToolAction::ToggleRemoveEmpty,
        ),
        (
            "合并空格",
            view.collapse_spaces,
            TextToolAction::ToggleCollapseSpaces,
        ),
        ("去 ANSI", view.strip_ansi, TextToolAction::ToggleStripAnsi),
        ("去公共缩进", view.dedent, TextToolAction::ToggleDedent),
        (
            "加行号",
            view.add_line_numbers,
            TextToolAction::ToggleLineNumbers,
        ),
    ] {
        x = draw_tool_pill(
            frame,
            x,
            row1_y,
            pill_h,
            label,
            active,
            HitTarget::TextTool(action),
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
        row1_y,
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

    // Row 2: Line deduplication & sorting
    let row2_y = row1_y + pill_h + row_gap;
    let mut x = draw_row_label(
        frame,
        toolbar.x + pad_x,
        row2_y,
        label_w,
        pill_h,
        "行序",
        toolbar,
        layout,
        palette,
    );
    for (label, dedupe) in [
        ("行去重", TextDedupeKind::Unique),
        ("仅重复行", TextDedupeKind::DuplicatesOnly),
    ] {
        let next = if view.dedupe == dedupe {
            TextDedupeKind::None
        } else {
            dedupe
        };
        x = draw_tool_pill(
            frame,
            x,
            row2_y,
            pill_h,
            label,
            view.dedupe == dedupe,
            HitTarget::TextTool(TextToolAction::SetDedupe(next)),
            toolbar,
            layout,
            state,
            palette,
            output,
        ) + gap;
    }
    x += group_gap - gap;
    for (label, sort) in [
        ("升序 A→Z", TextSortKind::Asc),
        ("降序 Z→A", TextSortKind::Desc),
        ("自然序", TextSortKind::Natural),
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
            row2_y,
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

    // Row 3: Case & identifier naming styles
    let row3_y = row2_y + pill_h + row_gap;
    let mut x = draw_row_label(
        frame,
        toolbar.x + pad_x,
        row3_y,
        label_w,
        pill_h,
        "风格",
        toolbar,
        layout,
        palette,
    );
    for (label, case) in [
        ("UPPER", TextCaseKind::Upper),
        ("lower", TextCaseKind::Lower),
        ("camelCase", TextCaseKind::Camel),
        ("snake_case", TextCaseKind::Snake),
        ("PascalCase", TextCaseKind::Pascal),
        ("kebab-case", TextCaseKind::Kebab),
        ("CONSTANT", TextCaseKind::Constant),
    ] {
        let next = if view.case == case {
            TextCaseKind::Original
        } else {
            case
        };
        x = draw_tool_pill(
            frame,
            x,
            row3_y,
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

    // Row 4: Line Filter (left half) + Literal Find & Replace (right half)
    let row4_y = row3_y + pill_h + section_gap;
    let usable_w = (toolbar.w - pad_x * 2.0).max(0.0);
    let split_gap = metrics.scale(14.0);
    let left_section_w = ((usable_w - split_gap) * 0.44).max(0.0);
    let left_section_right = toolbar.x + pad_x + left_section_w;
    let right_section_x = left_section_right + split_gap;
    let right_section_right = toolbar.right() - pad_x;

    // Row 4 Left: Filter mode pills + filter input + Aa
    let mut fx = toolbar.x + pad_x;
    for (label, mode) in [
        ("保留行", TextFilterKind::Include),
        ("剔除行", TextFilterKind::Exclude),
    ] {
        let next = if view.filter_mode == mode {
            TextFilterKind::Off
        } else {
            mode
        };
        fx = draw_tool_pill(
            frame,
            fx,
            row4_y + (input_h - pill_h) * 0.5,
            pill_h,
            label,
            view.filter_mode == mode,
            HitTarget::TextTool(TextToolAction::SetFilterMode(next)),
            toolbar,
            layout,
            state,
            palette,
            output,
        ) + gap;
    }
    let aa_w = frame.measure(FontKind::Ui, metrics.ui_font_small, "Aa") + metrics.scale(18.0);
    let filter_input_w = (left_section_right - fx - aa_w - gap).max(0.0);
    if filter_input_w > 48.0 {
        draw_inline_input(
            frame,
            Rect::new(fx, row4_y, filter_input_w, input_h),
            "过滤",
            view.filter_query,
            view.filter_cursor,
            view.filter_selected_all,
            "关键词…",
            view.focus == TextToolFocus::Filter,
            false,
            HitTarget::TextTool(TextToolAction::Focus(TextToolFocus::Filter)),
            toolbar,
            layout,
            state,
            palette,
            output,
        );
        let _ = draw_tool_pill(
            frame,
            fx + filter_input_w + gap,
            row4_y + (input_h - pill_h) * 0.5,
            pill_h,
            "Aa",
            view.filter_case_sensitive,
            HitTarget::TextTool(TextToolAction::ToggleFilterCaseSensitive),
            toolbar,
            layout,
            state,
            palette,
            output,
        );
    }

    // Row 4 Right: Find input + Replace input + Aa
    let right_w = (right_section_right - right_section_x).max(0.0);
    let inputs_total_w = (right_w - aa_w - gap * 2.0).max(0.0);
    let each_w = (inputs_total_w * 0.5).floor();
    if each_w > 48.0 {
        let find_rect = Rect::new(right_section_x, row4_y, each_w, input_h);
        draw_inline_input(
            frame,
            find_rect,
            "查找",
            view.find_query,
            view.find_cursor,
            view.find_selected_all,
            "查找文本…",
            view.focus == TextToolFocus::Find,
            false,
            HitTarget::TextTool(TextToolAction::Focus(TextToolFocus::Find)),
            toolbar,
            layout,
            state,
            palette,
            output,
        );
        let replace_rect = Rect::new(find_rect.right() + gap, row4_y, each_w, input_h);
        draw_inline_input(
            frame,
            replace_rect,
            "替换",
            view.replace_with,
            view.replace_cursor,
            view.replace_selected_all,
            "替换为…",
            view.focus == TextToolFocus::Replace,
            false,
            HitTarget::TextTool(TextToolAction::Focus(TextToolFocus::Replace)),
            toolbar,
            layout,
            state,
            palette,
            output,
        );
        let _ = draw_tool_pill(
            frame,
            replace_rect.right() + gap,
            row4_y + (input_h - pill_h) * 0.5,
            pill_h,
            "Aa",
            view.find_case_sensitive,
            HitTarget::TextTool(TextToolAction::ToggleFindCaseSensitive),
            toolbar,
            layout,
            state,
            palette,
            output,
        );
    }

    // Live text statistics in left & right pane headers
    let left_stats = format!(
        "{} 行 · {} 词 · {} 字符 · {}",
        view.input_line_count,
        view.input_word_count,
        view.input_char_count,
        format_bytes(view.input_byte_count)
    );
    let mut right_parts = vec![
        format!("{} 行", view.output_line_count),
        format!("{} 词", view.output_word_count),
        format!("{} 字符", view.output_char_count),
        format_bytes(view.output_byte_count),
    ];
    if view.replace_count > 0 {
        right_parts.push(format!("替换 {} 处", view.replace_count));
    }
    if view.filtered_out_lines > 0 {
        right_parts.push(format!("过滤 {} 行", view.filtered_out_lines));
    }
    if view.removed_duplicates > 0 {
        right_parts.push(format!("去重 {} 行", view.removed_duplicates));
    }
    let right_stats = right_parts.join(" · ");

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
            left_placeholder:
                "在此粘贴或输入文本，上方可叠加清洗、排序去重、行过滤、命名风格与查找替换…",
            left_lines: model.text_tool_input_lines(),
            left_selection: view.input_selection,
            left_focused: view.focus == TextToolFocus::Input,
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

#[allow(clippy::too_many_arguments)]
fn draw_row_label(
    frame: &mut Painter<'_, '_>,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    label: &str,
    clip: Rect,
    layout: &Layout,
    palette: &Palette,
) -> f32 {
    let rect = Rect::new(x, y, w, h);
    let baseline = centered_baseline(frame, FontKind::Ui, layout.metrics.ui_font_small, rect);
    frame.text(
        FontKind::Ui,
        layout.metrics.ui_font_small,
        x,
        baseline,
        label,
        palette.text_muted,
        clip,
    );
    x + w + layout.metrics.scale(4.0)
}

fn format_bytes(bytes: usize) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}
