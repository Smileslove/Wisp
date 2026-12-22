// SPDX-License-Identifier: GPL-3.0-or-later

//! Structured temporary todo block layout, height measurement, and painting.
//!
//! Preserves Wisp's continuous editing surface: flat fills, quiet gutter alignment
//! (checkboxes centered in the gutter when line numbers are enabled, inline otherwise),
//! a compact single-line filter header, a fixed top add-item field, and automatic
//! Today / Yesterday / Earlier creation-date grouping with completed items sunk to the
//! bottom of each bucket.

use crate::backend::{Color, FontKind, Painter, Stroke};
use crate::icons::{self, Direction};
use crate::layout::{Layout, BLOCK_BOTTOM_PAD, BLOCK_TOP_PAD, RADIUS_ROW};
use crate::state::{PendingTodoDelete, TodoInputTarget};
use crate::theme::{mix, Palette};
use crate::{
    BlockView, HitRegion, HitTarget, Rect, ShellState, TodoAction, TodoBlockView, TodoBucket,
    TodoFilter, TodoItemView,
};

use super::common::{
    centered_baseline, draw_elided, draw_hover, draw_inline_preedit, draw_outline, hovered,
    push_clipped_hit,
};
use super::editor::{block_gutter_rects, EditorColumns, EditorMetrics, BLOCK_SIDE_PAD};

#[derive(Debug, Clone, Copy)]
struct TodoRowHeights {
    header: f32,
    input: f32,
    input_gap: f32,
    group_header: f32,
    item: f32,
    group_gap: f32,
    empty: f32,
}

fn todo_row_heights(metrics: EditorMetrics) -> TodoRowHeights {
    TodoRowHeights {
        header: (metrics.line_height * 1.15).max(24.0),
        input: (metrics.line_height + 6.0).max(28.0),
        input_gap: 6.0,
        group_header: (metrics.line_height * 1.05).max(22.0),
        item: (metrics.line_height + 4.0).max(26.0),
        group_gap: 6.0,
        empty: (metrics.line_height * 1.25).max(26.0),
    }
}

fn bucket_counts(view: &TodoBlockView, bucket: TodoBucket) -> (usize, usize) {
    let mut open = 0usize;
    let mut total = 0usize;
    for item in &view.items {
        if item.bucket == bucket {
            total += 1;
            if !item.done {
                open += 1;
            }
        }
    }
    (open, total)
}

fn filter_buckets(filter: TodoFilter) -> &'static [TodoBucket] {
    match filter {
        TodoFilter::All => &TodoBucket::ALL,
        TodoFilter::Today => &[TodoBucket::Today],
        TodoFilter::Yesterday => &[TodoBucket::Yesterday],
        TodoFilter::Earlier => &[TodoBucket::Earlier],
    }
}

