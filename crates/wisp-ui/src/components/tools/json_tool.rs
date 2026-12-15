// SPDX-License-Identifier: GPL-3.0-or-later

//! Dual-pane JSON Workbench UI: validation, relaxed repair, formatting & key
//! sorting, escape/unescape & deep nested JSON expansion, JSONPath query, and
//! typed model code generation.

use super::regex_tool::draw_inline_input;
use super::workbench::{draw_dual_pane_body, draw_tool_pill, DualPaneBody};
use crate::backend::Painter;
use crate::components::DrawOutput;
use crate::layout::Layout;
use crate::theme::Palette;
use crate::{
    HitTarget, JsonCodegenLang, JsonEscapeOp, JsonFormatStyle, JsonToolAction, JsonToolFocus,
    JsonToolMode, Rect, ShellState, UiModel,
};

pub(super) fn draw_json_tool(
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

    let view = model.json_tool_view();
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

    // Row 1: Primary mode switch + workflow actions
    let mut x = toolbar.x + pad_x;
    for (label, mode) in [
        ("格式化", JsonToolMode::Format),
        ("转义 / 展开", JsonToolMode::Escape),
        ("JSONPath", JsonToolMode::Query),
        ("生成类型", JsonToolMode::Codegen),
    ] {
        x = draw_tool_pill(
            frame,
            x,
            pill_y,
            pill_h,
            label,
            view.mode == mode,
            HitTarget::JsonTool(JsonToolAction::SetMode(mode)),
            toolbar,
            layout,
            state,
            palette,
            output,
        ) + gap;
    }
    x += group_gap - gap;
    x = draw_tool_pill(
        frame,
        x,
        pill_y,
        pill_h,
        "填入示例",
        false,
        HitTarget::JsonTool(JsonToolAction::FillSample),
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
        "存为笔记",
        false,
        HitTarget::JsonTool(JsonToolAction::SaveOutputAsNote),
        toolbar,
        layout,
        state,
        palette,
        output,
    );

    // Row 2: Mode-specific compact controls bar
    let subbar_h = metrics.scale(40.0);
    let subbar = Rect::new(area.x, toolbar.bottom(), area.w, subbar_h);
    frame.rect(subbar, palette.editor_bg);
    frame.rect(
        Rect::new(subbar.x, subbar.bottom() - 1.0, subbar.w, 1.0),
        palette.border,
    );
    let sub_pill_y = subbar.y + (subbar_h - pill_h) * 0.5;

    match view.mode {
        JsonToolMode::Format => {
            let mut sx = subbar.x + pad_x;
            for (label, style) in [
                ("2 空格", JsonFormatStyle::Pretty2),
                ("4 空格", JsonFormatStyle::Pretty4),
                ("Tab", JsonFormatStyle::PrettyTab),
                ("压缩", JsonFormatStyle::Compact),
            ] {
                sx = draw_tool_pill(
                    frame,
                    sx,
                    sub_pill_y,
                    pill_h,
                    label,
                    view.format_style == style,
                    HitTarget::JsonTool(JsonToolAction::SetFormatStyle(style)),
                    subbar,
                    layout,
                    state,
                    palette,
                    output,
                ) + gap;
            }
            sx += group_gap - gap;
            sx = draw_tool_pill(
                frame,
                sx,
                sub_pill_y,
                pill_h,
                "按 Key 排序",
                view.sort_keys,
                HitTarget::JsonTool(JsonToolAction::ToggleSortKeys),
                subbar,
                layout,
                state,
                palette,
                output,
            ) + gap;
            let _ = draw_tool_pill(
                frame,
                sx,
                sub_pill_y,
                pill_h,
                "宽容修复",
                view.tolerant_repair,
                HitTarget::JsonTool(JsonToolAction::ToggleTolerantRepair),
                subbar,
                layout,
                state,
                palette,
                output,
            );
        }
        JsonToolMode::Escape => {
            let mut sx = subbar.x + pad_x;
            for (label, op) in [
                ("深度展开嵌套 JSON", JsonEscapeOp::DeepUnescape),
                ("反转义字符串", JsonEscapeOp::Unescape),
                ("转义为字符串", JsonEscapeOp::Escape),
            ] {
                sx = draw_tool_pill(
                    frame,
                    sx,
                    sub_pill_y,
                    pill_h,
                    label,
                    view.escape_op == op,
                    HitTarget::JsonTool(JsonToolAction::SetEscapeOp(op)),
                    subbar,
                    layout,
                    state,
                    palette,
                    output,
                ) + gap;
            }
            sx += group_gap - gap;
            let _ = draw_tool_pill(
                frame,
                sx,
                sub_pill_y,
                pill_h,
                "按 Key 排序",
                view.sort_keys,
                HitTarget::JsonTool(JsonToolAction::ToggleSortKeys),
                subbar,
                layout,
                state,
                palette,
                output,
            );
        }
        JsonToolMode::Query => {
            let field_h = metrics.scale(26.0);
            let field_y = subbar.y + (subbar_h - field_h) * 0.5;
            let inner_w = (subbar.w - pad_x * 2.0).max(0.0);
            draw_inline_input(
                frame,
                Rect::new(subbar.x + pad_x, field_y, inner_w, field_h),
                "JSONPath",
                view.query,
                view.query_cursor,
                view.query_selected_all,
                "例如：$.items[*].name、$.items[?(@.price > 20)]、$..id（Tab 切换焦点）…",
                view.focus == JsonToolFocus::Query,
                view.error.is_some(),
                HitTarget::JsonTool(JsonToolAction::Focus(JsonToolFocus::Query)),
                subbar,
                layout,
                state,
                palette,
                output,
            );
        }
        JsonToolMode::Codegen => {
            let mut sx = subbar.x + pad_x;
            for (label, lang) in [
                ("TypeScript", JsonCodegenLang::TypeScript),
                ("Rust", JsonCodegenLang::Rust),
                ("Go", JsonCodegenLang::Go),
                ("Java", JsonCodegenLang::Java),
                ("Python", JsonCodegenLang::Python),
            ] {
                sx = draw_tool_pill(
                    frame,
                    sx,
                    sub_pill_y,
                    pill_h,
                    label,
                    view.codegen_lang == lang,
                    HitTarget::JsonTool(JsonToolAction::SetCodegenLang(lang)),
                    subbar,
                    layout,
                    state,
                    palette,
                    output,
                ) + gap;
            }
            let field_x = sx + group_gap - gap;
            let field_w = (subbar.right() - pad_x - field_x).clamp(0.0, metrics.scale(200.0));
            let field_h = metrics.scale(26.0);
            let field_y = subbar.y + (subbar_h - field_h) * 0.5;
            if field_w >= metrics.scale(100.0) {
                draw_inline_input(
                    frame,
                    Rect::new(field_x, field_y, field_w, field_h),
                    "根类型",
                    view.root_name,
                    view.root_name_cursor,
                    view.root_name_selected_all,
                    "Root",
                    view.focus == JsonToolFocus::RootName,
                    false,
                    HitTarget::JsonTool(JsonToolAction::Focus(JsonToolFocus::RootName)),
                    subbar,
                    layout,
                    state,
                    palette,
                    output,
                );
            }
        }
    }

    let left_stats = format!("{} 字符", view.input_char_count);
    let right_title = match view.mode {
        JsonToolMode::Format => "格式化输出",
        JsonToolMode::Escape => match view.escape_op {
            JsonEscapeOp::DeepUnescape => "深度展开结果",
            JsonEscapeOp::Unescape => "反转义结果",
            JsonEscapeOp::Escape => "转义字符串结果",
        },
        JsonToolMode::Query => "JSONPath 查询结果",
        JsonToolMode::Codegen => "类型定义输出",
    };

    let body = Rect::new(
        area.x,
        subbar.bottom(),
        area.w,
        (area.h - toolbar_h - subbar_h).max(0.0),
    );
    let get_line = |idx: usize| model.json_tool_output_line(idx);
    let right_extra = matches!(view.mode, JsonToolMode::Format | JsonToolMode::Escape).then_some((
        "回填左侧",
        HitTarget::JsonTool(JsonToolAction::UseOutputAsInput),
    ));
    draw_dual_pane_body(
        frame,
        layout,
        model,
        state,
        palette,
        output,
        DualPaneBody {
            body,
            left_title: "JSON 输入",
            left_stats: &left_stats,
            left_placeholder: "在此粘贴或输入 JSON（支持单引号/注释/尾逗号一键宽容修复）…",
            left_lines: model.json_tool_input_lines(),
            left_selection: view.input_selection,
            left_focused: view.focus == JsonToolFocus::Input,
            left_highlights: &[],
            left_paste_target: HitTarget::JsonTool(JsonToolAction::PasteInput),
            left_clear_target: HitTarget::JsonTool(JsonToolAction::ClearInput),
            right_title,
            right_stats: view.summary,
            right_placeholder: "在左侧输入 JSON，右侧将实时校验并展示处理结果",
            right_error: view.error,
            right_copy_target: HitTarget::JsonTool(JsonToolAction::CopyOutput),
            right_extra_btn: right_extra,
            right_output_count: model.json_tool_output_line_count(),
            right_output_line: &get_line,
            right_hashes: None,
            hash_copy_target: None,
        },
    );
}
