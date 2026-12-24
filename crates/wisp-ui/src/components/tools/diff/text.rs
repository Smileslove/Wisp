// SPDX-License-Identifier: GPL-3.0-or-later

//! Shared text diff helpers: wrapping, syntax highlighting, find bar, overview ruler,
//! pane headers, and hunk merge controls.

use crate::backend::{Color, Faux, FontKind, Painter, Stroke};
use crate::layout::RADIUS_ROW;
use crate::theme::{mix, Palette, BLACK, WHITE};
use crate::{DiffPane, DiffPaneSelection, DiffRowKind, HitTarget, Rect, ShellState, UiModel};
use wisp_syntax::{highlight_line, Language, LineState, MAX_LINE_CHARS};

use super::super::super::common::{
    centered_baseline, draw_elided, draw_outline, hovered, push_clipped_hit,
};
use super::super::super::DrawOutput;
use super::{DiffPalette, DIFF_LANGUAGE_CHOICES};

pub(super) fn draw_empty_hint(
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
pub(super) fn draw_collapsed_banner(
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
pub(super) fn draw_overview_ruler(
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
pub(super) fn draw_pane_header(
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
pub(super) fn draw_empty_pane_caret(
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
pub(super) fn draw_nav_button(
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

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct DiffWrapSegment {
    pub(super) char_start: usize,
    pub(super) char_end: usize,
    pub(super) start_x: f32,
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

pub(super) fn measure_line_width(frame: &mut Painter<'_, '_>, mono_font: f32, text: &str) -> f32 {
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

pub(super) fn wrap_diff_line(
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

pub(super) fn wrapped_line_count(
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

pub(super) fn draw_horizontal_scrollbar(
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
pub(super) fn draw_diff_text_body(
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

        let caret_in_seg = is_caret_line
            && !painted_caret
            && caret_col >= seg.char_start
            && (caret_col < seg.char_end || seg_idx == last_seg_idx);
        let seg_preedit_gap = if caret_in_seg {
            state
                .preedit
                .as_ref()
                .filter(|p| !p.text.is_empty())
                .map(|p| (caret_col, frame.measure(FontKind::Mono, mono_font, &p.text)))
        } else {
            None
        };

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
                seg_preedit_gap,
                palette,
                seg_clip,
            );
        }

        if caret_in_seg {
            let caret_x = col_x(caret_col);
            draw_diff_caret_and_preedit(
                frame, caret_x, seg_row, mono_font, state, palette, seg_clip, output,
            );
            painted_caret = true;
        }
    }

    painted_caret
}

pub(super) fn draw_diagonal_hatch(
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

pub(super) fn draw_hunk_edges(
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

pub(super) fn is_diff_changed(kind: DiffRowKind) -> bool {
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
    preedit_gap: Option<(usize, f32)>,
    palette: &Palette,
    text_clip: Rect,
) {
    let draw_piece = |frame: &mut Painter<'_, '_>, s: usize, e: usize, fg: Color| {
        if s >= e {
            return;
        }
        let parts = match preedit_gap {
            Some((col, w)) if s < col && col < e => [(s, col, 0.0), (col, e, w)],
            Some((col, w)) if s >= col => [(s, e, w), (0, 0, 0.0)],
            _ => [(s, e, 0.0), (0, 0, 0.0)],
        };
        for (ps, pe, dx) in parts {
            if ps >= pe {
                continue;
            }
            frame.text(
                FontKind::Mono,
                mono_font,
                seg_origin_x + positions[ps] + dx,
                base_y,
                &text[char_to_byte[ps]..char_to_byte[pe]],
                fg,
                text_clip,
            );
        }
    };

    let Some(tokens) = tokens else {
        draw_piece(frame, seg.char_start, seg.char_end, palette.text);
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
            let fg = if overlaps_highlight(cursor_char, start, highlights) {
                boost_highlighted_fg(palette.text, palette)
            } else {
                palette.text
            };
            draw_piece(frame, cursor_char, start, fg);
        }
        if end > start {
            let base_fg = palette.token_color(token.kind);
            let fg = if overlaps_highlight(start, end, highlights) {
                boost_highlighted_fg(base_fg, palette)
            } else {
                base_fg
            };
            draw_piece(frame, start, end, fg);
            cursor_char = end;
        }
    }
    if cursor_char < seg.char_end {
        let fg = if overlaps_highlight(cursor_char, seg.char_end, highlights) {
            boost_highlighted_fg(palette.text, palette)
        } else {
            palette.text
        };
        draw_piece(frame, cursor_char, seg.char_end, fg);
    }
}

pub(super) fn count_case_insensitive_matches(text: &str, lower_query: &str) -> usize {
    find_char_match_ranges(text, lower_query).len()
}

pub(super) fn find_char_match_ranges(text: &str, lower_query: &str) -> Vec<(usize, usize)> {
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
pub(super) fn draw_hunk_merge_buttons(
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
pub(super) fn draw_diff_find_bar(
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
pub(super) fn draw_diff_language_menu(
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
