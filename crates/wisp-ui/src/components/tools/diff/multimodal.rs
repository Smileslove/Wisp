// SPDX-License-Identifier: GPL-3.0-or-later

//! Multimodal diff views: recursive folder diff list and image comparison
//! (side-by-side, swipe slider, and pixel diff).

use crate::backend::{Color, FontKind, Painter, Stroke};
use crate::layout::{Layout, RADIUS_ROW};
use crate::theme::{mix, Palette, WHITE};
use crate::{
    DiffImageCompareView, DiffImageMode, DiffImagePaneView, DiffPane, FolderDiffStatus,
    FolderDiffSummaryView, HitTarget, Rect, ShellState, UiModel,
};

use super::super::super::common::{
    centered_baseline, draw_elided, draw_outline, hovered, push_clipped_hit,
};
use super::super::super::DrawOutput;
use super::{diff_palette, draw_return_to_folder_btn, PANE_HEADER_HEIGHT, TOOLBAR_HEIGHT};

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_folder_diff_tool(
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
pub(super) fn draw_image_diff_tool(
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
