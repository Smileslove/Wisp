// SPDX-License-Identifier: Apache-2.0
// Adapted from Winc's workspace top bar at commit
// d92e169e1ad59ee0512ce444d9adfd29a1ac541d for Jotray document tabs.

//! Tab-list projection and overflow-window selection.

use crate::backend::{FontKind, Painter, Stroke};
use crate::icons;
use crate::layout::{Layout, BUTTON, RADIUS_ROW, RADIUS_TAB, TAB_GAP, TAB_HEIGHT, UI_FONT};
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
pub(super) fn visible_tab_span(widths: &[f32], active: usize, room: f32) -> (usize, usize) {
    if widths.is_empty() || room <= 0.0 {
        return (0, 0);
    }
    let full = widths.iter().sum::<f32>() + TAB_GAP * widths.len().saturating_sub(1) as f32;
    if full <= room {
        return (0, widths.len());
    }

    let active = active.min(widths.len() - 1);
    let (mut start, mut end) = (active, active + 1);
    let mut used = widths[active].min(room);
    loop {
        let left = start
            .checked_sub(1)
            .filter(|&index| used + TAB_GAP + widths[index] <= room);
        let right = (end < widths.len())
            .then_some(end)
            .filter(|&index| used + TAB_GAP + widths[index] <= room);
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
        used += TAB_GAP + widths[next.0];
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

    let button_y = layout.top_bar.y + (layout.top_bar.h - BUTTON) / 2.0;
    let available = layout.tabs.w;
    let plus_room = BUTTON + TAB_GAP;
    let tabs_room = (available - plus_room).max(0.0);
    let tab_width_limit = tabs_room.max(TAB_WIDTH_MAX);
    let documents = open_document_indices(model);
    let active_document_index = model.active_document_index();
    let active = documents
        .iter()
        .position(|&index| Some(index) == active_document_index)
        .unwrap_or(0);
    let natural_widths: Vec<f32> = documents
        .iter()
        .map(|&index| {
            model.document(index).map_or(TAB_WIDTH_MIN, |document| {
                (frame.measure(FontKind::Ui, UI_FONT, document.name) + TAB_CHROME)
                    .ceil()
                    .clamp(TAB_WIDTH_MIN, tab_width_limit)
            })
        })
        .collect();
    let (start, end) = visible_tab_span(&natural_widths, active, tabs_room);

    let mut x = layout.tabs.x;
    let mut previous_plain = false;
    for tab_index in start..end {
        let document_index = documents[tab_index];
        let Some(document) = model.document(document_index) else {
            continue;
        };
        let tab_width =
            natural_widths[tab_index].min((layout.tabs.right() - BUTTON - TAB_GAP - x).max(0.0));
        if tab_width <= 0.0 {
            break;
        }
        let tab = Rect::new(
            x,
            button_y + (BUTTON - TAB_HEIGHT) / 2.0,
            tab_width,
            TAB_HEIGHT,
        );
        let active_tab = Some(document_index) == active_document_index;
        let tab_hovered = hovered(state, tab);
        let dragged = state
            .tab_drag()
            .is_some_and(|(from, _, moving)| moving && from == document_index);
        let plain = !active_tab && !tab_hovered && !dragged;
        if previous_plain && plain {
            let divider = Rect::new(
                tab.x - TAB_GAP / 2.0 - 0.5,
                tab.y + (tab.h - TAB_DIVIDER_HEIGHT) / 2.0,
                1.0,
                TAB_DIVIDER_HEIGHT,
            );
            frame.rect_clipped(divider, palette.tab_divider, 0.0, layout.top_bar);
        }
        previous_plain = plain;
        if active_tab {
            frame.rect_clipped(tab, palette.tab_fill, RADIUS_TAB, layout.top_bar);
        } else if tab_hovered {
            frame.rect_clipped(tab, palette.hover, RADIUS_TAB, layout.top_bar);
        }
        let tab_baseline = centered_baseline(frame, FontKind::Ui, UI_FONT, tab);
        let close = Rect::new(
            tab.right() - TAB_END_INSET - TAB_CLOSE_SIZE,
            tab.y + (tab.h - TAB_CLOSE_SIZE) / 2.0,
            TAB_CLOSE_SIZE,
            TAB_CLOSE_SIZE,
        );
        let icon_x = tab.x + TAB_ICON_INSET;
        let label_x = icon_x + icons::FILE_WIDTH + TAB_LABEL_GAP;
        let tab_clip = tab.intersect(layout.top_bar);
        icons::note(
            frame,
            (
                icon_x + icons::FILE_WIDTH / 2.0,
                ui_icon_center_y(frame, UI_FONT, tab),
            ),
            palette.text_muted,
            tab_clip,
        );
        draw_elided(
            frame,
            FontKind::Ui,
            UI_FONT,
            label_x,
            tab_baseline,
            document.name,
            (close.x - TAB_CLOSE_GAP - label_x).max(0.0),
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
            let dot = Rect::new(close.x + 5.0, close.y + 5.0, 6.0, 6.0);
            frame.rect_clipped(dot, palette.accent, 3.0, tab_clip);
        } else if tab_hovered || active_tab {
            let close_hovered = hovered(state, close);
            if close_hovered {
                frame.rect_clipped(close, palette.hover, close.h / 2.0, tab_clip);
            }
            icons::close(
                frame,
                center(close),
                6.5,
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
        x += tab_width + TAB_GAP;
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
                    target_rect.y + 3.0,
                    marker_x,
                    target_rect.bottom() - 3.0,
                )],
                2.0,
                palette.accent,
                layout.top_bar,
            );
        }
    }

    let plus = Rect::new(
        x.min(layout.tabs.right() - BUTTON).max(layout.tabs.x),
        button_y,
        BUTTON.min(layout.tabs.w),
        BUTTON,
    );
    draw_hover(frame, plus, state, palette, RADIUS_ROW);
    icons::plus(
        frame,
        center(plus),
        11.0,
        palette.text_muted,
        layout.top_bar,
    );
    output.hits.push((plus, HitTarget::NewDocument));
}

fn draw_view_switch(
    frame: &mut Painter<'_, '_>,
    layout: &Layout,
    state: &ShellState,
    palette: &Palette,
    output: &mut DrawOutput,
) {
    let track_width = 2.0 * SEGMENT_WIDTH + SEGMENT_SPACING + 2.0 * SEGMENT_PADDING;
    let track = Rect::new(
        (layout.sidebar.right() - SEGMENT_RIGHT_INSET - track_width)
            .max(layout.sidebar_button.right() + SEGMENT_TOGGLE_GAP),
        layout.sidebar_button.y + (BUTTON - SEGMENT_HEIGHT) / 2.0 - SEGMENT_PADDING,
        track_width,
        SEGMENT_HEIGHT + 2.0 * SEGMENT_PADDING,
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
    ]
    .into_iter()
    .enumerate()
    {
        let segment = Rect::new(
            track.x + SEGMENT_PADDING + index as f32 * (SEGMENT_WIDTH + SEGMENT_SPACING),
            track.y + SEGMENT_PADDING,
            SEGMENT_WIDTH,
            SEGMENT_HEIGHT,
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
        }
        output
            .hits
            .push((segment.intersect(layout.sidebar), target));
    }
}
