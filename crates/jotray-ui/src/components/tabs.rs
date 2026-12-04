// SPDX-License-Identifier: Apache-2.0
// Adapted from Winc's workspace top bar at commit
// d92e169e1ad59ee0512ce444d9adfd29a1ac541d for Jotray document tabs.

//! Tab-list projection and overflow-window selection.

use crate::backend::{FontKind, Painter, Stroke};
use crate::icons;
#[cfg(test)]
use crate::layout::TAB_GAP;
use crate::layout::{Layout, RADIUS_ROW, RADIUS_TAB};
use crate::theme::{mix, Palette, BLACK, WHITE};
use crate::{HitTarget, Rect, ShellState, SidebarView, UiModel};

use super::common::{
    center, centered_baseline, draw_elided, draw_hover, hovered, ui_icon_center_y,
};
use super::DrawOutput;

const TAB_WIDTH_MIN: f32 = 80.0;
const TAB_WIDTH_MAX: f32 = 180.0;
// Winc's tab chrome: leading inset, file icon, label gap, trailing gap,
// close target, and trailing inset. Long names may use the available strip.
const TAB_ICON_INSET: f32 = 10.0;
const TAB_LABEL_GAP: f32 = 7.0;
const TAB_CLOSE_GAP: f32 = 6.0;
const TAB_CLOSE_SIZE: f32 = 16.0;
const TAB_END_INSET: f32 = 6.0;
const TAB_CHROME: f32 = TAB_ICON_INSET
    + icons::FILE_WIDTH
    + TAB_LABEL_GAP
    + TAB_CLOSE_GAP
    + TAB_CLOSE_SIZE
    + TAB_END_INSET;
const TAB_DIVIDER_HEIGHT: f32 = 14.0;

// Match Winc's icon-only sidebar segments, including the two-pixel track rim.
const SEGMENT_WIDTH: f32 = 28.0;
const SEGMENT_HEIGHT: f32 = 22.0;
const SEGMENT_SPACING: f32 = 2.0;
const SEGMENT_PADDING: f32 = 2.0;
const SEGMENT_TOGGLE_GAP: f32 = 6.0;
const SEGMENT_RIGHT_INSET: f32 = 8.0;

pub(super) fn open_document_indices(model: &dyn UiModel) -> Vec<usize> {
    (0..model.open_tab_count())
        .filter_map(|tab| model.open_tab_document(tab))
        .collect()
}

pub(super) fn document_is_open(model: &dyn UiModel, document_index: usize) -> bool {
    (0..model.open_tab_count()).any(|tab| model.open_tab_document(tab) == Some(document_index))
}

/// Choose a contiguous natural-width tab window that always includes active.
#[cfg(test)]
pub(super) fn visible_tab_span(widths: &[f32], active: usize, room: f32) -> (usize, usize) {
    visible_tab_span_with_gap(widths, active, room, TAB_GAP)
}

fn visible_tab_span_with_gap(widths: &[f32], active: usize, room: f32, gap: f32) -> (usize, usize) {
    if widths.is_empty() || room <= 0.0 {
        return (0, 0);
    }
    let full = widths.iter().sum::<f32>() + gap * widths.len().saturating_sub(1) as f32;
    if full <= room {
        return (0, widths.len());
    }

    let active = active.min(widths.len() - 1);
    let (mut start, mut end) = (active, active + 1);
    let mut used = widths[active].min(room);
    loop {
        let left = start
            .checked_sub(1)
            .filter(|&index| used + gap + widths[index] <= room);
        let right = (end < widths.len())
            .then_some(end)
            .filter(|&index| used + gap + widths[index] <= room);
        let next = match (left, right) {
            (Some(left), Some(right)) => {
                if active - start < end - active {
                    (left, true)
                } else {
                    (right, false)
                }
            }
            (Some(left), None) => (left, true),
            (None, Some(right)) => (right, false),
            (None, None) => break,
        };
        used += gap + widths[next.0];
        if next.1 {
            start = next.0;
        } else {
            end = next.0 + 1;
        }
    }
    (start, end)
}

