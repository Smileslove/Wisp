// SPDX-License-Identifier: Apache-2.0
// Adapted from Winc's workspace sidebar/search views at commit
// d92e169e1ad59ee0512ce444d9adfd29a1ac541d for Jotray documents and blocks.

//! Flat note navigation and workspace search.

use crate::backend::{FontKind, Painter};
use crate::icons;
use crate::layout::{Layout, RADIUS_ROW, ROW_HEIGHT, UI_FONT, UI_FONT_SMALL};
use crate::theme::Palette;
use crate::{HitRegion, HitTarget, Rect, ShellState, SidebarView, UiModel};

use super::common::{
    center, centered_baseline, draw_elided, draw_hover, draw_inline_preedit, draw_outline,
    first_line, hovered, push_clipped_hit, single_line, ui_icon_center_y,
};
use super::DrawOutput;

const SIDEBAR_PAD: f32 = 8.0;
const SEARCH_FIELD_HEIGHT: f32 = 32.0;
const SEARCH_RESULT_HEIGHT: f32 = 48.0;

fn paint_note_row(
    frame: &mut Painter<'_, '_>,
    row: Rect,
    selected: bool,
    state: &ShellState,
    palette: &Palette,
    clip: Rect,
) {
    if selected {
        frame.rect_clipped(
            row,
            palette.selected_unfocused,
            crate::layout::RADIUS_ROW,
            clip,
        );
    } else if hovered(state, row) {
        frame.rect_clipped(row, palette.hover, crate::layout::RADIUS_ROW, clip);
    }
}

pub(super) fn vertically_visible(row: Rect, clip: Rect) -> bool {
    row.bottom() > clip.y && row.y < clip.bottom()
}

pub(super) fn draw_sidebar(
    frame: &mut Painter<'_, '_>,
    layout: &Layout,
    model: &dyn UiModel,
    state: &ShellState,
    palette: &Palette,
    output: &mut DrawOutput,
) {
    if !layout.sidebar_visible {
        return;
    }

    if state.sidebar_view == SidebarView::Search {
        draw_search_sidebar(frame, layout, model, state, palette, output);
        draw_sidebar_footer(frame, layout, state, palette, &mut output.hits);
        return;
    }

    let rows = model.document_count();
    let content_height = SIDEBAR_PAD + rows as f32 * ROW_HEIGHT + SIDEBAR_PAD;
    output.max_sidebar_scroll_y = (content_height - layout.tree.h).max(0.0);
    let scroll = state
        .sidebar_scroll_y
        .min(output.max_sidebar_scroll_y)
        .max(0.0);
    let mut y = layout.tree.y + SIDEBAR_PAD - scroll;
    let active_document_index = model.active_document_index();
    frame.within(layout.tree, |frame| {
        for document_index in 0..model.document_count() {
            let Some(document) = model.document(document_index) else {
                continue;
            };
            let active_document = Some(document_index) == active_document_index;
            let row = Rect::new(
                layout.tree.x + 4.0,
                y,
                (layout.tree.w - 8.0).max(0.0),
                ROW_HEIGHT,
            );
            if vertically_visible(row, layout.tree) {
                paint_note_row(frame, row, active_document, state, palette, layout.tree);
                icons::note(
                    frame,
                    (row.x + 13.0, ui_icon_center_y(frame, UI_FONT, row)),
                    if active_document {
                        palette.text_muted
                    } else {
                        palette.text_dim
                    },
                    layout.tree,
                );
                let row_baseline = centered_baseline(frame, FontKind::Ui, UI_FONT, row);
                draw_elided(
                    frame,
                    FontKind::Ui,
                    UI_FONT,
                    row.x + 27.0,
                    row_baseline,
                    document.name,
                    (row.w - 35.0).max(0.0),
                    if active_document {
                        palette.text
                    } else {
                        palette.text_muted
                    },
                    layout.tree,
                );
                push_clipped_hit(
                    &mut output.hits,
                    row,
                    layout.tree,
                    HitTarget::SelectDocument(document_index),
                );
            }
            y += ROW_HEIGHT;
        }
    });

    draw_sidebar_footer(frame, layout, state, palette, &mut output.hits);
}

