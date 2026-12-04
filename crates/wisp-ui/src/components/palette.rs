// SPDX-License-Identifier: Apache-2.0

//! Spotlight-style Command Palette modal overlay (`⌘K` / `⌘⇧P`).

use crate::backend::{FontKind, Painter, Stroke};
use crate::icons;
use crate::layout::{ShellMetrics, RADIUS_ROW};
use crate::theme::Palette;
use crate::{HitTarget, Rect, ShellState, UiModel};

use super::common::{
    center, centered_baseline, draw_elided, draw_inline_preedit, draw_outline, hovered,
    push_clipped_hit,
};
use super::DrawOutput;

const CARD_MAX_WIDTH: f32 = 560.0;
const CARD_MARGIN_X: f32 = 24.0;
const CARD_TOP_RATIO: f32 = 0.13;
const CARD_MIN_TOP: f32 = 36.0;
const CARD_RADIUS: f32 = 12.0;
const INPUT_BAR_HEIGHT: f32 = 46.0;
const FOOTER_HEIGHT: f32 = 28.0;
const ROW_HEIGHT: f32 = 36.0;
const LIST_PAD_Y: f32 = 6.0;
const LIST_PAD_X: f32 = 8.0;
const MAX_VISIBLE_ROWS: usize = 9;
const CARET_WIDTH: f32 = 1.5;