pub(super) fn draw_top_bar(
    frame: &mut Painter<'_, '_>,
    layout: &Layout,
    model: &dyn UiModel,
    state: &ShellState,
    palette: &Palette,
    output: &mut DrawOutput,
) {
    let metrics = layout.metrics;
    let toggle_clip = if layout.sidebar_visible {
        layout.sidebar
    } else {
        layout.main_island()
    };
    draw_hover(frame, layout.sidebar_button, state, palette, RADIUS_ROW);
    icons::sidebar(
        frame,
        center(layout.sidebar_button),
        layout.sidebar_visible,
        palette.text_muted,
        toggle_clip,
    );
    output
        .hits
        .push((layout.sidebar_button, HitTarget::ToggleSidebar));

    if layout.sidebar_visible {
        draw_view_switch(frame, layout, state, palette, output);
    }

    let pinned = model.window_options().always_on_top;
    let button_y = layout.top_bar.y + (layout.top_bar.h - metrics.button_size) / 2.0;
    let pin_rect = Rect::new(
        (layout.tabs.right() - metrics.button_size).max(layout.tabs.x),
        button_y,
        metrics.button_size.min(layout.tabs.w),
        metrics.button_size,
    );
    draw_pin_button(
        frame,
        pin_rect,
        pinned,
        state,
        palette,
        layout.top_bar,
        output,
    );

    if state.sidebar_view == SidebarView::Tools {
        draw_tools_top_bar(
            frame,
            layout,
            pin_rect.x - metrics.tab_gap,
            state,
            palette,
            output,
        );
        return;
    }

    let tabs_right = (pin_rect.x - metrics.tab_gap).max(layout.tabs.x);
    let available = (tabs_right - layout.tabs.x).max(0.0);
    let plus_room = metrics.button_size + metrics.tab_gap;
    let tabs_room = (available - plus_room).max(0.0);
    let tab_width_limit = tabs_room.max(metrics.scale(TAB_WIDTH_MAX));
    let documents = open_document_indices(model);
    let active_document_index = model.active_document_index();
    let active = documents
        .iter()
        .position(|&index| Some(index) == active_document_index)
        .unwrap_or(0);
    let natural_widths: Vec<f32> = documents
        .iter()
        .map(|&index| {
            model
                .document(index)
                .map_or(metrics.scale(TAB_WIDTH_MIN), |document| {
                    (frame.measure(FontKind::Ui, metrics.ui_font_size, document.name)
                        + metrics.scale(TAB_CHROME))
                    .ceil()
                    .clamp(metrics.scale(TAB_WIDTH_MIN), tab_width_limit)
                })
        })
        .collect();
    let (start, end) =
        visible_tab_span_with_gap(&natural_widths, active, tabs_room, metrics.tab_gap);

    let mut x = layout.tabs.x;
    let mut previous_plain = false;
    for tab_index in start..end {
        let document_index = documents[tab_index];
        let Some(document) = model.document(document_index) else {
            continue;
        };
        let tab_width = natural_widths[tab_index]
            .min((tabs_right - metrics.button_size - metrics.tab_gap - x).max(0.0));
        if tab_width <= 0.0 {
            break;
        }
        let tab = Rect::new(
            x,
            button_y + (metrics.button_size - metrics.tab_height) / 2.0,
            tab_width,
            metrics.tab_height,
        );
        let active_tab = Some(document_index) == active_document_index;
        let tab_hovered = hovered(state, tab);
        let dragged = state
            .tab_drag()
            .is_some_and(|(from, _, moving)| moving && from == document_index);
        let plain = !active_tab && !tab_hovered && !dragged;
        if previous_plain && plain {
            let divider = Rect::new(
                tab.x - metrics.tab_gap / 2.0 - 0.5,
                tab.y + (tab.h - metrics.scale(TAB_DIVIDER_HEIGHT)) / 2.0,
                1.0,
                metrics.scale(TAB_DIVIDER_HEIGHT),
            );
            frame.rect_clipped(divider, palette.tab_divider, 0.0, layout.top_bar);
        }
        previous_plain = plain;
        if active_tab {
            frame.rect_clipped(tab, palette.tab_fill, RADIUS_TAB, layout.top_bar);
        } else if tab_hovered {
            frame.rect_clipped(tab, palette.hover, RADIUS_TAB, layout.top_bar);
        }
        let tab_baseline = centered_baseline(frame, FontKind::Ui, metrics.ui_font_size, tab);
        let tab_end_inset = metrics.scale(TAB_END_INSET);
        let tab_close_size = metrics.scale(TAB_CLOSE_SIZE);
        let close = Rect::new(
            tab.right() - tab_end_inset - tab_close_size,
            tab.y + (tab.h - tab_close_size) / 2.0,
            tab_close_size,
            tab_close_size,
        );
        let icon_x = tab.x + metrics.scale(TAB_ICON_INSET);
        let label_x = icon_x + icons::FILE_WIDTH + metrics.scale(TAB_LABEL_GAP);
        let tab_clip = tab.intersect(layout.top_bar);
        icons::note(
            frame,
            (
                icon_x + icons::FILE_WIDTH / 2.0,
                ui_icon_center_y(frame, metrics.ui_font_size, tab),
            ),
            palette.text_muted,
            tab_clip,
        );
        draw_elided(
            frame,
            FontKind::Ui,
            metrics.ui_font_size,
            label_x,
            tab_baseline,
            document.name,
            (close.x - metrics.scale(TAB_CLOSE_GAP) - label_x).max(0.0),
            if active_tab {
                palette.text
            } else {
                palette.text_muted
            },
            tab_clip,
        );
        output
            .hits
            .push((tab, HitTarget::SelectDocument(document_index)));
        output.tab_slots.push((tab, document_index));
        if document.dirty && !tab_hovered {
            let dot_size = metrics.scale(6.0);
            let dot = Rect::new(
                close.x + (close.w - dot_size) / 2.0,
                close.y + (close.h - dot_size) / 2.0,
                dot_size,
                dot_size,
            );
            frame.rect_clipped(dot, palette.accent, dot_size / 2.0, tab_clip);
        } else if tab_hovered || active_tab {
            let close_hovered = hovered(state, close);
            if close_hovered {
                frame.rect_clipped(close, palette.hover, close.h / 2.0, tab_clip);
            }
            icons::close(
                frame,
                center(close),
                metrics.scale(6.5),
                if close_hovered {
                    palette.text_muted
                } else {
                    palette.text_dim
                },
                tab_clip,
            );
        }
        output
            .hits
            .push((close, HitTarget::CloseDocument(document_index)));
        x += tab_width + metrics.tab_gap;
    }

    if let Some((from, target, true)) = state.tab_drag() {
        if let Some((target_rect, _)) = output
            .tab_slots
            .iter()
            .find(|(_, document_index)| *document_index == target)
        {
            let marker_x = if documents
                .iter()
                .position(|&index| index == target)
                .unwrap_or(0)
                < documents
                    .iter()
                    .position(|&index| index == from)
                    .unwrap_or(0)
            {
                target_rect.x - 1.0
            } else {
                target_rect.right() + 1.0
            };
            frame.stroke(
                &[Stroke::Line(
                    marker_x,
                    target_rect.y + metrics.scale(3.0),
                    marker_x,
                    target_rect.bottom() - metrics.scale(3.0),
                )],
                2.0,
                palette.accent,
                layout.top_bar,
            );
        }
    }

    let plus = Rect::new(
        x.min(tabs_right - metrics.button_size).max(layout.tabs.x),
        button_y,
        metrics.button_size.min(available),
        metrics.button_size,
    );
    draw_hover(frame, plus, state, palette, RADIUS_ROW);
    icons::plus(
        frame,
        center(plus),
        metrics.scale(11.0),
        palette.text_muted,
        layout.top_bar,
    );
    output.hits.push((plus, HitTarget::NewDocument));
}

