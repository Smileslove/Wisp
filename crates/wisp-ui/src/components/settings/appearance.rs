// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use crate::state::ThemeRowMetrics;
use crate::{AppearanceMode, ThemeMode};

pub(super) fn draw_theme_row(
    frame: &mut Painter<'_, '_>,
    row: Rect,
    metrics: SettingsMetrics,
    state: &ShellState,
    palette: &Palette,
    clip: Rect,
    hits: &mut Vec<crate::HitRegion>,
) {
    let inset = metrics.scale(SETTING_INSET);
    let content_x = row.x + inset;
    let content_w = (row.w - inset * 2.0).max(0.0);
    let layout = ThemeRowMetrics::new(state.settings.ui_font_size);

    // 1. Mode row: "模式" + segmented control [跟随系统 | 浅色 | 深色]
    let mode_row = Rect::new(content_x, row.y, content_w, layout.mode_row_h);
    let seg_pad = metrics.scale(2.0);
    let seg_h = metrics
        .grow(24.0)
        .min((mode_row.h - metrics.scale(8.0)).max(16.0));
    let item_h_pad = metrics.scale(10.0);
    let raw_widths: [f32; 3] = [
        frame.measure(
            FontKind::Ui,
            metrics.small_font(),
            AppearanceMode::System.label(),
        ) + item_h_pad * 2.0,
        frame.measure(
            FontKind::Ui,
            metrics.small_font(),
            AppearanceMode::Light.label(),
        ) + item_h_pad * 2.0,
        frame.measure(
            FontKind::Ui,
            metrics.small_font(),
            AppearanceMode::Dark.label(),
        ) + item_h_pad * 2.0,
    ];
    let raw_total: f32 = raw_widths.iter().sum::<f32>() + seg_pad * 2.0;
    let max_seg_w = (content_w - metrics.scale(36.0)).max(content_w * 0.72);
    let seg_w = raw_total.min(max_seg_w).max(0.0);
    let scale_x = if raw_total > seg_pad * 2.0 && raw_total > seg_w {
        ((seg_w - seg_pad * 2.0).max(0.0)) / (raw_total - seg_pad * 2.0)
    } else {
        1.0
    };
    let seg_rect = Rect::new(
        mode_row.right() - seg_w,
        mode_row.y + (mode_row.h - seg_h) / 2.0,
        seg_w,
        seg_h,
    );
    let label_w = (seg_rect.x - mode_row.x - metrics.scale(8.0)).max(0.0);
    draw_elided(
        frame,
        FontKind::Ui,
        metrics.font(),
        mode_row.x,
        centered_baseline(frame, FontKind::Ui, metrics.font(), mode_row),
        "模式",
        label_w,
        palette.text,
        clip,
    );

    if seg_rect.w > seg_pad * 2.0 {
        let seg_radius = metrics.scale(6.0);
        frame.rect_clipped(seg_rect, palette.editor_bg, seg_radius, clip);
        draw_outline(frame, seg_rect, palette.border, seg_radius, clip);

        let mut cursor_x = seg_rect.x + seg_pad;
        let inner_h = (seg_rect.h - seg_pad * 2.0).max(0.0);
        let item_radius = metrics.scale(4.0);
        for (idx, &mode) in AppearanceMode::ALL.iter().enumerate() {
            let item_w = if idx + 1 == AppearanceMode::ALL.len() {
                (seg_rect.right() - seg_pad - cursor_x).max(0.0)
            } else {
                raw_widths[idx] * scale_x
            };
            let item = Rect::new(cursor_x, seg_rect.y + seg_pad, item_w, inner_h);
            let selected = state.appearance_mode == mode;
            if selected {
                frame.rect_clipped(item, palette.selected_inactive, item_radius, clip);
            } else if hovered(state, item) {
                frame.rect_clipped(item, palette.hover, item_radius, clip);
            }
            if state.settings.keyboard
                && state.settings.focused == SettingsFocus::AppearanceMode(mode)
            {
                focus_outline(
                    frame,
                    item.inset(metrics.scale(0.5), metrics.scale(0.5)),
                    metrics,
                    palette,
                    clip,
                );
            }
            let text_w = frame
                .measure(FontKind::Ui, metrics.small_font(), mode.label())
                .min((item.w - metrics.scale(4.0)).max(0.0));
            let text_x = item.x + ((item.w - text_w) / 2.0).max(0.0);
            draw_elided(
                frame,
                FontKind::Ui,
                metrics.small_font(),
                text_x,
                centered_baseline(frame, FontKind::Ui, metrics.small_font(), item),
                mode.label(),
                (item.w - metrics.scale(4.0)).max(0.0),
                if selected {
                    palette.text
                } else {
                    palette.text_muted
                },
                clip,
            );
            push_clipped_hit(hits, item, clip, HitTarget::SetAppearanceMode(mode));
            cursor_x += item_w;
        }
    }

    frame.rect_clipped(
        Rect::new(content_x, mode_row.bottom() - 1.0, content_w, 1.0),
        palette.separator,
        0.0,
        clip,
    );

    // 2. Light themes group & Dark themes group
    let card_h = layout.card_height();
    let light_y = mode_row.bottom() + layout.group_gap_top;
    draw_theme_group(
        frame,
        Rect::new(content_x, light_y, content_w, layout.group_title_h + card_h),
        "浅色主题",
        ThemeMode::LIGHT_THEMES,
        layout,
        metrics,
        state,
        palette,
        clip,
        hits,
    );

    let dark_y = light_y + layout.group_title_h + card_h + layout.group_gap_mid;
    draw_theme_group(
        frame,
        Rect::new(content_x, dark_y, content_w, layout.group_title_h + card_h),
        "深色主题",
        ThemeMode::DARK_THEMES,
        layout,
        metrics,
        state,
        palette,
        clip,
        hits,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_theme_group(
    frame: &mut Painter<'_, '_>,
    area: Rect,
    title: &str,
    themes: &[ThemeMode],
    layout: ThemeRowMetrics,
    metrics: SettingsMetrics,
    state: &ShellState,
    palette: &Palette,
    clip: Rect,
    hits: &mut Vec<crate::HitRegion>,
) {
    let title_rect = Rect::new(area.x, area.y, area.w, layout.group_title_h);
    draw_elided(
        frame,
        FontKind::Ui,
        metrics.small_font(),
        title_rect.x,
        centered_baseline(frame, FontKind::Ui, metrics.small_font(), title_rect),
        title,
        title_rect.w,
        palette.text_muted,
        clip,
    );

    let cols = THEME_GRID_COLS.max(1);
    let gap = metrics.scale(10.0);
    let cell_w = ((area.w - gap * (cols.saturating_sub(1) as f32)) / cols as f32).max(0.0);
    let grid_y = title_rect.bottom();
    let card_h = layout.card_height();

    for (index, &mode) in themes.iter().enumerate() {
        let col = index % cols;
        let item = Rect::new(area.x + col as f32 * (cell_w + gap), grid_y, cell_w, card_h);
        let selected = if mode.is_dark() {
            state.dark_theme == mode
        } else {
            state.light_theme == mode
        };
        let focused =
            state.settings.keyboard && state.settings.focused == SettingsFocus::Theme(mode);
        let preview_rect = Rect::new(item.x, item.y, item.w, layout.card_preview_h);
        let label_rect = Rect::new(
            item.x,
            preview_rect.bottom() + layout.card_label_gap,
            item.w,
            layout.card_label_h,
        );

        draw_theme_preview_card(
            frame,
            preview_rect,
            mode.palette(),
            selected,
            hovered(state, item),
            focused,
            metrics,
            palette,
            clip,
        );

        let label = mode.label();
        let text_w = frame
            .measure(FontKind::Ui, metrics.small_font(), label)
            .min(label_rect.w);
        let text_x = label_rect.x + ((label_rect.w - text_w) / 2.0).max(0.0);
        draw_elided(
            frame,
            FontKind::Ui,
            metrics.small_font(),
            text_x,
            centered_baseline(frame, FontKind::Ui, metrics.small_font(), label_rect),
            label,
            label_rect.w,
            if selected {
                palette.text
            } else {
                palette.text_muted
            },
            clip,
        );
        push_clipped_hit(hits, item, clip, HitTarget::SetTheme(mode));
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_theme_preview_card(
    frame: &mut Painter<'_, '_>,
    rect: Rect,
    preview: &Palette,
    selected: bool,
    is_hovered: bool,
    focused: bool,
    metrics: SettingsMetrics,
    chrome: &Palette,
    clip: Rect,
) {
    if rect.w <= 4.0 || rect.h <= 4.0 {
        return;
    }
    let radius = metrics.scale(6.0);
    frame.rect_clipped(rect, preview.frame_bg, radius, clip);

    let pad = metrics.scale(4.0).min(rect.w * 0.08);
    let top_bar_h = metrics.scale(6.0).min(rect.h * 0.16);
    let dot_size = metrics.scale(2.4).max(1.5);
    let dot_gap = metrics.scale(2.2);
    let dot_y = rect.y + (pad + top_bar_h - dot_size) * 0.45;
    for i in 0..3 {
        let dot = Rect::new(
            rect.x + pad + i as f32 * (dot_size + dot_gap),
            dot_y,
            dot_size,
            dot_size,
        );
        frame.rect_clipped(dot, preview.text_dim.alpha(0.55), dot_size * 0.5, clip);
    }

    let body_y = rect.y + pad + top_bar_h;
    let body_h = (rect.bottom() - pad - body_y).max(0.0);
    let body_w = (rect.w - pad * 2.0).max(0.0);
    if body_w > 8.0 && body_h > 8.0 {
        let island_gap = metrics.scale(3.0);
        let island_radius = metrics.scale(3.0);
        let sidebar_w = (body_w * 0.27).max(6.0);
        let sidebar = Rect::new(rect.x + pad, body_y, sidebar_w, body_h);
        frame.rect_clipped(sidebar, preview.sidebar_bg, island_radius, clip);

        // Mini sidebar list items.
        let sb_pad = metrics.scale(2.5);
        let sb_line_h = metrics.scale(2.4).max(1.5);
        let sb_step = ((sidebar.h - sb_pad * 2.0) / 4.0).max(sb_line_h + 1.5);
        let sb_inner_w = (sidebar.w - sb_pad * 2.0).max(0.0);
        let sb_widths = [0.68, 0.82, 0.55, 0.72];
        for (i, ratio) in sb_widths.iter().enumerate() {
            let ly = sidebar.y + sb_pad + i as f32 * sb_step;
            if ly + sb_line_h > sidebar.bottom() - 1.0 {
                break;
            }
            if i == 1 {
                let sel_bar = Rect::new(
                    sidebar.x + 1.5,
                    (ly - 1.5).max(sidebar.y + 1.0),
                    (sidebar.w - 3.0).max(0.0),
                    sb_line_h + 3.0,
                );
                frame.rect_clipped(sel_bar, preview.selected, metrics.scale(1.5), clip);
            }
            let bar = Rect::new(
                sidebar.x + sb_pad,
                ly,
                (sb_inner_w * *ratio).max(2.0),
                sb_line_h,
            );
            let bar_color = if i == 1 {
                preview.accent
            } else {
                preview.text_dim.alpha(0.65)
            };
            frame.rect_clipped(bar, bar_color, sb_line_h * 0.5, clip);
        }

        // Mini editor island with two Wisp blocks (primary + alt block) and syntax bars.
        let editor_x = sidebar.right() + island_gap;
        let editor_w = (rect.right() - pad - editor_x).max(0.0);
        let editor = Rect::new(editor_x, body_y, editor_w, body_h);
        frame.rect_clipped(editor, preview.editor_bg, island_radius, clip);

        let split_y = editor.y + (editor.h * 0.58).round();
        let alt_block = Rect::new(
            editor.x,
            split_y,
            editor.w,
            (editor.bottom() - split_y).max(0.0),
        );
        frame.rect_clipped(alt_block, preview.block_alt_bg, island_radius, clip);
        frame.rect_clipped(
            Rect::new(editor.x, split_y, editor.w, 1.0),
            preview.block_separator,
            0.0,
            clip,
        );

        let ed_pad = metrics.scale(3.0);
        let gutter_w = metrics.scale(4.5);
        let code_x = editor.x + ed_pad + gutter_w;
        let code_w = (editor.right() - ed_pad - code_x).max(0.0);
        let line_h = metrics.scale(2.4).max(1.5);
        let line_step = ((editor.h - ed_pad * 2.0) / 5.0).max(line_h + 2.0);
        let token_gap = metrics.scale(2.0);

        let syntax_rows: [&[(f32, Color)]; 5] = [
            &[(0.22, preview.syntax[1]), (0.34, preview.syntax[6])],
            &[
                (0.16, preview.syntax[2]),
                (0.32, preview.syntax[3]),
                (0.16, preview.syntax[4]),
            ],
            &[(0.28, preview.syntax[8]), (0.26, preview.syntax[3])],
            &[(0.24, preview.syntax[1]), (0.36, preview.syntax[6])],
            &[(0.48, preview.syntax[5])],
        ];

        for (row_idx, tokens) in syntax_rows.iter().enumerate() {
            let ly = editor.y + ed_pad + row_idx as f32 * line_step;
            if ly + line_h > editor.bottom() - 1.5 {
                break;
            }
            // Active selection highlight on row 3 (first line of second block).
            if row_idx == 3 {
                let sel = Rect::new(
                    code_x - 1.0,
                    ly - 1.0,
                    (code_w * 0.72).max(4.0),
                    line_h + 2.0,
                );
                frame.rect_clipped(sel, preview.selection, metrics.scale(1.5), clip);
            }
            // Mini line-number dot.
            let num_dot = Rect::new(
                editor.x + ed_pad,
                ly + line_h * 0.15,
                (gutter_w - metrics.scale(2.0)).max(1.5),
                line_h * 0.7,
            );
            frame.rect_clipped(num_dot, preview.gutter_text.alpha(0.7), 0.75, clip);

            // Mini syntax-colored code tokens.
            let mut tx = code_x;
            for &(ratio, color) in *tokens {
                let tw = (code_w * ratio).max(2.0);
                if tx + tw > editor.right() - ed_pad {
                    break;
                }
                frame.rect_clipped(Rect::new(tx, ly, tw, line_h), color, line_h * 0.5, clip);
                tx += tw + token_gap;
            }
        }
    }

    if selected {
        draw_outline(frame, rect, chrome.accent, radius, clip);
        draw_outline(
            frame,
            rect.inset(-metrics.scale(0.8), -metrics.scale(0.8)),
            chrome.accent,
            radius + metrics.scale(0.8),
            clip,
        );
    } else if is_hovered {
        draw_outline(frame, rect, chrome.text_dim, radius, clip);
    } else {
        draw_outline(frame, rect, chrome.border, radius, clip);
    }
    if focused {
        focus_outline(
            frame,
            rect.inset(metrics.scale(1.5), metrics.scale(1.5)),
            metrics,
            chrome,
            clip,
        );
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_app_icon_row(
    frame: &mut Painter<'_, '_>,
    row: Rect,
    metrics: SettingsMetrics,
    state: &ShellState,
    palette: &Palette,
    clip: Rect,
    hits: &mut Vec<crate::HitRegion>,
) {
    let inset = metrics.scale(SETTING_INSET);
    let title_y = row.y + metrics.scale(12.0);
    let title_h = metrics.scale(18.0);
    let title_rect = Rect::new(
        row.x + inset,
        title_y,
        (row.w - inset * 2.0).max(0.0),
        title_h,
    );
    frame.text(
        FontKind::Ui,
        metrics.shell.ui_font_size,
        title_rect.x,
        centered_baseline(frame, FontKind::Ui, metrics.shell.ui_font_size, title_rect),
        "应用图标",
        palette.text,
        clip,
    );
    let desc_rect = Rect::new(
        title_rect.x,
        title_rect.bottom() + metrics.scale(2.0),
        title_rect.w,
        metrics.scale(14.0),
    );
    frame.text(
        FontKind::Ui,
        metrics.small_font(),
        desc_rect.x,
        centered_baseline(frame, FontKind::Ui, metrics.small_font(), desc_rect),
        "点击切换 Dock 与任务切换器中的应用图标",
        palette.text_dim,
        clip,
    );

    let cols = 3usize;
    let styles = crate::AppIconStyle::ALL;
    let grid_top = desc_rect.bottom() + metrics.scale(10.0);
    let grid_w = (row.w - inset * 2.0).max(0.0);
    let col_gap = metrics.scale(12.0);
    let row_gap = metrics.scale(10.0);
    let tile_w = ((grid_w - col_gap * (cols as f32 - 1.0)) / cols as f32).max(56.0);
    let icon_size = metrics.scale(48.0).round().clamp(36.0, 56.0);
    let label_h = metrics.scale(18.0);
    let tile_h = icon_size + metrics.scale(8.0) + label_h;
    let label_font = metrics.small_font();
    let active_style = state.settings.window_options.app_icon;

    for (idx, style) in styles.into_iter().enumerate() {
        let col = idx % cols;
        let grid_row = idx / cols;
        let tile_x = row.x + inset + col as f32 * (tile_w + col_gap);
        let tile_y = grid_top + grid_row as f32 * (tile_h + row_gap);
        let tile = Rect::new(tile_x, tile_y, tile_w, tile_h);

        let selected = active_style == style;
        let focused =
            state.settings.keyboard && state.settings.focused == SettingsFocus::AppIcon(style);
        let is_hov = hovered(state, tile.intersect(clip));

        let img_rect = Rect::new(
            (tile.x + (tile.w - icon_size) * 0.5).round(),
            tile.y + metrics.scale(2.0),
            icon_size,
            icon_size,
        );

        // Selection / hover outer halo frame tightly hugging the squircle icon.
        if selected || focused || is_hov {
            let pad = metrics.scale(3.0);
            let ring = Rect::new(
                img_rect.x - pad,
                img_rect.y - pad,
                img_rect.w + pad * 2.0,
                img_rect.h + pad * 2.0,
            );
            let ring_radius = (icon_size * 0.28).round();
            if is_hov && !selected {
                frame.rect_clipped(ring, palette.hover, ring_radius, clip);
            }
            if selected || focused {
                draw_outline(frame, ring, palette.accent, ring_radius, clip);
                let outer = Rect::new(ring.x - 1.0, ring.y - 1.0, ring.w + 2.0, ring.h + 2.0);
                draw_outline(
                    frame,
                    outer,
                    palette.accent.alpha(0.55),
                    ring_radius + 1.0,
                    clip,
                );
            }
        }

        let preview = crate::app_icon::cached_preview_rgba(style, 96);
        frame.pixels_scaled(img_rect, 96, 96, &preview, clip);

        let label = style.label();
        let label_w = frame.measure(FontKind::Ui, label_font, label);
        let label_rect = Rect::new(
            tile.x,
            img_rect.bottom() + metrics.scale(5.0),
            tile.w,
            label_h,
        );
        let base = centered_baseline(frame, FontKind::Ui, label_font, label_rect);
        frame.text(
            FontKind::Ui,
            label_font,
            (tile.x + (tile.w - label_w) * 0.5).max(tile.x),
            base,
            label,
            if selected {
                palette.text
            } else {
                palette.text_muted
            },
            tile.intersect(clip),
        );
        push_clipped_hit(hits, tile, clip, HitTarget::SetAppIcon(style));
    }
}
