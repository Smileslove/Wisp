// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use crate::backend::Stroke;
use crate::font_catalog;
use crate::icons::{self, Direction};
use crate::state::font_picker_visible_rows;

pub(super) fn draw_toggle(
    frame: &mut Painter<'_, '_>,
    control: Rect,
    metrics: SettingsMetrics,
    selected: bool,
    focused: bool,
    action: HitTarget,
    palette: &Palette,
    clip: Rect,
    hits: &mut Vec<crate::HitRegion>,
) {
    let toggle_width = metrics.scale(38.0);
    let toggle_height = metrics.grow(22.0);
    let toggle = Rect::new(
        control.right() - toggle_width,
        control.y + (control.h - toggle_height) / 2.0,
        toggle_width,
        toggle_height,
    );
    let track = if selected {
        palette.accent_fill
    } else {
        palette.switch_off
    };
    frame.rect_clipped(toggle, track, toggle.h / 2.0, clip);
    let knob_size = (toggle.h - metrics.scale(6.0)).max(metrics.scale(10.0));
    let knob = Rect::new(
        if selected {
            toggle.right() - metrics.scale(3.0) - knob_size
        } else {
            toggle.x + metrics.scale(3.0)
        },
        toggle.y + (toggle.h - knob_size) / 2.0,
        knob_size,
        knob_size,
    );
    frame.rect_clipped(knob, palette.switch_knob, knob_size / 2.0, clip);
    if focused {
        focus_outline(
            frame,
            toggle.inset(-metrics.scale(1.0), -metrics.scale(1.0)),
            metrics,
            palette,
            clip,
        );
    }
    push_clipped_hit(hits, toggle, clip, action);
}

