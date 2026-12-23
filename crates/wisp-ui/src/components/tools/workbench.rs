// SPDX-License-Identifier: GPL-3.0-or-later

//! Shared dual-pane input/output workbench painting helpers for standalone
//! developer tools (Text Workbench, Codec & Hash, and future tools).

use crate::backend::{FontKind, Painter};
use crate::components::common::{
    centered_baseline, draw_elided, draw_outline, hovered, single_line,
};
use crate::components::DrawOutput;
use crate::layout::{Layout, RADIUS_ROW};
use crate::theme::Palette;
use crate::{
    DiffPaneSelection, HitTarget, Rect, RegexHighlightView, ShellState, TextLines, TextPosition,
    UiModel,
};

const GUTTER_WIDTH: f32 = 38.0;
const ROW_HEIGHT: f32 = 22.0;

/// Draw a compact pill button inside a tool toolbar and return its right edge.
pub(super) fn draw_tool_pill(
    frame: &mut Painter<'_, '_>,
    x: f32,
    y: f32,
    h: f32,
    label: &str,
    active: bool,
    target: HitTarget,
    clip: Rect,
    layout: &Layout,
    state: &ShellState,
    palette: &Palette,
    output: &mut DrawOutput,
) -> f32 {
    let metrics = layout.metrics;
    let font_size = metrics.ui_font_small;
    let pad_x = metrics.scale(9.0);
    let text_w = frame.measure(FontKind::Ui, font_size, label);
    let rect = Rect::new(x, y, text_w + pad_x * 2.0, h);
    if rect.right() > clip.right() {
        return x;
    }
    let is_hovered = hovered(state, rect.intersect(clip));
    let bg = if active {
        palette.selected
    } else if is_hovered {
        palette.hover
    } else {
        palette.group_bg
    };
    let fg = if active {
        palette.accent
    } else if is_hovered {
        palette.text
    } else {
        palette.text_muted
    };
    let border = if active {
        palette.accent
    } else {
        palette.border
    };
    let radius = metrics.scale(5.0);
    frame.rect_clipped(rect, bg, radius, clip);
    draw_outline(frame, rect, border, radius, clip);
    let baseline = centered_baseline(frame, FontKind::Ui, font_size, rect);
    frame.text(
        FontKind::Ui,
        font_size,
        rect.x + pad_x,
        baseline,
        label,
        fg,
        clip,
    );
    output.hits.push((rect.intersect(clip), target));
    rect.right()
}

/// Draw a right-aligned mini button inside a pane header and return its left edge.
pub(super) fn draw_header_btn_right(
    frame: &mut Painter<'_, '_>,
    right_x: f32,
    y: f32,
    h: f32,
    label: &str,
    target: HitTarget,
    clip: Rect,
    layout: &Layout,
    state: &ShellState,
    palette: &Palette,
    output: &mut DrawOutput,
) -> f32 {
    let metrics = layout.metrics;
    let font_size = metrics.ui_font_small;
    let pad_x = metrics.scale(8.0);
    let text_w = frame.measure(FontKind::Ui, font_size, label);
    let w = text_w + pad_x * 2.0;
    let rect = Rect::new(right_x - w, y, w, h);
    if rect.x < clip.x {
        return right_x;
    }
    let is_hovered = hovered(state, rect.intersect(clip));
    if is_hovered {
        frame.rect_clipped(rect, palette.hover, metrics.scale(RADIUS_ROW), clip);
    }
    let fg = if is_hovered {
        palette.text
    } else {
        palette.text_muted
    };
    let baseline = centered_baseline(frame, FontKind::Ui, font_size, rect);
    frame.text(
        FontKind::Ui,
        font_size,
        rect.x + pad_x,
        baseline,
        label,
        fg,
        clip,
    );
    output.hits.push((rect.intersect(clip), target));
    rect.x
}

/// Parameters for rendering the shared dual-pane input/output body.
pub(super) struct DualPaneBody<'a> {
    pub(super) body: Rect,
    pub(super) left_title: &'a str,
    pub(super) left_stats: &'a str,
    pub(super) left_placeholder: &'a str,
    pub(super) left_lines: Option<&'a dyn TextLines>,
    pub(super) left_selection: DiffPaneSelection,
    pub(super) left_focused: bool,
    pub(super) left_highlights: &'a [RegexHighlightView],
    pub(super) left_paste_target: HitTarget,
    pub(super) left_clear_target: HitTarget,
    pub(super) right_title: &'a str,
    pub(super) right_stats: &'a str,
    pub(super) right_placeholder: &'a str,
    pub(super) right_error: Option<&'a str>,
    pub(super) right_copy_target: HitTarget,
    pub(super) right_extra_btn: Option<(&'a str, HitTarget)>,
    pub(super) right_output_count: usize,
    pub(super) right_output_line: &'a dyn Fn(usize) -> Option<&'a str>,
    pub(super) right_hashes: Option<[(&'static str, &'a str); 4]>,
    pub(super) hash_copy_target: Option<&'a dyn Fn(u8) -> HitTarget>,
}