/// Exact logical height of an expanded structured todo block.
pub(super) fn todo_block_height(
    block_id: &str,
    view: &TodoBlockView,
    metrics: EditorMetrics,
    state: &ShellState,
) -> f32 {
    let heights = todo_row_heights(metrics);
    let filter = state.todo_filter(block_id);
    let buckets = filter_buckets(filter);

    let mut body_h = heights.header + heights.input + heights.input_gap;
    let mut visible_groups = 0usize;
    let mut visible_items = 0usize;

    for &bucket in buckets {
        let (open, total) = bucket_counts(view, bucket);
        if total == 0 {
            continue;
        }
        visible_items += total;
        if visible_groups > 0 {
            body_h += heights.group_gap;
        }
        visible_groups += 1;
        let show_group_header = filter == TodoFilter::All;
        if show_group_header {
            body_h += heights.group_header;
        }
        let expanded = !show_group_header || state.todo_bucket_expanded(block_id, bucket, open > 0);
        if expanded {
            body_h += total as f32 * heights.item;
        }
    }

    if visible_items == 0 {
        body_h += heights.empty;
    }

    BLOCK_TOP_PAD + body_h + BLOCK_BOTTOM_PAD
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_todo_block(
    frame: &mut Painter<'_, '_>,
    layout: &Layout,
    block: BlockView<'_>,
    block_index: usize,
    view: &TodoBlockView,
    block_rect: Rect,
    columns: EditorColumns,
    metrics: EditorMetrics,
    show_line_numbers: bool,
    block_background: Color,
    palette: &Palette,
    viewport: Rect,
    state: &ShellState,
    hits: &mut Vec<HitRegion>,
    caret_rect: &mut Option<Rect>,
    todo_input_char_edges: &mut Vec<f32>,
) {
    let heights = todo_row_heights(metrics);
    let filter = state.todo_filter(block.id);
    let right_edge = (block_rect.right() - BLOCK_SIDE_PAD).max(columns.text_left + 40.0);
    let content_width = (right_edge - columns.text_left).max(40.0);
    let small_font = layout.metrics.ui_font_small.min(metrics.font_size);
    let body_font = layout.metrics.ui_font_size.min(metrics.font_size + 1.0);
    let time_font = (metrics.number_font_size - 0.5).max(9.5);

    let mut y = block_rect.y + BLOCK_TOP_PAD;

    // 1. Compact single-line filter header + progress / clear completed
    let header_rect = Rect::new(columns.text_left, y, content_width, heights.header);
    draw_todo_header(
        frame,
        block.id,
        block_index,
        filter,
        view,
        header_rect,
        small_font,
        time_font,
        block_background,
        palette,
        viewport,
        state,
        hits,
    );
    y += heights.header;

    // 2. Fixed top "+ 添加待办..." input row
    let input_row = Rect::new(block_rect.x, y, block_rect.w, heights.input);
    draw_todo_add_input(
        frame,
        block.id,
        block_index,
        input_row,
        columns,
        show_line_numbers,
        right_edge,
        body_font,
        small_font,
        block_background,
        palette,
        viewport,
        state,
        hits,
        caret_rect,
        todo_input_char_edges,
    );
    y += heights.input + heights.input_gap;

    // 3. Time-bucket groups (Today / Yesterday / Earlier)
    let buckets = filter_buckets(filter);
    let mut visible_groups = 0usize;
    let mut visible_items = 0usize;

    for &bucket in buckets {
        let items: Vec<&TodoItemView> = view
            .items
            .iter()
            .filter(|item| item.bucket == bucket)
            .collect();
        if items.is_empty() {
            continue;
        }
        let open_count = items.iter().filter(|item| !item.done).count();
        visible_items += items.len();
        if visible_groups > 0 {
            y += heights.group_gap;
        }
        visible_groups += 1;

        let show_group_header = filter == TodoFilter::All;
        let expanded =
            !show_group_header || state.todo_bucket_expanded(block.id, bucket, open_count > 0);

        if show_group_header {
            let group_row = Rect::new(columns.text_left, y, content_width, heights.group_header);
            draw_bucket_header(
                frame,
                block_index,
                bucket,
                view,
                open_count,
                items.len(),
                expanded,
                group_row,
                small_font,
                time_font,
                palette,
                viewport,
                state,
                hits,
            );
            y += heights.group_header;
        }

        if expanded {
            for item in items {
                let item_row = Rect::new(block_rect.x, y, block_rect.w, heights.item);
                if item_row.bottom() > viewport.y && item_row.y < viewport.bottom() {
                    draw_todo_item_row(
                        frame,
                        block.id,
                        block_index,
                        item,
                        item_row,
                        columns,
                        show_line_numbers,
                        right_edge,
                        body_font,
                        small_font,
                        time_font,
                        block_background,
                        palette,
                        viewport,
                        state,
                        hits,
                        caret_rect,
                        todo_input_char_edges,
                    );
                }
                y += heights.item;
            }
        }
    }

    if visible_items == 0 {
        let empty_rect = Rect::new(columns.text_left, y, content_width, heights.empty);
        let msg = match filter {
            TodoFilter::All => "暂无待办，在上方输入后回车添加",
            TodoFilter::Today => "今天暂无待办",
            TodoFilter::Yesterday => "昨天暂无待办",
            TodoFilter::Earlier => "更早暂无待办",
        };
        let baseline = centered_baseline(frame, FontKind::Ui, small_font, empty_rect);
        draw_elided(
            frame,
            FontKind::Ui,
            small_font,
            empty_rect.x,
            baseline,
            msg,
            empty_rect.w,
            palette.text_dim,
            viewport,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_todo_header(
    frame: &mut Painter<'_, '_>,
    block_id: &str,
    block_index: usize,
    active_filter: TodoFilter,
    view: &TodoBlockView,
    rect: Rect,
    small_font: f32,
    time_font: f32,
    block_background: Color,
    palette: &Palette,
    viewport: Rect,
    state: &ShellState,
    hits: &mut Vec<HitRegion>,
) {
    let total = view.items.len();
    let done = view.items.iter().filter(|item| item.done).count();
    // Reserve the top-right corner for the shared floating block quick-actions toolbar (`··· ⌄ ❐ ×`).
    let reserved_right = 116.0;
    let max_right = (rect.right() - reserved_right).max(rect.x + 120.0);

    let mut x = rect.x;
    let pill_h = (rect.h - 4.0).max(18.0);
    let pill_y = rect.y + (rect.h - pill_h) / 2.0;
    let active_bg = mix(palette.accent, block_background, 0.15);

    // 1. Left-aligned filter pills (全部 / 今天 / 昨天 / 更早)
    for filter in TodoFilter::ALL {
        let count = match filter {
            TodoFilter::All => total,
            TodoFilter::Today => bucket_counts(view, TodoBucket::Today).1,
            TodoFilter::Yesterday => bucket_counts(view, TodoBucket::Yesterday).1,
            TodoFilter::Earlier => bucket_counts(view, TodoBucket::Earlier).1,
        };
        let label = if count > 0 && filter != TodoFilter::All {
            format!("{} {count}", filter.label())
        } else {
            filter.label().to_owned()
        };
        let pill_w = frame.measure(FontKind::Ui, small_font, &label) + 14.0;
        if x + pill_w > max_right && x > rect.x {
            break;
        }
        let pill = Rect::new(x, pill_y, pill_w, pill_h);
        let selected = filter == active_filter;
        let is_hovered = hovered(state, pill);
        if selected {
            frame.rect_clipped(pill, active_bg, RADIUS_ROW, viewport);
        } else if is_hovered {
            frame.rect_clipped(pill, palette.hover, RADIUS_ROW, viewport);
        }
        let baseline = centered_baseline(frame, FontKind::Ui, small_font, pill);
        frame.text(
            FontKind::Ui,
            small_font,
            pill.x + 7.0,
            baseline,
            &label,
            if selected {
                palette.accent
            } else if is_hovered {
                palette.text
            } else {
                palette.text_dim
            },
            viewport,
        );
        push_clipped_hit(
            hits,
            pill,
            viewport,
            HitTarget::Todo(TodoAction::SetFilter {
                block_index,
                filter,
            }),
        );
        x += pill_w + 4.0;
    }

    // 2. Subtle divider + progress ("done/total") + "清理已完成" (or inline confirmation)
    if total > 0 && x + 36.0 <= max_right {
        x += 4.0;
        let sep_y1 = pill_y + 3.0;
        let sep_y2 = pill_y + pill_h - 3.0;
        frame.stroke(
            &[Stroke::Line(x, sep_y1, x, sep_y2)],
            1.0,
            palette.block_separator,
            viewport,
        );
        x += 10.0;

        let progress = format!("{done}/{total}");
        let progress_w = frame.measure(FontKind::Mono, time_font, &progress);
        if x + progress_w <= max_right {
            let baseline = centered_baseline(frame, FontKind::Mono, time_font, rect);
            frame.text(
                FontKind::Mono,
                time_font,
                x,
                baseline,
                &progress,
                palette.gutter_text,
                viewport,
            );
            x += progress_w + 8.0;
        }

        if done > 0 {
            let confirming_clear = matches!(
                state.pending_todo_delete.as_ref(),
                Some(PendingTodoDelete::ClearCompleted { block_id: id, .. }) if id == block_id
            );
            if confirming_clear {
                let confirm_label = format!("确认清理 ({done})");
                let confirm_w = frame.measure(FontKind::Ui, small_font, &confirm_label) + 14.0;
                if x + confirm_w + pill_h + 4.0 <= max_right {
                    let confirm_rect = Rect::new(x, pill_y, confirm_w, pill_h);
                    let cancel_rect = Rect::new(confirm_rect.right() + 4.0, pill_y, pill_h, pill_h);
                    draw_delete_confirm_pair(
                        frame,
                        confirm_rect,
                        cancel_rect,
                        &confirm_label,
                        small_font,
                        7.0,
                        block_background,
                        palette,
                        viewport,
                        state,
                        hits,
                        HitTarget::Todo(TodoAction::ConfirmClearCompleted { block_index }),
                    );
                }
            } else {
                let clear_label = "清理已完成";
                let clear_w = frame.measure(FontKind::Ui, small_font, clear_label) + 12.0;
                if x + clear_w <= max_right {
                    let clear_rect = Rect::new(x, pill_y, clear_w, pill_h);
                    let clear_hovered = hovered(state, clear_rect);
                    if clear_hovered {
                        frame.rect_clipped(clear_rect, palette.hover, RADIUS_ROW, viewport);
                    }
                    let baseline = centered_baseline(frame, FontKind::Ui, small_font, clear_rect);
                    frame.text(
                        FontKind::Ui,
                        small_font,
                        clear_rect.x + 6.0,
                        baseline,
                        clear_label,
                        if clear_hovered {
                            palette.text
                        } else {
                            palette.text_dim
                        },
                        viewport,
                    );
                    push_clipped_hit(
                        hits,
                        clear_rect,
                        viewport,
                        HitTarget::Todo(TodoAction::RequestClearCompleted { block_index }),
                    );
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_todo_add_input(
    frame: &mut Painter<'_, '_>,
    block_id: &str,
    block_index: usize,
    row: Rect,
    columns: EditorColumns,
    show_line_numbers: bool,
    right_edge: f32,
    body_font: f32,
    small_font: f32,
    block_background: Color,
    palette: &Palette,
    viewport: Rect,
    state: &ShellState,
    hits: &mut Vec<HitRegion>,
    caret_rect: &mut Option<Rect>,
    todo_input_char_edges: &mut Vec<f32>,
) {
    let focused_input = state.todo_input.as_ref().filter(|input| {
        matches!(
            &input.target,
            TodoInputTarget::Add { block_id: id, .. } if id == block_id
        )
    });
    let focused = focused_input.is_some();

    let field_rect = Rect::new(
        columns.text_left,
        row.y + 2.0,
        (right_edge - columns.text_left).max(40.0),
        (row.h - 4.0).max(20.0),
    );
    let field_bg = if focused {
        mix(palette.accent, block_background, 0.06)
    } else if hovered(state, field_rect) {
        palette.hover
    } else {
        mix(palette.text, block_background, 0.035)
    };
    frame.rect_clipped(field_rect, field_bg, RADIUS_ROW, viewport);
    draw_outline(
        frame,
        field_rect,
        if focused {
            palette.accent
        } else {
            palette.block_separator
        },
        RADIUS_ROW,
        viewport,
    );

    let plus_size = (body_font * 0.62).clamp(8.0, 11.0);
    let plus_color = if focused {
        palette.accent
    } else {
        palette.text_dim
    };
    let text_x = if let Some((gutter, _)) = block_gutter_rects(row, columns, show_line_numbers) {
        icons::plus(
            frame,
            (gutter.x + gutter.w / 2.0, row.y + row.h / 2.0),
            plus_size,
            plus_color,
            viewport,
        );
        field_rect.x + 8.0
    } else {
        icons::plus(
            frame,
            (field_rect.x + 12.0, row.y + row.h / 2.0),
            plus_size,
            plus_color,
            viewport,
        );
        field_rect.x + 24.0
    };

    let hint = "回车新建";
    let hint_w = frame.measure(FontKind::Ui, small_font, hint);
    let show_hint = field_rect.w > hint_w + 110.0;
    let text_right = if show_hint {
        let hint_baseline = centered_baseline(frame, FontKind::Ui, small_font, field_rect);
        frame.text(
            FontKind::Ui,
            small_font,
            field_rect.right() - hint_w - 8.0,
            hint_baseline,
            hint,
            palette.gutter_text,
            viewport,
        );
        field_rect.right() - hint_w - 14.0
    } else {
        field_rect.right() - 8.0
    };
    let text_clip = Rect::new(
        text_x,
        field_rect.y,
        (text_right - text_x).max(1.0),
        field_rect.h,
    )
    .intersect(viewport);
    let baseline = centered_baseline(frame, FontKind::Ui, body_font, field_rect);

    if let Some(input) = focused_input {
        draw_inline_editable_text(
            frame,
            &input.text,
            input.cursor,
            input.all_selected,
            text_x,
            baseline,
            field_rect,
            body_font,
            "添加待办...",
            palette,
            text_clip,
            state,
            caret_rect,
            todo_input_char_edges,
        );
    } else {
        draw_elided(
            frame,
            FontKind::Ui,
            body_font,
            text_x,
            baseline,
            "添加待办...",
            text_clip.w,
            palette.text_dim,
            text_clip,
        );
    }

    push_clipped_hit(
        hits,
        Rect::new(row.x, row.y, (right_edge - row.x).max(40.0), row.h),
        viewport,
        HitTarget::Todo(TodoAction::FocusInput { block_index }),
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_bucket_header(
    frame: &mut Painter<'_, '_>,
    block_index: usize,
    bucket: TodoBucket,
    view: &TodoBlockView,
    open_count: usize,
    total_count: usize,
    expanded: bool,
    row: Rect,
    small_font: f32,
    time_font: f32,
    palette: &Palette,
    viewport: Rect,
    state: &ShellState,
    hits: &mut Vec<HitRegion>,
) {
    draw_hover(frame, row, state, palette, RADIUS_ROW);
    let cy = row.y + row.h / 2.0;
    icons::chevron(
        frame,
        (row.x + 6.0, cy),
        4.0,
        if expanded {
            Direction::Down
        } else {
            Direction::Right
        },
        palette.text_dim,
        viewport,
    );
    let title = match bucket {
        TodoBucket::Today if !view.today_label.is_empty() => {
            format!("今天 · {}", view.today_label)
        }
        TodoBucket::Yesterday if !view.yesterday_label.is_empty() => {
            format!("昨天 · {}", view.yesterday_label)
        }
        _ => bucket.label().to_owned(),
    };
    let baseline = centered_baseline(frame, FontKind::Ui, small_font, row);
    frame.text(
        FontKind::Ui,
        small_font,
        row.x + 16.0,
        baseline,
        &title,
        palette.text_dim,
        viewport,
    );

    let summary = if !expanded && open_count == 0 {
        format!("{total_count} 项已完成")
    } else if open_count > 0 {
        format!("{open_count} 项待办")
    } else {
        format!("{total_count} 项已完成")
    };
    let summary_w = frame.measure(FontKind::Mono, time_font, &summary);
    let summary_x = row.right() - summary_w;
    if summary_x > row.x + 110.0 {
        let summary_baseline = centered_baseline(frame, FontKind::Mono, time_font, row);
        frame.text(
            FontKind::Mono,
            time_font,
            summary_x,
            summary_baseline,
            &summary,
            palette.gutter_text,
            viewport,
        );
    }

    push_clipped_hit(
        hits,
        row,
        viewport,
        HitTarget::Todo(TodoAction::ToggleBucket {
            block_index,
            bucket,
        }),
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_todo_item_row(
    frame: &mut Painter<'_, '_>,
    block_id: &str,
    block_index: usize,
    item: &TodoItemView,
    row: Rect,
    columns: EditorColumns,
    show_line_numbers: bool,
    right_edge: f32,
    body_font: f32,
    small_font: f32,
    time_font: f32,
    block_background: Color,
    palette: &Palette,
    viewport: Rect,
    state: &ShellState,
    hits: &mut Vec<HitRegion>,
    caret_rect: &mut Option<Rect>,
    todo_input_char_edges: &mut Vec<f32>,
) {
    let editing_input = state.todo_input.as_ref().filter(|input| {
        matches!(
            &input.target,
            TodoInputTarget::Edit {
                block_id: id,
                item_index,
                ..
            } if id == block_id && *item_index == item.item_index
        )
    });
    let editing = editing_input.is_some();
    let row_hovered = hovered(state, row.intersect(viewport));

    if row_hovered && !editing {
        frame.rect_clipped(row, palette.hover, 0.0, viewport);
    }

    // Checkbox geometry: centered in gutter when line numbers are enabled, inline otherwise.
    let box_size = 14.0;
    let (checkbox_rect, checkbox_hit, text_left) =
        if let Some((gutter, _)) = block_gutter_rects(row, columns, show_line_numbers) {
            let bx = (gutter.x + (gutter.w - box_size) / 2.0).round();
            let by = (row.y + (row.h - box_size) / 2.0).round();
            (
                Rect::new(bx, by, box_size, box_size),
                Rect::new(gutter.x, row.y, gutter.w, row.h),
                columns.text_left,
            )
        } else {
            let bx = columns.text_left;
            let by = (row.y + (row.h - box_size) / 2.0).round();
            (
                Rect::new(bx, by, box_size, box_size),
                Rect::new(bx - 3.0, row.y, box_size + 6.0, row.h),
                bx + box_size + 8.0,
            )
        };

    // Draw checkbox
    if item.done {
        frame.rect_clipped(checkbox_rect, palette.accent, 3.5, viewport);
        icons::check(
            frame,
            (
                checkbox_rect.x + checkbox_rect.w / 2.0,
                checkbox_rect.y + checkbox_rect.h / 2.0,
            ),
            Color::hex(0xFFFFFF),
            viewport,
        );
    } else {
        let border_color = if hovered(state, checkbox_hit) {
            palette.accent
        } else {
            palette.text_dim
        };
        draw_outline(frame, checkbox_rect, border_color, 3.5, viewport);
    }
    push_clipped_hit(
        hits,
        checkbox_hit,
        viewport,
        HitTarget::Todo(TodoAction::ToggleItem {
            block_index,
            item_index: item.item_index,
        }),
    );

    // Right side: inline delete confirmation, hover actions ("移到今天" + "×"), or compact timestamp
    let confirming_delete = matches!(
        state.pending_todo_delete.as_ref(),
        Some(PendingTodoDelete::Item {
            block_id: id,
            item_index,
            ..
        }) if id == block_id && *item_index == item.item_index
    );
    let mut text_right = right_edge;
    if !editing && confirming_delete {
        let cancel_size = 20.0;
        let cancel_rect = Rect::new(
            right_edge - cancel_size,
            row.y + (row.h - cancel_size) / 2.0,
            cancel_size,
            cancel_size,
        );
        let confirm_label = "确认删除";
        let confirm_w = frame.measure(FontKind::Ui, small_font, confirm_label) + 12.0;
        let confirm_h = (row.h - 6.0).max(18.0);
        let confirm_rect = Rect::new(
            (cancel_rect.x - 4.0 - confirm_w).max(text_left + 40.0),
            row.y + (row.h - confirm_h) / 2.0,
            confirm_w,
            confirm_h,
        );
        draw_delete_confirm_pair(
            frame,
            confirm_rect,
            cancel_rect,
            confirm_label,
            small_font,
            7.5,
            block_background,
            palette,
            viewport,
            state,
            hits,
            HitTarget::Todo(TodoAction::ConfirmDeleteItem {
                block_index,
                item_index: item.item_index,
            }),
        );
        text_right = confirm_rect.x - 8.0;
    } else if !editing && row_hovered {
        let del_size = 20.0;
        let del_rect = Rect::new(
            right_edge - del_size,
            row.y + (row.h - del_size) / 2.0,
            del_size,
            del_size,
        );
        let del_hovered = hovered(state, del_rect);
        if del_hovered {
            frame.rect_clipped(
                del_rect,
                mix(palette.error, block_background, 0.15),
                RADIUS_ROW,
                viewport,
            );
        }
        icons::close(
            frame,
            (del_rect.x + del_rect.w / 2.0, del_rect.y + del_rect.h / 2.0),
            7.5,
            if del_hovered {
                palette.error
            } else {
                palette.text_dim
            },
            viewport,
        );
        push_clipped_hit(
            hits,
            del_rect,
            viewport,
            HitTarget::Todo(TodoAction::RequestDeleteItem {
                block_index,
                item_index: item.item_index,
            }),
        );
        text_right = del_rect.x - 6.0;

        let can_move_today = !item.done && item.bucket != TodoBucket::Today;
        if can_move_today {
            let move_label = "移到今天";
            let move_w = frame.measure(FontKind::Ui, small_font, move_label) + 12.0;
            let move_h = (row.h - 6.0).max(18.0);
            let move_rect = Rect::new(
                (text_right - move_w).max(text_left + 40.0),
                row.y + (row.h - move_h) / 2.0,
                move_w,
                move_h,
            );
            let move_hovered = hovered(state, move_rect);
            frame.rect_clipped(
                move_rect,
                if move_hovered {
                    mix(palette.accent, block_background, 0.22)
                } else {
                    mix(palette.accent, block_background, 0.12)
                },
                RADIUS_ROW,
                viewport,
            );
            let move_baseline = centered_baseline(frame, FontKind::Ui, small_font, move_rect);
            frame.text(
                FontKind::Ui,
                small_font,
                move_rect.x + 6.0,
                move_baseline,
                move_label,
                palette.accent,
                viewport,
            );
            push_clipped_hit(
                hits,
                move_rect,
                viewport,
                HitTarget::Todo(TodoAction::MoveToToday {
                    block_index,
                    item_index: item.item_index,
                }),
            );
            text_right = move_rect.x - 8.0;
        }
    } else if !editing && !item.time_label.is_empty() {
        let time_w = frame.measure(FontKind::Mono, time_font, &item.time_label);
        let time_x = right_edge - time_w;
        if time_x > text_left + 40.0 {
            let time_baseline = centered_baseline(frame, FontKind::Mono, time_font, row);
            frame.text(
                FontKind::Mono,
                time_font,
                time_x,
                time_baseline,
                &item.time_label,
                palette.gutter_text,
                viewport,
            );
            text_right = time_x - 10.0;
        }
    }

    // Center: task text or inline edit field
    let text_rect = Rect::new(
        text_left,
        row.y + 2.0,
        (text_right - text_left).max(16.0),
        (row.h - 4.0).max(18.0),
    );
    let baseline = centered_baseline(frame, FontKind::Ui, body_font, text_rect);

    if let Some(input) = editing_input {
        frame.rect_clipped(
            text_rect,
            mix(palette.accent, block_background, 0.07),
            RADIUS_ROW,
            viewport,
        );
        draw_outline(frame, text_rect, palette.accent, RADIUS_ROW, viewport);
        let edit_clip = Rect::new(
            text_rect.x + 6.0,
            text_rect.y,
            (text_rect.w - 12.0).max(1.0),
            text_rect.h,
        )
        .intersect(viewport);
        draw_inline_editable_text(
            frame,
            &input.text,
            input.cursor,
            input.all_selected,
            text_rect.x + 6.0,
            baseline,
            text_rect,
            body_font,
            "",
            palette,
            edit_clip,
            state,
            caret_rect,
            todo_input_char_edges,
        );
    } else {
        let text_color = if item.done {
            mix(palette.text, block_background, 0.44)
        } else {
            palette.text
        };
        let text_clip = text_rect.intersect(viewport);
        draw_elided(
            frame,
            FontKind::Ui,
            body_font,
            text_rect.x,
            baseline,
            &item.text,
            text_rect.w,
            text_color,
            text_clip,
        );
        if item.done {
            let measured = frame
                .measure(FontKind::Ui, body_font, &item.text)
                .min(text_rect.w);
            let strike_y = (row.y + row.h / 2.0).round() + 0.5;
            frame.stroke(
                &[Stroke::Line(
                    text_rect.x,
                    strike_y,
                    text_rect.x + measured,
                    strike_y,
                )],
                1.0,
                text_color,
                text_clip,
            );
        }
    }
    push_clipped_hit(
        hits,
        Rect::new(text_rect.x, row.y, text_rect.w, row.h),
        viewport,
        HitTarget::Todo(TodoAction::StartEditItem {
            block_index,
            item_index: item.item_index,
        }),
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_delete_confirm_pair(
    frame: &mut Painter<'_, '_>,
    confirm_rect: Rect,
    cancel_rect: Rect,
    confirm_label: &str,
    font_size: f32,
    close_icon_size: f32,
    block_background: Color,
    palette: &Palette,
    viewport: Rect,
    state: &ShellState,
    hits: &mut Vec<HitRegion>,
    confirm_target: HitTarget,
) {
    let confirm_hovered = hovered(state, confirm_rect);
    frame.rect_clipped(
        confirm_rect,
        if confirm_hovered {
            mix(palette.error, block_background, 0.28)
        } else {
            mix(palette.error, block_background, 0.18)
        },
        RADIUS_ROW,
        viewport,
    );
    let text_w = frame.measure(FontKind::Ui, font_size, confirm_label);
    let baseline = centered_baseline(frame, FontKind::Ui, font_size, confirm_rect);
    frame.text(
        FontKind::Ui,
        font_size,
        confirm_rect.x + ((confirm_rect.w - text_w) / 2.0).max(4.0),
        baseline,
        confirm_label,
        palette.error,
        viewport,
    );
    push_clipped_hit(hits, confirm_rect, viewport, confirm_target);

    draw_hover(frame, cancel_rect, state, palette, RADIUS_ROW);
    icons::close(
        frame,
        (
            cancel_rect.x + cancel_rect.w / 2.0,
            cancel_rect.y + cancel_rect.h / 2.0,
        ),
        close_icon_size,
        palette.text_dim,
        viewport,
    );
    push_clipped_hit(
        hits,
        cancel_rect,
        viewport,
        HitTarget::Todo(TodoAction::CancelDelete),
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_inline_editable_text(
    frame: &mut Painter<'_, '_>,
    text: &str,
    cursor: usize,
    all_selected: bool,
    x: f32,
    baseline: f32,
    field_rect: Rect,
    font_size: f32,
    placeholder: &str,
    palette: &Palette,
    clip: Rect,
    state: &ShellState,
    caret_rect: &mut Option<Rect>,
    char_edges: &mut Vec<f32>,
) {
    let split_byte = text
        .char_indices()
        .nth(cursor)
        .map_or(text.len(), |(byte_idx, _)| byte_idx);
    let before = &text[..split_byte];
    let after = &text[split_byte..];

    let before_width = frame.measure(FontKind::Ui, font_size, before);
    let preedit_width = state
        .preedit
        .as_ref()
        .map_or(0.0, |p| frame.measure(FontKind::Ui, font_size, &p.text));
    let after_width = frame.measure(FontKind::Ui, font_size, after);
    let total_width = before_width + preedit_width + after_width;
    let caret_offset = before_width + preedit_width;
    let max_visible = (clip.w - 4.0).max(1.0);
    let scroll_x = if total_width <= max_visible {
        0.0
    } else if caret_offset > max_visible {
        (caret_offset - max_visible).min(total_width - max_visible)
    } else {
        0.0
    };
    let draw_x = x - scroll_x;

    // Record each character boundary for click-to-position cursor hit testing.
    char_edges.clear();
    char_edges.push(draw_x);
    for (byte_idx, ch) in text.char_indices() {
        let prefix = &text[..byte_idx + ch.len_utf8()];
        char_edges.push(draw_x + frame.measure(FontKind::Ui, font_size, prefix));
    }

    if all_selected && !text.is_empty() {
        frame.rect_clipped(
            Rect::new(
                draw_x,
                field_rect.y + 3.0,
                (before_width + after_width).max(2.0),
                (field_rect.h - 6.0).max(1.0),
            ),
            palette.selection,
            3.0,
            clip,
        );
    }

    if !text.is_empty() {
        if !before.is_empty() {
            frame.text(
                FontKind::Ui,
                font_size,
                draw_x,
                baseline,
                before,
                palette.text,
                clip,
            );
        }
        if !after.is_empty() {
            frame.text(
                FontKind::Ui,
                font_size,
                draw_x + before_width + preedit_width,
                baseline,
                after,
                palette.text,
                clip,
            );
        }
    } else if state.preedit.is_none() && !placeholder.is_empty() {
        draw_elided(
            frame,
            FontKind::Ui,
            font_size,
            x,
            baseline,
            placeholder,
            clip.w,
            palette.text_dim,
            clip,
        );
    }

    if let Some(preedit) = &state.preedit {
        let caret_x = draw_inline_preedit(
            frame,
            preedit,
            draw_x + before_width,
            baseline,
            field_rect,
            FontKind::Ui,
            font_size,
            palette,
            clip,
        );
        *caret_rect = Some(Rect::new(
            caret_x,
            field_rect.y + 4.0,
            1.5,
            (field_rect.h - 8.0).max(1.0),
        ));
    } else if state.caret_visible {
        let caret_x = (draw_x + before_width).min(clip.right() - 2.0).max(clip.x);
        let rect = Rect::new(
            caret_x,
            field_rect.y + 4.0,
            1.5,
            (field_rect.h - 8.0).max(1.0),
        );
        frame.rect_clipped(rect, palette.caret, 0.75, clip);
        *caret_rect = Some(rect);
    }
}
