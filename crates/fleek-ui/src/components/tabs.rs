// SPDX-License-Identifier: Apache-2.0
// Adapted from Winc's workspace top bar at commit
// d92e169e1ad59ee0512ce444d9adfd29a1ac541d for Fleek document tabs.

//! Tab-list projection and overflow-window selection.

use crate::backend::{FontKind, Painter, Stroke};
use crate::icons;
use crate::layout::{
    Layout, BUTTON, RADIUS_ROW, RADIUS_TAB, TAB_GAP, TAB_HEIGHT, UI_FONT, UI_FONT_SMALL,
};
use crate::theme::Palette;
use crate::{HitTarget, Rect, ShellState, SidebarView, UiModel};

use super::common::{center, centered_baseline, draw_elided, draw_hover, draw_outline, hovered};
use super::DrawOutput;

const TAB_WIDTH_MIN: f32 = 80.0;
const TAB_WIDTH_MAX: f32 = 180.0;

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
        let left = (layout.sidebar_button.right() + 4.0).max(layout.sidebar.x + 8.0);
        let track = Rect::new(
            left,
            layout.sidebar.y + 7.0,
            (layout.sidebar.right() - left - 8.0).max(0.0),
            26.0,
        );
        if track.w > 8.0 {
            frame.rect_clipped(track, palette.hover, RADIUS_TAB, layout.sidebar);
            let half = track.w / 2.0;
            for (index, (label, target, selected)) in [
                (
                    "Notes",
                    HitTarget::ShowNotes,
                    state.sidebar_view == SidebarView::Notes,
                ),
                (
                    "Search",
                    HitTarget::ShowSearch,
                    state.sidebar_view == SidebarView::Search,
                ),
            ]
            .into_iter()
            .enumerate()
            {
                let segment = Rect::new(track.x + index as f32 * half, track.y, half, track.h);
                if selected {
                    frame.rect_clipped(
                        segment.inset(1.5, 1.5),
                        palette.tab_fill,
                        RADIUS_ROW,
                        layout.sidebar,
                    );
                    draw_outline(
                        frame,
                        segment.inset(1.5, 1.5),
                        palette.border,
                        RADIUS_ROW,
                        layout.sidebar,
                    );
                } else if hovered(state, segment) {
                    frame.rect_clipped(segment, palette.hover, RADIUS_ROW, layout.sidebar);
                }
                let icon_x = if segment.w >= 62.0 {
                    segment.x + 15.0
                } else {
                    segment.x + segment.w / 2.0
                };
                let icon_color = if hovered(state, segment) {
                    palette.text
                } else {
                    palette.text_muted
                };
                if index == 0 {
                    icons::files(
                        frame,
                        (icon_x, segment.y + segment.h / 2.0),
                        icon_color,
                        layout.sidebar,
                    );
                } else {
                    icons::search(
                        frame,
                        (icon_x, segment.y + segment.h / 2.0),
                        icon_color,
                        layout.sidebar,
                    );
                }
                if segment.w >= 62.0 {
                    draw_elided(
                        frame,
                        FontKind::Ui,
                        UI_FONT_SMALL,
                        segment.x + 27.0,
                        centered_baseline(frame, FontKind::Ui, UI_FONT_SMALL, segment),
                        label,
                        (segment.w - 31.0).max(0.0),
                        icon_color,
                        layout.sidebar,
                    );
                }
                output.hits.push((segment, target));
            }
        }
    }

    let button_y = layout.top_bar.y + (layout.top_bar.h - BUTTON) / 2.0;
    let available = layout.tabs.w;
    let plus_room = BUTTON + TAB_GAP;
    let tabs_room = (available - plus_room).max(0.0);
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
                (frame.measure(FontKind::Ui, UI_FONT, document.name) + 42.0)
                    .clamp(TAB_WIDTH_MIN, TAB_WIDTH_MAX)
            })
        })
        .collect();
    let (start, end) = visible_tab_span(&natural_widths, active, tabs_room);

    let mut x = layout.tabs.x;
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
        if active_tab {
            frame.rect_clipped(tab, palette.tab_fill, RADIUS_TAB, layout.top_bar);
        } else if hovered(state, tab) {
            frame.rect_clipped(tab, palette.hover, RADIUS_TAB, layout.top_bar);
        }
        let tab_baseline = centered_baseline(frame, FontKind::Ui, UI_FONT, tab);
        let close = Rect::new(tab.right() - 25.0, tab.y + 3.0, 20.0, tab.h - 6.0);
        let tab_hovered = hovered(state, tab);
        draw_elided(
            frame,
            FontKind::Ui,
            UI_FONT,
            tab.x + 10.0,
            tab_baseline,
            document.name,
            (tab.w - 39.0).max(0.0),
            if active_tab {
                palette.text
            } else {
                palette.text_muted
            },
            layout.top_bar,
        );
        output
            .hits
            .push((tab, HitTarget::SelectDocument(document_index)));
        output.tab_slots.push((tab, document_index));
        if document.dirty && !tab_hovered {
            let dot = Rect::new(close.x + 7.0, close.y + 6.0, 6.0, 6.0);
            frame.rect_clipped(dot, palette.accent, 3.0, layout.top_bar);
        } else if tab_hovered || active_tab {
            if hovered(state, close) {
                frame.rect_clipped(close, palette.hover, RADIUS_ROW, layout.top_bar);
            }
            icons::close(
                frame,
                center(close),
                7.0,
                palette.text_muted,
                layout.top_bar,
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