fn draw_pin_button(
    frame: &mut Painter<'_, '_>,
    rect: Rect,
    pinned: bool,
    state: &ShellState,
    palette: &Palette,
    clip: Rect,
    output: &mut DrawOutput,
) {
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return;
    }
    let is_hovered = hovered(state, rect);
    if pinned {
        frame.rect_clipped(rect, palette.selected, RADIUS_ROW, clip);
    } else if is_hovered {
        frame.rect_clipped(rect, palette.hover, RADIUS_ROW, clip);
    }
    let color = if pinned {
        palette.accent
    } else if is_hovered {
        palette.text
    } else {
        palette.text_dim
    };
    icons::pin(frame, center(rect), pinned, color, clip);
    output.hits.push((rect, HitTarget::SetAlwaysOnTop(!pinned)));
}

fn draw_tools_top_bar(
    frame: &mut Painter<'_, '_>,
    layout: &Layout,
    right_limit: f32,
    state: &ShellState,
    palette: &Palette,
    output: &mut DrawOutput,
) {
    let metrics = layout.metrics;
    let bar = Rect::new(
        layout.tabs.x,
        layout.tabs.y,
        (right_limit - layout.tabs.x).max(0.0),
        layout.tabs.h,
    );
    let title = format!("工具箱  /  {}", state.active_tool.title());
    let title_base = centered_baseline(frame, FontKind::Ui, metrics.ui_font_size, bar);
    frame.text(
        FontKind::Ui,
        metrics.ui_font_size,
        bar.x + metrics.scale(6.0),
        title_base,
        &title,
        palette.text,
        bar,
    );

    let back_label = "← 返回笔记";
    let small_font = metrics.ui_font_small;
    let text_w = frame.measure(FontKind::Ui, small_font, back_label);
    let btn_w = text_w + metrics.scale(14.0);
    let btn_h = metrics.scale(24.0);
    let btn = Rect::new(
        (bar.right() - btn_w - metrics.scale(4.0)).max(bar.x),
        bar.y + (bar.h - btn_h) * 0.5,
        btn_w,
        btn_h,
    );
    if hovered(state, btn) {
        frame.rect_clipped(btn, palette.hover, RADIUS_ROW, bar);
    } else {
        frame.rect_clipped(btn, palette.group_bg, RADIUS_ROW, bar);
    }
    let btn_base = centered_baseline(frame, FontKind::Ui, small_font, btn);
    frame.text(
        FontKind::Ui,
        small_font,
        btn.x + metrics.scale(7.0),
        btn_base,
        back_label,
        palette.text_muted,
        btn,
    );
    output.hits.push((btn, HitTarget::ShowNotes));
}

