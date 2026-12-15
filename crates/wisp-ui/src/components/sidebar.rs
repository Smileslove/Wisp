// SPDX-License-Identifier: GPL-3.0-or-later
// Adapted from Winc's workspace sidebar/search views at commit
// d92e169e1ad59ee0512ce444d9adfd29a1ac541d for Wisp documents and blocks.

//! Flat note navigation and workspace search.

use crate::backend::{FontKind, Painter};
use crate::icons;
use crate::layout::{Layout, RADIUS_ROW};
use crate::state::RenameOrigin;
use crate::theme::Palette;
use crate::{HitTarget, Rect, ShellState, SidebarView, ToolKind, UiModel};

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
        return;
    }
    if state.sidebar_view == SidebarView::Tools {
        draw_tools_sidebar(frame, layout, state, palette, output);
        return;
    }

    let metrics = layout.metrics;
    let sidebar_pad = metrics.scale(SIDEBAR_PAD);
    let rows = model.document_count();
    let content_height = sidebar_pad + rows as f32 * metrics.row_height + sidebar_pad;
    output.max_sidebar_scroll_y = (content_height - layout.tree.h).max(0.0);
    let scroll = state
        .sidebar_scroll_y
        .min(output.max_sidebar_scroll_y)
        .max(0.0);
    let mut y = layout.tree.y + sidebar_pad - scroll;
    let active_document_index = model.active_document_index();
    frame.within(layout.tree, |frame| {
        let active_drag = state.sidebar_drag_visual_y();
        let mut deferred_dragged: Option<(usize, crate::DocumentView<'_>, Rect, bool)> = None;

        for document_index in 0..model.document_count() {
            let Some(document) = model.document(document_index) else {
                continue;
            };
            let active_document = Some(document_index) == active_document_index;
            let rest_row = Rect::new(
                layout.tree.x + metrics.scale(4.0),
                y,
                (layout.tree.w - metrics.scale(8.0)).max(0.0),
                metrics.row_height,
            );
            let is_renaming = state.renaming_document.as_ref().is_some_and(|rename| {
                rename.origin == RenameOrigin::Sidebar && rename.document_index == document_index
            });
            let is_confirming_delete = state.pending_delete_document == Some(document_index);

            if vertically_visible(rest_row, layout.tree) && !is_renaming && !is_confirming_delete {
                let visible_row = rest_row.intersect(layout.tree);
                if visible_row.w > 0.0 && visible_row.h > 0.0 {
                    output.sidebar_slots.push((visible_row, document_index));
                }
            }

            if let Some((drag_from, drag_y)) = active_drag {
                if drag_from == document_index && !is_renaming {
                    let floating_row = Rect::new(rest_row.x, drag_y, rest_row.w, rest_row.h);
                    deferred_dragged =
                        Some((document_index, document, floating_row, active_document));
                    y += metrics.row_height;
                    continue;
                }
            }

            let animated_offset = state.sidebar_drag_offset(document_index);
            let row = Rect::new(
                rest_row.x,
                rest_row.y + animated_offset,
                rest_row.w,
                rest_row.h,
            );
            if vertically_visible(row, layout.tree) {
                let row_hovered = active_drag.is_none() && hovered(state, row);

                if is_renaming {
                    draw_inline_rename_row(
                        frame,
                        row,
                        metrics,
                        state,
                        palette,
                        layout.tree,
                        output,
                    );
                } else {
                    paint_note_row(frame, row, active_document, state, palette, layout.tree);
                    icons::note(
                        frame,
                        (
                            row.x + metrics.scale(13.0),
                            ui_icon_center_y(frame, metrics.ui_font_size, row),
                        ),
                        if active_document {
                            palette.text_muted
                        } else {
                            palette.text_dim
                        },
                        layout.tree,
                    );

                    let btn_size = metrics.scale(18.0).min((row.h - 2.0).max(12.0));
                    let btn_gap = metrics.scale(2.0);
                    let show_actions = is_confirming_delete || row_hovered;
                    let actions_reserve = if show_actions {
                        btn_size * 2.0 + btn_gap + metrics.scale(6.0)
                    } else {
                        0.0
                    };
                    let row_baseline =
                        centered_baseline(frame, FontKind::Ui, metrics.ui_font_size, row);
                    draw_elided(
                        frame,
                        FontKind::Ui,
                        metrics.ui_font_size,
                        row.x + metrics.scale(27.0),
                        row_baseline,
                        document.name,
                        (row.w - metrics.scale(35.0) - actions_reserve).max(0.0),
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

                    if show_actions && row.w > metrics.scale(64.0) {
                        let btn_y = row.y + (row.h - btn_size) / 2.0;
                        let right_btn = Rect::new(
                            row.right() - metrics.scale(4.0) - btn_size,
                            btn_y,
                            btn_size,
                            btn_size,
                        );
                        let left_btn =
                            Rect::new(right_btn.x - btn_gap - btn_size, btn_y, btn_size, btn_size);
                        if is_confirming_delete {
                            frame.rect_clipped(left_btn, palette.accent, RADIUS_ROW, layout.tree);
                            icons::check(frame, center(left_btn), palette.editor_bg, layout.tree);
                            push_clipped_hit(
                                &mut output.hits,
                                left_btn,
                                layout.tree,
                                HitTarget::ConfirmDeleteDocument(document_index),
                            );

                            draw_hover(frame, right_btn, state, palette, RADIUS_ROW);
                            icons::close(
                                frame,
                                center(right_btn),
                                metrics.scale(7.5),
                                palette.text_muted,
                                layout.tree,
                            );
                            push_clipped_hit(
                                &mut output.hits,
                                right_btn,
                                layout.tree,
                                HitTarget::CancelDeleteDocument,
                            );
                        } else {
                            draw_hover(frame, left_btn, state, palette, RADIUS_ROW);
                            icons::pencil(frame, center(left_btn), palette.text_muted, layout.tree);
                            push_clipped_hit(
                                &mut output.hits,
                                left_btn,
                                layout.tree,
                                HitTarget::StartRenameDocument(document_index),
                            );

                            draw_hover(frame, right_btn, state, palette, RADIUS_ROW);
                            icons::close(
                                frame,
                                center(right_btn),
                                metrics.scale(7.5),
                                palette.text_muted,
                                layout.tree,
                            );
                            push_clipped_hit(
                                &mut output.hits,
                                right_btn,
                                layout.tree,
                                HitTarget::RequestDeleteDocument(document_index),
                            );
                        }
                    }
                }
            }
            y += metrics.row_height;
        }
        if let Some((document_index, document, floating_row, _active_document)) = deferred_dragged {
            if vertically_visible(floating_row, layout.tree) {
                frame.shadow(
                    floating_row,
                    RADIUS_ROW,
                    metrics.scale(10.0),
                    metrics.scale(2.0),
                    palette.shadow.alpha(0.35),
                );
                frame.rect_clipped(floating_row, palette.tab_fill, RADIUS_ROW, layout.tree);
                draw_outline(
                    frame,
                    floating_row,
                    palette.accent.alpha(0.6),
                    RADIUS_ROW,
                    layout.tree,
                );
                icons::note(
                    frame,
                    (
                        floating_row.x + metrics.scale(13.0),
                        ui_icon_center_y(frame, metrics.ui_font_size, floating_row),
                    ),
                    palette.text_muted,
                    layout.tree,
                );
                let row_baseline =
                    centered_baseline(frame, FontKind::Ui, metrics.ui_font_size, floating_row);
                draw_elided(
                    frame,
                    FontKind::Ui,
                    metrics.ui_font_size,
                    floating_row.x + metrics.scale(27.0),
                    row_baseline,
                    document.name,
                    (floating_row.w - metrics.scale(35.0)).max(0.0),
                    palette.text,
                    layout.tree,
                );
                push_clipped_hit(
                    &mut output.hits,
                    floating_row,
                    layout.tree,
                    HitTarget::SelectDocument(document_index),
                );
            }
        }
    });
}

fn draw_inline_rename_row(
    frame: &mut Painter<'_, '_>,
    row: Rect,
    metrics: crate::layout::ShellMetrics,
    state: &ShellState,
    palette: &Palette,
    clip: Rect,
    output: &mut DrawOutput,
) {
    let Some(rename) = state.renaming_document.as_ref() else {
        return;
    };
    frame.rect_clipped(row, palette.selected_unfocused, RADIUS_ROW, clip);
    draw_outline(frame, row, palette.accent, RADIUS_ROW, clip);
    icons::note(
        frame,
        (
            row.x + metrics.scale(13.0),
            ui_icon_center_y(frame, metrics.ui_font_size, row),
        ),
        palette.text_muted,
        clip,
    );
    let text_clip = Rect::new(
        row.x + metrics.scale(26.0),
        row.y,
        (row.w - metrics.scale(32.0)).max(0.0),
        row.h,
    );
    let baseline = centered_baseline(frame, FontKind::Ui, metrics.ui_font_size, row);
    let text_width = frame.measure(FontKind::Ui, metrics.ui_font_size, &rename.text);
    let preedit_width = state.preedit.as_ref().map_or(0.0, |preedit| {
        frame.measure(
            FontKind::Ui,
            metrics.ui_font_size,
            &single_line(&preedit.text),
        )
    });
    let total_width = text_width + preedit_width;
    let text_x = if total_width > text_clip.w {
        text_clip.right() - total_width
    } else {
        text_clip.x
    };
    if rename.all_selected && !rename.text.is_empty() {
        frame.rect_clipped(
            Rect::new(
                text_x,
                row.y + metrics.scale(3.0),
                text_width.max(2.0),
                (row.h - metrics.scale(6.0)).max(1.0),
            ),
            palette.selection,
            3.0,
            text_clip,
        );
    }
    if !rename.text.is_empty() {
        frame.text(
            FontKind::Ui,
            metrics.ui_font_size,
            text_x,
            baseline,
            &rename.text,
            palette.text,
            text_clip,
        );
    }
    let mut caret_x = text_x + text_width;
    if let Some(preedit) = state.preedit.as_ref().filter(|p| !p.text.is_empty()) {
        caret_x = draw_inline_preedit(
            frame,
            preedit,
            caret_x,
            baseline,
            row,
            FontKind::Ui,
            metrics.ui_font_size,
            palette,
            text_clip,
        );
    } else if state.caret_visible && !rename.all_selected {
        frame.rect_clipped(
            Rect::new(
                caret_x,
                row.y + metrics.scale(4.0),
                1.5,
                (row.h - metrics.scale(8.0)).max(1.0),
            ),
            palette.caret,
            0.75,
            text_clip,
        );
    }
    output.caret_rect = Some(Rect::new(
        caret_x.clamp(text_clip.x, text_clip.right()),
        row.y + metrics.scale(4.0),
        1.5,
        (row.h - metrics.scale(8.0)).max(1.0),
    ));
    push_clipped_hit(&mut output.hits, row, clip, HitTarget::FocusRenameInput);
}

fn draw_search_sidebar(
    frame: &mut Painter<'_, '_>,
    layout: &Layout,
    model: &dyn UiModel,
    state: &ShellState,
    palette: &Palette,
    output: &mut DrawOutput,
) {
    let metrics = layout.metrics;
    let sidebar_pad = metrics.scale(SIDEBAR_PAD);
    let search_field_height = metrics.scale(SEARCH_FIELD_HEIGHT);
    let search_result_height = metrics.scale(SEARCH_RESULT_HEIGHT);
    let field = Rect::new(
        layout.tree.x + metrics.scale(7.0),
        layout.tree.y + metrics.scale(5.0),
        (layout.tree.w - metrics.scale(14.0)).max(0.0),
        search_field_height,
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
        (field.x + metrics.scale(15.0), field.y + field.h / 2.0),
        palette.text_muted,
        layout.tree,
    );

    let clear = Rect::new(
        field.right() - metrics.scale(27.0),
        field.y + metrics.scale(4.0),
        metrics.small_button_size,
        (field.h - metrics.scale(8.0)).max(0.0),
    );
    let text_clip = Rect::new(
        field.x + metrics.scale(29.0),
        field.y,
        (clear.x - field.x - metrics.scale(33.0)).max(0.0),
        field.h,
    );
    let baseline = centered_baseline(frame, FontKind::Ui, metrics.ui_font_size, field);
    let query_width = frame.measure(FontKind::Ui, metrics.ui_font_size, &state.search_query);
    let preedit_width = state
        .preedit
        .as_ref()
        .filter(|_| state.search_focused)
        .map_or(0.0, |preedit| {
            frame.measure(
                FontKind::Ui,
                metrics.ui_font_size,
                &single_line(&preedit.text),
            )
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
            metrics.ui_font_size,
            text_clip.x,
            baseline,
            "Search notes",
            palette.text_dim,
            text_clip,
        );
    } else {
        if state.search_all_selected() && !state.search_query.is_empty() {
            frame.rect_clipped(
                Rect::new(
                    text_x,
                    field.y + metrics.scale(5.0),
                    query_width.max(2.0),
                    (field.h - metrics.scale(10.0)).max(1.0),
                ),
                palette.selection,
                3.0,
                text_clip,
            );
        }
        frame.text(
            FontKind::Ui,
            metrics.ui_font_size,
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
                metrics.ui_font_size,
                palette,
                text_clip,
            );
        } else if state.caret_visible && !state.search_all_selected() {
            frame.rect_clipped(
                Rect::new(
                    caret_x,
                    field.y + metrics.scale(6.0),
                    1.5,
                    (field.h - metrics.scale(12.0)).max(1.0),
                ),
                palette.caret,
                0.75,
                text_clip,
            );
        }
        output.caret_rect = Some(Rect::new(
            caret_x.clamp(text_clip.x, text_clip.right()),
            field.y + metrics.scale(6.0),
            1.5,
            (field.h - metrics.scale(12.0)).max(1.0),
        ));
    }
    output.hits.push((field, HitTarget::FocusSearch));

    if !state.search_query.is_empty() {
        draw_hover(frame, clear, state, palette, RADIUS_ROW);
        icons::close(
            frame,
            center(clear),
            metrics.scale(8.0),
            palette.text_muted,
            layout.tree,
        );
        output.hits.push((clear, HitTarget::ClearSearch));
    }

    let result_count = model.search_result_count();
    let results_area = Rect::new(
        layout.tree.x,
        field.bottom() + metrics.scale(5.0),
        layout.tree.w,
        (layout.tree.bottom() - field.bottom() - metrics.scale(5.0)).max(0.0),
    );
    let content_height = result_count as f32 * search_result_height + sidebar_pad * 2.0;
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
                results_area.x + metrics.scale(8.0),
                results_area.y + metrics.scale(18.0),
                (results_area.w - metrics.scale(16.0)).max(0.0),
                metrics.row_height,
            );
            let width = frame.measure(FontKind::Ui, metrics.ui_font_small, message);
            frame.text(
                FontKind::Ui,
                metrics.ui_font_small,
                (row.x + (row.w - width) / 2.0).max(row.x),
                centered_baseline(frame, FontKind::Ui, metrics.ui_font_small, row),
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
                results_area.x + metrics.scale(4.0),
                results_area.y + sidebar_pad + result_index as f32 * search_result_height - scroll,
                (results_area.w - metrics.scale(8.0)).max(0.0),
                search_result_height,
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
            let title_row = Rect::new(
                row.x,
                row.y + metrics.scale(2.0),
                row.w,
                metrics.scale(21.0),
            );
            draw_elided(
                frame,
                FontKind::Ui,
                metrics.ui_font_small,
                row.x + metrics.scale(9.0),
                centered_baseline(frame, FontKind::Ui, metrics.ui_font_small, title_row),
                document_name,
                (row.w - metrics.scale(88.0)).max(0.0),
                palette.text,
                results_area,
            );
            let place = format!(
                "B{}  {}:{}",
                result.block_index + 1,
                result.line + 1,
                result.column + 1
            );
            let place_width = frame.measure(FontKind::Ui, metrics.ui_font_small, &place);
            frame.text(
                FontKind::Ui,
                metrics.ui_font_small,
                row.right() - place_width - metrics.scale(8.0),
                centered_baseline(frame, FontKind::Ui, metrics.ui_font_small, title_row),
                &place,
                palette.text_dim,
                results_area,
            );
            let preview_row = Rect::new(
                row.x,
                row.y + metrics.scale(22.0),
                row.w,
                metrics.scale(21.0),
            );
            draw_elided(
                frame,
                FontKind::Ui,
                metrics.ui_font_small,
                row.x + metrics.scale(9.0),
                centered_baseline(frame, FontKind::Ui, metrics.ui_font_small, preview_row),
                first_line(result.preview),
                (row.w - metrics.scale(18.0)).max(0.0),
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

fn draw_tools_sidebar(
    frame: &mut Painter<'_, '_>,
    layout: &Layout,
    state: &ShellState,
    palette: &Palette,
    output: &mut DrawOutput,
) {
    let metrics = layout.metrics;
    let pad = metrics.scale(SIDEBAR_PAD);
    let row_h = metrics.scale(48.0);
    let tools = ToolKind::all();
    let content_h = pad + tools.len() as f32 * (row_h + metrics.scale(4.0)) + metrics.scale(40.0);
    output.max_sidebar_scroll_y = (content_h - layout.tree.h).max(0.0);
    let scroll = state
        .sidebar_scroll_y
        .min(output.max_sidebar_scroll_y)
        .max(0.0);
    let mut y = layout.tree.y + pad - scroll;

    frame.within(layout.tree, |frame| {
        let heading = Rect::new(
            layout.tree.x + metrics.scale(10.0),
            y,
            (layout.tree.w - metrics.scale(20.0)).max(0.0),
            metrics.scale(22.0),
        );
        let h_base = centered_baseline(frame, FontKind::Ui, metrics.ui_font_small, heading);
        frame.text(
            FontKind::Ui,
            metrics.ui_font_small,
            heading.x,
            h_base,
            "开发者工具箱",
            palette.text_dim,
            layout.tree,
        );
        y += heading.h + metrics.scale(6.0);

        for &tool in tools {
            let row = Rect::new(
                layout.tree.x + metrics.scale(6.0),
                y,
                (layout.tree.w - metrics.scale(12.0)).max(0.0),
                row_h,
            );
            let selected = state.active_tool == tool;
            if vertically_visible(row, layout.tree) {
                if selected {
                    frame.rect_clipped(row, palette.selected, RADIUS_ROW, layout.tree);
                } else if hovered(state, row) {
                    frame.rect_clipped(row, palette.hover, RADIUS_ROW, layout.tree);
                }

                let icon_box = Rect::new(
                    row.x + metrics.scale(10.0),
                    row.y + metrics.scale(8.0),
                    metrics.scale(16.0),
                    metrics.scale(16.0),
                );
                icons::diff(
                    frame,
                    center(icon_box),
                    if selected {
                        palette.accent
                    } else {
                        palette.text_muted
                    },
                    layout.tree,
                );

                let text_x = icon_box.right() + metrics.scale(8.0);
                let text_w = (row.right() - text_x - metrics.scale(8.0)).max(0.0);
                let title_row = Rect::new(
                    text_x,
                    row.y + metrics.scale(5.0),
                    text_w,
                    metrics.scale(20.0),
                );
                draw_elided(
                    frame,
                    FontKind::Ui,
                    metrics.ui_font_size,
                    title_row.x,
                    centered_baseline(frame, FontKind::Ui, metrics.ui_font_size, title_row),
                    tool.title(),
                    title_row.w,
                    palette.text,
                    layout.tree,
                );
                let sub_row = Rect::new(
                    text_x,
                    row.y + metrics.scale(25.0),
                    text_w,
                    metrics.scale(18.0),
                );
                draw_elided(
                    frame,
                    FontKind::Ui,
                    metrics.ui_font_small,
                    sub_row.x,
                    centered_baseline(frame, FontKind::Ui, metrics.ui_font_small, sub_row),
                    tool.subtitle(),
                    sub_row.w,
                    palette.text_dim,
                    layout.tree,
                );

                push_clipped_hit(
                    &mut output.hits,
                    row,
                    layout.tree,
                    HitTarget::SelectTool(tool),
                );
            }
            y += row_h + metrics.scale(4.0);
        }
    });
}
