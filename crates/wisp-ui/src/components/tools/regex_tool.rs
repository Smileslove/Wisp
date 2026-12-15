// SPDX-License-Identifier: GPL-3.0-or-later

//! Dual-pane Regex Tester workbench UI with pattern/replacement input bar
//! and inline match highlights in the test text pane.

use super::workbench::{draw_dual_pane_body, draw_tool_pill, DualPaneBody};
use crate::backend::{FontKind, Painter};
use crate::components::common::{centered_baseline, draw_elided, draw_outline};
use crate::components::DrawOutput;
use crate::layout::Layout;
use crate::theme::Palette;
use crate::{HitTarget, Rect, RegexToolAction, RegexToolFocus, RegexToolMode, ShellState, UiModel};

pub(super) fn draw_regex_tool(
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

    let view = model.regex_tool_view();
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
        "匹配分析",
        view.mode == RegexToolMode::Match,
        HitTarget::RegexTool(RegexToolAction::SetMode(RegexToolMode::Match)),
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
        "替换预览",
        view.mode == RegexToolMode::Replace,
        HitTarget::RegexTool(RegexToolAction::SetMode(RegexToolMode::Replace)),
        toolbar,
        layout,
        state,
        palette,
        output,
    ) + group_gap;

    x = draw_tool_pill(
        frame,
        x,
        pill_y,
        pill_h,
        "i 忽略大小写",
        view.case_insensitive,
        HitTarget::RegexTool(RegexToolAction::ToggleCaseInsensitive),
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
        "m 多行",
        view.multi_line,
        HitTarget::RegexTool(RegexToolAction::ToggleMultiLine),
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
        "s 含换行",
        view.dot_all,
        HitTarget::RegexTool(RegexToolAction::ToggleDotAll),
        toolbar,
        layout,
        state,
        palette,
        output,
    ) + group_gap;
    let _ = draw_tool_pill(
        frame,
        x,
        pill_y,
        pill_h,
        "填入示例",
        false,
        HitTarget::RegexTool(RegexToolAction::FillSample),
        toolbar,
        layout,
        state,
        palette,
        output,
    );

    // Pattern (and optional Replacement) single-line bar
    let bar_h = metrics.scale(40.0);
    let bar = Rect::new(area.x, toolbar.bottom(), area.w, bar_h);
    frame.rect(bar, palette.editor_bg);
    frame.rect(
        Rect::new(bar.x, bar.bottom() - 1.0, bar.w, 1.0),
        palette.border,
    );

    let field_h = metrics.scale(26.0);
    let field_y = bar.y + (bar_h - field_h) * 0.5;
    let inner_w = (bar.w - pad_x * 2.0).max(0.0);
    if view.mode == RegexToolMode::Replace {
        let gap_x = metrics.scale(10.0);
        let pat_w = ((inner_w - gap_x) * 0.58).max(0.0);
        let rep_w = (inner_w - gap_x - pat_w).max(0.0);
        draw_inline_input(
            frame,
            Rect::new(bar.x + pad_x, field_y, pat_w, field_h),
            "正则 /",
            view.pattern,
            view.pattern_cursor,
            view.pattern_selected_all,
            "输入正则表达式（Tab 切换焦点）…",
            view.focus == RegexToolFocus::Pattern,
            view.error.is_some(),
            HitTarget::RegexTool(RegexToolAction::Focus(RegexToolFocus::Pattern)),
            bar,
            layout,
            state,
            palette,
            output,
        );
        draw_inline_input(
            frame,
            Rect::new(bar.x + pad_x + pat_w + gap_x, field_y, rep_w, field_h),
            "替换为",
            view.replacement,
            view.replacement_cursor,
            view.replacement_selected_all,
            "替换模板（支持 $0 / $1 / $name）…",
            view.focus == RegexToolFocus::Replacement,
            false,
            HitTarget::RegexTool(RegexToolAction::Focus(RegexToolFocus::Replacement)),
            bar,
            layout,
            state,
            palette,
            output,
        );
    } else {
        draw_inline_input(
            frame,
            Rect::new(bar.x + pad_x, field_y, inner_w, field_h),
            "正则 /",
            view.pattern,
            view.pattern_cursor,
            view.pattern_selected_all,
            "输入正则表达式，支持 (?P<name>...) 命名捕获组（Tab 切换到测试文本）…",
            view.focus == RegexToolFocus::Pattern,
            view.error.is_some(),
            HitTarget::RegexTool(RegexToolAction::Focus(RegexToolFocus::Pattern)),
            bar,
            layout,
            state,
            palette,
            output,
        );
    }

    let left_stats = format!("{} 字符", view.input_char_count);
    let right_title = match view.mode {
        RegexToolMode::Match => "匹配与捕获组",
        RegexToolMode::Replace => "替换预览结果",
    };

    let body = Rect::new(
        area.x,
        bar.bottom(),
        area.w,
        (area.h - toolbar_h - bar_h).max(0.0),
    );
    let get_line = |idx: usize| model.regex_tool_output_line(idx);
    draw_dual_pane_body(
        frame,
        layout,
        model,
        state,
        palette,
        output,
        DualPaneBody {
            body,
            left_title: "测试文本",
            left_stats: &left_stats,
            left_placeholder: "在此输入或粘贴待匹配文本，命中区间会实时高亮…",
            left_lines: model.regex_tool_input_lines(),
            left_selection: view.input_selection,
            left_focused: view.focus == RegexToolFocus::Input,
            left_highlights: view.highlights,
            left_paste_target: HitTarget::RegexTool(RegexToolAction::PasteInput),
            left_clear_target: HitTarget::RegexTool(RegexToolAction::ClearInput),
            right_title,
            right_stats: view.summary,
            right_placeholder: "输入正则表达式后，匹配结果将显示在这里",
            right_error: view.error,
            right_copy_target: HitTarget::RegexTool(RegexToolAction::CopyOutput),
            right_extra_btn: None,
            right_output_count: model.regex_tool_output_line_count(),
            right_output_line: &get_line,
            right_hashes: None,
            hash_copy_target: None,
        },
    );
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_inline_input(
    frame: &mut Painter<'_, '_>,
    rect: Rect,
    prefix: &str,
    value: &str,
    cursor_chars: usize,
    selected_all: bool,
    placeholder: &str,
    focused: bool,
    has_error: bool,
    target: HitTarget,
    clip: Rect,
    layout: &Layout,
    state: &ShellState,
    palette: &Palette,
    output: &mut DrawOutput,
) {
    if rect.w <= 20.0 {
        return;
    }
    let metrics = layout.metrics;
    let radius = metrics.scale(5.0);
    let border = if has_error {
        palette.error
    } else if focused {
        palette.accent
    } else {
        palette.border
    };
    frame.rect_clipped(rect, palette.group_bg, radius, clip);
    draw_outline(frame, rect, border, radius, clip);

    let font_size = metrics.ui_font_small;
    let pad_x = metrics.scale(8.0);
    let baseline_ui = centered_baseline(frame, FontKind::Ui, font_size, rect);
    let prefix_w = frame.measure(FontKind::Ui, font_size, prefix);
    frame.text(
        FontKind::Ui,
        font_size,
        rect.x + pad_x,
        baseline_ui,
        prefix,
        palette.text_muted,
        rect.intersect(clip),
    );

    let text_x = rect.x + pad_x + prefix_w + metrics.scale(6.0);
    let text_clip = Rect::new(
        text_x,
        rect.y,
        (rect.right() - text_x - pad_x).max(0.0),
        rect.h,
    )
    .intersect(clip);

    let mono_size = (font_size + 0.5).max(12.0);
    let baseline_mono = centered_baseline(frame, FontKind::Mono, mono_size, rect);
    if value.is_empty() {
        draw_elided(
            frame,
            FontKind::Ui,
            font_size,
            text_x,
            baseline_ui,
            placeholder,
            text_clip.w,
            palette.text_muted,
            text_clip,
        );
    } else {
        if focused && selected_all {
            let value_w = frame.measure(FontKind::Mono, mono_size, value);
            frame.rect_clipped(
                Rect::new(
                    text_x,
                    rect.y + 3.0,
                    value_w.min(text_clip.w),
                    (rect.h - 6.0).max(10.0),
                ),
                palette.selection,
                2.5,
                text_clip,
            );
        }
        frame.text(
            FontKind::Mono,
            mono_size,
            text_x,
            baseline_mono,
            value,
            palette.text,
            text_clip,
        );
    }

    let can_show_caret = focused
        && !state.settings_is_open()
        && !state.language_menu_is_open()
        && !state.search_focused;
    if can_show_caret {
        let prefix_end = value
            .char_indices()
            .nth(cursor_chars)
            .map_or(value.len(), |(idx, _)| idx);
        let prefix_w = frame.measure(FontKind::Mono, mono_size, &value[..prefix_end]);
        let caret_x = (text_x + prefix_w).min(text_clip.right() - 2.0).max(text_x);
        let caret_rect = Rect::new(caret_x, rect.y + 4.0, 1.5, (rect.h - 8.0).max(10.0));
        output.caret_rect = Some(caret_rect);
        if state.caret_visible {
            frame.rect_clipped(caret_rect, palette.accent, 0.0, text_clip);
        }
    }

    output.hits.push((rect.intersect(clip), target));
}
