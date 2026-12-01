// SPDX-License-Identifier: Apache-2.0
// Adapted from Winc's workspace panel painting at commit
// d92e169e1ad59ee0512ce444d9adfd29a1ac541d for Fleek block editors.

//! Editor line geometry, highlighting, and pointer-region construction.

use std::borrow::Cow;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use fleek_syntax::highlighter::HighlightKind;
use fleek_syntax::{Highlighter, Language};

use crate::backend::{Faux, FontKind, Painter, Stroke};
use crate::cache::{LineVisual, LineVisualKey, PreviewCache, SyntaxRun};
use crate::icons;
use crate::layout::{
    Layout, BLOCK_BOTTOM_PAD, BLOCK_HEADER, CODE_FONT, GUTTER_WIDTH, LINE_HEIGHT, RADIUS_ROW,
    TEXT_PAD, UI_FONT, UI_FONT_SMALL,
};
use crate::theme::Palette;
use crate::{
    BlockView, DocumentView, EditorView, HitRegion, HitTarget, IndentStyle, Preedit, Rect,
    SelectionView, ShellState, ThemeMode, UiModel,
};

use super::common::{centered_baseline, draw_hover, hovered, push_clipped_hit};
use super::sidebar::build_editor_preview;
use super::tabs::document_is_open;
use super::DrawOutput;

const BLOCK_SIDE_PAD: f32 = 14.0;
const NEW_BLOCK_HEIGHT: f32 = 34.0;

pub(super) fn block_height(lines: usize) -> f32 {
    BLOCK_HEADER + lines.max(1) as f32 * LINE_HEIGHT + BLOCK_BOTTOM_PAD
}

pub(super) fn syntax_language(hint: &str) -> Language {
    if matches!(hint.trim().to_ascii_lowercase().as_str(), "md" | "markdown") {
        Language::Text
    } else {
        Language::detect(hint)
    }
}

pub(super) fn line_positions(
    frame: &mut Painter<'_, '_>,
    line: &str,
    indent: IndentStyle,
) -> Vec<f32> {
    let chars: Vec<char> = line.chars().collect();
    let raw = frame.advances_faux(FontKind::Mono, Faux::default(), CODE_FONT, &chars);
    let space = frame.measure(FontKind::Mono, CODE_FONT, " ").max(1.0);
    let tab = space * indent.columns() as f32;
    let mut positions = Vec::with_capacity(chars.len() + 1);
    positions.push(0.0);
    let mut x = 0.0;
    for (index, character) in chars.iter().enumerate() {
        let advance = if *character == '\t' {
            ((x / tab).floor() + 1.0) * tab - x
        } else {
            raw.get(index).copied().unwrap_or(space).max(0.0)
        };
        x += advance;
        positions.push(x);
    }
    positions
}

#[allow(clippy::too_many_arguments)]
pub(super) fn cached_line_visual(
    frame: &mut Painter<'_, '_>,
    state: &ShellState,
    block: BlockView<'_>,
    line_index: usize,
    line: &str,
    active: bool,
    source_revision: u64,
    indent: IndentStyle,
) -> Arc<LineVisual> {
    let language = syntax_language(block.language);
    let source_revision = if active {
        source_revision
    } else {
        block.revision
    };
    let key = LineVisualKey {
        block: hash_value(block.id),
        source_revision,
        line: line_index,
        line_hash: hash_value(&line),
        language,
        theme: state.theme,
        indent,
        scale: frame.scale().to_bits(),
    };
    state
        .render_caches
        .borrow_mut()
        .visuals
        .get_or_insert_with(key, || {
            build_line_visual(frame, line, language, state.theme, indent)
        })
}

