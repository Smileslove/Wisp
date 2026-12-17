// SPDX-License-Identifier: GPL-3.0-or-later

//! Unified developer Tools workspace rendered inside the right main island.

use crate::backend::{Color, Faux, FontKind, Painter, Stroke};
use crate::layout::{Layout, RADIUS_ROW};
use crate::theme::{mix, Palette, BLACK, WHITE};
use crate::{
    DiffPane, DiffPaneSelection, DiffRowKind, DiffViewMode, HitTarget, Rect, ShellState, UiModel,
};
use wisp_syntax::{highlight_line, start_state, Language, MAX_LINE_CHARS};

use super::super::common::{
    centered_baseline, draw_elided, draw_outline, hovered, push_clipped_hit,
};
use super::super::DrawOutput;

const TOOLBAR_HEIGHT: f32 = 40.0;
const PANE_HEADER_HEIGHT: f32 = 30.0;
const DIFF_ROW_HEIGHT: f32 = 24.0;
const GUTTER_WIDTH: f32 = 38.0;
const SIGN_COL_WIDTH: f32 = 18.0;
const OVERVIEW_RULER_WIDTH: f32 = 12.0;

#[derive(Debug, Clone, Copy)]
struct DiffPalette {
    add_row_bg: Color,
    add_gutter_bg: Color,
    add_word_bg: Color,
    add_word_border: Color,
    add_bar: Color,
    add_sign: Color,
    del_row_bg: Color,
    del_gutter_bg: Color,
    del_word_bg: Color,
    del_word_border: Color,
    del_bar: Color,
    del_sign: Color,
    mod_accent: Color,
    filler_bg: Color,
    filler_hatch: Color,
    hunk_edge: Color,
    ruler_bg: Color,
    ruler_viewport: Color,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CellTone {
    Equal,
    Added,
    Removed,
    Filler,
}

pub(super) fn draw_diff_tool(
    frame: &mut Painter<'_, '_>,
    layout: &Layout,
    model: &dyn UiModel,
    state: &ShellState,
    palette: &Palette,
    output: &mut DrawOutput,
) {
    let viewport = layout.editor_viewport;
    let metrics = layout.metrics;
    let summary = model.diff_summary();
    let dp = diff_palette(palette);
    let toolbar_h = metrics.scale(TOOLBAR_HEIGHT);
    let pane_header_h = metrics.scale(PANE_HEADER_HEIGHT);
    let small_font = metrics.ui_font_small;

    // 1. Top compact Diff toolbar (stats + language badge + hunk nav + toggles + actions)
    let toolbar = Rect::new(viewport.x, viewport.y, viewport.w, toolbar_h);
    frame.rect_clipped(toolbar, palette.editor_bg, 0.0, viewport);
    frame.stroke(
        &[Stroke::Line(
            toolbar.x,
            toolbar.bottom() - 0.5,
            toolbar.right(),
            toolbar.bottom() - 0.5,
        )],
        1.0,
        palette.separator,
        viewport,
    );

    let pad_x = metrics.scale(14.0);
    let mut left_x = toolbar.x + pad_x;
    let base_y = centered_baseline(frame, FontKind::Ui, small_font, toolbar);

    if summary.left_lines == 0 && summary.right_lines == 0 {
        frame.text(
            FontKind::Ui,
            small_font,
            left_x,
            base_y,
            "粘贴或输入两段文本，实时查看行级与词级差异",
            palette.text_dim,
            toolbar,
        );
    } else if summary.added == 0 && summary.removed == 0 && summary.modified == 0 {
        let label = format!("✓ 内容完全一致（{} 行）", summary.left_lines);
        let w = frame.measure(FontKind::Ui, small_font, &label);
        frame.text(
            FontKind::Ui,
            small_font,
            left_x,
            base_y,
            &label,
            dp.add_sign,
            toolbar,
        );
        left_x += w + metrics.scale(12.0);
    } else {
        for (text, color) in [
            (format!("+{} 新增", summary.added), dp.add_sign),
            (format!("-{} 删除", summary.removed), dp.del_sign),
            (format!("~{} 修改", summary.modified), dp.mod_accent),
        ] {
            let w = frame.measure(FontKind::Ui, small_font, &text);
            frame.text(
                FontKind::Ui,
                small_font,
                left_x,
                base_y,
                &text,
                color,
                toolbar,
            );
            left_x += w + metrics.scale(10.0);
        }
    }

    let diff_lang = Language::from_hint(model.diff_language());
    let has_syntax_lang = !matches!(diff_lang, Language::Text | Language::Unknown);
    if has_syntax_lang && (summary.left_lines > 0 || summary.right_lines > 0) {
        let lang_label = diff_lang.display_name();
        let lw = frame.measure(FontKind::Ui, small_font, lang_label);
        let badge_w = lw + metrics.scale(12.0);
        let badge_h = metrics.scale(20.0);
        let badge = Rect::new(
            left_x,
            toolbar.y + (toolbar.h - badge_h) * 0.5,
            badge_w,
            badge_h,
        );
        frame.rect_clipped(badge, palette.group_bg, RADIUS_ROW, toolbar);
        draw_outline(frame, badge, palette.separator, RADIUS_ROW, toolbar);
        let b_base = centered_baseline(frame, FontKind::Ui, small_font, badge);
        frame.text(
            FontKind::Ui,
            small_font,
            badge.x + metrics.scale(6.0),
            b_base,
            lang_label,
            palette.text_muted,
            badge,
        );
        left_x = badge.right() + metrics.scale(10.0);
    }

    // Right-aligned toolbar buttons
    let mut right_x = toolbar.right() - pad_x;
    let btn_h = metrics.scale(24.0);
    let btn_y = toolbar.y + (toolbar.h - btn_h) * 0.5;
    let btn_gap = metrics.scale(6.0);

    let view_mode_label = match state.diff_view_mode {
        DiffViewMode::Split => "统一视图",
        DiffViewMode::Unified => "并排视图",
    };
    let buttons = [
        ("清空", false, HitTarget::DiffClearAll),
        ("交换", false, HitTarget::DiffSwap),
        (
            "自动换行",
            state.diff_word_wrap,
            HitTarget::DiffToggleWordWrap,
        ),
        (
            "忽略空白",
            summary.ignore_whitespace,
            HitTarget::DiffToggleIgnoreWhitespace,
        ),
        (
            "折叠相同",
            summary.only_changes,
            HitTarget::DiffToggleOnlyChanges,
        ),
        (
            view_mode_label,
            state.diff_view_mode == DiffViewMode::Unified,
            HitTarget::DiffToggleViewMode,
        ),
    ];
    for (label, active, target) in buttons {
        let text_w = frame.measure(FontKind::Ui, small_font, label);
        let btn_w = text_w + metrics.scale(12.0);
        if right_x - btn_w < left_x + metrics.scale(8.0) {
            break;
        }
        let btn = Rect::new(right_x - btn_w, btn_y, btn_w, btn_h);
        let is_hovered = hovered(state, btn);
        let fill = if active {
            palette.selected
        } else if is_hovered {
            palette.hover
        } else {
            palette.group_bg
        };
        frame.rect_clipped(btn, fill, RADIUS_ROW, toolbar);
        draw_outline(
            frame,
            btn,
            if active {
                palette.accent
            } else {
                palette.separator
            },
            RADIUS_ROW,
            toolbar,
        );
        let btn_base = centered_baseline(frame, FontKind::Ui, small_font, btn);
        frame.text(
            FontKind::Ui,
            small_font,
            btn.x + metrics.scale(6.0),
            btn_base,
            label,
            if active {
                palette.accent
            } else {
                palette.text_muted
            },
            btn,
        );
        output.hits.push((btn, target));
        right_x = btn.x - btn_gap;
    }

    // Hunk navigation group: [ ↑ ] [ 1 / 5 处 ] [ ↓ ]
    if summary.hunk_count > 0 {
        let nav_w = metrics.scale(24.0);
        let counter_label = match summary.active_hunk {
            Some(idx) => format!("{} / {} 处", idx + 1, summary.hunk_count),
            None => format!("{} 处差异", summary.hunk_count),
        };
        let counter_w =
            frame.measure(FontKind::Ui, small_font, &counter_label) + metrics.scale(10.0);
        let total_nav_w = nav_w * 2.0 + counter_w + metrics.scale(4.0);
        if right_x - total_nav_w >= left_x + metrics.scale(8.0) {
            let next_btn = Rect::new(right_x - nav_w, btn_y, nav_w, btn_h);
            draw_nav_button(
                frame,
                next_btn,
                "↓",
                HitTarget::DiffNextHunk,
                small_font,
                state,
                palette,
                toolbar,
                output,
            );
            let counter_rect = Rect::new(next_btn.x - counter_w - 2.0, btn_y, counter_w, btn_h);
            let c_base = centered_baseline(frame, FontKind::Ui, small_font, counter_rect);
            frame.text(
                FontKind::Ui,
                small_font,
                counter_rect.x + metrics.scale(5.0),
                c_base,
                &counter_label,
                palette.text_muted,
                toolbar,
            );
            let prev_btn = Rect::new(counter_rect.x - nav_w - 2.0, btn_y, nav_w, btn_h);
            draw_nav_button(
                frame,
                prev_btn,
                "↑",
                HitTarget::DiffPrevHunk,
                small_font,
                state,
                palette,
                toolbar,
                output,
            );
        }
    }

    // 2. Column headers + Overview Ruler reserve
    let ruler_w = metrics.scale(OVERVIEW_RULER_WIDTH);
    let content_w = (viewport.w - ruler_w).max(0.0);
    let header_y = toolbar.bottom();
    let body_y = header_y + pane_header_h;
    let body = Rect::new(
        viewport.x,
        body_y,
        content_w,
        (viewport.bottom() - body_y).max(0.0),
    );
    let ruler = Rect::new(viewport.x + content_w, body_y, ruler_w, body.h);

    let row_count = model.diff_row_count();
    let options = model.options();
    let mono_font = options.font_size.clamp(10, 22) as f32;
    let line_h = (mono_font * options.line_height_ratio())
        .round()
        .max(metrics.scale(DIFF_ROW_HEIGHT));
    let word_wrap = state.diff_word_wrap;
    let gutter_w = metrics.scale(GUTTER_WIDTH);
    let sign_w = metrics.scale(SIGN_COL_WIDTH);
    let left_sel = model.diff_pane_selection(DiffPane::Left);
    let right_sel = model.diff_pane_selection(DiffPane::Right);
    let can_show_caret =
        !state.settings_is_open() && !state.language_menu_is_open() && !state.search_focused;
    let left_focused = can_show_caret && state.diff_focused_pane == DiffPane::Left;
    let right_focused = can_show_caret && state.diff_focused_pane == DiffPane::Right;
    let syntax_lang = has_syntax_lang.then_some(diff_lang);

    match state.diff_view_mode {
        DiffViewMode::Split => {
            draw_split_diff(
                frame,
                viewport,
                header_y,
                pane_header_h,
                body,
                ruler,
                model,
                summary,
                row_count,
                line_h,
                word_wrap,
                gutter_w,
                sign_w,
                mono_font,
                small_font,
                left_sel,
                right_sel,
                can_show_caret,
                left_focused,
                right_focused,
                syntax_lang,
                state,
                palette,
                &dp,
                metrics,
                output,
            );
        }
        DiffViewMode::Unified => {
            draw_unified_diff(
                frame,
                viewport,
                header_y,
                pane_header_h,
                body,
                ruler,
                model,
                summary,
                row_count,
                line_h,
                word_wrap,
                gutter_w,
                sign_w,
                mono_font,
                small_font,
                left_sel,
                right_sel,
                can_show_caret,
                left_focused,
                right_focused,
                syntax_lang,
                state,
                palette,
                &dp,
                metrics,
                output,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_split_diff(
    frame: &mut Painter<'_, '_>,
    viewport: Rect,
    header_y: f32,
    pane_header_h: f32,
    body: Rect,
    ruler: Rect,
    model: &dyn UiModel,
    summary: crate::DiffSummaryView,
    row_count: usize,
    line_h: f32,
    word_wrap: bool,
    gutter_w: f32,
    sign_w: f32,
    mono_font: f32,
    small_font: f32,
    left_sel: DiffPaneSelection,
    right_sel: DiffPaneSelection,
    can_show_caret: bool,
    left_focused: bool,
    right_focused: bool,
    syntax_lang: Option<Language>,
    state: &ShellState,
    palette: &Palette,
    dp: &DiffPalette,
    metrics: crate::ShellMetrics,
    output: &mut DrawOutput,
) {
    let split_x = (body.x + body.w * 0.5).floor();
    let left_header = Rect::new(body.x, header_y, (split_x - body.x).max(0.0), pane_header_h);
    let right_header = Rect::new(
        split_x + 1.0,
        header_y,
        (viewport.right() - (split_x + 1.0)).max(0.0),
        pane_header_h,
    );

    draw_pane_header(
        frame,
        left_header,
        "原文本（左侧）",
        summary.left_lines,
        state.diff_focused_pane == DiffPane::Left,
        DiffPane::Left,
        state,
        palette,
        metrics,
        output,
    );
    draw_pane_header(
        frame,
        right_header,
        "新文本（右侧）",
        summary.right_lines,
        state.diff_focused_pane == DiffPane::Right,
        DiffPane::Right,
        state,
        palette,
        metrics,
        output,
    );

    frame.stroke(
        &[Stroke::Line(
            viewport.x,
            header_y + pane_header_h - 0.5,
            viewport.right(),
            header_y + pane_header_h - 0.5,
        )],
        1.0,
        palette.separator,
        viewport,
    );

    let left_pane = Rect::new(body.x, body.y, (split_x - body.x).max(0.0), body.h);
    let right_pane = Rect::new(
        split_x + 1.0,
        body.y,
        (body.right() - (split_x + 1.0)).max(0.0),
        body.h,
    );

    output
        .hits
        .push((left_pane, HitTarget::DiffFocusPane(DiffPane::Left)));
    output
        .hits
        .push((right_pane, HitTarget::DiffFocusPane(DiffPane::Right)));

    // Center vertical divider
    frame.stroke(
        &[Stroke::Line(
            split_x + 0.5,
            header_y,
            split_x + 0.5,
            body.bottom(),
        )],
        1.0,
        palette.separator,
        viewport,
    );

    let bar_w = 3.0;
    let gutter_total_w = bar_w + gutter_w + sign_w;
    let left_text_w = (left_pane.w - gutter_total_w - 14.0).max(0.0);
    let right_text_w = (right_pane.w - gutter_total_w - 14.0).max(0.0);
    let pane_text_w = left_text_w.min(right_text_w);

    let mut row_tops = Vec::with_capacity(row_count);
    let mut row_heights = Vec::with_capacity(row_count);
    let mut content_h = 0.0_f32;
    let mut max_line_w = 0.0_f32;
    let space_w = frame.measure(FontKind::Mono, mono_font, " ").max(1.0);

    for idx in 0..row_count {
        row_tops.push(content_h);
        let Some(row) = model.diff_row(idx) else {
            row_heights.push(line_h);
            content_h += line_h;
            continue;
        };
        if row.kind == DiffRowKind::Collapsed {
            row_heights.push(line_h);
            content_h += line_h;
            continue;
        }
        if word_wrap {
            let l_lines = wrapped_line_count(frame, mono_font, row.left_text, left_text_w, space_w);
            let r_lines =
                wrapped_line_count(frame, mono_font, row.right_text, right_text_w, space_w);
            let h = l_lines.max(r_lines).max(1) as f32 * line_h;
            row_heights.push(h);
            content_h += h;
        } else {
            row_heights.push(line_h);
            content_h += line_h;
            if row.left_text.len() as f32 * space_w * 2.1 > max_line_w {
                max_line_w = max_line_w.max(measure_line_width(frame, mono_font, row.left_text));
            }
            if row.right_text.len() as f32 * space_w * 2.1 > max_line_w {
                max_line_w = max_line_w.max(measure_line_width(frame, mono_font, row.right_text));
            }
        }
    }

    let total_h = content_h + metrics.scale(24.0);
    output.max_tool_scroll_y = (total_h - body.h).max(0.0);
    output.max_tool_scroll_x = if word_wrap {
        0.0
    } else {
        (max_line_w - pane_text_w + 24.0).max(0.0)
    };
    let scroll = state.tool_scroll_y.min(output.max_tool_scroll_y).max(0.0);
    let scroll_x = if word_wrap {
        0.0
    } else {
        state.tool_scroll_x.min(output.max_tool_scroll_x).max(0.0)
    };

    if row_count == 0 {
        let active_pane_rect = match state.diff_focused_pane {
            DiffPane::Left => left_pane,
            DiffPane::Right => right_pane,
        };
        if can_show_caret && summary.left_lines == 0 && summary.right_lines == 0 {
            draw_empty_pane_caret(
                frame,
                active_pane_rect,
                line_h,
                gutter_w,
                sign_w,
                mono_font,
                small_font,
                state,
                palette,
                output,
            );
        }
        draw_empty_hint(frame, body, summary, metrics, palette);
        draw_overview_ruler(
            frame, ruler, model, 0, scroll, total_h, body.h, dp, palette, output,
        );
        return;
    }

    let active_hunk_rows = model.diff_active_hunk_rows();
    if let Some((start, _)) = active_hunk_rows {
        output.diff_active_hunk_scroll_y = row_tops
            .get(start)
            .map(|&top| (top - line_h * 2.0).max(0.0));
    }

    let first_row = row_tops
        .partition_point(|&top| top < scroll)
        .saturating_sub(1);
    let mut painted_caret = false;

    frame.within(body, |frame| {
        for idx in first_row..row_count {
            let y = body.y + row_tops[idx] - scroll;
            if y > body.bottom() {
                break;
            }
            let row_h = row_heights[idx];
            if y + row_h < body.y {
                continue;
            }
            let Some(row) = model.diff_row(idx) else {
                continue;
            };

            if row.kind == DiffRowKind::Collapsed {
                draw_collapsed_banner(
                    frame,
                    Rect::new(body.x, y, body.w, row_h),
                    row.left_text,
                    small_font,
                    state,
                    palette,
                    body,
                    output,
                );
                continue;
            }

            let is_changed = is_diff_changed(row.kind);
            let prev_changed = idx
                .checked_sub(1)
                .and_then(|p| model.diff_row(p))
                .is_some_and(|r| is_diff_changed(r.kind));
            let next_changed = model
                .diff_row(idx + 1)
                .is_some_and(|r| is_diff_changed(r.kind));
            let hunk_top = is_changed && !prev_changed;
            let hunk_bottom = is_changed && !next_changed;

            let l_rect = Rect::new(left_pane.x, y, left_pane.w, row_h);
            let r_rect = Rect::new(right_pane.x, y, right_pane.w, row_h);
            let in_active_hunk =
                active_hunk_rows.is_some_and(|(start, end)| idx >= start && idx < end);

            let (l_tone, r_tone) = match row.kind {
                DiffRowKind::Equal => (CellTone::Equal, CellTone::Equal),
                DiffRowKind::Added => (CellTone::Filler, CellTone::Added),
                DiffRowKind::Removed => (CellTone::Removed, CellTone::Filler),
                DiffRowKind::Modified => (CellTone::Removed, CellTone::Added),
                DiffRowKind::Collapsed => (CellTone::Equal, CellTone::Equal),
            };

            painted_caret |= draw_diff_cell(
                frame,
                l_rect,
                line_h,
                word_wrap,
                scroll_x,
                DiffPane::Left,
                row.left_line,
                row.left_text,
                row.left_highlights,
                l_tone,
                left_sel,
                left_focused,
                in_active_hunk,
                hunk_top,
                hunk_bottom,
                syntax_lang,
                gutter_w,
                sign_w,
                mono_font,
                small_font,
                state,
                palette,
                dp,
                left_pane,
                output,
            );
            painted_caret |= draw_diff_cell(
                frame,
                r_rect,
                line_h,
                word_wrap,
                scroll_x,
                DiffPane::Right,
                row.right_line,
                row.right_text,
                row.right_highlights,
                r_tone,
                right_sel,
                right_focused,
                in_active_hunk,
                hunk_top,
                hunk_bottom,
                syntax_lang,
                gutter_w,
                sign_w,
                mono_font,
                small_font,
                state,
                palette,
                dp,
                right_pane,
                output,
            );
        }
    });

    if output.max_tool_scroll_x > 0.0 {
        draw_horizontal_scrollbar(
            frame,
            Rect::new(
                left_pane.x + gutter_total_w + 6.0,
                left_pane.bottom() - 8.0,
                left_text_w,
                5.0,
            ),
            scroll_x,
            output.max_tool_scroll_x,
            palette,
            left_pane,
        );
        draw_horizontal_scrollbar(
            frame,
            Rect::new(
                right_pane.x + gutter_total_w + 6.0,
                right_pane.bottom() - 8.0,
                right_text_w,
                5.0,
            ),
            scroll_x,
            output.max_tool_scroll_x,
            palette,
            right_pane,
        );
    }

    if can_show_caret && !painted_caret {
        let focused_empty = match state.diff_focused_pane {
            DiffPane::Left => summary.left_lines == 0,
            DiffPane::Right => summary.right_lines == 0,
        };
        if focused_empty {
            let pane_rect = match state.diff_focused_pane {
                DiffPane::Left => left_pane,
                DiffPane::Right => right_pane,
            };
            draw_empty_pane_caret(
                frame, pane_rect, line_h, gutter_w, sign_w, mono_font, small_font, state, palette,
                output,
            );
        }
    }

    draw_overview_ruler(
        frame, ruler, model, row_count, scroll, total_h, body.h, dp, palette, output,
    );
}

struct UnifiedEntry<'a> {
    source_idx: usize,
    pane: Option<DiffPane>,
    left_line: Option<usize>,
    right_line: Option<usize>,
    text: &'a str,
    highlights: &'a [(usize, usize)],
    tone: CellTone,
    collapsed: bool,
}

#[allow(clippy::too_many_arguments)]
fn draw_unified_diff(
    frame: &mut Painter<'_, '_>,
    viewport: Rect,
    header_y: f32,
    pane_header_h: f32,
    body: Rect,
    ruler: Rect,
    model: &dyn UiModel,
    summary: crate::DiffSummaryView,
    row_count: usize,
    line_h: f32,
    word_wrap: bool,
    gutter_w: f32,
    sign_w: f32,
    mono_font: f32,
    small_font: f32,
    left_sel: DiffPaneSelection,
    right_sel: DiffPaneSelection,
    can_show_caret: bool,
    left_focused: bool,
    right_focused: bool,
    syntax_lang: Option<Language>,
    state: &ShellState,
    palette: &Palette,
    dp: &DiffPalette,
    metrics: crate::ShellMetrics,
    output: &mut DrawOutput,
) {
    // Unified single header strip with quick paste/clear controls for both sides
    let header = Rect::new(viewport.x, header_y, viewport.w, pane_header_h);
    frame.rect_clipped(header, palette.group_bg, 0.0, header);
    let h_base = centered_baseline(frame, FontKind::Ui, small_font, header);
    let active_side = match state.diff_focused_pane {
        DiffPane::Left => "原文本",
        DiffPane::Right => "新文本",
    };
    let header_title = format!(
        "统一对比视图  ·  原文本 {} 行  →  新文本 {} 行  ·  当前编辑：{}",
        summary.left_lines, summary.right_lines, active_side
    );
    frame.text(
        FontKind::Ui,
        small_font,
        header.x + metrics.scale(12.0),
        h_base,
        &header_title,
        palette.text_muted,
        header,
    );

    let mut rx = header.right() - metrics.scale(10.0);
    let btn_h = metrics.scale(20.0);
    let btn_y = header.y + (header.h - btn_h) * 0.5;
    for (label, target) in [
        ("粘贴新文本", HitTarget::DiffPastePane(DiffPane::Right)),
        ("粘贴原文本", HitTarget::DiffPastePane(DiffPane::Left)),
    ] {
        let tw = frame.measure(FontKind::Ui, small_font, label);
        let bw = tw + metrics.scale(10.0);
        let btn = Rect::new(rx - bw, btn_y, bw, btn_h);
        if hovered(state, btn) {
            frame.rect_clipped(btn, palette.hover, RADIUS_ROW, header);
        }
        let b_base = centered_baseline(frame, FontKind::Ui, small_font, btn);
        frame.text(
            FontKind::Ui,
            small_font,
            btn.x + metrics.scale(5.0),
            b_base,
            label,
            palette.text_muted,
            btn,
        );
        output.hits.push((btn, target));
        rx = btn.x - metrics.scale(6.0);
    }

    frame.stroke(
        &[Stroke::Line(
            viewport.x,
            header.bottom() - 0.5,
            viewport.right(),
            header.bottom() - 0.5,
        )],
        1.0,
        palette.separator,
        viewport,
    );

    output
        .hits
        .push((body, HitTarget::DiffFocusPane(state.diff_focused_pane)));

    // Expand side-by-side rows into Git-style stacked unified entries
    let mut entries: Vec<UnifiedEntry<'_>> = Vec::with_capacity(row_count + summary.modified);
    for idx in 0..row_count {
        let Some(row) = model.diff_row(idx) else {
            continue;
        };
        match row.kind {
            DiffRowKind::Collapsed => entries.push(UnifiedEntry {
                source_idx: idx,
                pane: None,
                left_line: None,
                right_line: None,
                text: row.left_text,
                highlights: &[],
                tone: CellTone::Equal,
                collapsed: true,
            }),
            DiffRowKind::Equal => entries.push(UnifiedEntry {
                source_idx: idx,
                pane: Some(state.diff_focused_pane),
                left_line: row.left_line,
                right_line: row.right_line,
                text: row.left_text,
                highlights: &[],
                tone: CellTone::Equal,
                collapsed: false,
            }),
            DiffRowKind::Removed => entries.push(UnifiedEntry {
                source_idx: idx,
                pane: Some(DiffPane::Left),
                left_line: row.left_line,
                right_line: None,
                text: row.left_text,
                highlights: row.left_highlights,
                tone: CellTone::Removed,
                collapsed: false,
            }),
            DiffRowKind::Added => entries.push(UnifiedEntry {
                source_idx: idx,
                pane: Some(DiffPane::Right),
                left_line: None,
                right_line: row.right_line,
                text: row.right_text,
                highlights: row.right_highlights,
                tone: CellTone::Added,
                collapsed: false,
            }),
            DiffRowKind::Modified => {
                entries.push(UnifiedEntry {
                    source_idx: idx,
                    pane: Some(DiffPane::Left),
                    left_line: row.left_line,
                    right_line: None,
                    text: row.left_text,
                    highlights: row.left_highlights,
                    tone: CellTone::Removed,
                    collapsed: false,
                });
                entries.push(UnifiedEntry {
                    source_idx: idx,
                    pane: Some(DiffPane::Right),
                    left_line: None,
                    right_line: row.right_line,
                    text: row.right_text,
                    highlights: row.right_highlights,
                    tone: CellTone::Added,
                    collapsed: false,
                });
            }
        }
    }

    let entry_count = entries.len();
    let bar_w = 3.0;
    let gutter_total_w = bar_w + gutter_w * 2.0 + sign_w;
    let unified_text_w = (body.w - gutter_total_w - 16.0).max(0.0);
    let space_w = frame.measure(FontKind::Mono, mono_font, " ").max(1.0);

    let mut entry_tops = Vec::with_capacity(entry_count);
    let mut entry_heights = Vec::with_capacity(entry_count);
    let mut content_h = 0.0_f32;
    let mut max_line_w = 0.0_f32;

    for entry in &entries {
        entry_tops.push(content_h);
        if entry.collapsed {
            entry_heights.push(line_h);
            content_h += line_h;
            continue;
        }
        if word_wrap {
            let lines = wrapped_line_count(frame, mono_font, entry.text, unified_text_w, space_w);
            let h = lines.max(1) as f32 * line_h;
            entry_heights.push(h);
            content_h += h;
        } else {
            entry_heights.push(line_h);
            content_h += line_h;
            if entry.text.len() as f32 * space_w * 2.1 > max_line_w {
                max_line_w = max_line_w.max(measure_line_width(frame, mono_font, entry.text));
            }
        }
    }

    let total_h = content_h + metrics.scale(24.0);
    output.max_tool_scroll_y = (total_h - body.h).max(0.0);
    output.max_tool_scroll_x = if word_wrap {
        0.0
    } else {
        (max_line_w - unified_text_w + 24.0).max(0.0)
    };
    let scroll = state.tool_scroll_y.min(output.max_tool_scroll_y).max(0.0);
    let scroll_x = if word_wrap {
        0.0
    } else {
        state.tool_scroll_x.min(output.max_tool_scroll_x).max(0.0)
    };

    if entry_count == 0 {
        if can_show_caret && summary.left_lines == 0 && summary.right_lines == 0 {
            draw_empty_pane_caret(
                frame,
                body,
                line_h,
                gutter_w * 2.0,
                sign_w,
                mono_font,
                small_font,
                state,
                palette,
                output,
            );
        }
        draw_empty_hint(frame, body, summary, metrics, palette);
        draw_overview_ruler(
            frame, ruler, model, 0, scroll, total_h, body.h, dp, palette, output,
        );
        return;
    }

    let active_hunk_rows = model.diff_active_hunk_rows();
    if let Some((start, _)) = active_hunk_rows {
        if let Some(pos) = entries.iter().position(|e| e.source_idx >= start) {
            output.diff_active_hunk_scroll_y = Some((entry_tops[pos] - line_h * 2.0).max(0.0));
        }
    }

    let first_row = entry_tops
        .partition_point(|&top| top < scroll)
        .saturating_sub(1);

    frame.within(body, |frame| {
        for idx in first_row..entry_count {
            let y = body.y + entry_tops[idx] - scroll;
            if y > body.bottom() {
                break;
            }
            let row_h = entry_heights[idx];
            if y + row_h < body.y {
                continue;
            }
            let entry = &entries[idx];
            let row_rect = Rect::new(body.x, y, body.w, row_h);

            if entry.collapsed {
                draw_collapsed_banner(
                    frame, row_rect, entry.text, small_font, state, palette, body, output,
                );
                continue;
            }

            let is_changed = entry.tone != CellTone::Equal;
            let prev_changed = idx
                .checked_sub(1)
                .and_then(|p| entries.get(p))
                .is_some_and(|e| !e.collapsed && e.tone != CellTone::Equal);
            let next_changed = entries
                .get(idx + 1)
                .is_some_and(|e| !e.collapsed && e.tone != CellTone::Equal);
            let hunk_top = is_changed && !prev_changed;
            let hunk_bottom = is_changed && !next_changed;
            let in_active_hunk = active_hunk_rows
                .is_some_and(|(start, end)| entry.source_idx >= start && entry.source_idx < end);

            let pane = entry.pane.unwrap_or(state.diff_focused_pane);
            let (sel, focused, line_no) = match pane {
                DiffPane::Left => (left_sel, left_focused, entry.left_line),
                DiffPane::Right => (right_sel, right_focused, entry.right_line),
            };

            draw_unified_row(
                frame,
                row_rect,
                line_h,
                word_wrap,
                scroll_x,
                entry.left_line,
                entry.right_line,
                pane,
                line_no,
                entry.text,
                entry.highlights,
                entry.tone,
                sel,
                focused,
                in_active_hunk,
                hunk_top,
                hunk_bottom,
                syntax_lang,
                gutter_w,
                sign_w,
                mono_font,
                small_font,
                state,
                palette,
                dp,
                body,
                output,
            );
        }
    });

    if output.max_tool_scroll_x > 0.0 {
        draw_horizontal_scrollbar(
            frame,
            Rect::new(
                body.x + gutter_total_w + 8.0,
                body.bottom() - 8.0,
                unified_text_w,
                5.0,
            ),
            scroll_x,
            output.max_tool_scroll_x,
            palette,
            body,
        );
    }

    draw_overview_ruler(
        frame, ruler, model, row_count, scroll, total_h, body.h, dp, palette, output,
    );
}

fn draw_empty_hint(
    frame: &mut Painter<'_, '_>,
    body: Rect,
    summary: crate::DiffSummaryView,
    metrics: crate::ShellMetrics,
    palette: &Palette,
) {
    let hint = if summary.left_lines == 0 && summary.right_lines == 0 {
        if cfg!(target_os = "macos") {
            "直接输入或按 ⌘V 粘贴文本，点击任意行可编辑并实时对比（Tab 切换左右栏）"
        } else {
            "直接输入或按 Ctrl+V 粘贴文本，点击任意行可编辑并实时对比（Tab 切换左右栏）"
        }
    } else {
        "当前过滤条件下没有差异行"
    };
    let hint_w = frame.measure(FontKind::Ui, metrics.ui_font_size, hint);
    let hint_base = centered_baseline(frame, FontKind::Ui, metrics.ui_font_size, body);
    draw_elided(
        frame,
        FontKind::Ui,
        metrics.ui_font_size,
        (body.x + (body.w - hint_w) * 0.5).max(body.x + 16.0),
        hint_base,
        hint,
        (body.w - 32.0).max(0.0),
        palette.text_dim,
        body,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_collapsed_banner(
    frame: &mut Painter<'_, '_>,
    banner: Rect,
    label: &str,
    small_font: f32,
    state: &ShellState,
    palette: &Palette,
    clip: Rect,
    output: &mut DrawOutput,
) {
    let is_hovered = hovered(state, banner);
    let bg = if is_hovered {
        palette.hover
    } else {
        palette.block_alt_bg
    };
    frame.rect_clipped(banner, bg, 0.0, clip);
    frame.stroke(
        &[
            Stroke::Line(banner.x, banner.y + 0.5, banner.right(), banner.y + 0.5),
            Stroke::Line(
                banner.x,
                banner.bottom() - 0.5,
                banner.right(),
                banner.bottom() - 0.5,
            ),
        ],
        1.0,
        palette.separator,
        clip,
    );
    let label_w = frame.measure(FontKind::Ui, small_font, label);
    let b_base = centered_baseline(frame, FontKind::Ui, small_font, banner);
    frame.text(
        FontKind::Ui,
        small_font,
        (banner.x + (banner.w - label_w) * 0.5).max(banner.x + 12.0),
        b_base,
        label,
        if is_hovered {
            palette.text
        } else {
            palette.text_dim
        },
        banner,
    );
    push_clipped_hit(
        &mut output.hits,
        banner,
        clip,
        HitTarget::DiffToggleOnlyChanges,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_overview_ruler(
    frame: &mut Painter<'_, '_>,
    ruler: Rect,
    model: &dyn UiModel,
    row_count: usize,
    scroll: f32,
    total_h: f32,
    viewport_h: f32,
    dp: &DiffPalette,
    palette: &Palette,
    output: &mut DrawOutput,
) {
    if ruler.w <= 0.0 || ruler.h <= 0.0 {
        return;
    }
    frame.rect_clipped(ruler, dp.ruler_bg, 0.0, ruler);
    frame.stroke(
        &[Stroke::Line(
            ruler.x + 0.5,
            ruler.y,
            ruler.x + 0.5,
            ruler.bottom(),
        )],
        1.0,
        palette.separator,
        ruler,
    );

    if row_count == 0 {
        return;
    }

    // Paint proportional colored markers for every changed row
    let scale_y = ruler.h / row_count.max(1) as f32;
    let marker_x = ruler.x + 2.5;
    let marker_w = (ruler.w - 4.0).max(2.0);
    let mut idx = 0;
    while idx < row_count {
        let Some(row) = model.diff_row(idx) else {
            idx += 1;
            continue;
        };
        let kind = row.kind;
        if !is_diff_changed(kind) {
            idx += 1;
            continue;
        }
        let start = idx;
        while idx < row_count && model.diff_row(idx).is_some_and(|r| r.kind == kind) {
            idx += 1;
        }
        let y0 = ruler.y + start as f32 * scale_y;
        let h = ((idx - start) as f32 * scale_y).max(3.0);
        let color = match kind {
            DiffRowKind::Added => dp.add_bar,
            DiffRowKind::Removed => dp.del_bar,
            DiffRowKind::Modified => dp.mod_accent,
            _ => dp.mod_accent,
        };
        frame.rect_clipped(Rect::new(marker_x, y0, marker_w, h), color, 1.0, ruler);
    }

    // Paint current viewport indicator
    if total_h > viewport_h + 1.0 {
        let max_scroll = (total_h - viewport_h).max(1.0);
        let frac = (scroll / max_scroll).clamp(0.0, 1.0);
        let vp_h = ((viewport_h / total_h) * ruler.h).clamp(16.0, ruler.h);
        let vp_y = ruler.y + frac * (ruler.h - vp_h);
        frame.rect_clipped(
            Rect::new(ruler.x + 1.0, vp_y, (ruler.w - 1.0).max(1.0), vp_h),
            dp.ruler_viewport,
            1.0,
            ruler,
        );
    }

    // Divide overview ruler into 40 clickable bands for instant jumping
    const BANDS: usize = 40;
    let band_h = ruler.h / BANDS as f32;
    for band in 0..BANDS {
        let ratio = ((band as f32 / (BANDS - 1) as f32) * 1000.0).round() as u16;
        let rect = Rect::new(
            ruler.x,
            ruler.y + band as f32 * band_h,
            ruler.w,
            band_h + 0.5,
        );
        output
            .hits
            .push((rect, HitTarget::DiffScrollToRatio(ratio)));
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_pane_header(
    frame: &mut Painter<'_, '_>,
    rect: Rect,
    title: &str,
    line_count: usize,
    focused: bool,
    pane: DiffPane,
    state: &ShellState,
    palette: &Palette,
    metrics: crate::ShellMetrics,
    output: &mut DrawOutput,
) {
    let bg = if focused {
        palette.group_bg
    } else {
        palette.block_alt_bg
    };
    frame.rect_clipped(rect, bg, 0.0, rect);
    if focused {
        frame.rect_clipped(
            Rect::new(rect.x, rect.y, rect.w, 2.0),
            palette.accent,
            0.0,
            rect,
        );
    }

    let font = metrics.ui_font_small;
    let base_y = centered_baseline(frame, FontKind::Ui, font, rect);
    let label = format!("{title} · {line_count} 行");
    frame.text(
        FontKind::Ui,
        font,
        rect.x + metrics.scale(10.0),
        base_y,
        &label,
        if focused {
            palette.text
        } else {
            palette.text_muted
        },
        rect,
    );

    let mut rx = rect.right() - metrics.scale(8.0);
    let btn_h = metrics.scale(20.0);
    let btn_y = rect.y + (rect.h - btn_h) * 0.5;
    for (btn_label, target) in [
        ("清空", HitTarget::DiffClearPane(pane)),
        ("粘贴", HitTarget::DiffPastePane(pane)),
    ] {
        let tw = frame.measure(FontKind::Ui, font, btn_label);
        let bw = tw + metrics.scale(10.0);
        let btn = Rect::new(rx - bw, btn_y, bw, btn_h);
        if hovered(state, btn) {
            frame.rect_clipped(btn, palette.hover, RADIUS_ROW, rect);
        }
        let b_base = centered_baseline(frame, FontKind::Ui, font, btn);
        frame.text(
            FontKind::Ui,
            font,
            btn.x + metrics.scale(5.0),
            b_base,
            btn_label,
            palette.text_muted,
            btn,
        );
        output.hits.push((btn, target));
        rx = btn.x - metrics.scale(4.0);
    }
    output.hits.push((
        Rect::new(rect.x, rect.y, (rx - rect.x).max(0.0), rect.h),
        HitTarget::DiffFocusPane(pane),
    ));
}

#[allow(clippy::too_many_arguments)]
fn draw_empty_pane_caret(
    frame: &mut Painter<'_, '_>,
    pane_rect: Rect,
    row_h: f32,
    gutter_w: f32,
    sign_w: f32,
    mono_font: f32,
    gutter_font: f32,
    state: &ShellState,
    palette: &Palette,
    output: &mut DrawOutput,
) {
    let row = Rect::new(pane_rect.x, pane_rect.y, pane_rect.w, row_h);
    let gutter = Rect::new(row.x + 3.0, row.y, gutter_w, row.h);
    let nw = frame.measure(FontKind::Mono, gutter_font, "1");
    let g_base = centered_baseline(frame, FontKind::Mono, gutter_font, gutter);
    frame.text(
        FontKind::Mono,
        gutter_font,
        gutter.right() - nw - 6.0,
        g_base,
        "1",
        palette.gutter_text,
        pane_rect,
    );
    let text_x = gutter.right() + sign_w + 6.0;
    let text_clip = Rect::new(text_x, row.y, (row.right() - text_x - 8.0).max(0.0), row.h);
    draw_diff_caret_and_preedit(
        frame, text_x, row, mono_font, state, palette, text_clip, output,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_nav_button(
    frame: &mut Painter<'_, '_>,
    btn: Rect,
    label: &str,
    target: HitTarget,
    font: f32,
    state: &ShellState,
    palette: &Palette,
    clip: Rect,
    output: &mut DrawOutput,
) {
    let is_hovered = hovered(state, btn);
    frame.rect_clipped(
        btn,
        if is_hovered {
            palette.hover
        } else {
            palette.group_bg
        },
        RADIUS_ROW,
        clip,
    );
    draw_outline(frame, btn, palette.separator, RADIUS_ROW, clip);
    let tw = frame.measure(FontKind::Ui, font, label);
    let base = centered_baseline(frame, FontKind::Ui, font, btn);
    frame.text(
        FontKind::Ui,
        font,
        btn.x + (btn.w - tw) * 0.5,
        base,
        label,
        if is_hovered {
            palette.text
        } else {
            palette.text_muted
        },
        btn,
    );
    output.hits.push((btn, target));
}

#[allow(clippy::too_many_arguments)]
fn draw_diff_cell(
    frame: &mut Painter<'_, '_>,
    row: Rect,
    line_h: f32,
    word_wrap: bool,
    scroll_x: f32,
    pane: DiffPane,
    line_no: Option<usize>,
    text: &str,
    highlights: &[(usize, usize)],
    tone: CellTone,
    selection: DiffPaneSelection,
    focused: bool,
    in_active_hunk: bool,
    hunk_top: bool,
    hunk_bottom: bool,
    syntax_lang: Option<Language>,
    gutter_w: f32,
    sign_w: f32,
    mono_font: f32,
    gutter_font: f32,
    state: &ShellState,
    palette: &Palette,
    dp: &DiffPalette,
    clip: Rect,
    output: &mut DrawOutput,
) -> bool {
    let line_idx = line_no.map(|n| n.saturating_sub(1));
    let is_caret_line = focused && line_idx == Some(selection.caret.line);
    let bar_w = 3.0;
    let gutter_total_w = bar_w + gutter_w + sign_w;

    if tone == CellTone::Filler {
        draw_diagonal_hatch(frame, row, dp.filler_bg, dp.filler_hatch, clip);
        draw_hunk_edges(frame, row, hunk_top, hunk_bottom, dp.hunk_edge, clip);
        if in_active_hunk {
            frame.rect_clipped(
                Rect::new(row.x, row.y, bar_w, row.h),
                palette.accent,
                0.0,
                clip,
            );
        }
        return false;
    }

    // 1. Row background + deeper gutter background + 3px status bar
    let (row_bg, gutter_bg, bar_color, sign_glyph, sign_color, word_bg, word_border) = match tone {
        CellTone::Added => (
            Some(dp.add_row_bg),
            Some(dp.add_gutter_bg),
            Some(dp.add_bar),
            Some("+"),
            dp.add_sign,
            dp.add_word_bg,
            dp.add_word_border,
        ),
        CellTone::Removed => (
            Some(dp.del_row_bg),
            Some(dp.del_gutter_bg),
            Some(dp.del_bar),
            Some("-"),
            dp.del_sign,
            dp.del_word_bg,
            dp.del_word_border,
        ),
        CellTone::Equal | CellTone::Filler => (
            is_caret_line.then_some(palette.hover),
            None,
            None,
            None,
            palette.gutter_text,
            dp.add_word_bg,
            dp.add_word_border,
        ),
    };

    if let Some(bg) = row_bg {
        frame.rect_clipped(row, bg, 0.0, clip);
    }
    let gutter_area = Rect::new(row.x, row.y, gutter_total_w, row.h);
    if let Some(g_bg) = gutter_bg {
        frame.rect_clipped(gutter_area, g_bg, 0.0, clip);
    }
    if in_active_hunk {
        frame.rect_clipped(
            Rect::new(row.x, row.y, bar_w, row.h),
            palette.accent,
            0.0,
            clip,
        );
    } else if let Some(bar) = bar_color {
        frame.rect_clipped(Rect::new(row.x, row.y, bar_w, row.h), bar, 0.0, clip);
    }

    // Subtle vertical divider between gutter+sign and text body
    frame.stroke(
        &[Stroke::Line(
            gutter_area.right() - 0.5,
            row.y,
            gutter_area.right() - 0.5,
            row.bottom(),
        )],
        1.0,
        palette.separator,
        clip,
    );

    // Line number (aligned to the first visual line of this logical row)
    let num_rect = Rect::new(row.x + bar_w, row.y, gutter_w, line_h);
    if let Some(num) = line_no {
        let num_str = num.to_string();
        let nw = frame.measure(FontKind::Mono, gutter_font, &num_str);
        let g_base = centered_baseline(frame, FontKind::Mono, mono_font, num_rect);
        frame.text(
            FontKind::Mono,
            gutter_font,
            num_rect.right() - nw - 6.0,
            g_base,
            &num_str,
            if is_caret_line || tone != CellTone::Equal {
                palette.text_muted
            } else {
                palette.gutter_text
            },
            clip,
        );
    }

    // Explicit `+` / `-` sign column
    if let Some(glyph) = sign_glyph {
        let sign_rect = Rect::new(num_rect.right(), row.y, sign_w, line_h);
        let sw = frame.measure(FontKind::Mono, mono_font, glyph);
        let s_base = centered_baseline(frame, FontKind::Mono, mono_font, sign_rect);
        frame.text(
            FontKind::Mono,
            mono_font,
            sign_rect.x + (sign_rect.w - sw) * 0.5,
            s_base,
            glyph,
            sign_color,
            clip,
        );
    }

    draw_hunk_edges(frame, row, hunk_top, hunk_bottom, dp.hunk_edge, clip);

    let text_x = gutter_area.right() + 6.0;
    let text_clip =
        Rect::new(text_x, row.y, (row.right() - text_x - 8.0).max(0.0), row.h).intersect(clip);
    draw_diff_text_body(
        frame,
        row,
        line_h,
        word_wrap,
        scroll_x,
        pane,
        line_idx,
        text,
        highlights,
        word_bg,
        word_border,
        sign_color,
        selection,
        focused,
        is_caret_line,
        syntax_lang,
        text_x,
        text_clip,
        mono_font,
        state,
        palette,
        output,
    )
}

#[allow(clippy::too_many_arguments)]
fn draw_unified_row(
    frame: &mut Painter<'_, '_>,
    row: Rect,
    line_h: f32,
    word_wrap: bool,
    scroll_x: f32,
    left_line: Option<usize>,
    right_line: Option<usize>,
    pane: DiffPane,
    active_line_no: Option<usize>,
    text: &str,
    highlights: &[(usize, usize)],
    tone: CellTone,
    selection: DiffPaneSelection,
    focused: bool,
    in_active_hunk: bool,
    hunk_top: bool,
    hunk_bottom: bool,
    syntax_lang: Option<Language>,
    gutter_w: f32,
    sign_w: f32,
    mono_font: f32,
    gutter_font: f32,
    state: &ShellState,
    palette: &Palette,
    dp: &DiffPalette,
    clip: Rect,
    output: &mut DrawOutput,
) {
    let line_idx = active_line_no.map(|n| n.saturating_sub(1));
    let is_caret_line = focused && line_idx == Some(selection.caret.line);
    let bar_w = 3.0;
    let gutter_total_w = bar_w + gutter_w * 2.0 + sign_w;

    let (row_bg, gutter_bg, bar_color, sign_glyph, sign_color, word_bg, word_border) = match tone {
        CellTone::Added => (
            Some(dp.add_row_bg),
            Some(dp.add_gutter_bg),
            Some(dp.add_bar),
            Some("+"),
            dp.add_sign,
            dp.add_word_bg,
            dp.add_word_border,
        ),
        CellTone::Removed => (
            Some(dp.del_row_bg),
            Some(dp.del_gutter_bg),
            Some(dp.del_bar),
            Some("-"),
            dp.del_sign,
            dp.del_word_bg,
            dp.del_word_border,
        ),
        CellTone::Equal | CellTone::Filler => (
            is_caret_line.then_some(palette.hover),
            None,
            None,
            None,
            palette.gutter_text,
            dp.add_word_bg,
            dp.add_word_border,
        ),
    };

    if let Some(bg) = row_bg {
        frame.rect_clipped(row, bg, 0.0, clip);
    }
    let gutter_area = Rect::new(row.x, row.y, gutter_total_w, row.h);
    if let Some(g_bg) = gutter_bg {
        frame.rect_clipped(gutter_area, g_bg, 0.0, clip);
    }
    if in_active_hunk {
        frame.rect_clipped(
            Rect::new(row.x, row.y, bar_w, row.h),
            palette.accent,
            0.0,
            clip,
        );
    } else if let Some(bar) = bar_color {
        frame.rect_clipped(Rect::new(row.x, row.y, bar_w, row.h), bar, 0.0, clip);
    }

    frame.stroke(
        &[Stroke::Line(
            gutter_area.right() - 0.5,
            row.y,
            gutter_area.right() - 0.5,
            row.bottom(),
        )],
        1.0,
        palette.separator,
        clip,
    );

    // Dual line-number gutters: [ old | new | +/- ] (aligned to first visual line)
    let old_rect = Rect::new(row.x + bar_w, row.y, gutter_w, line_h);
    let new_rect = Rect::new(old_rect.right(), row.y, gutter_w, line_h);
    let num_color = if is_caret_line || tone != CellTone::Equal {
        palette.text_muted
    } else {
        palette.gutter_text
    };
    if let Some(num) = left_line {
        let s = num.to_string();
        let nw = frame.measure(FontKind::Mono, gutter_font, &s);
        let base = centered_baseline(frame, FontKind::Mono, mono_font, old_rect);
        frame.text(
            FontKind::Mono,
            gutter_font,
            old_rect.right() - nw - 6.0,
            base,
            &s,
            num_color,
            clip,
        );
    }
    if let Some(num) = right_line {
        let s = num.to_string();
        let nw = frame.measure(FontKind::Mono, gutter_font, &s);
        let base = centered_baseline(frame, FontKind::Mono, mono_font, new_rect);
        frame.text(
            FontKind::Mono,
            gutter_font,
            new_rect.right() - nw - 6.0,
            base,
            &s,
            num_color,
            clip,
        );
    }
    if let Some(glyph) = sign_glyph {
        let sign_rect = Rect::new(new_rect.right(), row.y, sign_w, line_h);
        let sw = frame.measure(FontKind::Mono, mono_font, glyph);
        let s_base = centered_baseline(frame, FontKind::Mono, mono_font, sign_rect);
        frame.text(
            FontKind::Mono,
            mono_font,
            sign_rect.x + (sign_rect.w - sw) * 0.5,
            s_base,
            glyph,
            sign_color,
            clip,
        );
    }

    draw_hunk_edges(frame, row, hunk_top, hunk_bottom, dp.hunk_edge, clip);

    let text_x = gutter_area.right() + 8.0;
    let text_clip =
        Rect::new(text_x, row.y, (row.right() - text_x - 8.0).max(0.0), row.h).intersect(clip);
    draw_diff_text_body(
        frame,
        row,
        line_h,
        word_wrap,
        scroll_x,
        pane,
        line_idx,
        text,
        highlights,
        word_bg,
        word_border,
        sign_color,
        selection,
        focused,
        is_caret_line,
        syntax_lang,
        text_x,
        text_clip,
        mono_font,
        state,
        palette,
        output,
    );
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct DiffWrapSegment {
    char_start: usize,
    char_end: usize,
    start_x: f32,
}

fn measure_char_positions(
    frame: &mut Painter<'_, '_>,
    mono_font: f32,
    text: &str,
) -> (Vec<char>, Vec<f32>) {
    let chars: Vec<char> = text.chars().collect();
    let raw = frame.advances_faux(FontKind::Mono, Faux::default(), mono_font, &chars);
    let mut positions = Vec::with_capacity(chars.len() + 1);
    positions.push(0.0);
    let mut x = 0.0_f32;
    for (idx, _) in chars.iter().enumerate() {
        x += raw.get(idx).copied().unwrap_or(0.0).max(0.0);
        positions.push(x);
    }
    (chars, positions)
}

fn measure_line_width(frame: &mut Painter<'_, '_>, mono_font: f32, text: &str) -> f32 {
    if text.is_empty() {
        return 0.0;
    }
    let chars: Vec<char> = text.chars().collect();
    let raw = frame.advances_faux(FontKind::Mono, Faux::default(), mono_font, &chars);
    raw.into_iter().map(|w| w.max(0.0)).sum()
}

fn is_diff_wrap_break_after(ch: char) -> bool {
    ch.is_whitespace()
        || matches!(
            ch,
            ',' | ';' | ':' | ')' | ']' | '}' | '/' | '\\' | '-' | '.' | '|' | '&' | '='
        )
        || !ch.is_ascii()
}

fn wrap_diff_line(
    chars: &[char],
    positions: &[f32],
    max_width: f32,
    word_wrap: bool,
) -> Vec<DiffWrapSegment> {
    let char_count = chars.len();
    let total_width = *positions.last().unwrap_or(&0.0);
    if !word_wrap || max_width <= 0.0 || char_count == 0 || total_width <= max_width {
        return vec![DiffWrapSegment {
            char_start: 0,
            char_end: char_count,
            start_x: 0.0,
        }];
    }
    let mut segments = Vec::new();
    let mut start = 0usize;
    while start < char_count {
        let base_x = positions[start];
        let remaining = &positions[start + 1..=char_count];
        let fit = remaining.partition_point(|&x| x - base_x <= max_width);
        let hard_end = (start + fit.max(1)).min(char_count);
        let end = if hard_end >= char_count {
            char_count
        } else {
            let mut chosen = hard_end;
            let min_fill_x = base_x + max_width * 0.35;
            for candidate in (start + 1..hard_end).rev() {
                if positions[candidate] < min_fill_x {
                    break;
                }
                if is_diff_wrap_break_after(chars[candidate - 1]) {
                    chosen = candidate;
                    break;
                }
            }
            chosen
        };
        segments.push(DiffWrapSegment {
            char_start: start,
            char_end: end,
            start_x: base_x,
        });
        start = end;
    }
    segments
}

fn wrapped_line_count(
    frame: &mut Painter<'_, '_>,
    mono_font: f32,
    text: &str,
    max_width: f32,
    space_w: f32,
) -> usize {
    if text.is_empty() || max_width <= 0.0 {
        return 1;
    }
    // Fast path: even if every character were double-width, it still fits on one line.
    if (text.len() as f32) * space_w * 2.1 <= max_width {
        return 1;
    }
    let (chars, positions) = measure_char_positions(frame, mono_font, text);
    wrap_diff_line(&chars, &positions, max_width, true)
        .len()
        .max(1)
}

fn draw_horizontal_scrollbar(
    frame: &mut Painter<'_, '_>,
    track: Rect,
    scroll_x: f32,
    max_scroll_x: f32,
    palette: &Palette,
    clip: Rect,
) {
    if track.w <= 16.0 || max_scroll_x <= 0.0 {
        return;
    }
    let total_w = track.w + max_scroll_x;
    let thumb_w = ((track.w / total_w) * track.w).clamp(28.0, track.w);
    let frac = (scroll_x / max_scroll_x).clamp(0.0, 1.0);
    let thumb_x = track.x + frac * (track.w - thumb_w);
    let track_color = mix(palette.text, palette.editor_bg, 0.08);
    let thumb_color = mix(palette.text, palette.editor_bg, 0.28);
    frame.rect_clipped(track, track_color, 2.5, clip);
    frame.rect_clipped(
        Rect::new(thumb_x, track.y, thumb_w, track.h),
        thumb_color,
        2.5,
        clip,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_diff_text_body(
    frame: &mut Painter<'_, '_>,
    row: Rect,
    line_h: f32,
    word_wrap: bool,
    scroll_x: f32,
    pane: DiffPane,
    line_idx: Option<usize>,
    text: &str,
    highlights: &[(usize, usize)],
    word_bg: Color,
    word_border: Color,
    whitespace_dot_color: Color,
    selection: DiffPaneSelection,
    focused: bool,
    is_caret_line: bool,
    syntax_lang: Option<Language>,
    text_x: f32,
    text_clip: Rect,
    mono_font: f32,
    state: &ShellState,
    palette: &Palette,
    output: &mut DrawOutput,
) -> bool {
    if text_clip.w <= 0.0 {
        return false;
    }
    let Some(line) = line_idx else {
        return false;
    };

    let (chars, positions) = measure_char_positions(frame, mono_font, text);
    let char_count = chars.len();
    let segments = wrap_diff_line(&chars, &positions, text_clip.w, word_wrap);

    let mut char_to_byte = Vec::with_capacity(char_count + 1);
    for (byte_idx, _) in text.char_indices() {
        char_to_byte.push(byte_idx);
    }
    char_to_byte.push(text.len());

    let syntax_tokens = syntax_lang.and_then(|lang| {
        if text.is_empty() || text.len() > MAX_LINE_CHARS * 4 || char_count > MAX_LINE_CHARS {
            return None;
        }
        let highlighted = highlight_line(lang, text, start_state(lang));
        if highlighted.truncated || highlighted.tokens.is_empty() {
            None
        } else {
            Some(highlighted.tokens)
        }
    });

    let effective_scroll_x = if word_wrap { 0.0 } else { scroll_x };
    let caret_col = selection.caret.column.min(char_count);
    if is_caret_line && !word_wrap {
        output.diff_active_caret_x = Some((positions[caret_col], text_clip.w));
    }

    let sel_range = if selection.anchor != selection.caret {
        let (sel_start, sel_end) = if selection.anchor <= selection.caret {
            (selection.anchor, selection.caret)
        } else {
            (selection.caret, selection.anchor)
        };
        if line >= sel_start.line && line <= sel_end.line {
            let start_col = if line == sel_start.line {
                sel_start.column.min(char_count)
            } else {
                0
            };
            let end_col = if line == sel_end.line {
                sel_end.column.min(char_count)
            } else {
                char_count
            };
            Some((
                start_col,
                end_col,
                sel_start.line < sel_end.line,
                line > sel_start.line || sel_start.column == 0,
                line < sel_end.line,
            ))
        } else {
            None
        }
    } else {
        None
    };

    let mut painted_caret = false;
    let last_seg_idx = segments.len().saturating_sub(1);

    for (seg_idx, seg) in segments.iter().enumerate() {
        let seg_y = row.y + seg_idx as f32 * line_h;
        let seg_row = Rect::new(row.x, seg_y, row.w, line_h);
        let seg_clip = Rect::new(text_clip.x, seg_y, text_clip.w, line_h).intersect(text_clip);
        if seg_clip.w <= 0.0 || seg_clip.h <= 0.0 {
            continue;
        }
        let seg_origin_x = text_x - effective_scroll_x - seg.start_x;
        let col_x = |col: usize| seg_origin_x + positions[col];

        // Selection highlight for this visual segment
        if let Some((start_col, end_col, is_multiline, flush_left_first, extends_right_last)) =
            sel_range
        {
            let seg_s = start_col.max(seg.char_start);
            let seg_e = end_col.min(seg.char_end);
            let touches_seg = seg_s < seg_e
                || (seg_idx == last_seg_idx && extends_right_last)
                || (start_col <= seg.char_start
                    && end_col >= seg.char_end
                    && seg_idx < last_seg_idx);
            if touches_seg {
                let sx = if (seg_idx == 0 && flush_left_first)
                    || (seg_idx > 0 && start_col <= seg.char_start)
                {
                    seg_clip.x
                } else {
                    col_x(seg_s)
                };
                let ex = if (seg_idx < last_seg_idx && end_col >= seg.char_end)
                    || (seg_idx == last_seg_idx && extends_right_last)
                {
                    seg_clip.right()
                } else {
                    col_x(seg_e)
                };
                if ex > sx {
                    let sel_color = if focused {
                        palette.selection
                    } else {
                        palette.selection_inactive
                    };
                    let radius = if is_multiline || segments.len() > 1 {
                        0.0
                    } else {
                        2.5
                    };
                    frame.rect_clipped(
                        Rect::new(sx, seg_row.y, ex - sx, seg_row.h.max(1.0)),
                        sel_color,
                        radius,
                        seg_clip,
                    );
                }
            }
        }

        // Clickable per-character caret targets for this visual segment
        let end_inclusive = if seg_idx == last_seg_idx {
            seg.char_end
        } else {
            seg.char_end.saturating_sub(1)
        };
        for col in seg.char_start..=end_inclusive {
            let left = if col == seg.char_start {
                seg_clip.x
            } else {
                (col_x(col - 1) + col_x(col)) * 0.5
            };
            let right = if col < seg.char_end {
                (col_x(col) + col_x(col + 1)) * 0.5
            } else {
                seg_clip.right()
            };
            if left >= seg_clip.right() {
                break;
            }
            if right <= seg_clip.x || right <= left {
                continue;
            }
            push_clipped_hit(
                &mut output.hits,
                Rect::new(left, seg_row.y, right - left, seg_row.h),
                seg_clip,
                HitTarget::DiffPosition {
                    pane,
                    line,
                    column: col,
                },
            );
        }
        if seg_idx < last_seg_idx {
            let tail_left = if seg.char_end > seg.char_start {
                (col_x(seg.char_end - 1) + col_x(seg.char_end)) * 0.5
            } else {
                seg_clip.x
            };
            if tail_left < seg_clip.right() {
                push_clipped_hit(
                    &mut output.hits,
                    Rect::new(
                        tail_left.max(seg_clip.x),
                        seg_row.y,
                        (seg_clip.right() - tail_left.max(seg_clip.x)).max(0.0),
                        seg_row.h,
                    ),
                    seg_clip,
                    HitTarget::DiffPosition {
                        pane,
                        line,
                        column: seg.char_end,
                    },
                );
            }
        }

        // High-contrast word-level inline diff blocks + bottom accent + visible whitespace dots
        let base_y = centered_baseline(frame, FontKind::Mono, mono_font, seg_row);
        if !highlights.is_empty() {
            for &(start, end) in highlights {
                let s = start.min(char_count).max(seg.char_start);
                let e = end.min(char_count).min(seg.char_end);
                if s >= e {
                    continue;
                }
                let sx = col_x(s);
                let sw = (col_x(e) - sx).max(5.0);
                let hl_rect = Rect::new(sx, seg_row.y + 2.0, sw, (seg_row.h - 4.0).max(4.0));
                frame.rect_clipped(hl_rect, word_bg, 3.0, seg_clip);
                frame.stroke(
                    &[Stroke::Line(
                        hl_rect.x + 1.0,
                        hl_rect.bottom() - 0.75,
                        hl_rect.right() - 1.0,
                        hl_rect.bottom() - 0.75,
                    )],
                    1.5,
                    word_border,
                    seg_clip,
                );

                // Render visible markers for changed spaces / tabs so whitespace diffs are obvious
                for (ci, &ch) in chars.iter().enumerate().take(e).skip(s) {
                    let marker = match ch {
                        ' ' => Some("·"),
                        '\t' => Some("→"),
                        _ => None,
                    };
                    if let Some(m) = marker {
                        frame.text(
                            FontKind::Mono,
                            mono_font,
                            col_x(ci),
                            base_y,
                            m,
                            whitespace_dot_color,
                            seg_clip,
                        );
                    }
                }
            }
        }

        if seg.char_start < seg.char_end {
            draw_diff_segment_text(
                frame,
                text,
                &char_to_byte,
                &positions,
                seg,
                seg_origin_x,
                base_y,
                mono_font,
                syntax_tokens.as_deref(),
                palette,
                seg_clip,
            );
        }

        if is_caret_line
            && !painted_caret
            && caret_col >= seg.char_start
            && (caret_col < seg.char_end || seg_idx == last_seg_idx)
        {
            let caret_x = col_x(caret_col);
            draw_diff_caret_and_preedit(
                frame, caret_x, seg_row, mono_font, state, palette, seg_clip, output,
            );
            painted_caret = true;
        }
    }

    painted_caret
}

fn draw_diagonal_hatch(
    frame: &mut Painter<'_, '_>,
    rect: Rect,
    bg: Color,
    line_color: Color,
    clip: Rect,
) {
    let visible = rect.intersect(clip);
    if visible.w <= 0.0 || visible.h <= 0.0 {
        return;
    }
    frame.rect_clipped(rect, bg, 0.0, clip);
    let step = 10.0_f32;
    let h = rect.h;
    let mut strokes = Vec::with_capacity(((rect.w + h) / step) as usize + 2);
    let mut x = rect.x - h;
    while x < rect.right() {
        strokes.push(Stroke::Line(x, rect.bottom(), x + h, rect.y));
        x += step;
    }
    if !strokes.is_empty() {
        frame.stroke(&strokes, 1.0, line_color, visible);
    }
}

fn draw_hunk_edges(
    frame: &mut Painter<'_, '_>,
    row: Rect,
    top: bool,
    bottom: bool,
    color: Color,
    clip: Rect,
) {
    if top {
        frame.stroke(
            &[Stroke::Line(row.x, row.y + 0.5, row.right(), row.y + 0.5)],
            1.0,
            color,
            clip,
        );
    }
    if bottom {
        frame.stroke(
            &[Stroke::Line(
                row.x,
                row.bottom() - 0.5,
                row.right(),
                row.bottom() - 0.5,
            )],
            1.0,
            color,
            clip,
        );
    }
}

fn is_diff_changed(kind: DiffRowKind) -> bool {
    matches!(
        kind,
        DiffRowKind::Added | DiffRowKind::Removed | DiffRowKind::Modified
    )
}

#[allow(clippy::too_many_arguments)]
fn draw_diff_caret_and_preedit(
    frame: &mut Painter<'_, '_>,
    caret_x: f32,
    row: Rect,
    mono_font: f32,
    state: &ShellState,
    palette: &Palette,
    text_clip: Rect,
    output: &mut DrawOutput,
) {
    let mut final_caret_x = caret_x;
    if let Some(preedit) = state.preedit.as_ref().filter(|p| !p.text.is_empty()) {
        let base_y = centered_baseline(frame, FontKind::Mono, mono_font, row);
        let pre_w = frame.measure(FontKind::Mono, mono_font, &preedit.text);
        let pre_rect = Rect::new(caret_x, row.y + 1.0, pre_w.max(2.0), (row.h - 2.0).max(4.0));
        frame.rect_clipped(pre_rect, palette.group_bg, 2.0, text_clip);
        frame.text(
            FontKind::Mono,
            mono_font,
            caret_x,
            base_y,
            &preedit.text,
            palette.text,
            text_clip,
        );
        frame.stroke(
            &[Stroke::Line(
                caret_x,
                row.bottom() - 2.0,
                caret_x + pre_w,
                row.bottom() - 2.0,
            )],
            1.0,
            palette.accent,
            text_clip,
        );
        final_caret_x = caret_x + pre_w;
    }

    let caret_rect = Rect::new(
        final_caret_x.clamp(text_clip.x, (text_clip.right() - 2.0).max(text_clip.x)),
        row.y + 3.0,
        1.8,
        (row.h - 6.0).max(6.0),
    );
    output.caret_rect = Some(caret_rect);
    if state.caret_visible {
        frame.rect_clipped(caret_rect, palette.caret, 0.9, text_clip);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_diff_segment_text(
    frame: &mut Painter<'_, '_>,
    text: &str,
    char_to_byte: &[usize],
    positions: &[f32],
    seg: &DiffWrapSegment,
    seg_origin_x: f32,
    base_y: f32,
    mono_font: f32,
    tokens: Option<&[wisp_syntax::Token]>,
    palette: &Palette,
    text_clip: Rect,
) {
    let seg_slice = &text[char_to_byte[seg.char_start]..char_to_byte[seg.char_end]];
    let Some(tokens) = tokens else {
        frame.text(
            FontKind::Mono,
            mono_font,
            seg_origin_x + positions[seg.char_start],
            base_y,
            seg_slice,
            palette.text,
            text_clip,
        );
        return;
    };

    let mut cursor_char = seg.char_start;
    for token in tokens {
        if token.end <= seg.char_start {
            continue;
        }
        if token.start >= seg.char_end {
            break;
        }
        let start = token.start.max(seg.char_start).min(seg.char_end);
        let end = token.end.max(seg.char_start).min(seg.char_end);
        if start > cursor_char {
            let plain = &text[char_to_byte[cursor_char]..char_to_byte[start]];
            frame.text(
                FontKind::Mono,
                mono_font,
                seg_origin_x + positions[cursor_char],
                base_y,
                plain,
                palette.text,
                text_clip,
            );
        }
        if end > start {
            let slice = &text[char_to_byte[start]..char_to_byte[end]];
            frame.text(
                FontKind::Mono,
                mono_font,
                seg_origin_x + positions[start],
                base_y,
                slice,
                palette.token_color(token.kind),
                text_clip,
            );
            cursor_char = end;
        }
    }
    if cursor_char < seg.char_end {
        let tail = &text[char_to_byte[cursor_char]..char_to_byte[seg.char_end]];
        frame.text(
            FontKind::Mono,
            mono_font,
            seg_origin_x + positions[cursor_char],
            base_y,
            tail,
            palette.text,
            text_clip,
        );
    }
}

fn diff_palette(palette: &Palette) -> DiffPalette {
    let base = palette.editor_bg;
    if palette.dark {
        DiffPalette {
            add_row_bg: mix(Color::hex(0x22C55E), base, 0.20),
            add_gutter_bg: mix(Color::hex(0x22C55E), base, 0.30),
            add_word_bg: mix(Color::hex(0x22C55E), base, 0.50),
            add_word_border: mix(Color::hex(0x4ADE80), base, 0.78),
            add_bar: Color::hex(0x22C55E),
            add_sign: Color::hex(0x4ADE80),
            del_row_bg: mix(Color::hex(0xEF4444), base, 0.22),
            del_gutter_bg: mix(Color::hex(0xEF4444), base, 0.32),
            del_word_bg: mix(Color::hex(0xEF4444), base, 0.52),
            del_word_border: mix(Color::hex(0xF87171), base, 0.80),
            del_bar: Color::hex(0xEF4444),
            del_sign: Color::hex(0xF87171),
            mod_accent: Color::hex(0xFBBF24),
            filler_bg: mix(WHITE, base, 0.03),
            filler_hatch: mix(WHITE, base, 0.09),
            hunk_edge: mix(WHITE, base, 0.14),
            ruler_bg: mix(BLACK, base, 0.18),
            ruler_viewport: mix(WHITE, base, 0.22),
        }
    } else {
        DiffPalette {
            add_row_bg: mix(Color::hex(0x22C55E), base, 0.16),
            add_gutter_bg: mix(Color::hex(0x22C55E), base, 0.26),
            add_word_bg: mix(Color::hex(0x22C55E), base, 0.42),
            add_word_border: mix(Color::hex(0x16A34A), base, 0.72),
            add_bar: Color::hex(0x16A34A),
            add_sign: Color::hex(0x15803D),
            del_row_bg: mix(Color::hex(0xEF4444), base, 0.16),
            del_gutter_bg: mix(Color::hex(0xEF4444), base, 0.25),
            del_word_bg: mix(Color::hex(0xEF4444), base, 0.40),
            del_word_border: mix(Color::hex(0xDC2626), base, 0.72),
            del_bar: Color::hex(0xDC2626),
            del_sign: Color::hex(0xB91C1C),
            mod_accent: Color::hex(0xD97706),
            filler_bg: mix(BLACK, base, 0.035),
            filler_hatch: mix(BLACK, base, 0.10),
            hunk_edge: mix(BLACK, base, 0.12),
            ruler_bg: mix(BLACK, base, 0.04),
            ruler_viewport: mix(BLACK, base, 0.18),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mono_positions(text: &str, char_w: f32) -> (Vec<char>, Vec<f32>) {
        let chars: Vec<char> = text.chars().collect();
        let mut pos = Vec::with_capacity(chars.len() + 1);
        pos.push(0.0);
        let mut x = 0.0;
        for &ch in &chars {
            x += if ch.is_ascii() { char_w } else { char_w * 2.0 };
            pos.push(x);
        }
        (chars, pos)
    }

    #[test]
    fn wrap_diff_line_disabled_keeps_single_segment() {
        let (chars, pos) = mono_positions("let very_long_variable_name = 1234567890;", 8.0);
        let segs = wrap_diff_line(&chars, &pos, 80.0, false);
        assert_eq!(segs.len(), 1);
        assert_eq!(segs[0].char_start, 0);
        assert_eq!(segs[0].char_end, chars.len());
    }

    #[test]
    fn wrap_diff_line_prefers_word_or_punctuation_boundaries() {
        let text = "fn compute_value(alpha: i32, beta: i32, gamma: i32) -> i32";
        let (chars, pos) = mono_positions(text, 8.0);
        let max_w = 160.0; // 20 ASCII chars
        let segs = wrap_diff_line(&chars, &pos, max_w, true);
        assert!(segs.len() >= 3);
        // Every segment must stay within max_w and cover the entire line contiguously.
        let mut prev_end = 0;
        for seg in &segs {
            assert_eq!(seg.char_start, prev_end);
            let seg_w = pos[seg.char_end] - pos[seg.char_start];
            assert!(
                seg_w <= max_w + f32::EPSILON,
                "segment width {seg_w} > {max_w}"
            );
            prev_end = seg.char_end;
        }
        assert_eq!(prev_end, chars.len());
    }

    #[test]
    fn wrap_diff_line_hard_breaks_unbreakable_token() {
        let text = "a".repeat(50);
        let (chars, pos) = mono_positions(&text, 8.0);
        let max_w = 80.0; // 10 chars
        let segs = wrap_diff_line(&chars, &pos, max_w, true);
        assert_eq!(segs.len(), 5);
        for seg in &segs {
            assert_eq!(seg.char_end - seg.char_start, 10);
        }
    }

    #[test]
    fn wrap_diff_line_handles_cjk_and_ascii_mix() {
        let text = "中文文本对比测试 very_long_identifier_value 结束";
        let (chars, pos) = mono_positions(text, 8.0);
        let max_w = 120.0;
        let segs = wrap_diff_line(&chars, &pos, max_w, true);
        assert!(segs.len() >= 3);
        let mut prev_end = 0;
        for seg in &segs {
            assert_eq!(seg.char_start, prev_end);
            assert!(pos[seg.char_end] - pos[seg.char_start] <= max_w + f32::EPSILON);
            prev_end = seg.char_end;
        }
        assert_eq!(prev_end, chars.len());
    }
}