pub(super) fn draw_palette(
    frame: &mut Painter<'_, '_>,
    window: Rect,
    model: &dyn UiModel,
    state: &ShellState,
    palette: &Palette,
    output: &mut DrawOutput,
) {
    let metrics = ShellMetrics::new(state.settings.ui_font_size);
    let item_count = model.palette_item_count();
    let max_rows = max_visible_rows_for_window(window, metrics);
    let shown_rows = item_count.clamp(1, max_rows);

    let input_h = metrics.scale(INPUT_BAR_HEIGHT);
    let footer_h = metrics.scale(FOOTER_HEIGHT);
    let row_h = metrics.scale(ROW_HEIGHT);
    let list_pad_y = metrics.scale(LIST_PAD_Y);
    let list_pad_x = metrics.scale(LIST_PAD_X);
    let radius = metrics.scale(CARD_RADIUS);

    let card_w = (window.w - metrics.scale(CARD_MARGIN_X) * 2.0)
        .min(metrics.scale(CARD_MAX_WIDTH))
        .max(260.0);
    let list_h = list_pad_y * 2.0 + shown_rows as f32 * row_h;
    let card_h = (input_h + 1.0 + list_h + 1.0 + footer_h).min((window.h - 32.0).max(160.0));
    let card_x = (window.x + (window.w - card_w) * 0.5).floor();
    let card_y = (window.y + (window.h * CARD_TOP_RATIO).max(metrics.scale(CARD_MIN_TOP)))
        .min((window.bottom() - card_h - 16.0).max(window.y + 12.0))
        .floor();
    let card = Rect::new(card_x, card_y, card_w, card_h);

    output.palette_card = card;
    output.palette_visible_rows = max_rows;

    // 1. Dim scrim and card shadow
    frame.rect(window, palette.scrim_strong);
    frame.rounded(
        Rect::new(card.x, card.y + 6.0, card.w, card.h),
        palette.shadow,
        radius,
    );
    frame.rounded(card, palette.editor_bg, radius);
    draw_outline(frame, card, palette.border, radius, window);

    // 2. Search input header
    let input_rect = Rect::new(card.x, card.y, card.w, input_h);
    output
        .hits
        .push((input_rect, HitTarget::FocusPaletteSearch));

    let icon_box = Rect::new(
        input_rect.x + metrics.scale(14.0),
        input_rect.y,
        metrics.scale(16.0),
        input_rect.h,
    );
    icons::search(frame, center(icon_box), palette.text_muted, input_rect);

    let mut right_edge = input_rect.right() - metrics.scale(12.0);
    let scope_label = model.palette_scope_label();
    if !scope_label.is_empty() {
        let pill_font = metrics.ui_font_small;
        let text_w = frame.measure(FontKind::Ui, pill_font, scope_label);
        let pill_w = text_w + metrics.scale(14.0);
        let pill_h = metrics.scale(22.0);
        let pill = Rect::new(
            right_edge - pill_w,
            input_rect.y + (input_rect.h - pill_h) * 0.5,
            pill_w,
            pill_h,
        );
        frame.rounded(pill, palette.group_bg, metrics.scale(6.0));
        draw_outline(frame, pill, palette.separator, metrics.scale(6.0), card);
        let base_y = centered_baseline(frame, FontKind::Ui, pill_font, pill);
        frame.text(
            FontKind::Ui,
            pill_font,
            pill.x + metrics.scale(7.0),
            base_y,
            scope_label,
            palette.text_muted,
            pill,
        );
        right_edge = pill.x - metrics.scale(8.0);
    }

    if !state.palette.query.is_empty() {
        let clear_size = metrics.scale(20.0);
        let clear_rect = Rect::new(
            right_edge - clear_size,
            input_rect.y + (input_rect.h - clear_size) * 0.5,
            clear_size,
            clear_size,
        );
        if hovered(state, clear_rect) {
            frame.rounded(clear_rect, palette.hover, metrics.scale(5.0));
        }
        icons::close(
            frame,
            center(clear_rect),
            metrics.scale(8.0),
            palette.text_muted,
            input_rect,
        );
        output
            .hits
            .push((clear_rect, HitTarget::ClearPaletteSearch));
        right_edge = clear_rect.x - metrics.scale(6.0);
    }

    let text_x = icon_box.right() + metrics.scale(10.0);
    let text_clip = Rect::new(
        text_x,
        input_rect.y + 4.0,
        (right_edge - text_x).max(0.0),
        (input_rect.h - 8.0).max(0.0),
    );
    let input_font = metrics.ui_font_size;
    let baseline = centered_baseline(frame, FontKind::Ui, input_font, input_rect);

    if state.palette.query.is_empty() && state.preedit.is_none() {
        draw_elided(
            frame,
            FontKind::Ui,
            input_font,
            text_clip.x,
            baseline,
            "搜索命令或开发者工具（JSON、Base64、URL、时间戳、排序、UUID…）",
            text_clip.w,
            palette.text_dim,
            text_clip,
        );
        if state.caret_visible {
            let caret_h = (input_font * 1.25).min(text_clip.h);
            let caret = Rect::new(
                text_clip.x,
                input_rect.y + (input_rect.h - caret_h) * 0.5,
                CARET_WIDTH,
                caret_h,
            );
            frame.rect(caret, palette.caret);
            output.caret_rect = Some(caret);
        }
    } else {
        let query_w = frame.measure(FontKind::Ui, input_font, &state.palette.query);
        let preedit_w = state
            .preedit
            .as_ref()
            .map(|p| frame.measure(FontKind::Ui, input_font, &p.text))
            .unwrap_or(0.0);
        let total_w = query_w + preedit_w;
        let scroll_x = (total_w + CARET_WIDTH + 2.0 - text_clip.w).max(0.0);
        let draw_x = text_clip.x - scroll_x;

        if state.palette.query_all_selected && !state.palette.query.is_empty() {
            let sel_h = (input_font * 1.3).min(text_clip.h);
            let sel_rect = Rect::new(
                draw_x.max(text_clip.x),
                input_rect.y + (input_rect.h - sel_h) * 0.5,
                query_w.min(text_clip.w),
                sel_h,
            );
            frame.rounded(sel_rect, palette.selection, 3.0);
        }

        if !state.palette.query.is_empty() {
            frame.text(
                FontKind::Ui,
                input_font,
                draw_x,
                baseline,
                &state.palette.query,
                palette.text,
                text_clip,
            );
        }

        let caret_x = if let Some(preedit) = &state.preedit {
            draw_inline_preedit(
                frame,
                preedit,
                draw_x + query_w,
                baseline,
                input_rect,
                FontKind::Ui,
                input_font,
                palette,
                text_clip,
            )
        } else {
            draw_x + query_w
        };

        let caret_h = (input_font * 1.25).min(text_clip.h);
        let caret = Rect::new(
            caret_x.clamp(text_clip.x, text_clip.right().max(text_clip.x)),
            input_rect.y + (input_rect.h - caret_h) * 0.5,
            CARET_WIDTH,
            caret_h,
        );
        if state.caret_visible {
            frame.rect(caret, palette.caret);
        }
        output.caret_rect = Some(caret);
    }

    // Header separator
    let sep_y = input_rect.bottom();
    frame.stroke(
        &[Stroke::Line(card.x, sep_y + 0.5, card.right(), sep_y + 0.5)],
        1.0,
        palette.separator,
        card,
    );

    // 3. Command list
    let list_top = sep_y + 1.0;
    let list_bottom = card.bottom() - footer_h - 1.0;
    let list_rect = Rect::new(card.x, list_top, card.w, (list_bottom - list_top).max(0.0));

    if item_count == 0 {
        let empty_base = centered_baseline(frame, FontKind::Ui, metrics.ui_font_size, list_rect);
        let empty_msg = "没有匹配的命令";
        let msg_w = frame.measure(FontKind::Ui, metrics.ui_font_size, empty_msg);
        frame.text(
            FontKind::Ui,
            metrics.ui_font_size,
            list_rect.x + (list_rect.w - msg_w) * 0.5,
            empty_base,
            empty_msg,
            palette.text_dim,
            list_rect,
        );
    } else {
        let start = state
            .palette
            .scroll_row
            .min(item_count.saturating_sub(max_rows));
        let end = (start + max_rows).min(item_count);
        let row_radius = metrics.scale(RADIUS_ROW);

        for (slot, item_index) in (start..end).enumerate() {
            let Some(item) = model.palette_item(item_index) else {
                continue;
            };
            let row = Rect::new(
                list_rect.x + list_pad_x,
                list_rect.y + list_pad_y + slot as f32 * row_h,
                (list_rect.w - list_pad_x * 2.0).max(0.0),
                row_h,
            );
            if row.bottom() > list_rect.bottom() + 1.0 {
                break;
            }
            let is_selected = item_index == state.palette.selected_index;
            let is_hovered = hovered(state, row);

            if is_selected {
                frame.rounded(row, palette.selected, row_radius);
                let accent_bar = Rect::new(
                    row.x + 2.0,
                    row.y + metrics.scale(7.0),
                    2.5,
                    (row.h - metrics.scale(14.0)).max(6.0),
                );
                frame.rounded(accent_bar, palette.accent, 1.5);
            } else if is_hovered {
                frame.rounded(row, palette.hover, row_radius);
            }

            // Category pill
            let badge_font = metrics.ui_font_small;
            let badge_text_w = frame.measure(FontKind::Ui, badge_font, item.category);
            let badge_w = (badge_text_w + metrics.scale(12.0)).max(metrics.scale(42.0));
            let badge_h = metrics.scale(20.0);
            let badge = Rect::new(
                row.x + metrics.scale(10.0),
                row.y + (row.h - badge_h) * 0.5,
                badge_w,
                badge_h,
            );
            frame.rounded(badge, palette.group_bg, metrics.scale(5.0));
            let badge_base = centered_baseline(frame, FontKind::Ui, badge_font, badge);
            frame.text(
                FontKind::Ui,
                badge_font,
                badge.x + (badge.w - badge_text_w) * 0.5,
                badge_base,
                item.category,
                if is_selected {
                    palette.accent
                } else {
                    palette.text_muted
                },
                badge,
            );

            // Right-aligned hint (live preview or shortcut)
            let mut label_right = row.right() - metrics.scale(12.0);
            if !item.hint.is_empty() {
                let hint_font = metrics.ui_font_small;
                let hint_color = if item.hint.starts_with("→ ") {
                    palette.accent
                } else {
                    palette.text_dim
                };
                let max_hint_w = (row.w * 0.42).max(80.0);
                let hint_w = frame
                    .measure(FontKind::Mono, hint_font, item.hint)
                    .min(max_hint_w);
                let hint_rect = Rect::new(label_right - hint_w, row.y, hint_w + 2.0, row.h);
                let hint_base = centered_baseline(frame, FontKind::Mono, hint_font, hint_rect);
                draw_elided(
                    frame,
                    FontKind::Mono,
                    hint_font,
                    hint_rect.x,
                    hint_base,
                    item.hint,
                    hint_rect.w,
                    hint_color,
                    hint_rect,
                );
                label_right = hint_rect.x - metrics.scale(10.0);
            }

            // Primary command label
            let label_x = badge.right() + metrics.scale(10.0);
            let label_rect = Rect::new(label_x, row.y, (label_right - label_x).max(0.0), row.h);
            let label_base =
                centered_baseline(frame, FontKind::Ui, metrics.ui_font_size, label_rect);
            draw_elided(
                frame,
                FontKind::Ui,
                metrics.ui_font_size,
                label_rect.x,
                label_base,
                item.label,
                label_rect.w,
                palette.text,
                label_rect,
            );

            push_clipped_hit(
                &mut output.hits,
                row,
                list_rect,
                HitTarget::RunPaletteCommand(item_index),
            );
        }
    }

    // 4. Compact keyboard hint footer
    let footer_sep_y = card.bottom() - footer_h - 1.0;
    frame.stroke(
        &[Stroke::Line(
            card.x,
            footer_sep_y + 0.5,
            card.right(),
            footer_sep_y + 0.5,
        )],
        1.0,
        palette.separator,
        card,
    );
    let footer = Rect::new(
        card.x + metrics.scale(14.0),
        footer_sep_y + 1.0,
        card.w - metrics.scale(28.0),
        footer_h,
    );
    let footer_font = metrics.ui_font_small;
    let footer_text = if cfg!(target_os = "macos") {
        "↑↓ 选择    ↵ 执行    ⌘C 复制预览    Esc 关闭"
    } else {
        "↑↓ 选择    Enter 执行    Ctrl+C 复制预览    Esc 关闭"
    };
    let footer_base = centered_baseline(frame, FontKind::Ui, footer_font, footer);
    draw_elided(
        frame,
        FontKind::Ui,
        footer_font,
        footer.x,
        footer_base,
        footer_text,
        footer.w,
        palette.text_dim,
        footer,
    );
}

fn max_visible_rows_for_window(window: Rect, metrics: ShellMetrics) -> usize {
    let chrome = metrics.scale(INPUT_BAR_HEIGHT)
        + metrics.scale(FOOTER_HEIGHT)
        + metrics.scale(LIST_PAD_Y) * 2.0
        + metrics.scale(CARD_MIN_TOP)
        + 40.0;
    let available = (window.h - chrome).max(metrics.scale(ROW_HEIGHT));
    let fit = (available / metrics.scale(ROW_HEIGHT)).floor() as usize;
    fit.clamp(1, MAX_VISIBLE_ROWS)
}
