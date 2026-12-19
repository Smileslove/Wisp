// SPDX-License-Identifier: GPL-3.0-or-later

//! Side-by-side (split) text diff renderer.

use crate::backend::{FontKind, Painter, Stroke};
use crate::theme::Palette;
use crate::{DiffPane, DiffPaneSelection, DiffRowKind, HitTarget, Rect, ShellState, UiModel};
use wisp_syntax::{highlight_line, start_state, Language, LineState, MAX_LINE_CHARS};

use super::super::super::common::{centered_baseline, hovered, push_clipped_hit};
use super::super::super::DrawOutput;
use super::text::{
    count_case_insensitive_matches, draw_collapsed_banner, draw_diagonal_hatch,
    draw_diff_text_body, draw_empty_hint, draw_empty_pane_caret, draw_horizontal_scrollbar,
    draw_hunk_edges, draw_hunk_merge_buttons, draw_overview_ruler, draw_pane_header,
    is_diff_changed, measure_line_width, wrapped_line_count,
};
use super::{CellTone, DiffPalette};

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_split_diff(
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