/// Paint a split dual-pane workbench: editable left input pane + live right output pane.
pub(super) fn draw_dual_pane_body(
    frame: &mut Painter<'_, '_>,
    layout: &Layout,
    model: &dyn UiModel,
    state: &ShellState,
    palette: &Palette,
    output: &mut DrawOutput,
    params: DualPaneBody<'_>,
) {
    let metrics = layout.metrics;
    let body = params.body;
    if body.w <= 40.0 || body.h <= 40.0 {
        return;
    }

    let header_h = metrics.scale(30.0);
    let half_w = (body.w * 0.5).floor();
    let left_pane = Rect::new(body.x, body.y, half_w, body.h);
    let right_pane = Rect::new(body.x + half_w, body.y, (body.w - half_w).max(0.0), body.h);

    // Center divider between left and right panes.
    frame.rect(Rect::new(right_pane.x, body.y, 1.0, body.h), palette.border);

    // Left pane header
    let left_header = Rect::new(left_pane.x, left_pane.y, left_pane.w, header_h);
    frame.rect(left_header, palette.group_bg);
    frame.rect(
        Rect::new(
            left_header.x,
            left_header.bottom() - 1.0,
            left_header.w,
            1.0,
        ),
        palette.border,
    );
    let btn_h = metrics.scale(22.0);
    let btn_y = left_header.y + (header_h - btn_h) * 0.5;
    let mut left_btn_right = left_header.right() - metrics.scale(8.0);
    left_btn_right = draw_header_btn_right(
        frame,
        left_btn_right,
        btn_y,
        btn_h,
        "清空",
        params.left_clear_target,
        left_header,
        layout,
        state,
        palette,
        output,
    ) - metrics.scale(4.0);
    left_btn_right = draw_header_btn_right(
        frame,
        left_btn_right,
        btn_y,
        btn_h,
        "粘贴",
        params.left_paste_target,
        left_header,
        layout,
        state,
        palette,
        output,
    ) - metrics.scale(8.0);

    let title_x = left_header.x + metrics.scale(12.0);
    let header_baseline =
        centered_baseline(frame, FontKind::Ui, metrics.ui_font_small, left_header);
    let title_w = frame.measure(FontKind::Ui, metrics.ui_font_small, params.left_title);
    frame.text(
        FontKind::Ui,
        metrics.ui_font_small,
        title_x,
        header_baseline,
        params.left_title,
        palette.text,
        left_header,
    );
    let stats_x = title_x + title_w + metrics.scale(10.0);
    if left_btn_right > stats_x + 20.0 {
        draw_elided(
            frame,
            FontKind::Ui,
            metrics.ui_font_small,
            stats_x,
            header_baseline,
            params.left_stats,
            left_btn_right - stats_x,
            palette.text_muted,
            left_header,
        );
    }

    // Right pane header
    let right_header = Rect::new(
        right_pane.x + 1.0,
        right_pane.y,
        (right_pane.w - 1.0).max(0.0),
        header_h,
    );
    frame.rect(right_header, palette.group_bg);
    frame.rect(
        Rect::new(
            right_header.x,
            right_header.bottom() - 1.0,
            right_header.w,
            1.0,
        ),
        palette.border,
    );
    let mut right_btn_right = right_header.right() - metrics.scale(8.0);
    right_btn_right = draw_header_btn_right(
        frame,
        right_btn_right,
        btn_y,
        btn_h,
        "复制结果",
        params.right_copy_target,
        right_header,
        layout,
        state,
        palette,
        output,
    ) - metrics.scale(4.0);
    if let Some((extra_label, extra_target)) = params.right_extra_btn {
        right_btn_right = draw_header_btn_right(
            frame,
            right_btn_right,
            btn_y,
            btn_h,
            extra_label,
            extra_target,
            right_header,
            layout,
            state,
            palette,
            output,
        ) - metrics.scale(8.0);
    }
    let r_title_x = right_header.x + metrics.scale(12.0);
    let r_title_w = frame.measure(FontKind::Ui, metrics.ui_font_small, params.right_title);
    frame.text(
        FontKind::Ui,
        metrics.ui_font_small,
        r_title_x,
        header_baseline,
        params.right_title,
        palette.text,
        right_header,
    );
    let r_stats_x = r_title_x + r_title_w + metrics.scale(10.0);
    if right_btn_right > r_stats_x + 20.0 {
        draw_elided(
            frame,
            FontKind::Ui,
            metrics.ui_font_small,
            r_stats_x,
            header_baseline,
            params.right_stats,
            right_btn_right - r_stats_x,
            palette.text_muted,
            right_header,
        );
    }

    let left_viewport = Rect::new(
        left_pane.x,
        left_header.bottom(),
        left_pane.w,
        (left_pane.h - header_h).max(0.0),
    );
    let right_viewport = Rect::new(
        right_pane.x + 1.0,
        right_header.bottom(),
        (right_pane.w - 1.0).max(0.0),
        (right_pane.h - header_h).max(0.0),
    );

    let options = model.options();
    let mono_font = options.clamped_font_size() as f32;
    let row_h = (mono_font * options.line_height_ratio())
        .round()
        .max(metrics.scale(ROW_HEIGHT));
    let gutter_w = metrics
        .scale(GUTTER_WIDTH)
        .max((GUTTER_WIDTH * mono_font / 14.0).round());
    let left_count = params.left_lines.map_or(1, TextLines::line_count).max(1);
    let right_count = params.right_output_count.max(1);
    let total_rows = left_count.max(right_count);
    let content_h = total_rows as f32 * row_h + metrics.scale(24.0);
    output.max_tool_scroll_y = (content_h - left_viewport.h).max(0.0);
    let scroll_y = state.tool_scroll_y.clamp(0.0, output.max_tool_scroll_y);

    // Draw editable left input pane
    draw_editable_input_pane(
        frame,
        left_viewport,
        gutter_w,
        row_h,
        mono_font,
        scroll_y,
        params.left_lines,
        params.left_selection,
        params.left_focused,
        params.left_highlights,
        params.left_placeholder,
        state,
        palette,
        output,
    );

    // Draw right output pane (hashes cards, error banner, or live mono text)
    if let Some(hashes) = params.right_hashes {
        draw_hash_cards(
            frame,
            right_viewport,
            hashes,
            params.hash_copy_target,
            layout,
            state,
            palette,
            output,
        );
    } else if let Some(err) = params.right_error {
        let pad = metrics.scale(14.0);
        let box_rect = Rect::new(
            right_viewport.x + pad,
            right_viewport.y + pad,
            (right_viewport.w - pad * 2.0).max(0.0),
            metrics.scale(48.0),
        );
        frame.rect_clipped(
            box_rect,
            palette.group_bg,
            metrics.scale(6.0),
            right_viewport,
        );
        draw_outline(
            frame,
            box_rect,
            palette.error,
            metrics.scale(6.0),
            right_viewport,
        );
        let baseline = centered_baseline(frame, FontKind::Ui, metrics.ui_font_small, box_rect);
        draw_elided(
            frame,
            FontKind::Ui,
            metrics.ui_font_small,
            box_rect.x + metrics.scale(12.0),
            baseline,
            err,
            (box_rect.w - metrics.scale(24.0)).max(0.0),
            palette.error,
            right_viewport,
        );
    } else {
        draw_readonly_output_pane(
            frame,
            right_viewport,
            gutter_w,
            row_h,
            mono_font,
            scroll_y,
            params.right_output_count,
            params.right_output_line,
            params.right_placeholder,
            palette,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_editable_input_pane(
    frame: &mut Painter<'_, '_>,
    viewport: Rect,
    gutter_w: f32,
    row_h: f32,
    mono_font: f32,
    scroll_y: f32,
    lines: Option<&dyn TextLines>,
    selection: DiffPaneSelection,
    left_focused: bool,
    highlights: &[RegexHighlightView],
    placeholder: &str,
    state: &ShellState,
    palette: &Palette,
    output: &mut DrawOutput,
) {
    let line_count = lines.map_or(1, TextLines::line_count).max(1);
    let text_x = viewport.x + gutter_w + 10.0;
    let text_clip = Rect::new(
        text_x,
        viewport.y,
        (viewport.right() - text_x - 8.0).max(0.0),
        viewport.h,
    );

    // Gutter background
    frame.rect_clipped(
        Rect::new(viewport.x, viewport.y, gutter_w, viewport.h),
        palette.group_bg,
        0.0,
        viewport,
    );
    frame.rect_clipped(
        Rect::new(viewport.x + gutter_w, viewport.y, 1.0, viewport.h),
        palette.border,
        0.0,
        viewport,
    );

    let can_show_caret = left_focused
        && !state.settings_is_open()
        && !state.language_menu_is_open()
        && !state.search_focused;
    let (sel_start, sel_end) = ordered_selection(selection);
    let has_selection = sel_start != sel_end;
    let is_multiline_sel = has_selection && sel_start.line != sel_end.line;

    let first_visible = ((scroll_y / row_h).floor() as usize).min(line_count.saturating_sub(1));
    let visible_rows = (viewport.h / row_h).ceil() as usize + 2;
    let last_visible = (first_visible + visible_rows).min(line_count);

    // Empty-input placeholder
    let is_empty = line_count == 1
        && lines
            .and_then(|l| l.line(0))
            .is_none_or(|cow| cow.is_empty());
    if is_empty && !placeholder.is_empty() {
        let first_row = Rect::new(viewport.x, viewport.y - scroll_y, viewport.w, row_h);
        let baseline = centered_baseline(frame, FontKind::Mono, mono_font, first_row);
        draw_elided(
            frame,
            FontKind::Ui,
            mono_font.min(13.0),
            text_x,
            baseline,
            placeholder,
            text_clip.w,
            palette.text_muted,
            text_clip,
        );
    }

    for line_idx in first_visible..last_visible {
        let row_y = viewport.y + line_idx as f32 * row_h - scroll_y;
        let row = Rect::new(viewport.x, row_y, viewport.w, row_h);
        let text_cow = lines.and_then(|l| l.line(line_idx));
        let text_str = text_cow.as_deref().unwrap_or("");
        let clean = single_line(text_str);
        let clean_str = clean.as_ref();

        if can_show_caret && !has_selection && selection.caret.line == line_idx {
            frame.rect_clipped(
                Rect::new(
                    viewport.x + gutter_w + 1.0,
                    row_y,
                    (viewport.w - gutter_w - 1.0).max(0.0),
                    row_h,
                ),
                palette.current_line,
                0.0,
                viewport,
            );
        }

        let baseline = centered_baseline(frame, FontKind::Mono, mono_font, row);
        let num = (line_idx + 1).to_string();
        let num_w = frame.measure(FontKind::Mono, (mono_font - 1.0).max(10.0), &num);
        frame.text(
            FontKind::Mono,
            (mono_font - 1.0).max(10.0),
            viewport.x + gutter_w - num_w - 8.0,
            baseline,
            &num,
            palette.text_muted,
            viewport,
        );

        // Regex / inline match highlights (painted under selection & text)
        if !highlights.is_empty() {
            let first = highlights.partition_point(|s| s.line < line_idx);
            if first < highlights.len() && highlights[first].line == line_idx {
                let line_chars = clean_str.chars().count();
                for span in &highlights[first..] {
                    if span.line != line_idx {
                        break;
                    }
                    let sc = span.start_col.min(line_chars);
                    let ec = span.end_col.min(line_chars);
                    if ec > sc {
                        let start_x = text_x + measure_prefix(frame, mono_font, clean_str, sc);
                        let end_x = (text_x + measure_prefix(frame, mono_font, clean_str, ec))
                            .max(start_x + 4.0);
                        frame.rect_clipped(
                            Rect::new(
                                start_x,
                                row_y + 1.0,
                                (end_x - start_x).max(0.0),
                                (row_h - 2.0).max(2.0),
                            ),
                            palette.selected,
                            3.0,
                            text_clip,
                        );
                    }
                }
            }
        }

        // Selection highlight
        if has_selection && line_idx >= sel_start.line && line_idx <= sel_end.line {
            let line_chars = clean_str.chars().count();
            let start_col = if line_idx == sel_start.line {
                sel_start.column.min(line_chars)
            } else {
                0
            };
            let end_col = if line_idx == sel_end.line {
                sel_end.column.min(line_chars)
            } else {
                line_chars
            };
            let skip = is_multiline_sel && line_idx == sel_end.line && sel_end.column == 0;
            if !skip {
                let start_x = if is_multiline_sel && line_idx > sel_start.line {
                    text_clip.x
                } else {
                    text_x + measure_prefix(frame, mono_font, clean_str, start_col)
                };
                let end_x = if line_idx < sel_end.line {
                    text_clip.right()
                } else {
                    (text_x + measure_prefix(frame, mono_font, clean_str, end_col))
                        .max(start_x + 4.0)
                };
                frame.rect_clipped(
                    Rect::new(start_x, row_y, (end_x - start_x).max(0.0), row_h),
                    palette.selection,
                    if is_multiline_sel { 0.0 } else { 2.5 },
                    text_clip,
                );
            }
        }

        if !clean_str.is_empty() {
            frame.text(
                FontKind::Mono,
                mono_font,
                text_x,
                baseline,
                clean_str,
                palette.text,
                text_clip,
            );
        }

        // Caret
        if can_show_caret && selection.caret.line == line_idx {
            let caret_x =
                text_x + measure_prefix(frame, mono_font, clean_str, selection.caret.column);
            let caret_rect = Rect::new(caret_x, row_y + 2.0, 1.5, (row_h - 4.0).max(10.0));
            output.caret_rect = Some(caret_rect);
            if state.caret_visible {
                frame.rect_clipped(caret_rect, palette.accent, 0.0, text_clip);
            }
        }

        // Click hit region for this row
        let clicked_col = state
            .pointer
            .filter(|&(px, py)| row.intersect(viewport).contains(px, py))
            .map(|(px, _)| hit_column(frame, mono_font, clean_str, (px - text_x).max(0.0)))
            .unwrap_or_else(|| clean_str.chars().count());
        output.hits.push((
            row.intersect(viewport),
            HitTarget::ToolInputPosition {
                line: line_idx,
                column: clicked_col,
            },
        ));
    }

    // Empty trailing click area focuses end of input
    let used_h = line_count as f32 * row_h - scroll_y;
    if used_h < viewport.h {
        let trailing = Rect::new(
            viewport.x,
            (viewport.y + used_h).max(viewport.y),
            viewport.w,
            (viewport.h - used_h.max(0.0)).max(0.0),
        );
        let last_line = line_count.saturating_sub(1);
        let last_col = lines
            .and_then(|l| l.line(last_line))
            .map_or(0, |s| single_line(&s).chars().count());
        output.hits.push((
            trailing,
            HitTarget::ToolInputPosition {
                line: last_line,
                column: last_col,
            },
        ));
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_readonly_output_pane<'a>(
    frame: &mut Painter<'_, '_>,
    viewport: Rect,
    gutter_w: f32,
    row_h: f32,
    mono_font: f32,
    scroll_y: f32,
    line_count: usize,
    get_line: &'a dyn Fn(usize) -> Option<&'a str>,
    placeholder: &str,
    palette: &Palette,
) {
    let text_x = viewport.x + gutter_w + 10.0;
    let text_clip = Rect::new(
        text_x,
        viewport.y,
        (viewport.right() - text_x - 8.0).max(0.0),
        viewport.h,
    );

    frame.rect_clipped(
        Rect::new(viewport.x, viewport.y, gutter_w, viewport.h),
        palette.group_bg,
        0.0,
        viewport,
    );
    frame.rect_clipped(
        Rect::new(viewport.x + gutter_w, viewport.y, 1.0, viewport.h),
        palette.border,
        0.0,
        viewport,
    );

    let is_empty = line_count == 0 || (line_count == 1 && get_line(0).is_none_or(str::is_empty));
    if is_empty {
        if !placeholder.is_empty() {
            let first_row = Rect::new(viewport.x, viewport.y, viewport.w, row_h);
            let baseline = centered_baseline(frame, FontKind::Mono, mono_font, first_row);
            draw_elided(
                frame,
                FontKind::Ui,
                mono_font.min(13.0),
                text_x,
                baseline,
                placeholder,
                text_clip.w,
                palette.text_muted,
                text_clip,
            );
        }
        return;
    }

    let first_visible = ((scroll_y / row_h).floor() as usize).min(line_count.saturating_sub(1));
    let visible_rows = (viewport.h / row_h).ceil() as usize + 2;
    let last_visible = (first_visible + visible_rows).min(line_count);

    for line_idx in first_visible..last_visible {
        let row_y = viewport.y + line_idx as f32 * row_h - scroll_y;
        let row = Rect::new(viewport.x, row_y, viewport.w, row_h);
        let baseline = centered_baseline(frame, FontKind::Mono, mono_font, row);
        let num = (line_idx + 1).to_string();
        let num_w = frame.measure(FontKind::Mono, (mono_font - 1.0).max(10.0), &num);
        frame.text(
            FontKind::Mono,
            (mono_font - 1.0).max(10.0),
            viewport.x + gutter_w - num_w - 8.0,
            baseline,
            &num,
            palette.text_muted,
            viewport,
        );
        if let Some(line) = get_line(line_idx) {
            if !line.is_empty() {
                frame.text(
                    FontKind::Mono,
                    mono_font,
                    text_x,
                    baseline,
                    line,
                    palette.text,
                    text_clip,
                );
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_hash_cards<'a>(
    frame: &mut Painter<'_, '_>,
    viewport: Rect,
    hashes: [(&'static str, &'a str); 4],
    copy_target: Option<&'a dyn Fn(u8) -> HitTarget>,
    layout: &Layout,
    state: &ShellState,
    palette: &Palette,
    output: &mut DrawOutput,
) {
    let metrics = layout.metrics;
    let pad = metrics.scale(14.0);
    let gap = metrics.scale(10.0);
    let card_h = metrics.scale(62.0);
    let radius = metrics.scale(8.0);
    let mut y = viewport.y + pad;

    for (idx, (name, value)) in hashes.into_iter().enumerate() {
        let card = Rect::new(
            viewport.x + pad,
            y,
            (viewport.w - pad * 2.0).max(0.0),
            card_h,
        );
        frame.rect_clipped(card, palette.group_bg, radius, viewport);
        draw_outline(frame, card, palette.border, radius, viewport);

        let top_row = Rect::new(
            card.x + metrics.scale(12.0),
            card.y + metrics.scale(6.0),
            (card.w - metrics.scale(24.0)).max(0.0),
            metrics.scale(22.0),
        );
        let top_base = centered_baseline(frame, FontKind::Ui, metrics.ui_font_small, top_row);
        frame.text(
            FontKind::Ui,
            metrics.ui_font_small,
            top_row.x,
            top_base,
            name,
            palette.accent,
            viewport,
        );
        if let Some(mk_target) = copy_target {
            draw_header_btn_right(
                frame,
                top_row.right(),
                top_row.y,
                top_row.h,
                "复制",
                mk_target(idx as u8),
                viewport,
                layout,
                state,
                palette,
                output,
            );
        }

        let val_row = Rect::new(
            card.x + metrics.scale(12.0),
            card.y + metrics.scale(30.0),
            (card.w - metrics.scale(24.0)).max(0.0),
            metrics.scale(24.0),
        );
        let val_base = centered_baseline(frame, FontKind::Mono, metrics.ui_font_small, val_row);
        draw_elided(
            frame,
            FontKind::Mono,
            metrics.ui_font_small,
            val_row.x,
            val_base,
            value,
            val_row.w,
            palette.text,
            viewport,
        );
        y += card_h + gap;
    }
}

fn ordered_selection(sel: DiffPaneSelection) -> (TextPosition, TextPosition) {
    if (sel.anchor.line, sel.anchor.column) <= (sel.caret.line, sel.caret.column) {
        (sel.anchor, sel.caret)
    } else {
        (sel.caret, sel.anchor)
    }
}

fn measure_prefix(frame: &mut Painter<'_, '_>, font_size: f32, line: &str, col: usize) -> f32 {
    if col == 0 || line.is_empty() {
        return 0.0;
    }
    let byte_end = line
        .char_indices()
        .nth(col)
        .map_or(line.len(), |(idx, _)| idx);
    frame.measure(FontKind::Mono, font_size, &line[..byte_end])
}

fn hit_column(frame: &mut Painter<'_, '_>, font_size: f32, line: &str, rel_x: f32) -> usize {
    if rel_x <= 0.0 || line.is_empty() {
        return 0;
    }
    let ends: Vec<usize> = line.char_indices().map(|(i, c)| i + c.len_utf8()).collect();
    let total = ends.len();
    if total == 0 {
        return 0;
    }
    // Binary-search the first prefix whose width reaches `rel_x` in O(log L) measurements.
    let mut lo = 0usize;
    let mut hi = total;
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        let w = frame.measure(FontKind::Mono, font_size, &line[..ends[mid]]);
        if w < rel_x {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    if lo >= total {
        return total;
    }
    let prev_w = if lo == 0 {
        0.0
    } else {
        frame.measure(FontKind::Mono, font_size, &line[..ends[lo - 1]])
    };
    let next_w = frame.measure(FontKind::Mono, font_size, &line[..ends[lo]]);
    if rel_x < (prev_w + next_w) * 0.5 {
        lo
    } else {
        lo + 1
    }
}
