// SPDX-License-Identifier: Apache-2.0
// Adapted from Winc's workspace sidebar/search views at commit
// d92e169e1ad59ee0512ce444d9adfd29a1ac541d for Fleek documents and blocks.

//! Sidebar row projection and bounded preview construction.

use std::borrow::Cow;

use crate::backend::{FontKind, Painter};
use crate::icons::{self, Direction};
use crate::layout::{
    Layout, BUTTON_SMALL, RADIUS_ROW, ROW_HEIGHT, TREE_INDENT, UI_FONT, UI_FONT_SMALL,
};
use crate::state::OpenMenu;
use crate::theme::Palette;
use crate::{HitRegion, HitTarget, Rect, ShellState, SidebarView, TextLines, UiModel};

use super::common::{
    center, centered_baseline, draw_elided, draw_hover, draw_inline_preedit, draw_outline,
    first_line, hovered, push_clipped_hit, single_line,
};
use super::editor::{editor_preview, language_label};
use super::DrawOutput;

const TREE_PAD: f32 = 8.0;
const SEARCH_FIELD_HEIGHT: f32 = 32.0;
const SEARCH_RESULT_HEIGHT: f32 = 48.0;
pub(super) const PREVIEW_CHARS: usize = 180;
const PREVIEW_LINES: usize = 64;

pub(super) fn sidebar_rows(model: &dyn UiModel) -> usize {
    model.document_count()
        + model
            .active_document_index()
            .and_then(|index| model.document(index))
            .map_or(0, |document| document.block_count)
}

pub(super) fn paint_tree_row(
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

pub(super) fn block_preview(content: &str) -> &str {
    content
        .split('\n')
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("Empty block")
}

pub(super) fn bounded_preview(text: &str, max_chars: usize) -> Cow<'_, str> {
    let Some((end, _)) = text.char_indices().nth(max_chars) else {
        return Cow::Borrowed(text);
    };
    let mut preview = String::with_capacity(end.saturating_add('…'.len_utf8()));
    preview.push_str(text[..end].trim_end());
    preview.push('…');
    Cow::Owned(preview)
}

/// Prefer a live active-editor preview, falling back to synchronized core text
/// when the active document has no open tab/editor.
pub(super) fn display_preview<'a>(active: Option<&'a str>, stored: &'a str) -> Cow<'a, str> {
    active.map_or_else(
        || bounded_preview(block_preview(stored), PREVIEW_CHARS),
        Cow::Borrowed,
    )
}

pub(super) fn vertically_visible(row: Rect, clip: Rect) -> bool {
    row.bottom() > clip.y && row.y < clip.bottom()
}

