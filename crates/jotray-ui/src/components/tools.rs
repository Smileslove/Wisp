// SPDX-License-Identifier: Apache-2.0

//! Unified developer Tools workspace rendered inside the right main island.

use crate::backend::{Color, FontKind, Painter, Stroke};
use crate::layout::{Layout, RADIUS_ROW};
use crate::theme::{mix, Palette};
use crate::{DiffPane, DiffRowKind, HitTarget, Rect, ShellState, ToolKind, UiModel};

use super::common::{centered_baseline, draw_elided, draw_outline, hovered};
use super::DrawOutput;

const TOOLBAR_HEIGHT: f32 = 40.0;
const PANE_HEADER_HEIGHT: f32 = 30.0;
const DIFF_ROW_HEIGHT: f32 = 24.0;
const GUTTER_WIDTH: f32 = 38.0;

pub(super) fn draw_tools_workspace(
    frame: &mut Painter<'_, '_>,
    layout: &Layout,
    model: &dyn UiModel,
    state: &ShellState,
    palette: &Palette,
    output: &mut DrawOutput,
) {
    match state.active_tool {
        ToolKind::Diff => draw_diff_tool(frame, layout, model, state, palette, output),
    }
}

fn draw_diff_tool(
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
    let toolbar_h = metrics.scale(TOOLBAR_HEIGHT);
    let pane_header_h = metrics.scale(PANE_HEADER_HEIGHT);

    // 1. Top compact Diff toolbar (stats + toggles + actions)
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
    let small_font = metrics.ui_font_small;
    let base_y = centered_baseline(frame, FontKind::Ui, small_font, toolbar);

    let (add_color, del_color, mod_color) = diff_accent_colors(palette);
    if summary.left_lines == 0 && summary.right_lines == 0 {
        frame.text(
            FontKind::Ui,
            small_font,
            left_x,
            base_y,
            "粘贴或输入两段文本，实时查看行级与字符级差异",
            palette.text_dim,
            toolbar,
        );
    } else if summary.added == 0 && summary.removed == 0 && summary.modified == 0 {
        let label = format!("✓ 内容完全一致（{} 行）", summary.left_lines);
        frame.text(
            FontKind::Ui,
            small_font,
            left_x,
            base_y,
            &label,
            add_color,
            toolbar,
        );
    } else {
        for (text, color) in [
            (format!("+{} 新增", summary.added), add_color),
            (format!("-{} 删除", summary.removed), del_color),
            (format!("~{} 修改", summary.modified), mod_color),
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
            left_x += w + metrics.scale(12.0);
        }
    }

    // Right-aligned compact toolbar buttons
    let mut right_x = toolbar.right() - pad_x;
    let btn_h = metrics.scale(24.0);
    let btn_y = toolbar.y + (toolbar.h - btn_h) * 0.5;
    let btn_gap = metrics.scale(6.0);

    let buttons = [
        ("存为笔记", false, HitTarget::DiffSaveToNote),
        ("清空", false, HitTarget::DiffClearAll),
        ("交换", false, HitTarget::DiffSwap),
        (
            "忽略空白",
            summary.ignore_whitespace,
            HitTarget::DiffToggleIgnoreWhitespace,
        ),
        (
            "仅看差异",
            summary.only_changes,
            HitTarget::DiffToggleOnlyChanges,
        ),
    ];
    for (label, active, target) in buttons {
        let text_w = frame.measure(FontKind::Ui, small_font, label);
        let btn_w = text_w + metrics.scale(14.0);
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
            btn.x + metrics.scale(7.0),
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

    // 2. Split column headers (50% Left | 1px divider | 50% Right)
    let split_x = (viewport.x + viewport.w * 0.5).floor();
    let header_y = toolbar.bottom();
    let left_header = Rect::new(
        viewport.x,
        header_y,
        (split_x - viewport.x).max(0.0),
        pane_header_h,
    );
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

    // 3. Synchronized dual-pane diff body
    let body_y = header_y + pane_header_h;
    let body = Rect::new(
        viewport.x,
        body_y,
        viewport.w,
        (viewport.bottom() - body_y).max(0.0),
    );
    let left_pane = Rect::new(body.x, body.y, (split_x - body.x).max(0.0), body.h);
    let right_pane = Rect::new(
        split_x + 1.0,
        body.y,
        (body.right() - (split_x + 1.0)).max(0.0),
        body.h,
    );

    // Clicking either half focuses it for paste/typing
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

    let row_count = model.diff_row_count();
    let row_h = metrics.scale(DIFF_ROW_HEIGHT);
    let total_h = row_count as f32 * row_h + metrics.scale(24.0);
    output.max_tool_scroll_y = (total_h - body.h).max(0.0);
    let scroll = state.tool_scroll_y.min(output.max_tool_scroll_y).max(0.0);

    if row_count == 0 {
        let hint = if summary.left_lines == 0 && summary.right_lines == 0 {
            if cfg!(target_os = "macos") {
                "点击左侧或右侧面板后按 ⌘V 粘贴文本，或在笔记中按 ⌘K 发送块到对比"
            } else {
                "点击左侧或右侧面板后按 Ctrl+V 粘贴文本，或在笔记中按 Ctrl+K 发送块到对比"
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
        return;
    }

    let first_row = (scroll / row_h).floor().max(0.0) as usize;
    let visible_rows = (body.h / row_h).ceil().max(1.0) as usize + 2;
    let last_row = (first_row + visible_rows).min(row_count);
    let mono_font = model.options().font_size.clamp(10, 22) as f32;
    let gutter_w = metrics.scale(GUTTER_WIDTH);

    let (add_bg, del_bg, add_hl, del_hl) = diff_row_fills(palette);

    frame.within(body, |frame| {
        for idx in first_row..last_row {
            let Some(row) = model.diff_row(idx) else {
                continue;
            };
            let y = body.y + idx as f32 * row_h - scroll;
            let l_rect = Rect::new(left_pane.x, y, left_pane.w, row_h);
            let r_rect = Rect::new(right_pane.x, y, right_pane.w, row_h);

            let (l_bg, r_bg) = match row.kind {
                DiffRowKind::Equal => (None, None),
                DiffRowKind::Added => (Some(palette.block_alt_bg), Some(add_bg)),
                DiffRowKind::Removed => (Some(del_bg), Some(palette.block_alt_bg)),
                DiffRowKind::Modified => (Some(del_bg), Some(add_bg)),
            };

            draw_diff_cell(
                frame,
                l_rect,
                row.left_line,
                row.left_text,
                row.left_highlights,
                l_bg,
                del_hl,
                gutter_w,
                mono_font,
                small_font,
                palette,
                left_pane,
            );
            draw_diff_cell(
                frame,
                r_rect,
                row.right_line,
                row.right_text,
                row.right_highlights,
                r_bg,
                add_hl,
                gutter_w,
                mono_font,
                small_font,
                palette,
                right_pane,
            );
        }
    });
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

    // Micro action buttons on the right of each pane header: Paste & Clear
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
fn draw_diff_cell(
    frame: &mut Painter<'_, '_>,
    row: Rect,
    line_no: Option<usize>,
    text: &str,
    highlights: &[(usize, usize)],
    row_bg: Option<Color>,
    hl_bg: Color,
    gutter_w: f32,
    mono_font: f32,
    gutter_font: f32,
    palette: &Palette,
    clip: Rect,
) {
    if let Some(bg) = row_bg {
        frame.rect_clipped(row, bg, 0.0, clip);
    }

    // Line number gutter
    let gutter = Rect::new(row.x, row.y, gutter_w, row.h);
    if let Some(num) = line_no {
        let num_str = num.to_string();
        let nw = frame.measure(FontKind::Mono, gutter_font, &num_str);
        let g_base = centered_baseline(frame, FontKind::Mono, gutter_font, gutter);
        frame.text(
            FontKind::Mono,
            gutter_font,
            gutter.right() - nw - 8.0,
            g_base,
            &num_str,
            palette.gutter_text,
            clip,
        );
    }

    let text_x = gutter.right() + 6.0;
    let text_clip = Rect::new(text_x, row.y, (row.right() - text_x - 8.0).max(0.0), row.h);
    if text.is_empty() || text_clip.w <= 0.0 {
        return;
    }

    // Inline character-level highlight spans for modified lines
    if !highlights.is_empty() {
        let chars: Vec<char> = text.chars().collect();
        for &(start, end) in highlights {
            let s = start.min(chars.len());
            let e = end.min(chars.len());
            if s >= e {
                continue;
            }
            let prefix: String = chars[..s].iter().collect();
            let span: String = chars[s..e].iter().collect();
            let sx = text_x + frame.measure(FontKind::Mono, mono_font, &prefix);
            let sw = frame.measure(FontKind::Mono, mono_font, &span).max(4.0);
            frame.rect_clipped(
                Rect::new(sx, row.y + 2.0, sw, (row.h - 4.0).max(4.0)),
                hl_bg,
                3.0,
                text_clip,
            );
        }
    }

    let base_y = centered_baseline(frame, FontKind::Mono, mono_font, row);
    draw_elided(
        frame,
        FontKind::Mono,
        mono_font,
        text_x,
        base_y,
        text,
        text_clip.w,
        palette.text,
        text_clip,
    );
}

fn diff_accent_colors(palette: &Palette) -> (Color, Color, Color) {
    if palette.dark {
        (
            Color::hex(0x4ADE80),
            Color::hex(0xF87171),
            Color::hex(0xFBBF24),
        )
    } else {
        (
            Color::hex(0x16A34A),
            Color::hex(0xDC2626),
            Color::hex(0xD97706),
        )
    }
}

fn diff_row_fills(palette: &Palette) -> (Color, Color, Color, Color) {
    let base = palette.editor_bg;
    if palette.dark {
        (
            mix(Color::hex(0x22C55E), base, 0.14),
            mix(Color::hex(0xEF4444), base, 0.15),
            mix(Color::hex(0x22C55E), base, 0.34),
            mix(Color::hex(0xEF4444), base, 0.36),
        )
    } else {
        (
            mix(Color::hex(0x22C55E), base, 0.14),
            mix(Color::hex(0xEF4444), base, 0.13),
            mix(Color::hex(0x22C55E), base, 0.30),
            mix(Color::hex(0xEF4444), base, 0.28),
        )
    }
}
