// SPDX-License-Identifier: GPL-3.0-or-later

//! Unified developer Tools workspace rendered inside the right main island.

use crate::backend::{Color, Faux, FontKind, Painter, Stroke};
use crate::layout::{Layout, RADIUS_ROW};
use crate::theme::{mix, Palette, BLACK, WHITE};
use crate::{
    DiffImageCompareView, DiffImageMode, DiffImagePaneView, DiffPane, DiffPaneSelection,
    DiffRowKind, DiffViewMode, FolderDiffStatus, FolderDiffSummaryView, HitTarget, Rect,
    ShellState, UiModel,
};
use wisp_syntax::{highlight_line, start_state, Language, LineState, MAX_LINE_CHARS};

use super::super::common::{
    centered_baseline, draw_elided, draw_outline, hovered, push_clipped_hit,
};
use super::super::DrawOutput;

const TOOLBAR_HEIGHT: f32 = 40.0;
const FIND_BAR_HEIGHT: f32 = 34.0;
const PANE_HEADER_HEIGHT: f32 = 30.0;
const DIFF_ROW_HEIGHT: f32 = 24.0;
const GUTTER_WIDTH: f32 = 38.0;
const SIGN_COL_WIDTH: f32 = 18.0;
const OVERVIEW_RULER_WIDTH: f32 = 12.0;