fn build_line_visual(
    frame: &mut Painter<'_, '_>,
    line: &str,
    language: Language,
    theme: ThemeMode,
    indent: IndentStyle,
) -> LineVisual {
    let positions = line_positions(frame, line, indent);
    let syntax_theme = if theme == ThemeMode::Dark {
        fleek_syntax::Theme::dark()
    } else {
        fleek_syntax::Theme::light()
    };
    let highlighted = Highlighter::new(language, syntax_theme).highlight_line(0, line);
    let chars: Vec<(usize, char)> = line.char_indices().collect();
    let mut runs = Vec::new();
    let mut index = 0;
    while index < chars.len() {
        if chars[index].1 == '\t' {
            index += 1;
            continue;
        }
        let color = syntax_color_index(&highlighted.highlights, chars[index].0);
        let mut end = index + 1;
        while end < chars.len()
            && chars[end].1 != '\t'
            && syntax_color_index(&highlighted.highlights, chars[end].0) == color
        {
            end += 1;
        }
        runs.push(SyntaxRun {
            char_start: index,
            byte_start: chars[index].0,
            byte_end: chars.get(end).map_or(line.len(), |item| item.0),
            color,
        });
        index = end;
    }
    LineVisual { positions, runs }
}

fn hash_value<T: Hash + ?Sized>(value: &T) -> u64 {
    let mut hasher = DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

#[allow(clippy::too_many_arguments)]
pub(super) fn push_editor_hits(
    hits: &mut Vec<HitRegion>,
    clip: Rect,
    row: Rect,
    text_left: f32,
    positions: &[f32],
    block_index: usize,
    line: usize,
) {
    let line_clip = row.intersect(clip);
    if line_clip.w <= 0.0 || line_clip.h <= 0.0 {
        return;
    }
    let gutter = Rect::new(row.x, row.y, (text_left - row.x).max(0.0), row.h);
    push_clipped_hit(
        hits,
        gutter,
        clip,
        HitTarget::EditorPosition {
            block_index,
            line,
            column: 0,
        },
    );
    for column in 0..positions.len() {
        let left = if column == 0 {
            text_left
        } else {
            text_left + (positions[column - 1] + positions[column]) / 2.0
        };
        let right = if column + 1 < positions.len() {
            text_left + (positions[column] + positions[column + 1]) / 2.0
        } else {
            clip.right()
        };
        if left >= clip.right() {
            break;
        }
        if right <= left {
            continue;
        }
        push_clipped_hit(
            hits,
            Rect::new(left, row.y, right.min(clip.right()) - left, row.h),
            clip,
            HitTarget::EditorPosition {
                block_index,
                line,
                column,
            },
        );
    }
}

fn syntax_color_index(highlights: &[fleek_syntax::Highlight], byte: usize) -> usize {
    let kind = highlights
        .iter()
        .rev()
        .find(|highlight| highlight.start <= byte && byte < highlight.end)
        .map(|highlight| highlight.kind);
    match kind {
        Some(HighlightKind::Keyword) => 1,
        Some(HighlightKind::Type) => 2,
        Some(HighlightKind::String) => 3,
        Some(HighlightKind::Number) => 4,
        Some(HighlightKind::Comment) => 5,
        Some(HighlightKind::Function) => 6,
        Some(HighlightKind::Variable) => 8,
        Some(HighlightKind::Operator | HighlightKind::Unknown) | None => 0,
    }
}

pub(super) fn byte_to_char_index(text: &str, byte: usize) -> usize {
    let mut byte = byte.min(text.len());
    while byte > 0 && !text.is_char_boundary(byte) {
        byte -= 1;
    }
    text[..byte].chars().count()
}

pub(super) fn draw_blocks(
    frame: &mut Painter<'_, '_>,
    layout: &Layout,
    model: &dyn UiModel,
    state: &ShellState,
    palette: &Palette,
    output: &mut DrawOutput,
) {
    let Some(document_index) = model.active_document_index() else {
        output.max_scroll_y = 0.0;
        draw_empty_editor(frame, layout, model, state, palette, output);
        return;
    };
    let Some(document) = model.document(document_index) else {
        output.max_scroll_y = 0.0;
        draw_empty_editor(frame, layout, model, state, palette, output);
        return;
    };
    if !document_is_open(model, document_index) {
        output.max_scroll_y = 0.0;
        draw_empty_editor(frame, layout, model, state, palette, output);
        return;
    }

    let editor = model.active_editor();
    let line_counts = block_line_counts(model, document_index, document, editor, state);
    let content_height =
        line_counts.iter().copied().map(block_height).sum::<f32>() + NEW_BLOCK_HEIGHT;
    output.max_scroll_y = (content_height - layout.editor_viewport.h).max(0.0);
    let scroll = state.scroll_y.min(output.max_scroll_y).max(0.0);
    let mut block_y = layout.editor_viewport.y - scroll;
    let viewport = layout.editor_viewport;

    frame.within(viewport, |frame| {
        for (block_index, &line_count) in line_counts.iter().enumerate() {
            let Some(block) = model.block(document_index, block_index) else {
                continue;
            };
            let active = block_index == document.current_block_index;
            let block_height = block_height(line_count);
            let block_rect = Rect::new(viewport.x, block_y, viewport.w, block_height);
            if block_rect.bottom() > viewport.y && block_rect.y < viewport.bottom() {
                if !active || editor.is_none() {
                    state.render_caches.borrow_mut().offsets.ensure(block);
                }
                draw_block_header(
                    frame,
                    block_rect,
                    block,
                    block_index,
                    active,
                    state,
                    palette,
                    viewport,
                    &mut output.hits,
                );
                draw_block_lines(
                    frame,
                    layout,
                    block,
                    block_index,
                    active,
                    line_count,
                    block_y + BLOCK_HEADER,
                    editor,
                    state,
                    model.options().indent,
                    palette,
                    viewport,
                    &mut output.hits,
                    &mut output.caret_rect,
                );
            }
            block_y += block_height;
        }

        let new_block = Rect::new(
            viewport.x + BLOCK_SIDE_PAD,
            block_y,
            (viewport.w - BLOCK_SIDE_PAD * 2.0).max(0.0),
            NEW_BLOCK_HEIGHT,
        );
        draw_hover(frame, new_block, state, palette, RADIUS_ROW);
        icons::plus(
            frame,
            (new_block.x + 12.0, new_block.y + new_block.h / 2.0),
            9.0,
            palette.text_dim,
            viewport,
        );
        let new_block_baseline = centered_baseline(frame, FontKind::Ui, UI_FONT_SMALL, new_block);
        frame.text(
            FontKind::Ui,
            UI_FONT_SMALL,
            new_block.x + 24.0,
            new_block_baseline,
            "New block",
            palette.text_dim,
            viewport,
        );
        push_clipped_hit(&mut output.hits, new_block, viewport, HitTarget::NewBlock);
    });
}

fn draw_block_header(
    frame: &mut Painter<'_, '_>,
    block: Rect,
    model: BlockView<'_>,
    block_index: usize,
    active: bool,
    state: &ShellState,
    palette: &Palette,
    clip: Rect,
    hits: &mut Vec<HitRegion>,
) {
    let header = Rect::new(block.x, block.y, block.w, BLOCK_HEADER);
    let center_y = header.y + header.h / 2.0;
    frame.rect_clipped(
        Rect::new(
            header.x + BLOCK_SIDE_PAD,
            center_y,
            (header.w - BLOCK_SIDE_PAD * 2.0).max(0.0),
            1.0,
        ),
        palette.separator,
        0.0,
        clip,
    );
    let label = format!("{}  ·  Block {}", language_label(model), block_index + 1);
    let label_width = frame.measure(FontKind::Ui, UI_FONT_SMALL, &label);
    let label_x = header.x + GUTTER_WIDTH + TEXT_PAD;
    frame.rect_clipped(
        Rect::new(label_x - 6.0, header.y, label_width + 12.0, header.h),
        palette.editor_bg,
        0.0,
        clip,
    );
    let header_baseline = centered_baseline(frame, FontKind::Ui, UI_FONT_SMALL, header);
    frame.text(
        FontKind::Ui,
        UI_FONT_SMALL,
        label_x,
        header_baseline,
        &label,
        if active {
            palette.accent
        } else {
            palette.text_dim
        },
        clip,
    );
    if hovered(state, header) && !active {
        frame.rect_clipped(header.inset(6.0, 2.0), palette.hover, RADIUS_ROW, clip);
    }
    push_clipped_hit(hits, header, clip, HitTarget::SelectBlock(block_index));
}

fn draw_block_lines(
    frame: &mut Painter<'_, '_>,
    layout: &Layout,
    block: BlockView<'_>,
    block_index: usize,
    active: bool,
    line_count: usize,
    top: f32,
    editor: Option<EditorView<'_>>,
    state: &ShellState,
    indent: IndentStyle,
    palette: &Palette,
    clip: Rect,
    hits: &mut Vec<HitRegion>,
    caret_rect: &mut Option<Rect>,
) {
    let text_left = layout.editor.x + GUTTER_WIDTH + TEXT_PAD;
    let caret_line = editor.map_or(usize::MAX, |editor| editor.selection.end.line);
    let first_line = (((clip.y - top) / LINE_HEIGHT).floor().max(0.0) as usize).min(line_count);
    let last_line =
        (((clip.bottom() - top) / LINE_HEIGHT).ceil().max(0.0) as usize).min(line_count);

    for line_index in first_line..last_line {
        let line_top = top + line_index as f32 * LINE_HEIGHT;
        let row = Rect::new(layout.editor.x, line_top, layout.editor.w, LINE_HEIGHT);
        if row.bottom() <= clip.y || row.y >= clip.bottom() {
            continue;
        }
        let current = active && line_index == caret_line;
        if current {
            frame.rect_clipped(row, palette.current_line, 0.0, clip);
        }

        let live = active && editor.is_some();
        let line = if let Some(editor) = editor.filter(|_| active) {
            editor.text.line(line_index).unwrap_or(Cow::Borrowed(""))
        } else {
            let caches = state.render_caches.borrow();
            Cow::Borrowed(caches.offsets.line(block, line_index))
        };
        let visual = cached_line_visual(
            frame,
            state,
            block,
            line_index,
            line.as_ref(),
            live,
            editor.map_or(block.revision, |editor| editor.revision),
            indent,
        );
        let positions = &visual.positions;
        if let Some(editor) = editor.filter(|_| active) {
            draw_selection(
                frame,
                row,
                text_left,
                positions,
                line_index,
                positions.len().saturating_sub(1),
                editor.selection,
                state.editor_focused,
                palette,
                clip,
            );
        }

        let number = (line_index + 1).to_string();
        let number_width = frame.measure(FontKind::Ui, UI_FONT_SMALL, &number);
        let number_baseline = centered_baseline(frame, FontKind::Ui, UI_FONT_SMALL, row);
        frame.text(
            FontKind::Ui,
            UI_FONT_SMALL,
            text_left - TEXT_PAD - 7.0 - number_width,
            number_baseline,
            &number,
            if current {
                palette.gutter_text_current
            } else {
                palette.gutter_text
            },
            clip,
        );

        let baseline = centered_baseline(frame, FontKind::Mono, CODE_FONT, row);
        draw_syntax_line(
            frame,
            line.as_ref(),
            &visual,
            text_left,
            baseline,
            palette,
            clip,
        );

        push_editor_hits(
            hits,
            clip,
            row,
            text_left,
            positions,
            block_index,
            line_index,
        );

        if current && !state.search_focused {
            let column = editor
                .map(|editor| editor.selection.end.column)
                .unwrap_or(0)
                .min(positions.len().saturating_sub(1));
            let caret_x = text_left + positions[column];
            *caret_rect = Some(Rect::new(caret_x, row.y + 2.0, 1.5, (row.h - 4.0).max(1.0)));
            if let Some(preedit) = state
                .preedit
                .as_ref()
                .filter(|value| !value.text.is_empty())
            {
                draw_preedit(
                    frame, preedit, caret_x, baseline, row, indent, palette, clip,
                );
            } else if state.caret_visible {
                frame.rect_clipped(
                    Rect::new(caret_x, row.y + 2.0, 1.5, (row.h - 4.0).max(1.0)),
                    palette.caret,
                    0.75,
                    clip,
                );
            }
        }
    }
}

fn draw_selection(
    frame: &mut Painter<'_, '_>,
    row: Rect,
    text_left: f32,
    positions: &[f32],
    line_index: usize,
    line_len: usize,
    selection: SelectionView,
    focused: bool,
    palette: &Palette,
    clip: Rect,
) {
    if selection.is_cursor() {
        return;
    }
    let (start, end) = selection.range();
    if line_index < start.line || line_index > end.line {
        return;
    }
    let from = if line_index == start.line {
        start.column
    } else {
        0
    }
    .min(line_len);
    let to = if line_index == end.line {
        end.column
    } else {
        line_len
    }
    .min(line_len);
    let x0 = text_left + positions[from];
    let mut x1 = text_left + positions[to];
    if line_index < end.line {
        x1 += 5.0;
    }
    let color = if focused {
        palette.selection
    } else {
        palette.selection_inactive
    };
    frame.rect_clipped(
        Rect::new(x0, row.y + 2.0, (x1 - x0).max(2.0), (row.h - 4.0).max(1.0)),
        color,
        4.0,
        clip,
    );
}

fn draw_syntax_line(
    frame: &mut Painter<'_, '_>,
    line: &str,
    visual: &LineVisual,
    text_left: f32,
    baseline: f32,
    palette: &Palette,
    clip: Rect,
) {
    for run in &visual.runs {
        frame.text(
            FontKind::Mono,
            CODE_FONT,
            text_left + visual.positions[run.char_start],
            baseline,
            &line[run.byte_start..run.byte_end],
            palette.syntax[run.color],
            clip,
        );
    }
}

fn draw_preedit(
    frame: &mut Painter<'_, '_>,
    preedit: &Preedit,
    x: f32,
    baseline: f32,
    row: Rect,
    indent: IndentStyle,
    palette: &Palette,
    clip: Rect,
) {
    let text = preedit.text.replace(['\n', '\r'], " ");
    let positions = line_positions(frame, &text, indent);
    let width = *positions.last().unwrap_or(&0.0);
    // Composition is an insertion preview. Clear the same span first so the
    // uncommitted glyphs never overprint the original text after the caret.
    frame.rect_clipped(
        Rect::new(x, row.y, width.max(2.0), row.h),
        palette.editor_bg,
        0.0,
        clip,
    );
    if let Some((start, end)) = preedit.cursor {
        let start = byte_to_char_index(&text, start).min(positions.len().saturating_sub(1));
        let end = byte_to_char_index(&text, end).min(positions.len().saturating_sub(1));
        let (start, end) = if start <= end {
            (start, end)
        } else {
            (end, start)
        };
        if start != end {
            frame.rect_clipped(
                Rect::new(
                    x + positions[start],
                    row.y + 2.0,
                    (positions[end] - positions[start]).max(2.0),
                    (row.h - 4.0).max(1.0),
                ),
                palette.selection,
                3.0,
                clip,
            );
        }
    }
    frame.text(
        FontKind::Mono,
        CODE_FONT,
        x,
        baseline,
        &text,
        palette.text,
        clip,
    );
    frame.stroke(
        &[Stroke::Line(x, baseline + 2.0, x + width, baseline + 2.0)],
        1.25,
        palette.accent,
        clip,
    );
    // Winit uses `None` to explicitly request a hidden composition cursor.
    if let Some((_, cursor_byte)) = preedit.cursor {
        let cursor = byte_to_char_index(&text, cursor_byte).min(positions.len().saturating_sub(1));
        frame.rect_clipped(
            Rect::new(
                x + positions[cursor],
                row.y + 2.0,
                1.5,
                (row.h - 4.0).max(1.0),
            ),
            palette.caret,
            0.75,
            clip,
        );
    }
}

fn draw_empty_editor(
    frame: &mut Painter<'_, '_>,
    layout: &Layout,
    model: &dyn UiModel,
    state: &ShellState,
    palette: &Palette,
    output: &mut DrawOutput,
) {
    let area = layout.editor_viewport;
    if area.w <= 0.0 || area.h <= 0.0 {
        return;
    }
    let title = if model.document_count() == 0 {
        "No notes yet"
    } else {
        "All notes are closed"
    };
    let title_row = Rect::new(
        area.x + 12.0,
        (area.y + area.h * 0.42).round(),
        (area.w - 24.0).max(0.0),
        28.0,
    );
    let title_width = frame.measure(FontKind::Ui, UI_FONT, title);
    frame.text(
        FontKind::Ui,
        UI_FONT,
        (title_row.x + (title_row.w - title_width) / 2.0).max(title_row.x),
        centered_baseline(frame, FontKind::Ui, UI_FONT, title_row),
        title,
        palette.text_muted,
        area,
    );

    let choices: &[(&str, HitTarget)] = if model.document_count() == 0 {
        &[("New note", HitTarget::NewDocument)]
    } else {
        &[
            ("Reopen closed tab", HitTarget::ReopenClosedDocument),
            ("Show all notes", HitTarget::ShowAllDocuments),
        ]
    };
    let total_width = choices
        .iter()
        .map(|(label, _)| frame.measure(FontKind::Ui, UI_FONT_SMALL, label) + 24.0)
        .sum::<f32>()
        + choices.len().saturating_sub(1) as f32 * 8.0;
    let mut x = (area.x + (area.w - total_width) / 2.0).max(area.x + 8.0);
    for &(label, action) in choices {
        let width = frame.measure(FontKind::Ui, UI_FONT_SMALL, label) + 24.0;
        let button = Rect::new(x, title_row.bottom() + 9.0, width, 28.0);
        if hovered(state, button) {
            frame.rect_clipped(button, palette.hover, RADIUS_ROW, area);
        } else {
            frame.rect_clipped(button, palette.selected_unfocused, RADIUS_ROW, area);
        }
        frame.text(
            FontKind::Ui,
            UI_FONT_SMALL,
            button.x + 12.0,
            centered_baseline(frame, FontKind::Ui, UI_FONT_SMALL, button),
            label,
            palette.text,
            area,
        );
        push_clipped_hit(&mut output.hits, button, area, action);
        x += width + 8.0;
    }
}

pub(crate) fn document_content_height(model: &dyn UiModel, state: &ShellState) -> f32 {
    let Some(document_index) = model.active_document_index() else {
        return NEW_BLOCK_HEIGHT;
    };
    let Some(document) = model.document(document_index) else {
        return NEW_BLOCK_HEIGHT;
    };
    block_line_counts(
        model,
        document_index,
        document,
        model.active_editor(),
        state,
    )
    .into_iter()
    .map(block_height)
    .sum::<f32>()
        + NEW_BLOCK_HEIGHT
}

/// Active caret row in editor-content coordinates, before viewport scrolling.
pub(crate) fn active_caret_content_rect(model: &dyn UiModel, state: &ShellState) -> Option<Rect> {
    let document_index = model.active_document_index()?;
    let document = model.document(document_index)?;
    let editor = model.active_editor()?;
    let active = document.current_block_index;
    model.block(document_index, active)?;
    let preceding = block_line_counts(model, document_index, document, Some(editor), state)
        .into_iter()
        .take(active)
        .map(block_height)
        .sum::<f32>();
    let line = editor
        .selection
        .end
        .line
        .min(editor.text.line_count().saturating_sub(1));
    Some(Rect::new(
        0.0,
        preceding + BLOCK_HEADER + line as f32 * LINE_HEIGHT + 2.0,
        1.5,
        (LINE_HEIGHT - 4.0).max(1.0),
    ))
}

fn block_line_counts(
    model: &dyn UiModel,
    document_index: usize,
    document: DocumentView<'_>,
    editor: Option<EditorView<'_>>,
    state: &ShellState,
) -> Vec<usize> {
    let mut caches = state.render_caches.borrow_mut();
    (0..document.block_count)
        .map(|index| {
            if index == document.current_block_index && editor.is_some() {
                editor.map_or(1, |editor| editor.text.line_count().max(1))
            } else {
                model
                    .block(document_index, index)
                    .map_or(1, |block| caches.counts.line_count(block))
            }
        })
        .collect()
}

pub(super) fn editor_preview(
    editor: EditorView<'_>,
    block: BlockView<'_>,
    state: &ShellState,
) -> Arc<str> {
    if let Some(cached) = state
        .render_caches
        .borrow()
        .preview
        .as_ref()
        .filter(|cached| cached.block_id == block.id && cached.editor_revision == editor.revision)
    {
        return Arc::clone(&cached.text);
    }
    let text: Arc<str> = Arc::from(build_editor_preview(editor.text));
    state.render_caches.borrow_mut().preview = Some(PreviewCache {
        block_id: block.id.to_owned(),
        editor_revision: editor.revision,
        text: Arc::clone(&text),
    });
    text
}

pub(super) fn language_label(block: BlockView<'_>) -> Cow<'_, str> {
    if matches!(
        block.language.trim().to_ascii_lowercase().as_str(),
        "md" | "markdown"
    ) {
        return Cow::Borrowed("Markdown");
    }
    let detected = Language::detect(block.language);
    if detected == Language::Unknown && !block.language.trim().is_empty() {
        Cow::Borrowed(block.language.trim())
    } else {
        Cow::Borrowed(detected.display_name())
    }
}