fn draw_view_switch(
    frame: &mut Painter<'_, '_>,
    layout: &Layout,
    state: &ShellState,
    palette: &Palette,
    output: &mut DrawOutput,
) {
    let metrics = layout.metrics;
    let segment_width = metrics.scale(SEGMENT_WIDTH);
    let segment_height = metrics.scale(SEGMENT_HEIGHT);
    let segment_spacing = metrics.scale(SEGMENT_SPACING);
    let segment_padding = metrics.scale(SEGMENT_PADDING);
    let track_width = 3.0 * segment_width + 2.0 * segment_spacing + 2.0 * segment_padding;
    let track = Rect::new(
        (layout.sidebar.right() - metrics.scale(SEGMENT_RIGHT_INSET) - track_width)
            .max(layout.sidebar_button.right() + metrics.scale(SEGMENT_TOGGLE_GAP)),
        layout.sidebar_button.y + (layout.sidebar_button.h - segment_height) / 2.0
            - segment_padding,
        track_width,
        segment_height + 2.0 * segment_padding,
    );
    frame.rect_clipped(track, palette.hover, RADIUS_TAB, layout.sidebar);
    let track_bg = mix(palette.hover, palette.sidebar_bg, palette.hover.a);
    let (raised, edge) = if palette.dark {
        (mix(WHITE, track_bg, 0.09), mix(WHITE, track_bg, 0.14))
    } else {
        (WHITE, mix(BLACK, track_bg, 0.08))
    };
    for (index, (view, target)) in [
        (SidebarView::Notes, HitTarget::ShowNotes),
        (SidebarView::Search, HitTarget::ShowSearch),
        (SidebarView::Tools, HitTarget::ShowTools),
    ]
    .into_iter()
    .enumerate()
    {
        let segment = Rect::new(
            track.x + segment_padding + index as f32 * (segment_width + segment_spacing),
            track.y + segment_padding,
            segment_width,
            segment_height,
        );
        if state.sidebar_view == view {
            frame.rect_clipped(segment, edge, RADIUS_ROW, layout.sidebar);
            frame.rect_clipped(
                segment.inset(0.5, 0.5),
                raised,
                RADIUS_ROW - 0.5,
                layout.sidebar,
            );
        } else if hovered(state, segment) {
            frame.rect_clipped(segment, palette.hover, RADIUS_ROW, layout.sidebar);
        }
        let color = if hovered(state, segment) {
            palette.text
        } else {
            palette.text_muted
        };
        match view {
            SidebarView::Notes => icons::files(frame, center(segment), color, layout.sidebar),
            SidebarView::Search => icons::search(frame, center(segment), color, layout.sidebar),
            SidebarView::Tools => icons::tools(frame, center(segment), color, layout.sidebar),
        }
        output
            .hits
            .push((segment.intersect(layout.sidebar), target));
    }
}