const DIFF_LANGUAGE_CHOICES: [(&str, &str); 16] = [
    ("auto", "自动识别"),
    ("json", "JSON"),
    ("rust", "Rust"),
    ("typescript", "TypeScript"),
    ("javascript", "JavaScript"),
    ("python", "Python"),
    ("go", "Go"),
    ("sql", "SQL"),
    ("yaml", "YAML"),
    ("toml", "TOML"),
    ("html", "HTML"),
    ("css", "CSS"),
    ("bash", "Shell"),
    ("java", "Java"),
    ("markdown", "Markdown"),
    ("text", "Plain Text"),
];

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
    if let Some(folder) = model.diff_folder_summary() {
        draw_folder_diff_tool(frame, layout, model, folder, state, palette, output);
        return;
    }
    if let Some(img_compare) = model.diff_image_compare() {
        if img_compare.left.is_some() || img_compare.right.is_some() {
            draw_image_diff_tool(frame, layout, model, img_compare, state, palette, output);
            return;
        }
    }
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

    if model.diff_can_return_to_folder() {
        left_x = draw_return_to_folder_btn(
            frame, toolbar, left_x, small_font, state, palette, metrics, output,
        );
    }

    if summary.left_lines == 0 && summary.right_lines == 0 {
        frame.text(
            FontKind::Ui,
            small_font,
            left_x,
            base_y,
            "粘贴文本，或拖入文件 / 图片 / 文件夹实时对比",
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
    let lang_is_manual = model.diff_language_is_manual();
    let lang_badge_rect = {
        let lang_name = diff_lang.display_name();
        let lang_label = if lang_is_manual {
            format!("{lang_name} ▾")
        } else {
            format!("自动·{lang_name} ▾")
        };
        let lw = frame.measure(FontKind::Ui, small_font, &lang_label);
        let badge_w = lw + metrics.scale(12.0);
        let badge_h = metrics.scale(22.0);
        let badge = Rect::new(
            left_x,
            toolbar.y + (toolbar.h - badge_h) * 0.5,
            badge_w,
            badge_h,
        );
        let active = state.diff_lang_menu_open || lang_is_manual;
        let fill = if state.diff_lang_menu_open {
            palette.selected
        } else if hovered(state, badge) {
            palette.hover
        } else {
            palette.group_bg
        };
        frame.rect_clipped(badge, fill, RADIUS_ROW, toolbar);
        draw_outline(
            frame,
            badge,
            if active {
                palette.accent
            } else {
                palette.separator
            },
            RADIUS_ROW,
            toolbar,
        );
        let b_base = centered_baseline(frame, FontKind::Ui, small_font, badge);
        frame.text(
            FontKind::Ui,
            small_font,
            badge.x + metrics.scale(6.0),
            b_base,
            &lang_label,
            if active {
                palette.accent
            } else {
                palette.text_muted
            },
            badge,
        );
        output.hits.push((badge, HitTarget::DiffToggleLanguageMenu));
        left_x = badge.right() + metrics.scale(8.0);
        badge
    };

    // Right-aligned toolbar buttons
    let mut right_x = toolbar.right() - pad_x;
    let btn_h = metrics.scale(24.0);
    let btn_y = toolbar.y + (toolbar.h - btn_h) * 0.5;
    let btn_gap = metrics.scale(5.0);

    let view_mode_label = match state.diff_view_mode {
        DiffViewMode::Split => "统一",
        DiffViewMode::Unified => "并排",
    };
    let mut buttons: Vec<(&str, bool, HitTarget)> = vec![
        ("清空", false, HitTarget::DiffClearAll),
        ("交换", false, HitTarget::DiffSwap),
        ("Patch", false, HitTarget::DiffCopyPatch),
        ("格式化", false, HitTarget::DiffFormatBoth),
    ];
    if diff_lang == Language::Json {
        buttons.push(("键排序", false, HitTarget::DiffSemanticJson));
    }
    buttons.extend([
        ("换行", state.diff_word_wrap, HitTarget::DiffToggleWordWrap),
        (
            "忽略空白",
            summary.ignore_whitespace,
            HitTarget::DiffToggleIgnoreWhitespace,
        ),
        (
            "折叠",
            summary.only_changes,
            HitTarget::DiffToggleOnlyChanges,
        ),
        (
            view_mode_label,
            state.diff_view_mode == DiffViewMode::Unified,
            HitTarget::DiffToggleViewMode,
        ),
    ]);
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

    // 2. Optional in-Diff Find bar (⌘F) + Column headers + Overview Ruler reserve
    let find_bar_h = if state.diff_find_open {
        metrics.scale(FIND_BAR_HEIGHT)
    } else {
        0.0
    };
    let header_y = toolbar.bottom() + find_bar_h;
    let ruler_w = metrics.scale(OVERVIEW_RULER_WIDTH);
    let content_w = (viewport.w - ruler_w).max(0.0);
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
    let can_show_caret = !state.settings_is_open()
        && !state.language_menu_is_open()
        && !state.search_focused
        && !state.diff_find_focused
        && !state.diff_lang_menu_open;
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

    if state.diff_find_open {
        let find_bar = Rect::new(viewport.x, toolbar.bottom(), viewport.w, find_bar_h);
        draw_diff_find_bar(
            frame,
            find_bar,
            small_font,
            output.diff_find_match_count,
            state,
            palette,
            metrics,
            output,
        );
    }

    if state.diff_drop_hover {
        let overlay = body.inset(metrics.scale(10.0), metrics.scale(10.0));
        if overlay.w > 40.0 && overlay.h > 40.0 {
            frame.rect_clipped(
                overlay,
                mix(palette.accent, palette.editor_bg, 0.14),
                10.0,
                body,
            );
            draw_outline(frame, overlay, palette.accent, 10.0, body);
            let msg =
                "松开鼠标载入对比（支持文本、代码、图片、二进制与文件夹；拖入两个将自动分左右栏）";
            let mw = frame.measure(FontKind::Ui, metrics.ui_font_size, msg);
            let base = centered_baseline(frame, FontKind::Ui, metrics.ui_font_size, overlay);
            frame.text(
                FontKind::Ui,
                metrics.ui_font_size,
                (overlay.x + (overlay.w - mw) * 0.5).max(overlay.x + 12.0),
                base,
                msg,
                palette.accent,
                overlay,
            );
        }
    }

    if state.diff_lang_menu_open {
        draw_diff_language_menu(
            frame,
            lang_badge_rect,
            viewport,
            model.diff_language(),
            lang_is_manual,
            small_font,
            state,
            palette,
            metrics,
            output,
        );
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
    let split_ratio = state.diff_split_ratio.clamp(0.2, 0.8);
    let split_x = (body.x + body.w * split_ratio).floor();
    output.diff_body_rect = body;
    output.diff_splitter_rect = Rect::new(split_x - 4.0, header_y, 9.0, body.bottom() - header_y);

    let left_header = Rect::new(body.x, header_y, (split_x - body.x).max(0.0), pane_header_h);
    let right_header = Rect::new(
        split_x + 1.0,
        header_y,
        (viewport.right() - (split_x + 1.0)).max(0.0),
        pane_header_h,
    );

    let left_title = model
        .diff_pane_label(DiffPane::Left)
        .unwrap_or("原文本（左侧）");
    let right_title = model
        .diff_pane_label(DiffPane::Right)
        .unwrap_or("新文本（右侧）");
    draw_pane_header(
        frame,
        left_header,
        left_title,
        summary.left_lines,
        left_sel.anchor != left_sel.caret,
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
        right_title,
        summary.right_lines,
        right_sel.anchor != right_sel.caret,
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

    // Center vertical divider (draggable splitter)
    let splitter_hovered = hovered(state, output.diff_splitter_rect);
    frame.stroke(
        &[Stroke::Line(
            split_x + 0.5,
            header_y,
            split_x + 0.5,
            body.bottom(),
        )],
        if splitter_hovered { 2.0 } else { 1.0 },
        if splitter_hovered {
            palette.accent
        } else {
            palette.separator
        },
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

    // Count in-Diff find matches and locate the active match scroll position.
    let find_query = if state.diff_find_open && !state.diff_find_query.is_empty() {
        Some(state.diff_find_query.to_lowercase())
    } else {
        None
    };
    let mut row_find_offsets: Vec<(usize, usize)> = Vec::new();
    if let Some(ref q) = find_query {
        row_find_offsets.reserve(row_count);
        let mut total_matches = 0usize;
        let mut match_scroll_ys: Vec<f32> = Vec::new();
        for (idx, &row_top) in row_tops.iter().enumerate().take(row_count) {
            let l_start = total_matches;
            let Some(row) = model.diff_row(idx) else {
                row_find_offsets.push((l_start, l_start));
                continue;
            };
            if row.kind != DiffRowKind::Collapsed {
                if row.left_line.is_some() {
                    let c = count_case_insensitive_matches(row.left_text, q);
                    for _ in 0..c {
                        match_scroll_ys.push((row_top - line_h * 2.0).max(0.0));
                    }
                    total_matches += c;
                }
                let r_start = total_matches;
                if row.right_line.is_some() {
                    let c = count_case_insensitive_matches(row.right_text, q);
                    for _ in 0..c {
                        match_scroll_ys.push((row_top - line_h * 2.0).max(0.0));
                    }
                    total_matches += c;
                }
                row_find_offsets.push((l_start, r_start));
            } else {
                row_find_offsets.push((l_start, l_start));
            }
        }
        output.diff_find_match_count = total_matches;
        if total_matches > 0 {
            let active_idx = state.diff_find_match_index % total_matches;
            output.diff_find_active_scroll_y = match_scroll_ys.get(active_idx).copied();
        }
    }

    let first_row = row_tops
        .partition_point(|&top| top < scroll)
        .saturating_sub(1);
    let last_visible_row = row_tops
        .partition_point(|&top| top - scroll <= body.h)
        .min(row_count);

    // Advance cross-line lexical syntax state independently for left and right sides
    // up to the last visible row so multi-line comments and strings stay highlighted.
    let mut left_states: Vec<LineState> = Vec::new();
    let mut right_states: Vec<LineState> = Vec::new();
    if let Some(lang) = syntax_lang {
        left_states.reserve(last_visible_row);
        right_states.reserve(last_visible_row);
        let mut l_state = start_state(lang);
        let mut r_state = start_state(lang);
        for idx in 0..last_visible_row {
            left_states.push(l_state);
            right_states.push(r_state);
            if let Some(row) = model.diff_row(idx) {
                if row.kind != DiffRowKind::Collapsed {
                    if row.left_line.is_some() && row.left_text.len() <= MAX_LINE_CHARS * 4 {
                        l_state = highlight_line(lang, row.left_text, l_state).next_state;
                    }
                    if row.right_line.is_some() && row.right_text.len() <= MAX_LINE_CHARS * 4 {
                        r_state = highlight_line(lang, row.right_text, r_state).next_state;
                    }
                }
            }
        }
    }

    let active_find_idx = if output.diff_find_match_count > 0 {
        Some(state.diff_find_match_index % output.diff_find_match_count)
    } else {
        None
    };
    let mut painted_caret = false;
    let mut pending_hunk_buttons: Vec<(usize, f32, bool)> = Vec::new();

    frame.within(body, |frame| {
        for idx in first_row..last_visible_row {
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
                    row.collapsed_id,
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

            if let Some(hunk_idx) = model.diff_hunk_start_at_row(idx) {
                let in_active =
                    active_hunk_rows.is_some_and(|(start, end)| idx >= start && idx < end);
                pending_hunk_buttons.push((hunk_idx, y, in_active));
            }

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
            let l_syn_state = left_states.get(idx).copied().unwrap_or_default();
            let r_syn_state = right_states.get(idx).copied().unwrap_or_default();
            let (l_find_base, r_find_base) = row_find_offsets.get(idx).copied().unwrap_or((0, 0));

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
                l_syn_state,
                find_query.as_deref(),
                l_find_base,
                active_find_idx,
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
                r_syn_state,
                find_query.as_deref(),
                r_find_base,
                active_find_idx,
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

        // Paint interactive ← / → hunk merge buttons along the center divider
        for (hunk_idx, y, in_active) in pending_hunk_buttons {
            draw_hunk_merge_buttons(
                frame, split_x, body, y, line_h, hunk_idx, in_active, small_font, state, palette,
                body, output,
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
    collapsed_id: Option<usize>,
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
    let active_pane = state.diff_focused_pane;
    let active_has_sel = match active_pane {
        DiffPane::Left => left_sel.anchor != left_sel.caret,
        DiffPane::Right => right_sel.anchor != right_sel.caret,
    };
    let copy_label = if active_has_sel {
        "复制选区"
    } else {
        "复制"
    };
    for (label, target) in [
        ("粘贴新文本", HitTarget::DiffPastePane(DiffPane::Right)),
        ("粘贴原文本", HitTarget::DiffPastePane(DiffPane::Left)),
        (copy_label, HitTarget::DiffCopyPane(active_pane)),
        ("全选", HitTarget::DiffSelectAllPane(active_pane)),
    ] {
        let tw = frame.measure(FontKind::Ui, small_font, label);
        let bw = tw + metrics.scale(10.0);
        let btn = Rect::new(rx - bw, btn_y, bw, btn_h);
        let is_hovered = hovered(state, btn);
        frame.rect_clipped(
            btn,
            if is_hovered {
                palette.hover
            } else {
                palette.editor_bg
            },
            RADIUS_ROW,
            header,
        );
        draw_outline(
            frame,
            btn,
            if is_hovered {
                palette.accent
            } else {
                palette.separator
            },
            RADIUS_ROW,
            header,
        );
        let b_base = centered_baseline(frame, FontKind::Ui, small_font, btn);
        frame.text(
            FontKind::Ui,
            small_font,
            btn.x + metrics.scale(5.0),
            b_base,
            label,
            if is_hovered {
                palette.text
            } else {
                palette.text_muted
            },
            btn,
        );
        output.hits.push((btn, target));
        rx = btn.x - metrics.scale(5.0);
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

    output.diff_body_rect = body;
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
                collapsed_id: row.collapsed_id,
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
                collapsed_id: None,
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
                collapsed_id: None,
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
                collapsed_id: None,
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
                    collapsed_id: None,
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
                    collapsed_id: None,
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

    let find_query = if state.diff_find_open && !state.diff_find_query.is_empty() {
        Some(state.diff_find_query.to_lowercase())
    } else {
        None
    };
    let mut entry_find_offsets: Vec<usize> = Vec::new();
    if let Some(ref q) = find_query {
        entry_find_offsets.reserve(entry_count);
        let mut total_matches = 0usize;
        let mut match_scroll_ys: Vec<f32> = Vec::new();
        for (idx, entry) in entries.iter().enumerate() {
            entry_find_offsets.push(total_matches);
            if !entry.collapsed {
                let c = count_case_insensitive_matches(entry.text, q);
                for _ in 0..c {
                    match_scroll_ys.push((entry_tops[idx] - line_h * 2.0).max(0.0));
                }
                total_matches += c;
            }
        }
        output.diff_find_match_count = total_matches;
        if total_matches > 0 {
            let active_idx = state.diff_find_match_index % total_matches;
            output.diff_find_active_scroll_y = match_scroll_ys.get(active_idx).copied();
        }
    }

    let first_row = entry_tops
        .partition_point(|&top| top < scroll)
        .saturating_sub(1);
    let last_visible_row = entry_tops
        .partition_point(|&top| top - scroll <= body.h)
        .min(entry_count);

    let mut entry_states: Vec<LineState> = Vec::new();
    if let Some(lang) = syntax_lang {
        entry_states.reserve(last_visible_row);
        let mut l_state = start_state(lang);
        let mut r_state = start_state(lang);
        for entry in entries.iter().take(last_visible_row) {
            if entry.collapsed {
                entry_states.push(LineState::default());
                continue;
            }
            let st = match entry.tone {
                CellTone::Removed => {
                    let s = l_state;
                    if entry.text.len() <= MAX_LINE_CHARS * 4 {
                        l_state = highlight_line(lang, entry.text, l_state).next_state;
                    }
                    s
                }
                CellTone::Added => {
                    let s = r_state;
                    if entry.text.len() <= MAX_LINE_CHARS * 4 {
                        r_state = highlight_line(lang, entry.text, r_state).next_state;
                    }
                    s
                }
                CellTone::Equal | CellTone::Filler => {
                    let s = l_state;
                    if entry.text.len() <= MAX_LINE_CHARS * 4 {
                        let next_l = highlight_line(lang, entry.text, l_state).next_state;
                        let next_r = highlight_line(lang, entry.text, r_state).next_state;
                        l_state = next_l;
                        r_state = next_r;
                    }
                    s
                }
            };
            entry_states.push(st);
        }
    }
    let active_find_idx = if output.diff_find_match_count > 0 {
        Some(state.diff_find_match_index % output.diff_find_match_count)
    } else {
        None
    };

    frame.within(body, |frame| {
        for idx in first_row..last_visible_row {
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
                    frame,
                    row_rect,
                    entry.text,
                    entry.collapsed_id,
                    small_font,
                    state,
                    palette,
                    body,
                    output,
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
            let syn_state = entry_states.get(idx).copied().unwrap_or_default();
            let find_base = entry_find_offsets.get(idx).copied().unwrap_or(0);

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
                syn_state,
                find_query.as_deref(),
                find_base,
                active_find_idx,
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
            "直接输入、按 ⌘V 粘贴，或拖入文件 / 图片 / 文件夹实时对比（Tab 切换左右栏）"
        } else {
            "直接输入、按 Ctrl+V 粘贴，或拖入文件 / 图片 / 文件夹实时对比（Tab 切换左右栏）"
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
    collapsed_id: Option<usize>,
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
        match collapsed_id {
            Some(id) => HitTarget::DiffExpandFold(id),
            None => HitTarget::DiffToggleOnlyChanges,
        },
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

    // Paint proportional two-column colored markers (left = old/removed, right = new/added)
    // so pure additions, pure deletions, and modifications are immediately distinguishable.
    let scale_y = ruler.h / row_count.max(1) as f32;
    let inner_x = ruler.x + 2.0;
    let inner_w = (ruler.w - 3.0).max(3.0);
    let col_gap = if inner_w >= 5.0 { 1.0 } else { 0.0 };
    let col_w = ((inner_w - col_gap) * 0.5).max(1.5);
    let left_x = inner_x;
    let right_x = inner_x + col_w + col_gap;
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
        match kind {
            DiffRowKind::Removed => {
                frame.rect_clipped(Rect::new(left_x, y0, col_w, h), dp.del_bar, 1.0, ruler);
            }
            DiffRowKind::Added => {
                frame.rect_clipped(Rect::new(right_x, y0, col_w, h), dp.add_bar, 1.0, ruler);
            }
            DiffRowKind::Modified => {
                frame.rect_clipped(Rect::new(left_x, y0, col_w, h), dp.del_bar, 1.0, ruler);
                frame.rect_clipped(Rect::new(right_x, y0, col_w, h), dp.add_bar, 1.0, ruler);
            }
            _ => {
                frame.rect_clipped(
                    Rect::new(inner_x, y0, inner_w, h),
                    dp.mod_accent,
                    1.0,
                    ruler,
                );
            }
        }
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
    has_selection: bool,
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

    let mut rx = rect.right() - metrics.scale(8.0);
    let btn_h = metrics.scale(20.0);
    let btn_y = rect.y + (rect.h - btn_h) * 0.5;
    let copy_label = if has_selection {
        "复制选区"
    } else {
        "复制"
    };
    for (btn_label, target) in [
        ("清空", HitTarget::DiffClearPane(pane)),
        ("粘贴", HitTarget::DiffPastePane(pane)),
        (copy_label, HitTarget::DiffCopyPane(pane)),
        ("全选", HitTarget::DiffSelectAllPane(pane)),
    ] {
        let tw = frame.measure(FontKind::Ui, font, btn_label);
        let bw = tw + metrics.scale(10.0);
        if rx - bw < rect.x + metrics.scale(96.0) {
            break;
        }
        let btn = Rect::new(rx - bw, btn_y, bw, btn_h);
        let is_hovered = hovered(state, btn);
        let fill = if is_hovered {
            palette.hover
        } else {
            palette.editor_bg
        };
        frame.rect_clipped(btn, fill, RADIUS_ROW, rect);
        draw_outline(
            frame,
            btn,
            if is_hovered {
                palette.accent
            } else {
                palette.separator
            },
            RADIUS_ROW,
            rect,
        );
        let b_base = centered_baseline(frame, FontKind::Ui, font, btn);
        frame.text(
            FontKind::Ui,
            font,
            btn.x + metrics.scale(5.0),
            b_base,
            btn_label,
            if is_hovered {
                palette.text
            } else {
                palette.text_muted
            },
            btn,
        );
        output.hits.push((btn, target));
        rx = btn.x - metrics.scale(4.0);
    }

    let label = format!("{title} · {line_count} 行");
    let title_x = rect.x + metrics.scale(10.0);
    let title_max_w = (rx - title_x - metrics.scale(6.0)).max(0.0);
    draw_elided(
        frame,
        FontKind::Ui,
        font,
        title_x,
        base_y,
        &label,
        title_max_w,
        if focused {
            palette.text
        } else {
            palette.text_muted
        },
        rect,
    );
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
    syntax_state: LineState,
    find_query: Option<&str>,
    find_base_index: usize,
    active_find_index: Option<usize>,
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
        if let Some(line) = line_idx {
            push_clipped_hit(
                &mut output.hits,
                gutter_area,
                clip,
                HitTarget::DiffGutter { pane, line },
            );
        }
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
        syntax_state,
        find_query,
        find_base_index,
        active_find_index,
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
    syntax_state: LineState,
    find_query: Option<&str>,
    find_base_index: usize,
    active_find_index: Option<usize>,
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

    if let Some(line) = line_idx {
        push_clipped_hit(
            &mut output.hits,
            gutter_area,
            clip,
            HitTarget::DiffGutter { pane, line },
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
        syntax_state,
        find_query,
        find_base_index,
        active_find_index,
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
    syntax_state: LineState,
    find_query: Option<&str>,
    find_base_index: usize,
    active_find_index: Option<usize>,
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
        let highlighted = highlight_line(lang, text, syntax_state);
        if highlighted.truncated || highlighted.tokens.is_empty() {
            None
        } else {
            Some(highlighted.tokens)
        }
    });
    let find_matches = find_query
        .map(|q| find_char_match_ranges(text, q))
        .unwrap_or_default();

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

        // VS Code / GitHub style high-contrast rounded word-level inline diff pills
        let base_y = centered_baseline(frame, FontKind::Mono, mono_font, seg_row);
        if !highlights.is_empty() {
            for &(start, end) in highlights {
                let raw_s = start.min(char_count);
                let raw_e = end.min(char_count);
                if raw_s == raw_e {
                    // Zero-width deletion/insertion anchor marker
                    if raw_s >= seg.char_start && raw_s <= seg.char_end {
                        let mx = col_x(raw_s);
                        let marker =
                            Rect::new(mx - 1.0, seg_row.y + 2.0, 2.0, (seg_row.h - 4.0).max(4.0));
                        frame.rect_clipped(marker, word_border, 1.0, seg_clip);
                    }
                    continue;
                }
                let s = raw_s.max(seg.char_start);
                let e = raw_e.min(seg.char_end);
                if s >= e {
                    continue;
                }
                let sx = col_x(s) - 1.0;
                let sw = (col_x(e) - col_x(s) + 2.0).max(6.0);
                let hl_rect = Rect::new(sx, seg_row.y + 1.5, sw, (seg_row.h - 3.0).max(4.0));
                frame.rect_clipped(hl_rect, word_bg, 3.0, seg_clip);
                draw_outline(frame, hl_rect, word_border, 3.0, seg_clip);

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

        // In-Diff find match highlights (⌘F)
        if !find_matches.is_empty() {
            for (local_idx, &(ms, me)) in find_matches.iter().enumerate() {
                let s = ms.min(char_count).max(seg.char_start);
                let e = me.min(char_count).min(seg.char_end);
                if s >= e {
                    continue;
                }
                let is_active = active_find_index == Some(find_base_index + local_idx);
                let sx = col_x(s);
                let sw = (col_x(e) - sx).max(4.0);
                let mr = Rect::new(sx, seg_row.y + 1.5, sw, (seg_row.h - 3.0).max(4.0));
                let bg = if is_active {
                    mix(Color::hex(0xF59E0B), palette.editor_bg, 0.55)
                } else {
                    mix(Color::hex(0xF59E0B), palette.editor_bg, 0.28)
                };
                frame.rect_clipped(mr, bg, 3.0, seg_clip);
                if is_active {
                    draw_outline(frame, mr, Color::hex(0xF59E0B), 3.0, seg_clip);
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
                highlights,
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

fn boost_highlighted_fg(color: Color, palette: &Palette) -> Color {
    if palette.dark {
        mix(WHITE, color, 0.35)
    } else {
        mix(BLACK, color, 0.25)
    }
}

fn overlaps_highlight(start: usize, end: usize, highlights: &[(usize, usize)]) -> bool {
    highlights.iter().any(|&(hs, he)| hs < end && he > start)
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
    highlights: &[(usize, usize)],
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
            let fg = if overlaps_highlight(cursor_char, start, highlights) {
                boost_highlighted_fg(palette.text, palette)
            } else {
                palette.text
            };
            frame.text(
                FontKind::Mono,
                mono_font,
                seg_origin_x + positions[cursor_char],
                base_y,
                plain,
                fg,
                text_clip,
            );
        }
        if end > start {
            let slice = &text[char_to_byte[start]..char_to_byte[end]];
            let base_fg = palette.token_color(token.kind);
            let fg = if overlaps_highlight(start, end, highlights) {
                boost_highlighted_fg(base_fg, palette)
            } else {
                base_fg
            };
            frame.text(
                FontKind::Mono,
                mono_font,
                seg_origin_x + positions[start],
                base_y,
                slice,
                fg,
                text_clip,
            );
            cursor_char = end;
        }
    }
    if cursor_char < seg.char_end {
        let tail = &text[char_to_byte[cursor_char]..char_to_byte[seg.char_end]];
        let fg = if overlaps_highlight(cursor_char, seg.char_end, highlights) {
            boost_highlighted_fg(palette.text, palette)
        } else {
            palette.text
        };
        frame.text(
            FontKind::Mono,
            mono_font,
            seg_origin_x + positions[cursor_char],
            base_y,
            tail,
            fg,
            text_clip,
        );
    }
}

fn count_case_insensitive_matches(text: &str, lower_query: &str) -> usize {
    find_char_match_ranges(text, lower_query).len()
}

fn find_char_match_ranges(text: &str, lower_query: &str) -> Vec<(usize, usize)> {
    let query_chars: Vec<char> = lower_query.chars().collect();
    if query_chars.is_empty() || text.is_empty() {
        return Vec::new();
    }
    let text_chars: Vec<char> = text
        .chars()
        .map(|c| c.to_lowercase().next().unwrap_or(c))
        .collect();
    let q_len = query_chars.len();
    if text_chars.len() < q_len {
        return Vec::new();
    }
    let mut matches = Vec::new();
    let mut idx = 0usize;
    while idx + q_len <= text_chars.len() {
        if text_chars[idx..idx + q_len] == query_chars[..] {
            matches.push((idx, idx + q_len));
            idx += q_len;
        } else {
            idx += 1;
        }
    }
    matches
}

#[allow(clippy::too_many_arguments)]
fn draw_hunk_merge_buttons(
    frame: &mut Painter<'_, '_>,
    split_x: f32,
    body: Rect,
    row_y: f32,
    line_h: f32,
    hunk_index: usize,
    in_active_hunk: bool,
    small_font: f32,
    state: &ShellState,
    palette: &Palette,
    clip: Rect,
    output: &mut DrawOutput,
) {
    let btn_w = 18.0_f32;
    let btn_h = (line_h - 4.0).clamp(16.0, 20.0);
    let btn_y = row_y + (line_h - btn_h) * 0.5;

    // Place both merge buttons side-by-side just left of the center divider so
    // they never overlap multi-digit line numbers in the right gutter.
    let right_to_left = Rect::new(split_x - btn_w * 2.0 - 5.0, btn_y, btn_w, btn_h);
    let left_to_right = Rect::new(split_x - btn_w - 3.0, btn_y, btn_w, btn_h);
    let band = Rect::new(body.x, row_y, body.w, line_h * 2.0);
    let emphasized = in_active_hunk
        || hovered(state, band)
        || hovered(state, right_to_left)
        || hovered(state, left_to_right);

    for (rect, glyph, to_right) in [(right_to_left, "←", false), (left_to_right, "→", true)] {
        let is_hovered = hovered(state, rect);
        if is_hovered {
            frame.rect_clipped(rect, palette.accent, 4.0, clip);
            draw_outline(frame, rect, palette.accent, 4.0, clip);
        } else if emphasized {
            frame.rect_clipped(rect, palette.group_bg, 4.0, clip);
            draw_outline(frame, rect, palette.separator, 4.0, clip);
        }
        let fg = if is_hovered {
            WHITE
        } else if emphasized {
            palette.text_muted
        } else {
            palette.gutter_text
        };
        let gw = frame.measure(FontKind::Ui, small_font, glyph);
        let base = centered_baseline(frame, FontKind::Ui, small_font, rect);
        frame.text(
            FontKind::Ui,
            small_font,
            rect.x + (rect.w - gw) * 0.5,
            base,
            glyph,
            fg,
            clip,
        );
        push_clipped_hit(
            &mut output.hits,
            rect,
            clip,
            HitTarget::DiffApplyHunk {
                hunk_index,
                to_right,
            },
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_diff_find_bar(
    frame: &mut Painter<'_, '_>,
    bar: Rect,
    small_font: f32,
    match_count: usize,
    state: &ShellState,
    palette: &Palette,
    metrics: crate::ShellMetrics,
    output: &mut DrawOutput,
) {
    frame.rect_clipped(bar, palette.group_bg, 0.0, bar);
    frame.stroke(
        &[Stroke::Line(
            bar.x,
            bar.bottom() - 0.5,
            bar.right(),
            bar.bottom() - 0.5,
        )],
        1.0,
        palette.separator,
        bar,
    );

    let pad_x = metrics.scale(14.0);
    let input_h = metrics.scale(24.0);
    let input_y = bar.y + (bar.h - input_h) * 0.5;
    let input_w = (bar.w * 0.42).clamp(metrics.scale(180.0), metrics.scale(340.0));
    let input_rect = Rect::new(bar.x + pad_x, input_y, input_w, input_h);

    frame.rect_clipped(input_rect, palette.editor_bg, RADIUS_ROW, bar);
    draw_outline(
        frame,
        input_rect,
        if state.diff_find_focused {
            palette.accent
        } else {
            palette.separator
        },
        RADIUS_ROW,
        bar,
    );
    let base_y = centered_baseline(frame, FontKind::Ui, small_font, input_rect);
    let text_x = input_rect.x + metrics.scale(8.0);
    let text_clip = Rect::new(
        text_x,
        input_rect.y,
        (input_rect.w - metrics.scale(16.0)).max(0.0),
        input_rect.h,
    );
    if state.diff_find_query.is_empty() {
        frame.text(
            FontKind::Ui,
            small_font,
            text_x,
            base_y,
            "在对比内容中查找…",
            palette.text_dim,
            text_clip,
        );
    } else {
        frame.text(
            FontKind::Ui,
            small_font,
            text_x,
            base_y,
            &state.diff_find_query,
            palette.text,
            text_clip,
        );
    }
    if state.diff_find_focused {
        let q_w = frame.measure(FontKind::Ui, small_font, &state.diff_find_query);
        let cx = (text_x + q_w).clamp(text_clip.x, (text_clip.right() - 2.0).max(text_clip.x));
        let caret = Rect::new(cx, input_rect.y + 4.0, 1.6, (input_rect.h - 8.0).max(6.0));
        output.caret_rect = Some(caret);
        if state.caret_visible {
            frame.rect_clipped(caret, palette.caret, 0.8, text_clip);
        }
    }
    output.hits.push((input_rect, HitTarget::DiffOpenFind));

    // Match counter + prev/next/close buttons
    let mut x = input_rect.right() + metrics.scale(10.0);
    let count_label = if state.diff_find_query.is_empty() {
        String::new()
    } else if match_count == 0 {
        "无匹配".to_owned()
    } else {
        format!(
            "{} / {}",
            (state.diff_find_match_index % match_count) + 1,
            match_count
        )
    };
    if !count_label.is_empty() {
        let cw = frame.measure(FontKind::Ui, small_font, &count_label);
        frame.text(
            FontKind::Ui,
            small_font,
            x,
            centered_baseline(frame, FontKind::Ui, small_font, bar),
            &count_label,
            if match_count == 0 {
                palette.text_dim
            } else {
                palette.text_muted
            },
            bar,
        );
        x += cw + metrics.scale(10.0);
    }

    let btn_w = metrics.scale(24.0);
    for (label, target) in [
        ("↑", HitTarget::DiffFindStep(-1)),
        ("↓", HitTarget::DiffFindStep(1)),
        ("×", HitTarget::DiffCloseFind),
    ] {
        let btn = Rect::new(x, input_y, btn_w, input_h);
        draw_nav_button(
            frame, btn, label, target, small_font, state, palette, bar, output,
        );
        x = btn.right() + metrics.scale(4.0);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_diff_language_menu(
    frame: &mut Painter<'_, '_>,
    anchor: Rect,
    viewport: Rect,
    active_lang: &str,
    is_manual: bool,
    small_font: f32,
    state: &ShellState,
    palette: &Palette,
    metrics: crate::ShellMetrics,
    output: &mut DrawOutput,
) {
    let cols = 2usize;
    let rows = DIFF_LANGUAGE_CHOICES.len().div_ceil(cols);
    let cell_w = metrics.scale(116.0);
    let cell_h = metrics.scale(26.0);
    let pad = metrics.scale(6.0);
    let menu_w = cell_w * cols as f32 + pad * 2.0;
    let menu_h = cell_h * rows as f32 + pad * 2.0;
    let menu_x = anchor
        .x
        .min((viewport.right() - menu_w - 8.0).max(viewport.x + 8.0));
    let menu_y = anchor.bottom() + 4.0;
    let menu = Rect::new(menu_x, menu_y, menu_w, menu_h);

    output.overlay_hit_start = output.hits.len();
    frame.rect_clipped(menu, palette.editor_bg, 8.0, viewport);
    draw_outline(frame, menu, palette.separator, 8.0, viewport);

    for (idx, &(lang_id, label)) in DIFF_LANGUAGE_CHOICES.iter().enumerate() {
        let col = idx % cols;
        let row = idx / cols;
        let cell = Rect::new(
            menu.x + pad + col as f32 * cell_w,
            menu.y + pad + row as f32 * cell_h,
            cell_w - 2.0,
            cell_h - 2.0,
        );
        let selected = if lang_id == "auto" {
            !is_manual
        } else {
            is_manual && active_lang == lang_id
        };
        if selected {
            frame.rect_clipped(cell, palette.selected, RADIUS_ROW, menu);
        } else if hovered(state, cell) {
            frame.rect_clipped(cell, palette.hover, RADIUS_ROW, menu);
        }
        let base = centered_baseline(frame, FontKind::Ui, small_font, cell);
        frame.text(
            FontKind::Ui,
            small_font,
            cell.x + metrics.scale(8.0),
            base,
            label,
            if selected {
                palette.accent
            } else {
                palette.text
            },
            cell,
        );
        output
            .hits
            .push((cell, HitTarget::DiffSelectLanguage(lang_id)));
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_return_to_folder_btn(
    frame: &mut Painter<'_, '_>,
    toolbar: Rect,
    left_x: f32,
    small_font: f32,
    state: &ShellState,
    palette: &Palette,
    metrics: crate::ShellMetrics,
    output: &mut DrawOutput,
) -> f32 {
    let label = "← 返回目录";
    let tw = frame.measure(FontKind::Ui, small_font, label);
    let bw = tw + metrics.scale(12.0);
    let bh = metrics.scale(24.0);
    let btn = Rect::new(left_x, toolbar.y + (toolbar.h - bh) * 0.5, bw, bh);
    let is_hovered = hovered(state, btn);
    frame.rect_clipped(
        btn,
        if is_hovered {
            palette.hover
        } else {
            palette.group_bg
        },
        RADIUS_ROW,
        toolbar,
    );
    draw_outline(frame, btn, palette.accent, RADIUS_ROW, toolbar);
    let base = centered_baseline(frame, FontKind::Ui, small_font, btn);
    frame.text(
        FontKind::Ui,
        small_font,
        btn.x + metrics.scale(6.0),
        base,
        label,
        palette.accent,
        btn,
    );
    output.hits.push((btn, HitTarget::DiffReturnToFolder));
    btn.right() + metrics.scale(10.0)
}

#[allow(clippy::too_many_arguments)]
fn draw_folder_diff_tool(
    frame: &mut Painter<'_, '_>,
    layout: &Layout,
    model: &dyn UiModel,
    folder: FolderDiffSummaryView<'_>,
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

    // 1. Top folder-diff toolbar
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
    for (text, color) in [
        (format!("+{} 仅右侧", folder.only_right), dp.add_sign),
        (format!("-{} 仅左侧", folder.only_left), dp.del_sign),
        (format!("~{} 修改", folder.modified), dp.mod_accent),
        (format!("={} 相同", folder.equal), palette.text_dim),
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
    if folder.truncated {
        let note = "（文件过多，已截断至 5000）";
        frame.text(
            FontKind::Ui,
            small_font,
            left_x,
            base_y,
            note,
            palette.text_dim,
            toolbar,
        );
    }

    let mut right_x = toolbar.right() - pad_x;
    let btn_h = metrics.scale(24.0);
    let btn_y = toolbar.y + (toolbar.h - btn_h) * 0.5;
    let btn_gap = metrics.scale(5.0);
    for (label, active, target) in [
        ("清空", false, HitTarget::DiffClearAll),
        ("交换", false, HitTarget::DiffSwap),
        (
            "只看差异",
            summary.only_changes,
            HitTarget::DiffToggleOnlyChanges,
        ),
    ] {
        let tw = frame.measure(FontKind::Ui, small_font, label);
        let bw = tw + metrics.scale(12.0);
        if right_x - bw < left_x + metrics.scale(8.0) {
            break;
        }
        let btn = Rect::new(right_x - bw, btn_y, bw, btn_h);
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
        let b_base = centered_baseline(frame, FontKind::Ui, small_font, btn);
        frame.text(
            FontKind::Ui,
            small_font,
            btn.x + metrics.scale(6.0),
            b_base,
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

    // 2. Folder root header strip
    let header = Rect::new(viewport.x, toolbar.bottom(), viewport.w, pane_header_h);
    frame.rect_clipped(header, palette.group_bg, 0.0, header);
    let h_base = centered_baseline(frame, FontKind::Ui, small_font, header);
    let title = format!(
        "目录对比：{}  ↔  {}  ·  点击任意文件查看详细差异",
        folder.left_root, folder.right_root
    );
    draw_elided(
        frame,
        FontKind::Ui,
        small_font,
        header.x + pad_x,
        h_base,
        &title,
        (header.w - pad_x * 2.0).max(0.0),
        palette.text_muted,
        header,
    );
    frame.stroke(
        &[Stroke::Line(
            header.x,
            header.bottom() - 0.5,
            header.right(),
            header.bottom() - 0.5,
        )],
        1.0,
        palette.separator,
        viewport,
    );

    // 3. Scrollable file comparison list
    let body = Rect::new(
        viewport.x,
        header.bottom(),
        viewport.w,
        (viewport.bottom() - header.bottom()).max(0.0),
    );
    let mut visible_indices = Vec::with_capacity(folder.entry_count);
    for idx in 0..folder.entry_count {
        if let Some(entry) = model.diff_folder_entry(idx) {
            if !summary.only_changes || entry.status != FolderDiffStatus::Equal {
                visible_indices.push(idx);
            }
        }
    }

    let row_h = metrics.scale(28.0);
    let total_h = visible_indices.len() as f32 * row_h + metrics.scale(16.0);
    output.max_tool_scroll_y = (total_h - body.h).max(0.0);
    output.max_tool_scroll_x = 0.0;
    let scroll = state.tool_scroll_y.clamp(0.0, output.max_tool_scroll_y);

    if visible_indices.is_empty() {
        let msg = "两个目录内容完全一致";
        let mw = frame.measure(FontKind::Ui, metrics.ui_font_size, msg);
        let base = centered_baseline(frame, FontKind::Ui, metrics.ui_font_size, body);
        frame.text(
            FontKind::Ui,
            metrics.ui_font_size,
            (body.x + (body.w - mw) * 0.5).max(body.x + 12.0),
            base,
            msg,
            palette.text_dim,
            body,
        );
        return;
    }

    let first = (scroll / row_h).floor().max(0.0) as usize;
    let count = (body.h / row_h).ceil().max(1.0) as usize + 2;
    let last = (first + count).min(visible_indices.len());
    let mono_font = model.options().font_size.clamp(11, 16) as f32;

    frame.within(body, |frame| {
        for (vis_idx, &entry_idx) in visible_indices.iter().enumerate().take(last).skip(first) {
            let Some(entry) = model.diff_folder_entry(entry_idx) else {
                continue;
            };
            let y = body.y + vis_idx as f32 * row_h - scroll;
            let row_rect = Rect::new(body.x, y, body.w, row_h);
            let is_hovered = hovered(state, row_rect);

            let (badge, badge_color, row_tint) = match entry.status {
                FolderDiffStatus::OnlyRight => ("+", dp.add_sign, Some(dp.add_row_bg)),
                FolderDiffStatus::OnlyLeft => ("-", dp.del_sign, Some(dp.del_row_bg)),
                FolderDiffStatus::Modified => ("~", dp.mod_accent, None),
                FolderDiffStatus::Equal => ("=", palette.text_dim, None),
            };
            if is_hovered {
                frame.rect_clipped(row_rect, palette.hover, 0.0, body);
            } else if let Some(bg) = row_tint {
                frame.rect_clipped(row_rect, bg, 0.0, body);
            }
            frame.stroke(
                &[Stroke::Line(
                    row_rect.x,
                    row_rect.bottom() - 0.5,
                    row_rect.right(),
                    row_rect.bottom() - 0.5,
                )],
                1.0,
                mix(palette.separator, palette.editor_bg, 0.45),
                body,
            );

            let r_base = centered_baseline(frame, FontKind::Mono, mono_font, row_rect);
            frame.text(
                FontKind::Mono,
                mono_font,
                row_rect.x + pad_x,
                r_base,
                badge,
                badge_color,
                body,
            );

            let size_label = match (entry.left_size, entry.right_size) {
                (Some(l), Some(r)) if l == r => format_compact_bytes(l),
                (Some(l), Some(r)) => {
                    format!("{} → {}", format_compact_bytes(l), format_compact_bytes(r))
                }
                (Some(l), None) => format!("{} → —", format_compact_bytes(l)),
                (None, Some(r)) => format!("— → {}", format_compact_bytes(r)),
                (None, None) => String::new(),
            };
            let size_w = frame.measure(FontKind::Ui, small_font, &size_label);
            let size_x = (row_rect.right() - pad_x - size_w).max(row_rect.x + pad_x + 120.0);
            let path_x = row_rect.x + pad_x + metrics.scale(22.0);
            let path_max_w = (size_x - path_x - metrics.scale(16.0)).max(20.0);
            draw_elided(
                frame,
                FontKind::Mono,
                mono_font,
                path_x,
                r_base,
                entry.relative_path,
                path_max_w,
                if entry.status == FolderDiffStatus::Equal {
                    palette.text_muted
                } else {
                    palette.text
                },
                body,
            );
            let s_base = centered_baseline(frame, FontKind::Ui, small_font, row_rect);
            frame.text(
                FontKind::Ui,
                small_font,
                size_x,
                s_base,
                &size_label,
                palette.text_dim,
                body,
            );

            push_clipped_hit(
                &mut output.hits,
                row_rect,
                body,
                HitTarget::DiffOpenFolderEntry(entry.index),
            );
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn draw_image_diff_tool(
    frame: &mut Painter<'_, '_>,
    layout: &Layout,
    model: &dyn UiModel,
    img: DiffImageCompareView<'_>,
    state: &ShellState,
    palette: &Palette,
    output: &mut DrawOutput,
) {
    let viewport = layout.editor_viewport;
    let metrics = layout.metrics;
    let dp = diff_palette(palette);
    let toolbar_h = metrics.scale(TOOLBAR_HEIGHT);
    let pane_header_h = metrics.scale(PANE_HEADER_HEIGHT);
    let small_font = metrics.ui_font_small;

    // 1. Top image-diff toolbar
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

    if model.diff_can_return_to_folder() {
        left_x = draw_return_to_folder_btn(
            frame, toolbar, left_x, small_font, state, palette, metrics, output,
        );
    }

    let (status_text, status_color) = if img.left.is_some() && img.right.is_some() {
        if img.changed_pixels == 0 && img.dimensions_match {
            ("✓ 图片像素完全一致".to_owned(), dp.add_sign)
        } else if img.dimensions_match {
            (
                format!(
                    "差异像素 {:.2}%（{} / {} px）",
                    img.diff_percent, img.changed_pixels, img.total_pixels
                ),
                dp.mod_accent,
            )
        } else {
            (
                format!(
                    "尺寸不一致 · 差异像素 {:.2}%（{} px）",
                    img.diff_percent, img.changed_pixels
                ),
                dp.del_sign,
            )
        }
    } else {
        (
            "已载入一张图片，请拖入另一张图片进行对比".to_owned(),
            palette.text_muted,
        )
    };
    let sw = frame.measure(FontKind::Ui, small_font, &status_text);
    frame.text(
        FontKind::Ui,
        small_font,
        left_x,
        base_y,
        &status_text,
        status_color,
        toolbar,
    );
    left_x += sw + metrics.scale(12.0);

    let mut right_x = toolbar.right() - pad_x;
    let btn_h = metrics.scale(24.0);
    let btn_y = toolbar.y + (toolbar.h - btn_h) * 0.5;
    let btn_gap = metrics.scale(5.0);
    let buttons = [
        ("清空", false, HitTarget::DiffClearAll),
        ("交换", false, HitTarget::DiffSwap),
        (
            "像素差异",
            state.diff_image_mode == DiffImageMode::PixelDiff,
            HitTarget::DiffSetImageMode(DiffImageMode::PixelDiff),
        ),
        (
            "卷帘滑块",
            state.diff_image_mode == DiffImageMode::Slider,
            HitTarget::DiffSetImageMode(DiffImageMode::Slider),
        ),
        (
            "并排",
            state.diff_image_mode == DiffImageMode::SideBySide,
            HitTarget::DiffSetImageMode(DiffImageMode::SideBySide),
        ),
    ];
    for (label, active, target) in buttons {
        let tw = frame.measure(FontKind::Ui, small_font, label);
        let bw = tw + metrics.scale(12.0);
        if right_x - bw < left_x + metrics.scale(8.0) {
            break;
        }
        let btn = Rect::new(right_x - bw, btn_y, bw, btn_h);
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
        let b_base = centered_baseline(frame, FontKind::Ui, small_font, btn);
        frame.text(
            FontKind::Ui,
            small_font,
            btn.x + metrics.scale(6.0),
            b_base,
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

    // 2. Pane metadata header strip
    let header_y = toolbar.bottom();
    let split_x = (viewport.x + viewport.w * 0.5).floor();
    let left_hdr = Rect::new(
        viewport.x,
        header_y,
        (split_x - viewport.x).max(0.0),
        pane_header_h,
    );
    let right_hdr = Rect::new(
        split_x + 1.0,
        header_y,
        (viewport.right() - (split_x + 1.0)).max(0.0),
        pane_header_h,
    );
    draw_image_meta_header(
        frame,
        left_hdr,
        model.diff_pane_label(DiffPane::Left).unwrap_or("左侧图片"),
        img.left,
        small_font,
        palette,
        metrics,
    );
    draw_image_meta_header(
        frame,
        right_hdr,
        model.diff_pane_label(DiffPane::Right).unwrap_or("右侧图片"),
        img.right,
        small_font,
        palette,
        metrics,
    );
    frame.stroke(
        &[
            Stroke::Line(
                viewport.x,
                header_y + pane_header_h - 0.5,
                viewport.right(),
                header_y + pane_header_h - 0.5,
            ),
            Stroke::Line(
                split_x + 0.5,
                header_y,
                split_x + 0.5,
                header_y + pane_header_h,
            ),
        ],
        1.0,
        palette.separator,
        viewport,
    );

    // 3. Main image comparison canvas
    let body = Rect::new(
        viewport.x,
        header_y + pane_header_h,
        viewport.w,
        (viewport.bottom() - (header_y + pane_header_h)).max(0.0),
    );
    let pad = metrics.scale(16.0);
    let inner = body.inset(pad, pad);
    if inner.w <= 16.0 || inner.h <= 16.0 {
        return;
    }

    match state.diff_image_mode {
        DiffImageMode::SideBySide => {
            let half_w = ((inner.w - pad) * 0.5).max(1.0);
            let left_box = Rect::new(inner.x, inner.y, half_w, inner.h);
            let right_box = Rect::new(inner.x + half_w + pad, inner.y, half_w, inner.h);
            draw_image_pane_box(
                frame,
                left_box,
                img.left,
                "拖入左侧图片",
                small_font,
                palette,
            );
            draw_image_pane_box(
                frame,
                right_box,
                img.right,
                "拖入右侧图片",
                small_font,
                palette,
            );
        }
        DiffImageMode::Slider => {
            if let (Some(l), Some(r)) = (img.left, img.right) {
                let ref_w = l.width.max(r.width).max(1) as f32;
                let ref_h = l.height.max(r.height).max(1) as f32;
                let canvas = fit_aspect_rect(inner, ref_w, ref_h);
                output.diff_image_canvas_rect = canvas;
                draw_checkerboard(frame, canvas, palette);

                let cut_x =
                    (canvas.x + canvas.w * state.diff_image_slider.clamp(0.02, 0.98)).round();
                let left_clip =
                    Rect::new(canvas.x, canvas.y, (cut_x - canvas.x).max(0.0), canvas.h);
                let right_clip =
                    Rect::new(cut_x, canvas.y, (canvas.right() - cut_x).max(0.0), canvas.h);
                let l_rect = fit_aspect_rect(canvas, l.width as f32, l.height as f32);
                let r_rect = fit_aspect_rect(canvas, r.width as f32, r.height as f32);
                frame.pixels_scaled(l_rect, l.width, l.height, l.rgba, left_clip);
                frame.pixels_scaled(r_rect, r.width, r.height, r.rgba, right_clip);
                draw_outline(frame, canvas, palette.separator, 4.0, body);

                // Curtain divider line & circular grab handle
                frame.stroke(
                    &[Stroke::Line(cut_x, canvas.y, cut_x, canvas.bottom())],
                    2.0,
                    palette.accent,
                    body,
                );
                let handle = Rect::new(cut_x - 10.0, canvas.y + canvas.h * 0.5 - 14.0, 20.0, 28.0);
                frame.rect_clipped(handle, palette.accent, 10.0, body);
                let hw = frame.measure(FontKind::Ui, small_font, "⇔");
                let h_base = centered_baseline(frame, FontKind::Ui, small_font, handle);
                frame.text(
                    FontKind::Ui,
                    small_font,
                    handle.x + (handle.w - hw) * 0.5,
                    h_base,
                    "⇔",
                    WHITE,
                    handle,
                );
            } else {
                draw_image_pane_box(
                    frame,
                    inner,
                    img.left.or(img.right),
                    "请拖入两张图片以启用卷帘滑块对比",
                    small_font,
                    palette,
                );
            }
        }
        DiffImageMode::PixelDiff => {
            if let Some(diff_rgba) = img.diff_rgba {
                let canvas = fit_aspect_rect(
                    inner,
                    img.diff_width.max(1) as f32,
                    img.diff_height.max(1) as f32,
                );
                draw_checkerboard(frame, canvas, palette);
                frame.pixels_scaled(canvas, img.diff_width, img.diff_height, diff_rgba, canvas);
                draw_outline(frame, canvas, palette.separator, 4.0, body);
            } else {
                draw_image_pane_box(
                    frame,
                    inner,
                    img.left.or(img.right),
                    "请拖入两张图片以生成像素差异图",
                    small_font,
                    palette,
                );
            }
        }
    }
}

fn draw_image_meta_header(
    frame: &mut Painter<'_, '_>,
    rect: Rect,
    title: &str,
    pane: Option<DiffImagePaneView<'_>>,
    small_font: f32,
    palette: &Palette,
    metrics: crate::ShellMetrics,
) {
    frame.rect_clipped(rect, palette.group_bg, 0.0, rect);
    let label = if let Some(p) = pane {
        let size = format_compact_bytes(p.file_size);
        format!(
            "{title}  ·  {}×{}  ·  {}  ·  {size}",
            p.orig_width, p.orig_height, p.format_label
        )
    } else {
        format!("{title}  ·  未载入")
    };
    let base = centered_baseline(frame, FontKind::Ui, small_font, rect);
    draw_elided(
        frame,
        FontKind::Ui,
        small_font,
        rect.x + metrics.scale(10.0),
        base,
        &label,
        (rect.w - metrics.scale(20.0)).max(0.0),
        palette.text_muted,
        rect,
    );
}

fn draw_image_pane_box(
    frame: &mut Painter<'_, '_>,
    box_rect: Rect,
    pane: Option<DiffImagePaneView<'_>>,
    empty_hint: &str,
    small_font: f32,
    palette: &Palette,
) {
    frame.rect_clipped(box_rect, palette.block_alt_bg, 6.0, box_rect);
    draw_outline(frame, box_rect, palette.separator, 6.0, box_rect);
    let Some(p) = pane else {
        let w = frame.measure(FontKind::Ui, small_font, empty_hint);
        let base = centered_baseline(frame, FontKind::Ui, small_font, box_rect);
        frame.text(
            FontKind::Ui,
            small_font,
            (box_rect.x + (box_rect.w - w) * 0.5).max(box_rect.x + 8.0),
            base,
            empty_hint,
            palette.text_dim,
            box_rect,
        );
        return;
    };
    let inner = box_rect.inset(10.0, 10.0);
    let target = fit_aspect_rect(inner, p.width.max(1) as f32, p.height.max(1) as f32);
    draw_checkerboard(frame, target, palette);
    frame.pixels_scaled(target, p.width, p.height, p.rgba, target);
    draw_outline(frame, target, palette.separator, 2.0, box_rect);
}

fn fit_aspect_rect(bounds: Rect, src_w: f32, src_h: f32) -> Rect {
    if bounds.w <= 0.0 || bounds.h <= 0.0 || src_w <= 0.0 || src_h <= 0.0 {
        return bounds;
    }
    let scale = (bounds.w / src_w).min(bounds.h / src_h).min(1.0);
    let w = (src_w * scale).max(1.0);
    let h = (src_h * scale).max(1.0);
    Rect::new(
        bounds.x + (bounds.w - w) * 0.5,
        bounds.y + (bounds.h - h) * 0.5,
        w,
        h,
    )
}

fn draw_checkerboard(frame: &mut Painter<'_, '_>, rect: Rect, palette: &Palette) {
    let c1 = if palette.dark {
        Color::hex(0x22252C)
    } else {
        Color::hex(0xE8E8E8)
    };
    let c2 = if palette.dark {
        Color::hex(0x2B2F38)
    } else {
        Color::hex(0xF6F6F6)
    };
    frame.rect_clipped(rect, c1, 0.0, rect);
    let cell = 12.0_f32;
    let mut y = rect.y;
    let mut row = 0usize;
    while y < rect.bottom() {
        let mut x = rect.x + if row.is_multiple_of(2) { 0.0 } else { cell };
        while x < rect.right() {
            frame.rect_clipped(Rect::new(x, y, cell, cell), c2, 0.0, rect);
            x += cell * 2.0;
        }
        y += cell;
        row += 1;
    }
}

fn format_compact_bytes(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.2} MB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

fn diff_palette(palette: &Palette) -> DiffPalette {
    let base = palette.editor_bg;
    if palette.dark {
        // VS Code / GitHub dark style: calm ~11% row tint + high-contrast ~42% word pill.
        DiffPalette {
            add_row_bg: mix(Color::hex(0x2EA043), base, 0.11),
            add_gutter_bg: mix(Color::hex(0x2EA043), base, 0.18),
            add_word_bg: mix(Color::hex(0x3FB950), base, 0.42),
            add_word_border: mix(Color::hex(0x56D364), base, 0.56),
            add_bar: Color::hex(0x2EA043),
            add_sign: Color::hex(0x56D364),
            del_row_bg: mix(Color::hex(0xF85149), base, 0.12),
            del_gutter_bg: mix(Color::hex(0xF85149), base, 0.19),
            del_word_bg: mix(Color::hex(0xF85149), base, 0.44),
            del_word_border: mix(Color::hex(0xFF7B72), base, 0.58),
            del_bar: Color::hex(0xF85149),
            del_sign: Color::hex(0xFF7B72),
            mod_accent: Color::hex(0xE3B341),
            filler_bg: mix(WHITE, base, 0.025),
            filler_hatch: mix(WHITE, base, 0.065),
            hunk_edge: mix(WHITE, base, 0.08),
            ruler_bg: mix(BLACK, base, 0.18),
            ruler_viewport: mix(WHITE, base, 0.22),
        }
    } else {
        // VS Code / GitHub light style: soft ~9% row tint + crisp ~34% word pill.
        DiffPalette {
            add_row_bg: mix(Color::hex(0x22C55E), base, 0.09),
            add_gutter_bg: mix(Color::hex(0x22C55E), base, 0.16),
            add_word_bg: mix(Color::hex(0x22C55E), base, 0.34),
            add_word_border: mix(Color::hex(0x16A34A), base, 0.48),
            add_bar: Color::hex(0x16A34A),
            add_sign: Color::hex(0x15803D),
            del_row_bg: mix(Color::hex(0xEF4444), base, 0.09),
            del_gutter_bg: mix(Color::hex(0xEF4444), base, 0.16),
            del_word_bg: mix(Color::hex(0xEF4444), base, 0.32),
            del_word_border: mix(Color::hex(0xDC2626), base, 0.48),
            del_bar: Color::hex(0xDC2626),
            del_sign: Color::hex(0xB91C1C),
            mod_accent: Color::hex(0xD97706),
            filler_bg: mix(BLACK, base, 0.025),
            filler_hatch: mix(BLACK, base, 0.07),
            hunk_edge: mix(BLACK, base, 0.07),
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
