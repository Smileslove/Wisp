// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use crate::state::text_matches_settings_query;
use crate::ShortcutView;

pub(super) fn draw_shortcuts(
    frame: &mut Painter<'_, '_>,
    clip: Rect,
    mut y: f32,
    shortcuts: &[ShortcutView<'static>],
    query: &str,
    metrics: SettingsMetrics,
    palette: &Palette,
) -> f32 {
    let shown = shortcuts
        .iter()
        .filter(|shortcut| query.is_empty() || shortcut_matches(shortcut, query))
        .collect::<Vec<_>>();
    if shown.is_empty() {
        let x = clip.x + metrics.scale(BODY_PAD + SETTING_INSET);
        let row = Rect::new(
            x,
            y + metrics.scale(22.0),
            (clip.right() - metrics.scale(BODY_PAD) - x).max(0.0),
            metrics.grow(30.0),
        );
        draw_centered(
            frame,
            row,
            "没有可用的快捷键",
            metrics,
            palette.text_dim,
            clip,
        );
        return row.bottom();
    }

    let mut index = 0;
    while index < shown.len() {
        let category = shown[index].category;
        let end = shown[index..]
            .iter()
            .position(|shortcut| shortcut.category != category)
            .map_or(shown.len(), |offset| index + offset);
        let title = Rect::new(
            clip.x + metrics.scale(BODY_PAD + SETTING_INSET),
            y,
            (clip.w - metrics.scale(BODY_PAD * 2.0 + SETTING_INSET)).max(0.0),
            metrics.grow(SECTION_TITLE),
        );
        frame.text(
            FontKind::Ui,
            metrics.small_font(),
            title.x,
            centered_baseline(frame, FontKind::Ui, metrics.small_font(), title),
            category,
            palette.text_dim,
            clip,
        );
        let group = Rect::new(
            clip.x + metrics.scale(BODY_PAD),
            title.bottom(),
            (clip.w - metrics.scale(BODY_PAD * 2.0)).max(0.0),
            (end - index) as f32 * metrics.grow(SHORTCUT_ROW),
        );
        frame.rect_clipped(group, palette.group_bg, metrics.radius(), clip);
        for (row_index, shortcut) in shown[index..end].iter().enumerate() {
            let row = Rect::new(
                group.x,
                group.y + row_index as f32 * metrics.grow(SHORTCUT_ROW),
                group.w,
                metrics.grow(SHORTCUT_ROW),
            );
            if row_index > 0 {
                frame.rect_clipped(
                    Rect::new(
                        row.x + metrics.scale(SETTING_INSET),
                        row.y,
                        (row.w - metrics.scale(SETTING_INSET * 2.0)).max(0.0),
                        1.0,
                    ),
                    palette.separator,
                    0.0,
                    clip,
                );
            }
            let key_width = (frame.measure(FontKind::Ui, metrics.small_font(), shortcut.keys)
                + metrics.scale(16.0))
            .min(row.w * 0.46)
            .max(metrics.scale(30.0));
            let key = Rect::new(
                row.right() - metrics.scale(9.0) - key_width,
                row.y + metrics.scale(8.0),
                key_width,
                row.h - metrics.scale(16.0),
            );
            frame.rect_clipped(key, palette.selected_inactive, metrics.scale(5.0), clip);
            draw_elided(
                frame,
                FontKind::Ui,
                metrics.small_font(),
                row.x + metrics.scale(SETTING_INSET),
                centered_baseline(frame, FontKind::Ui, metrics.small_font(), row),
                shortcut.label,
                (key.x - row.x - metrics.scale(SETTING_INSET + 7.0)).max(0.0),
                palette.text,
                clip,
            );
            draw_elided(
                frame,
                FontKind::Ui,
                metrics.small_font(),
                key.x + metrics.scale(8.0),
                centered_baseline(frame, FontKind::Ui, metrics.small_font(), key),
                shortcut.keys,
                (key.w - metrics.scale(16.0)).max(0.0),
                palette.text_muted,
                clip,
            );
        }
        y = group.bottom() + metrics.scale(SECTION_GAP);
        index = end;
    }
    y - metrics.scale(SECTION_GAP)
}

pub(super) fn global_hotkey_matches(query: &str) -> bool {
    text_matches_settings_query(
        query,
        &[
            "全局",
            "热键",
            "呼出",
            "隐藏",
            "快捷键",
            "自定义",
            "global",
            "hotkey",
            "shortcut",
            "toggle",
        ],
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_global_hotkey_section(
    frame: &mut Painter<'_, '_>,
    clip: Rect,
    y: f32,
    model: &dyn UiModel,
    state: &ShellState,
    metrics: SettingsMetrics,
    palette: &Palette,
    hits: &mut Vec<crate::HitRegion>,
) -> f32 {
    let title_row = Rect::new(
        clip.x + metrics.scale(BODY_PAD),
        y,
        (clip.w - metrics.scale(BODY_PAD * 2.0)).max(0.0),
        metrics.grow(SECTION_TITLE),
    );
    frame.text(
        FontKind::Ui,
        metrics.small_font(),
        title_row.x,
        centered_baseline(frame, FontKind::Ui, metrics.small_font(), title_row),
        "全局热键",
        palette.text_dim,
        clip,
    );
    let group = Rect::new(
        clip.x + metrics.scale(BODY_PAD),
        title_row.bottom(),
        (clip.w - metrics.scale(BODY_PAD * 2.0)).max(0.0),
        metrics.grow(SETTING_ROW),
    );
    frame.rect_clipped(group, palette.group_bg, metrics.radius(), clip);

    let recording = state.settings.recording_hotkey;
    let display = model.global_hotkey_display();
    let key_label = if recording {
        "请按下组合键…"
    } else if display.trim().is_empty() {
        "未设置"
    } else {
        display
    };
    let status = model.global_hotkey_status();
    let description = if recording {
        "需包含 ⌘ / Ctrl / ⌥，按 ⌫ 清除，按 Esc 取消"
    } else {
        status.unwrap_or("在任意应用中一键呼出或隐藏窗口（点击右侧自定义）")
    };
    let desc_color = if recording || status.is_some() {
        palette.accent
    } else {
        palette.text_muted
    };

    let control_height = metrics.grow(28.0);
    let reset_width = metrics.scale(48.0);
    let gap = metrics.scale(6.0);
    let key_btn_width =
        (frame.measure(FontKind::Ui, metrics.small_font(), key_label) + metrics.scale(22.0)).clamp(
            metrics.scale(84.0),
            (group.w * 0.36).max(metrics.scale(84.0)),
        );
    let reset_rect = Rect::new(
        group.right() - metrics.scale(SETTING_INSET) - reset_width,
        group.y + (group.h - control_height) / 2.0,
        reset_width,
        control_height,
    );
    let key_rect = Rect::new(
        reset_rect.x - gap - key_btn_width,
        reset_rect.y,
        key_btn_width,
        control_height,
    );

    let label_x = group.x + metrics.scale(SETTING_INSET);
    let label_room = (key_rect.x - label_x - metrics.scale(14.0)).max(0.0);
    let label_pad = metrics.scale(5.0);
    let label_height = ((group.h - label_pad * 2.0) / 2.0).max(0.0);
    let top = Rect::new(label_x, group.y + label_pad, label_room, label_height);
    let bottom = Rect::new(label_x, top.bottom(), label_room, label_height);
    draw_elided(
        frame,
        FontKind::Ui,
        metrics.font(),
        top.x,
        centered_baseline(frame, FontKind::Ui, metrics.font(), top),
        "呼出 / 隐藏 Wisp",
        top.w,
        palette.text,
        clip,
    );
    draw_elided(
        frame,
        FontKind::Ui,
        metrics.small_font(),
        bottom.x,
        centered_baseline(frame, FontKind::Ui, metrics.small_font(), bottom),
        description,
        bottom.w,
        desc_color,
        clip,
    );

    let key_bg = if recording {
        palette.selected
    } else if hovered(state, key_rect) {
        palette.hover
    } else {
        palette.editor_bg
    };
    frame.rect_clipped(key_rect, key_bg, metrics.radius(), clip);
    draw_outline(
        frame,
        key_rect,
        if recording {
            palette.accent
        } else {
            palette.border
        },
        metrics.radius(),
        clip,
    );
    draw_centered(
        frame,
        key_rect,
        key_label,
        metrics,
        if recording {
            palette.accent
        } else {
            palette.text
        },
        clip,
    );
    push_clipped_hit(hits, key_rect, clip, HitTarget::StartRecordGlobalHotkey);

    let reset_bg = if hovered(state, reset_rect) {
        palette.hover
    } else {
        palette.editor_bg
    };
    frame.rect_clipped(reset_rect, reset_bg, metrics.radius(), clip);
    draw_outline(frame, reset_rect, palette.border, metrics.radius(), clip);
    draw_centered(frame, reset_rect, "重置", metrics, palette.text_muted, clip);
    push_clipped_hit(hits, reset_rect, clip, HitTarget::ResetGlobalHotkey);

    group.bottom()
}

pub(super) fn shortcut_matches(shortcut: &ShortcutView<'_>, query: &str) -> bool {
    text_matches_settings_query(
        query,
        &[
            shortcut.category,
            shortcut.label,
            shortcut.keys,
            "快捷键",
            "shortcut",
        ],
    )
}
