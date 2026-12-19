// SPDX-License-Identifier: GPL-3.0-or-later

//! Unified single-column text diff renderer.

use crate::backend::{FontKind, Painter, Stroke};
use crate::layout::RADIUS_ROW;
use crate::theme::Palette;
use crate::{DiffPane, DiffPaneSelection, DiffRowKind, HitTarget, Rect, ShellState, UiModel};
use wisp_syntax::{highlight_line, start_state, Language, LineState, MAX_LINE_CHARS};

use super::super::super::common::{centered_baseline, draw_outline, hovered, push_clipped_hit};
use super::super::super::DrawOutput;
use super::text::{
    count_case_insensitive_matches, draw_collapsed_banner, draw_diff_text_body, draw_empty_hint,
    draw_empty_pane_caret, draw_horizontal_scrollbar, draw_hunk_edges, draw_overview_ruler,
    measure_line_width, wrapped_line_count,
};
use super::{CellTone, DiffPalette};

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
pub(super) fn draw_unified_diff(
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