fn draw_sidebar_footer(
    frame: &mut Painter<'_, '_>,
    layout: &Layout,
    state: &ShellState,
    palette: &Palette,
    hits: &mut Vec<HitRegion>,
) {
    frame.rect(
        Rect::new(
            layout.sidebar_footer.x + SIDEBAR_PAD,
            layout.sidebar_footer.y,
            (layout.sidebar_footer.w - SIDEBAR_PAD * 2.0).max(0.0),
            1.0,
        ),
        palette.separator,
    );
    let theme_button = layout.sidebar_footer.inset(4.0, 4.0);
    draw_hover(frame, theme_button, state, palette, RADIUS_ROW);
    icons::appearance(
        frame,
        (theme_button.x + 15.0, theme_button.y + theme_button.h / 2.0),
        palette.text_muted,
        layout.sidebar_footer,
    );
    let theme_baseline = centered_baseline(frame, FontKind::Ui, UI_FONT_SMALL, theme_button);
    frame.text(
        FontKind::Ui,
        UI_FONT_SMALL,
        theme_button.x + 29.0,
        theme_baseline,
        state.theme.label(),
        palette.text_muted,
        layout.sidebar_footer,
    );
    hits.push((theme_button, HitTarget::ToggleTheme));
}

fn draw_search_sidebar(
    frame: &mut Painter<'_, '_>,
    layout: &Layout,
    model: &dyn UiModel,
    state: &ShellState,
    palette: &Palette,
    output: &mut DrawOutput,
) {
    let field = Rect::new(
        layout.tree.x + 7.0,
        layout.tree.y + 5.0,
        (layout.tree.w - 14.0).max(0.0),
        SEARCH_FIELD_HEIGHT,
    );
    let field_fill = if state.search_focused {
        palette.selected_unfocused
    } else {
        palette.hover
    };
    frame.rect_clipped(field, field_fill, RADIUS_ROW, layout.tree);
    if state.search_focused {
        let edge = if palette.dark {
            palette.text_dim
        } else {
            palette.border
        };
        draw_outline(frame, field, edge, RADIUS_ROW, layout.tree);
    }
    icons::search(
        frame,
        (field.x + 15.0, field.y + field.h / 2.0),
        palette.text_muted,
        layout.tree,
    );

    let clear = Rect::new(field.right() - 27.0, field.y + 4.0, 24.0, field.h - 8.0);
    let text_clip = Rect::new(
        field.x + 29.0,
        field.y,
        (clear.x - field.x - 33.0).max(0.0),
        field.h,
    );
    let baseline = centered_baseline(frame, FontKind::Ui, UI_FONT, field);
    let query_width = frame.measure(FontKind::Ui, UI_FONT, &state.search_query);
    let preedit_width = state
        .preedit
        .as_ref()
        .filter(|_| state.search_focused)
        .map_or(0.0, |preedit| {
            frame.measure(FontKind::Ui, UI_FONT, &single_line(&preedit.text))
        });
    let total_width = query_width + preedit_width;
    let text_x = if total_width > text_clip.w {
        text_clip.right() - total_width
    } else {
        text_clip.x
    };

    if state.search_query.is_empty() && state.preedit.is_none() {
        frame.text(
            FontKind::Ui,
            UI_FONT,
            text_clip.x,
            baseline,
            "Search notes",
            palette.text_dim,
            text_clip,
        );
    } else {
        if state.search_all_selected() && !state.search_query.is_empty() {
            frame.rect_clipped(
                Rect::new(text_x, field.y + 5.0, query_width.max(2.0), field.h - 10.0),
                palette.selection,
                3.0,
                text_clip,
            );
        }
        frame.text(
            FontKind::Ui,
            UI_FONT,
            text_x,
            baseline,
            &state.search_query,
            palette.text,
            text_clip,
        );
    }

    let mut caret_x = text_x + query_width;
    if state.search_focused {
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
                field,
                FontKind::Ui,
                UI_FONT,
                palette,
                text_clip,
            );
        } else if state.caret_visible && !state.search_all_selected() {
            frame.rect_clipped(
                Rect::new(caret_x, field.y + 6.0, 1.5, field.h - 12.0),
                palette.caret,
                0.75,
                text_clip,
            );
        }
        output.caret_rect = Some(Rect::new(
            caret_x.clamp(text_clip.x, text_clip.right()),
            field.y + 6.0,
            1.5,
            field.h - 12.0,
        ));
    }
    output.hits.push((field, HitTarget::FocusSearch));

    if !state.search_query.is_empty() {
        draw_hover(frame, clear, state, palette, RADIUS_ROW);
        icons::close(frame, center(clear), 8.0, palette.text_muted, layout.tree);
        output.hits.push((clear, HitTarget::ClearSearch));
    }

    let result_count = model.search_result_count();
    let results_area = Rect::new(
        layout.tree.x,
        field.bottom() + 5.0,
        layout.tree.w,
        (layout.tree.bottom() - field.bottom() - 5.0).max(0.0),
    );
    let content_height = result_count as f32 * SEARCH_RESULT_HEIGHT + SIDEBAR_PAD * 2.0;
    output.max_sidebar_scroll_y = (content_height - results_area.h).max(0.0);
    let scroll = state
        .sidebar_scroll_y
        .clamp(0.0, output.max_sidebar_scroll_y);

    frame.within(results_area, |frame| {
        if result_count == 0 {
            let message = if state.search_query.is_empty() {
                "Type to search every note"
            } else {
                "No matching notes"
            };
            let row = Rect::new(
                results_area.x + 8.0,
                results_area.y + 18.0,
                (results_area.w - 16.0).max(0.0),
                ROW_HEIGHT,
            );
            let width = frame.measure(FontKind::Ui, UI_FONT_SMALL, message);
            frame.text(
                FontKind::Ui,
                UI_FONT_SMALL,
                (row.x + (row.w - width) / 2.0).max(row.x),
                centered_baseline(frame, FontKind::Ui, UI_FONT_SMALL, row),
                message,
                palette.text_dim,
                results_area,
            );
            return;
        }

        for result_index in 0..result_count {
            let Some(result) = model.search_result(result_index) else {
                continue;
            };
            let row = Rect::new(
                results_area.x + 4.0,
                results_area.y + SIDEBAR_PAD + result_index as f32 * SEARCH_RESULT_HEIGHT - scroll,
                (results_area.w - 8.0).max(0.0),
                SEARCH_RESULT_HEIGHT,
            );
            if row.bottom() <= results_area.y || row.y >= results_area.bottom() {
                continue;
            }
            if hovered(state, row) {
                frame.rect_clipped(row, palette.hover, RADIUS_ROW, results_area);
            }
            let document_name = model
                .document(result.document_index)
                .map_or("Missing note", |document| document.name);
            let title_row = Rect::new(row.x, row.y + 2.0, row.w, 21.0);
            draw_elided(
                frame,
                FontKind::Ui,
                UI_FONT_SMALL,
                row.x + 9.0,
                centered_baseline(frame, FontKind::Ui, UI_FONT_SMALL, title_row),
                document_name,
                (row.w - 88.0).max(0.0),
                palette.text,
                results_area,
            );
            let place = format!(
                "B{}  {}:{}",
                result.block_index + 1,
                result.line + 1,
                result.column + 1
            );
            let place_width = frame.measure(FontKind::Ui, UI_FONT_SMALL, &place);
            frame.text(
                FontKind::Ui,
                UI_FONT_SMALL,
                row.right() - place_width - 8.0,
                centered_baseline(frame, FontKind::Ui, UI_FONT_SMALL, title_row),
                &place,
                palette.text_dim,
                results_area,
            );
            let preview_row = Rect::new(row.x, row.y + 22.0, row.w, 21.0);
            draw_elided(
                frame,
                FontKind::Ui,
                UI_FONT_SMALL,
                row.x + 9.0,
                centered_baseline(frame, FontKind::Ui, UI_FONT_SMALL, preview_row),
                first_line(result.preview),
                (row.w - 18.0).max(0.0),
                palette.text_muted,
                results_area,
            );
            push_clipped_hit(
                &mut output.hits,
                row,
                results_area,
                HitTarget::SelectSearchResult(result_index),
            );
        }
    });
}