pub(super) fn build_editor_preview(text_lines: &dyn TextLines) -> String {
    let line_count = text_lines.line_count();
    let scanned_lines = line_count.min(PREVIEW_LINES);
    for line_index in 0..scanned_lines {
        let mut text = String::new();
        let mut started = false;
        let mut truncated = false;
        let mut characters = 0usize;
        let Some(line) = text_lines.line(line_index) else {
            continue;
        };
        for character in line.chars() {
            if !started && character.is_whitespace() {
                continue;
            }
            started = true;
            if characters >= PREVIEW_CHARS {
                truncated = true;
                break;
            }
            text.push(character);
            characters += 1;
        }
        if started {
            let trimmed = text.trim_end().len();
            text.truncate(trimmed);
            if truncated {
                text.push('…');
            }
            return text;
        }
    }
    if scanned_lines < line_count {
        "…".to_owned()
    } else {
        "Empty block".to_owned()
    }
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

    let header = layout.sidebar_header;
    let new_document = Rect::new(
        header.right() - TREE_PAD - BUTTON_SMALL,
        header.y + (header.h - BUTTON_SMALL) / 2.0,
        BUTTON_SMALL,
        BUTTON_SMALL,
    );
    let workspace_badge = Rect::new(
        header.x + 6.0,
        header.y + 3.0,
        (new_document.x - header.x - 10.0).max(0.0),
        header.h - 6.0,
    );
    if state.open_menu == Some(OpenMenu::Workspace) {
        frame.rect_clipped(
            workspace_badge,
            palette.selected_unfocused,
            RADIUS_ROW,
            header,
        );
    } else {
        draw_hover(frame, workspace_badge, state, palette, RADIUS_ROW);
    }
    let icon_center = (
        workspace_badge.x + 13.0,
        workspace_badge.y + workspace_badge.h / 2.0,
    );
    icons::files(frame, icon_center, palette.text_muted, header);
    let header_baseline = centered_baseline(frame, FontKind::Ui, UI_FONT, workspace_badge);
    draw_elided(
        frame,
        FontKind::Ui,
        UI_FONT,
        workspace_badge.x + 27.0,
        header_baseline,
        model.workspace_name(),
        (workspace_badge.w - 47.0).max(0.0),
        palette.text,
        header,
    );
    icons::chevron(
        frame,
        (
            workspace_badge.right() - 10.0,
            workspace_badge.y + workspace_badge.h / 2.0,
        ),
        6.0,
        Direction::Down,
        palette.text_dim,
        header,
    );
    output
        .hits
        .push((workspace_badge, HitTarget::ToggleWorkspaceMenu));

    draw_hover(frame, new_document, state, palette, RADIUS_ROW);
    icons::plus(
        frame,
        center(new_document),
        10.0,
        palette.text_muted,
        header,
    );
    output.hits.push((new_document, HitTarget::NewDocument));

    if state.sidebar_view == SidebarView::Search {
        draw_search_sidebar(frame, layout, model, state, palette, output);
        draw_sidebar_footer(frame, layout, state, palette, &mut output.hits);
        return;
    }

    let rows = sidebar_rows(model);
    let content_height = TREE_PAD + rows as f32 * ROW_HEIGHT + TREE_PAD;
    output.max_sidebar_scroll_y = (content_height - layout.tree.h).max(0.0);
    let scroll = state
        .sidebar_scroll_y
        .min(output.max_sidebar_scroll_y)
        .max(0.0);
    let mut y = layout.tree.y + TREE_PAD - scroll;
    let active_document_index = model.active_document_index();
    let active_editor = model.active_editor();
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
                paint_tree_row(frame, row, active_document, state, palette, layout.tree);
                icons::chevron(
                    frame,
                    (row.x + 11.0, row.y + row.h / 2.0),
                    7.0,
                    if active_document {
                        Direction::Down
                    } else {
                        Direction::Right
                    },
                    palette.text_dim,
                    layout.tree,
                );
                let row_baseline = centered_baseline(frame, FontKind::Ui, UI_FONT, row);
                draw_elided(
                    frame,
                    FontKind::Ui,
                    UI_FONT,
                    row.x + 23.0,
                    row_baseline,
                    document.name,
                    (row.w - 31.0).max(0.0),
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

            if !active_document {
                continue;
            }
            for block_index in 0..document.block_count {
                let Some(block) = model.block(document_index, block_index) else {
                    continue;
                };
                let active_block = block_index == document.current_block_index;
                let row = Rect::new(
                    layout.tree.x + TREE_INDENT,
                    y,
                    (layout.tree.w - TREE_INDENT - 4.0).max(0.0),
                    ROW_HEIGHT,
                );
                y += ROW_HEIGHT;
                if !vertically_visible(row, layout.tree) {
                    continue;
                }
                paint_tree_row(frame, row, active_block, state, palette, layout.tree);
                icons::code(
                    frame,
                    (row.x + 13.0, row.y + row.h / 2.0),
                    if active_block {
                        palette.accent
                    } else {
                        palette.text_dim
                    },
                    layout.tree,
                );

                let active_preview = active_block
                    .then_some(active_editor)
                    .flatten()
                    .map(|editor| editor_preview(editor, block, state));
                let preview = display_preview(active_preview.as_deref(), block.stored_text);
                let language = language_label(block);
                let language_width = frame.measure(FontKind::Ui, UI_FONT_SMALL, &language);
                let right_pad = language_width + 14.0;
                let row_baseline = centered_baseline(frame, FontKind::Ui, UI_FONT, row);
                draw_elided(
                    frame,
                    FontKind::Ui,
                    UI_FONT,
                    row.x + 27.0,
                    row_baseline,
                    preview.as_ref(),
                    (row.w - 31.0 - right_pad).max(0.0),
                    if active_block {
                        palette.text
                    } else {
                        palette.text_muted
                    },
                    layout.tree,
                );
                let language_baseline = centered_baseline(frame, FontKind::Ui, UI_FONT_SMALL, row);
                frame.text(
                    FontKind::Ui,
                    UI_FONT_SMALL,
                    row.right() - language_width - 7.0,
                    language_baseline,
                    &language,
                    palette.text_dim,
                    layout.tree,
                );
                push_clipped_hit(
                    &mut output.hits,
                    row,
                    layout.tree,
                    HitTarget::SelectBlock(block_index),
                );
            }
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
            layout.sidebar_footer.x + TREE_PAD,
            layout.sidebar_footer.y,
            (layout.sidebar_footer.w - TREE_PAD * 2.0).max(0.0),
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
    let content_height = result_count as f32 * SEARCH_RESULT_HEIGHT + TREE_PAD * 2.0;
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
                results_area.y + TREE_PAD + result_index as f32 * SEARCH_RESULT_HEIGHT - scroll,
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

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    struct CountingLines {
        line_count: usize,
        content_at: Option<usize>,
        calls: Cell<usize>,
    }

    impl CountingLines {
        fn new(line_count: usize, content_at: Option<usize>) -> Self {
            Self {
                line_count,
                content_at,
                calls: Cell::new(0),
            }
        }
    }

    impl TextLines for CountingLines {
        fn line_count(&self) -> usize {
            self.line_count
        }

        fn line(&self, index: usize) -> Option<Cow<'_, str>> {
            self.calls.set(self.calls.get() + 1);
            (index < self.line_count).then(|| {
                Cow::Borrowed(if self.content_at == Some(index) {
                    "body"
                } else {
                    ""
                })
            })
        }
    }

    #[test]
    fn closed_active_tab_falls_back_to_stored_preview() {
        assert_eq!(display_preview(None, "saved body\nnext"), "saved body");
    }

    #[test]
    fn content_after_preview_budget_is_reported_as_omitted() {
        let lines = CountingLines::new(PREVIEW_LINES + 1, Some(PREVIEW_LINES));
        assert_eq!(build_editor_preview(&lines), "…");
        assert_eq!(lines.calls.get(), PREVIEW_LINES);
    }

    #[test]
    fn fully_scanned_blank_text_is_reported_empty() {
        let lines = CountingLines::new(PREVIEW_LINES, None);
        assert_eq!(build_editor_preview(&lines), "Empty block");
        assert_eq!(lines.calls.get(), PREVIEW_LINES);
    }

    #[test]
    fn preview_never_reads_beyond_its_line_budget() {
        let lines = CountingLines::new(1_000_000, None);
        assert_eq!(build_editor_preview(&lines), "…");
        assert_eq!(lines.calls.get(), PREVIEW_LINES);
    }
}