pub(super) fn draw_font_size_control(
    frame: &mut Painter<'_, '_>,
    control: Rect,
    metrics: SettingsMetrics,
    editor: bool,
    state: &ShellState,
    palette: &Palette,
    clip: Rect,
    hits: &mut Vec<crate::HitRegion>,
) {
    let (value, maximum) = if editor {
        (state.settings.options.clamped_font_size(), 32)
    } else {
        (state.settings.ui_font_size.clamp(10, 24), 24)
    };
    frame.rect_clipped(control, palette.editor_bg, metrics.radius(), clip);
    draw_outline(frame, control, palette.border, metrics.radius(), clip);
    let button = control.h;
    let minus = Rect::new(control.x, control.y, button, button);
    let plus = Rect::new(control.right() - button, control.y, button, button);
    for (rect, enabled, focused) in [
        (
            minus,
            value > 10,
            state.settings.keyboard
                && state.settings.focused
                    == if editor {
                        SettingsFocus::EditorFontSizeDecrease
                    } else {
                        SettingsFocus::UiFontSizeDecrease
                    },
        ),
        (
            plus,
            value < maximum,
            state.settings.keyboard
                && state.settings.focused
                    == if editor {
                        SettingsFocus::EditorFontSizeIncrease
                    } else {
                        SettingsFocus::UiFontSizeIncrease
                    },
        ),
    ] {
        if enabled && hovered(state, rect) {
            frame.rect_clipped(
                rect.inset(metrics.scale(2.0), metrics.scale(2.0)),
                palette.hover,
                metrics.scale(4.0),
                clip,
            );
        }
        if focused {
            focus_outline(
                frame,
                rect.inset(metrics.scale(1.0), metrics.scale(1.0)),
                metrics,
                palette,
                clip,
            );
        }
    }
    let cy = control.y + control.h / 2.0;
    frame.stroke(
        &[Stroke::Line(
            minus.x + metrics.scale(9.0),
            cy,
            minus.right() - metrics.scale(9.0),
            cy,
        )],
        metrics.scale(1.25),
        if value > 10 {
            palette.text
        } else {
            palette.text_dim
        },
        clip,
    );
    icons::plus(
        frame,
        center(plus),
        metrics.scale(10.0),
        if value < maximum {
            palette.text
        } else {
            palette.text_dim
        },
        clip,
    );
    draw_centered(
        frame,
        Rect::new(
            minus.right(),
            control.y,
            (plus.x - minus.right()).max(0.0),
            control.h,
        ),
        &value.to_string(),
        metrics,
        palette.text,
        clip,
    );
    if value > 10 {
        push_clipped_hit(
            hits,
            minus,
            clip,
            if editor {
                HitTarget::SetEditorFontSize(value - 1)
            } else {
                HitTarget::SetUiFontSize(value - 1)
            },
        );
    }
    if value < maximum {
        push_clipped_hit(
            hits,
            plus,
            clip,
            if editor {
                HitTarget::SetEditorFontSize(value + 1)
            } else {
                HitTarget::SetUiFontSize(value + 1)
            },
        );
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_line_height_control(
    frame: &mut Painter<'_, '_>,
    control: Rect,
    metrics: SettingsMetrics,
    state: &ShellState,
    palette: &Palette,
    clip: Rect,
    hits: &mut Vec<crate::HitRegion>,
) {
    let value = state.settings.options.clamped_line_height_percent();
    let minimum = crate::layout::MIN_LINE_HEIGHT_PERCENT;
    let maximum = crate::layout::MAX_LINE_HEIGHT_PERCENT;
    let step = crate::layout::LINE_HEIGHT_PERCENT_STEP;
    frame.rect_clipped(control, palette.editor_bg, metrics.radius(), clip);
    draw_outline(frame, control, palette.border, metrics.radius(), clip);
    let button = control.h;
    let minus = Rect::new(control.x, control.y, button, button);
    let plus = Rect::new(control.right() - button, control.y, button, button);
    for (rect, enabled, focused) in [
        (
            minus,
            value > minimum,
            state.settings.keyboard
                && state.settings.focused == SettingsFocus::EditorLineHeightDecrease,
        ),
        (
            plus,
            value < maximum,
            state.settings.keyboard
                && state.settings.focused == SettingsFocus::EditorLineHeightIncrease,
        ),
    ] {
        if enabled && hovered(state, rect) {
            frame.rect_clipped(
                rect.inset(metrics.scale(2.0), metrics.scale(2.0)),
                palette.hover,
                metrics.scale(4.0),
                clip,
            );
        }
        if focused {
            focus_outline(
                frame,
                rect.inset(metrics.scale(1.0), metrics.scale(1.0)),
                metrics,
                palette,
                clip,
            );
        }
    }
    let cy = control.y + control.h / 2.0;
    frame.stroke(
        &[Stroke::Line(
            minus.x + metrics.scale(9.0),
            cy,
            minus.right() - metrics.scale(9.0),
            cy,
        )],
        metrics.scale(1.25),
        if value > minimum {
            palette.text
        } else {
            palette.text_dim
        },
        clip,
    );
    icons::plus(
        frame,
        center(plus),
        metrics.scale(10.0),
        if value < maximum {
            palette.text
        } else {
            palette.text_dim
        },
        clip,
    );
    let label = format!("{:.1}x", value as f32 / 100.0);
    draw_centered(
        frame,
        Rect::new(
            minus.right(),
            control.y,
            (plus.x - minus.right()).max(0.0),
            control.h,
        ),
        &label,
        metrics,
        palette.text,
        clip,
    );
    if value > minimum {
        push_clipped_hit(
            hits,
            minus,
            clip,
            HitTarget::SetEditorLineHeight(value.saturating_sub(step).max(minimum)),
        );
    }
    if value < maximum {
        push_clipped_hit(
            hits,
            plus,
            clip,
            HitTarget::SetEditorLineHeight((value + step).min(maximum)),
        );
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_font_control(
    frame: &mut Painter<'_, '_>,
    control: Rect,
    metrics: SettingsMetrics,
    choice: SettingsChoice,
    state: &ShellState,
    palette: &Palette,
    clip: Rect,
    hits: &mut Vec<crate::HitRegion>,
) {
    if hovered(state, control) || state.settings.choice == Some(choice) {
        frame.rect_clipped(control, palette.hover, metrics.radius(), clip);
    } else {
        frame.rect_clipped(control, palette.editor_bg, metrics.radius(), clip);
    }
    draw_outline(frame, control, palette.border, metrics.radius(), clip);
    let focused = match choice {
        SettingsChoice::EditorFont => SettingsFocus::EditorFont,
        SettingsChoice::UiFont => SettingsFocus::UiFont,
        SettingsChoice::Indent => return,
    };
    if state.settings.keyboard && state.settings.focused == focused {
        focus_outline(frame, control, metrics, palette, clip);
    }
    let family = match choice {
        SettingsChoice::EditorFont => state.settings.editor_font_family.as_str(),
        SettingsChoice::UiFont => state.settings.ui_font_family.as_str(),
        SettingsChoice::Indent => "",
    };
    let label = if family.trim().is_empty() {
        if choice == SettingsChoice::EditorFont {
            "默认等宽字体"
        } else {
            "默认界面字体"
        }
    } else {
        family
    };
    let unavailable = !family.trim().is_empty()
        && font_catalog()
            .is_some_and(|catalog| !catalog.iter().any(|installed| installed.name == family));
    let unavailable_label = "不可用";
    let unavailable_width = if unavailable {
        frame.measure(FontKind::Ui, metrics.small_font(), unavailable_label) + metrics.scale(10.0)
    } else {
        0.0
    };
    let kind = if choice == SettingsChoice::EditorFont {
        FontKind::Mono
    } else {
        FontKind::Ui
    };
    draw_elided(
        frame,
        kind,
        metrics.small_font(),
        control.x + metrics.scale(9.0),
        centered_baseline(frame, kind, metrics.small_font(), control),
        label,
        (control.w - metrics.scale(31.0) - unavailable_width).max(0.0),
        palette.text,
        clip,
    );
    if unavailable {
        draw_centered(
            frame,
            Rect::new(
                control.right() - metrics.scale(24.0) - unavailable_width,
                control.y,
                unavailable_width,
                control.h,
            ),
            unavailable_label,
            metrics,
            palette.text_dim,
            clip,
        );
    }
    icons::chevron(
        frame,
        (
            control.right() - metrics.scale(13.0),
            control.y + control.h / 2.0,
        ),
        metrics.scale(6.0),
        Direction::Down,
        palette.text_muted,
        clip,
    );
    push_clipped_hit(hits, control, clip, HitTarget::ToggleSettingsChoice(choice));
}

pub(super) fn draw_indent_control(
    frame: &mut Painter<'_, '_>,
    control: Rect,
    metrics: SettingsMetrics,
    state: &ShellState,
    palette: &Palette,
    clip: Rect,
    hits: &mut Vec<crate::HitRegion>,
) {
    if hovered(state, control) || state.settings.choice == Some(SettingsChoice::Indent) {
        frame.rect_clipped(control, palette.hover, metrics.radius(), clip);
    } else {
        frame.rect_clipped(control, palette.editor_bg, metrics.radius(), clip);
    }
    draw_outline(frame, control, palette.border, metrics.radius(), clip);
    if state.settings.keyboard && state.settings.focused == SettingsFocus::Indent {
        focus_outline(frame, control, metrics, palette, clip);
    }
    let label = indent_label(state.settings.options.indent);
    draw_elided(
        frame,
        FontKind::Ui,
        metrics.small_font(),
        control.x + metrics.scale(9.0),
        centered_baseline(frame, FontKind::Ui, metrics.small_font(), control),
        &label,
        (control.w - metrics.scale(27.0)).max(0.0),
        palette.text,
        clip,
    );
    icons::chevron(
        frame,
        (
            control.right() - metrics.scale(12.0),
            control.y + control.h / 2.0,
        ),
        metrics.scale(6.0),
        Direction::Down,
        palette.text_muted,
        clip,
    );
    push_clipped_hit(
        hits,
        control,
        clip,
        HitTarget::ToggleSettingsChoice(SettingsChoice::Indent),
    );
}

pub(super) fn draw_indent_choices(
    frame: &mut Painter<'_, '_>,
    layout: &SettingsLayout,
    anchor: Rect,
    state: &ShellState,
    palette: &Palette,
    hits: &mut Vec<crate::HitRegion>,
) {
    let metrics = layout.metrics;
    let choices = [
        IndentStyle::Tabs,
        IndentStyle::Spaces(2),
        IndentStyle::Spaces(4),
        IndentStyle::Spaces(8),
    ];
    let row_height = metrics.grow(30.0);
    let height = choices.len() as f32 * row_height + metrics.scale(8.0);
    let below = anchor.bottom() + metrics.scale(4.0);
    let y = if below + height <= layout.card.bottom() - metrics.scale(6.0) {
        below
    } else {
        (anchor.y - height - metrics.scale(4.0)).max(layout.card.y + metrics.scale(6.0))
    };
    let width = metrics
        .scale(128.0)
        .min((layout.card.w - metrics.scale(12.0)).max(0.0));
    let popup = Rect::new(
        (anchor.right() - width).clamp(
            layout.card.x + metrics.scale(6.0),
            layout.card.right() - metrics.scale(6.0) - width,
        ),
        y,
        width,
        height,
    );
    frame.rect_clipped(popup, palette.editor_bg, metrics.radius(), layout.card);
    draw_outline(frame, popup, palette.border, metrics.radius(), layout.card);
    for (index, value) in choices.into_iter().enumerate() {
        let row = Rect::new(
            popup.x + metrics.scale(4.0),
            popup.y + metrics.scale(4.0) + index as f32 * row_height,
            popup.w - metrics.scale(8.0),
            row_height,
        );
        if (state.settings.keyboard && state.settings.focused == SettingsFocus::IndentChoice(value))
            || state.settings.options.indent == value
        {
            frame.rect_clipped(row, palette.selected_inactive, metrics.radius(), popup);
        } else if hovered(state, row) {
            frame.rect_clipped(row, palette.hover, metrics.radius(), popup);
        }
        frame.text(
            FontKind::Ui,
            metrics.small_font(),
            row.x + metrics.scale(9.0),
            centered_baseline(frame, FontKind::Ui, metrics.small_font(), row),
            &indent_label(value),
            palette.text,
            popup,
        );
        hits.push((row, HitTarget::SetIndent(value)));
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_font_choices(
    frame: &mut Painter<'_, '_>,
    layout: &SettingsLayout,
    anchor: Rect,
    choice: SettingsChoice,
    state: &ShellState,
    palette: &Palette,
    output: &mut DrawOutput,
) {
    let metrics = layout.metrics;
    let pad = metrics.scale(6.0);
    let gap = metrics.scale(4.0);
    let search_height = metrics.grow(30.0);
    let row_height = metrics.grow(30.0);
    let width = metrics
        .scale(360.0)
        .min((layout.card.w - pad * 2.0).max(0.0));
    let desired_height = pad * 2.0 + search_height + gap + row_height * 8.0;
    let height = desired_height.min((layout.card.h - pad * 2.0).max(search_height));
    let min_x = layout.card.x + pad;
    let max_x = layout.card.right() - pad - width;
    let x = (anchor.right() - width).clamp(min_x, max_x.max(min_x));
    let below = anchor.bottom() + gap;
    let min_y = layout.card.y + pad;
    let max_y = layout.card.bottom() - pad - height;
    let y = if below <= max_y {
        below
    } else {
        (anchor.y - gap - height).clamp(min_y, max_y.max(min_y))
    };
    let popup = Rect::new(x, y, width, height);
    frame.shadow(
        popup,
        metrics.radius(),
        metrics.scale(10.0),
        metrics.scale(2.0),
        palette.shadow,
    );
    frame.rect_clipped(popup, palette.editor_bg, metrics.radius(), layout.card);
    draw_outline(frame, popup, palette.border, metrics.radius(), layout.card);
    output.hits.push((popup, HitTarget::FocusSettingsSearch));

    let search = Rect::new(
        popup.x + pad,
        popup.y + pad,
        (popup.w - pad * 2.0).max(0.0),
        search_height,
    );
    draw_font_picker_search(frame, search, metrics, state, palette, popup, output);

    let list = Rect::new(
        popup.x + pad,
        search.bottom() + gap,
        (popup.w - pad * 2.0).max(0.0),
        (popup.bottom() - pad - search.bottom() - gap).max(0.0),
    );
    let visible_rows = font_picker_visible_rows(layout.card.h, state.settings.ui_font_size);
    let values = &state.settings.font_picker.items;
    let maximum = values.len().saturating_sub(visible_rows);
    let start = state.settings.font_picker.scroll_row.min(maximum);
    let current = match choice {
        SettingsChoice::EditorFont => state.settings.editor_font_family.as_str(),
        SettingsChoice::UiFont => state.settings.ui_font_family.as_str(),
        SettingsChoice::Indent => "",
    };
    let effective_current = if current.trim().is_empty() {
        Some("")
    } else {
        font_catalog().and_then(|catalog| {
            catalog
                .iter()
                .find(|family| family.name == current)
                .map(|family| family.name)
                .or(Some(""))
        })
    };

    if values.is_empty() {
        let message = if font_catalog().is_none() {
            "正在加载系统字体…"
        } else {
            "没有匹配的字体"
        };
        draw_centered(frame, list, message, metrics, palette.text_dim, popup);
    } else {
        for (visible_index, item) in values.iter().skip(start).take(visible_rows).enumerate() {
            let row = Rect::new(
                list.x,
                list.y + visible_index as f32 * row_height,
                list.w,
                row_height
                    .min((list.bottom() - list.y - visible_index as f32 * row_height).max(0.0)),
            );
            if row.h <= 0.0 {
                continue;
            }
            let selected = Some(item.name) == state.settings.font_picker.selected_name;
            if selected {
                frame.rect_clipped(row, palette.selected_inactive, metrics.radius(), list);
            } else if hovered(state, row) {
                frame.rect_clipped(row, palette.hover, metrics.radius(), list);
            }
            let label: std::borrow::Cow<'_, str> = if item.is_default {
                std::borrow::Cow::Borrowed(if choice == SettingsChoice::EditorFont {
                    "默认等宽字体"
                } else {
                    "默认界面字体"
                })
            } else {
                crate::state::format_font_display_name(item.name)
            };
            let active = effective_current == Some(item.name);
            let badge = if !item.is_default && item.monospace {
                "等宽"
            } else {
                ""
            };
            let badge_width = if badge.is_empty() {
                0.0
            } else {
                frame.measure(FontKind::Ui, metrics.small_font(), badge) + metrics.scale(14.0)
            };
            let active_width = if active { metrics.scale(16.0) } else { 0.0 };
            draw_elided(
                frame,
                FontKind::Ui,
                metrics.small_font(),
                row.x + metrics.scale(9.0),
                centered_baseline(frame, FontKind::Ui, metrics.small_font(), row),
                label.as_ref(),
                (row.w - metrics.scale(18.0) - badge_width - active_width).max(0.0),
                if active { palette.accent } else { palette.text },
                list,
            );
            if !badge.is_empty() {
                let badge_rect = Rect::new(
                    row.right() - metrics.scale(8.0) - active_width - badge_width,
                    row.y,
                    badge_width,
                    row.h,
                );
                draw_centered(frame, badge_rect, badge, metrics, palette.text_dim, list);
            }
            if active {
                draw_centered(
                    frame,
                    Rect::new(
                        row.right() - metrics.scale(22.0),
                        row.y,
                        metrics.scale(16.0),
                        row.h,
                    ),
                    "•",
                    metrics,
                    palette.accent,
                    list,
                );
            }
            output.hits.push((
                row,
                if choice == SettingsChoice::EditorFont {
                    HitTarget::SetEditorFontFamily(item.name)
                } else {
                    HitTarget::SetUiFontFamily(item.name)
                },
            ));
        }
        if font_catalog().is_none() {
            let loading_index = values.len().saturating_sub(start).min(visible_rows);
            if loading_index < visible_rows {
                let loading = Rect::new(
                    list.x,
                    list.y + loading_index as f32 * row_height,
                    list.w,
                    row_height
                        .min((list.bottom() - list.y - loading_index as f32 * row_height).max(0.0)),
                );
                draw_centered(
                    frame,
                    loading,
                    "正在加载系统字体…",
                    metrics,
                    palette.text_dim,
                    list,
                );
            }
        }
        if maximum > 0 {
            draw_scrollbar(
                frame,
                list,
                start as f32 * row_height,
                maximum as f32 * row_height,
                values.len() as f32 * row_height,
                metrics,
                palette,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_font_picker_search(
    frame: &mut Painter<'_, '_>,
    search: Rect,
    metrics: SettingsMetrics,
    state: &ShellState,
    palette: &Palette,
    clip: Rect,
    output: &mut DrawOutput,
) {
    frame.rect_clipped(
        search.inset(-metrics.scale(1.0), -metrics.scale(1.0)),
        palette.accent,
        metrics.radius() + metrics.scale(1.0),
        clip,
    );
    frame.rect_clipped(search, palette.editor_bg, metrics.radius(), clip);
    icons::search(
        frame,
        (search.x + metrics.scale(13.0), search.y + search.h / 2.0),
        palette.text_dim,
        search,
    );
    let query = &state.settings.font_picker.query;
    let has_query = !query.is_empty();
    let clear = Rect::new(
        search.right() - metrics.scale(25.0),
        search.y + metrics.scale(3.0),
        metrics.scale(22.0),
        search.h - metrics.scale(6.0),
    );
    let right = if has_query {
        clear.x - metrics.scale(2.0)
    } else {
        search.right() - metrics.scale(7.0)
    };
    let text_clip = Rect::new(
        search.x + metrics.scale(25.0),
        search.y,
        (right - search.x - metrics.scale(25.0)).max(0.0),
        search.h,
    );
    let query_width = frame.measure(FontKind::Ui, metrics.small_font(), query);
    let preedit_width = state.preedit.as_ref().map_or(0.0, |preedit| {
        frame.measure(
            FontKind::Ui,
            metrics.small_font(),
            &preedit.text.replace(['\n', '\r'], " "),
        )
    });
    let caret_width = metrics.scale(SEARCH_CARET_WIDTH);
    let available = (text_clip.w - caret_width - metrics.scale(0.5)).max(0.0);
    let text_x = text_clip.x - (query_width + preedit_width - available).max(0.0);
    let baseline = centered_baseline(frame, FontKind::Ui, metrics.small_font(), search);
    if query.is_empty() && state.preedit.is_none() {
        frame.text(
            FontKind::Ui,
            metrics.small_font(),
            text_clip.x,
            baseline,
            "搜索系统字体",
            palette.text_dim,
            text_clip,
        );
    } else {
        if state.settings.font_picker.query_all_selected && has_query {
            frame.rect_clipped(
                Rect::new(
                    text_x,
                    search.y + metrics.scale(5.0),
                    query_width.max(metrics.scale(2.0)),
                    search.h - metrics.scale(10.0),
                ),
                palette.selection,
                metrics.scale(3.0),
                text_clip,
            );
        }
        frame.text(
            FontKind::Ui,
            metrics.small_font(),
            text_x,
            baseline,
            query,
            palette.text,
            text_clip,
        );
    }
    let mut caret_x = text_x + query_width;
    if let Some(preedit) = state
        .preedit
        .as_ref()
        .filter(|value| !value.text.is_empty())
    {
        caret_x = draw_inline_preedit(
            frame,
            preedit,
            caret_x,
            baseline,
            search,
            FontKind::Ui,
            metrics.small_font(),
            palette,
            text_clip,
        );
    } else if state.caret_visible && !state.settings.font_picker.query_all_selected {
        frame.rect_clipped(
            Rect::new(
                caret_x,
                search.y + metrics.scale(6.0),
                caret_width,
                search.h - metrics.scale(12.0),
            ),
            palette.caret,
            caret_width / 2.0,
            text_clip,
        );
    }
    output.caret_rect = Some(Rect::new(
        caret_x.clamp(
            text_clip.x,
            (text_clip.right() - caret_width).max(text_clip.x),
        ),
        search.y + metrics.scale(6.0),
        caret_width,
        search.h - metrics.scale(12.0),
    ));
    output.hits.push((search, HitTarget::FocusSettingsSearch));
    if has_query {
        if hovered(state, clear) {
            frame.rect_clipped(clear, palette.hover, metrics.radius(), search);
        }
        icons::close(
            frame,
            center(clear),
            metrics.scale(7.0),
            palette.text_muted,
            search,
        );
        output.hits.push((clear, HitTarget::ClearSettingsSearch));
    }
}
