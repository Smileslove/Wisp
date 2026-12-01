// SPDX-License-Identifier: Apache-2.0
// Adapted from Winc's workspace panel painting at commit
// d92e169e1ad59ee0512ce444d9adfd29a1ac541d for Jotray block editors. Heynote's
// continuous editing surface informs the block hierarchy; Jotray keeps Winc's
// compact geometry and uses flat fills, a quiet gutter, and no card headers.

//! Editor line geometry, highlighting, and pointer-region construction.

use std::borrow::Cow;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use jotray_syntax::{highlight_line, Language, LineState, Token, TokenKind, MAX_LINE_CHARS};

use crate::backend::{Color, Faux, FontKind, Painter, Stroke};
use crate::cache::{LineVisual, LineVisualKey, SyntaxRun, TextSourceKey, TextSourceKind};
use crate::icons;
use crate::layout::{
    Layout, ShellMetrics, BLOCK_BOTTOM_PAD, BLOCK_TOP_PAD, LINE_HEIGHT_RATIO, RADIUS_ROW,
};
use crate::theme::{mix, Palette};
use crate::{
    BlockView, DocumentView, EditorOptions, EditorView, HitRegion, HitTarget, IndentStyle, Preedit,
    Rect, SelectionView, ShellState, SyntaxLine, UiModel,
};

use super::common::{centered_baseline, draw_hover, hovered, push_clipped_hit};
use super::tabs::document_is_open;
use super::DrawOutput;

const BLOCK_SIDE_PAD: f32 = 14.0;
const NEW_BLOCK_HEIGHT: f32 = 34.0;
const GUTTER_LEFT_PAD: f32 = 8.0;
const NUMBER_TEXT_GAP: f32 = 11.0;
const DIGITS: [&str; 10] = ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"];
/// Maximum number of offscreen lines whose lexical state one frame advances.
pub(crate) const SYNTAX_STATE_BUDGET_PER_FRAME: usize = 80;

#[derive(Debug, Clone, Copy, PartialEq)]
struct EditorColumns {
    number_right: f32,
    text_left: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct EditorMetrics {
    font_size: f32,
    line_height: f32,
    number_font_size: f32,
}

impl EditorMetrics {
    pub(super) fn new(options: EditorOptions) -> Self {
        let font_size = options.clamped_font_size() as f32;
        Self {
            font_size,
            line_height: font_size * LINE_HEIGHT_RATIO,
            number_font_size: (font_size - 1.0).max(9.0),
        }
    }
}

fn new_block_height(metrics: ShellMetrics) -> f32 {
    metrics.small_button_size + (NEW_BLOCK_HEIGHT - crate::layout::BUTTON_SMALL)
}

pub(super) fn block_height(lines: usize, metrics: EditorMetrics) -> f32 {
    BLOCK_TOP_PAD + lines.max(1) as f32 * metrics.line_height + BLOCK_BOTTOM_PAD
}

pub(super) fn syntax_language(hint: &str) -> Language {
    Language::from_hint(hint)
}

fn editor_columns(
    frame: &mut Painter<'_, '_>,
    editor: Rect,
    line_counts: &[usize],
    metrics: EditorMetrics,
    show_line_numbers: bool,
) -> EditorColumns {
    if !show_line_numbers {
        return EditorColumns {
            number_right: editor.x,
            text_left: editor.x + GUTTER_LEFT_PAD,
        };
    }
    let max_line_count = line_counts.iter().copied().max().unwrap_or(1).max(1);
    let digit_columns = decimal_digits(max_line_count).max(2);
    let max_digit_width = DIGITS
        .iter()
        .map(|digit| frame.measure(FontKind::Ui, metrics.number_font_size, digit))
        .fold(0.0f32, f32::max);
    let number_right = (editor.x + GUTTER_LEFT_PAD + max_digit_width * digit_columns as f32).ceil();
    EditorColumns {
        number_right,
        text_left: number_right + NUMBER_TEXT_GAP,
    }
}

fn decimal_digits(mut value: usize) -> usize {
    let mut digits = 1;
    while value >= 10 {
        value /= 10;
        digits += 1;
    }
    digits
}

fn line_top(top: f32, line: usize, line_height: f32) -> f32 {
    top + line as f32 * line_height
}

fn line_bottom(top: f32, line: usize, line_height: f32) -> f32 {
    line_top(top, line, line_height) + line_height
}

fn first_visible_line(top: f32, clip_top: f32, line_height: f32, line_count: usize) -> usize {
    let mut line = (((clip_top - top) / line_height).floor().max(0.0) as usize).min(line_count);
    // Division can round to either side of the row geometry. Correct both
    // directions using the exact operation order shared by the paint loop.
    while line > 0 && line_bottom(top, line - 1, line_height) > clip_top {
        line -= 1;
    }
    while line < line_count && line_bottom(top, line, line_height) <= clip_top {
        line += 1;
    }
    line
}

fn last_visible_line(top: f32, clip_bottom: f32, line_height: f32, line_count: usize) -> usize {
    let mut line = (((clip_bottom - top) / line_height).ceil().max(0.0) as usize).min(line_count);
    while line > 0 && line_top(top, line - 1, line_height) >= clip_bottom {
        line -= 1;
    }
    while line < line_count && line_top(top, line, line_height) < clip_bottom {
        line += 1;
    }
    line
}

fn block_fill(palette: &Palette, block_index: usize) -> Color {
    if block_index.is_multiple_of(2) {
        palette.editor_bg
    } else {
        palette.block_alt_bg
    }
}

fn block_gutter_rects(
    block: Rect,
    columns: EditorColumns,
    show_line_numbers: bool,
) -> Option<(Rect, Rect)> {
    if !show_line_numbers {
        return None;
    }
    let gutter_right = (columns.text_left - NUMBER_TEXT_GAP / 2.0).clamp(block.x, block.right());
    Some((
        Rect::new(block.x, block.y, (gutter_right - block.x).max(0.0), block.h),
        Rect::new(gutter_right, block.y, 1.0, block.h),
    ))
}

pub(super) fn line_positions(
    frame: &mut Painter<'_, '_>,
    line: &str,
    indent: IndentStyle,
    font_size: f32,
) -> Vec<f32> {
    let chars: Vec<char> = line.chars().collect();
    let raw = frame.advances_faux(FontKind::Mono, Faux::default(), font_size, &chars);
    let space = frame.measure(FontKind::Mono, font_size, " ").max(1.0);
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
    source: &TextSourceKey,
    source_revision: u64,
    line_index: usize,
    line: &str,
    language: Language,
    input_state: LineState,
    indent: IndentStyle,
    font_size: u32,
) -> Arc<LineVisual> {
    let key = LineVisualKey {
        source: source.clone(),
        source_revision,
        line: line_index,
        line_hash: hash_value(&line),
        language,
        input_state,
        indent,
        font_size,
        font_revision: frame.font_revision(),
        scale: frame.scale().to_bits(),
    };
    state
        .render_caches
        .borrow_mut()
        .visuals
        .get_or_insert_with(key, || {
            build_line_visual(frame, line, language, input_state, indent, font_size as f32)
        })
}

pub(super) fn build_line_visual(
    frame: &mut Painter<'_, '_>,
    line: &str,
    language: Language,
    input_state: LineState,
    indent: IndentStyle,
    font_size: f32,
) -> LineVisual {
    let positions = line_positions(frame, line, indent, font_size);
    let highlighted = highlight_line(language, line, input_state);
    let runs = syntax_runs(line, &highlighted.tokens);
    LineVisual {
        positions,
        runs,
        next_state: highlighted.next_state,
    }
}

fn syntax_runs(line: &str, tokens: &[Token]) -> Vec<SyntaxRun> {
    let chars: Vec<(usize, char)> = line.char_indices().collect();
    let mut kinds = vec![TokenKind::Text; chars.len()];
    for token in tokens {
        let start = token.start.min(kinds.len());
        let end = token.end.min(kinds.len());
        if start < end {
            kinds[start..end].fill(token.kind);
        }
    }
    let mut boundaries = chars.iter().map(|(byte, _)| *byte).collect::<Vec<_>>();
    boundaries.push(line.len());
    let mut runs = Vec::new();
    let mut index = 0;
    while index < chars.len() {
        if chars[index].1 == '\t' {
            index += 1;
            continue;
        }
        let kind = kinds[index];
        let mut end = index + 1;
        while end < chars.len() && chars[end].1 != '\t' && kinds[end] == kind {
            end += 1;
        }
        runs.push(SyntaxRun {
            char_start: index,
            byte_start: boundaries[index],
            byte_end: boundaries[end],
            kind,
        });
        index = end;
    }
    runs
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
    show_line_numbers: bool,
) {
    let line_clip = row.intersect(clip);
    if line_clip.w <= 0.0 || line_clip.h <= 0.0 {
        return;
    }
    if show_line_numbers {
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
    }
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
    let options = model.options();
    let metrics = EditorMetrics::new(options);
    let line_counts = block_line_counts(model, document_index, document, editor, state);
    let columns = editor_columns(
        frame,
        layout.editor,
        &line_counts,
        metrics,
        options.show_line_numbers,
    );
    let new_block_height = new_block_height(layout.metrics);
    let content_height = line_counts
        .iter()
        .copied()
        .map(|lines| block_height(lines, metrics))
        .sum::<f32>()
        + new_block_height;
    output.max_scroll_y = (content_height - layout.editor_viewport.h).max(0.0);
    let scroll = state.scroll_y.min(output.max_scroll_y).max(0.0);
    let mut block_y = layout.editor_viewport.y - scroll;
    let viewport = layout.editor_viewport;
    let mut syntax_budget = SYNTAX_STATE_BUDGET_PER_FRAME;

    frame.within(viewport, |frame| {
        for (block_index, &line_count) in line_counts.iter().enumerate() {
            let Some(block) = model.block(document_index, block_index) else {
                continue;
            };
            let active = block_index == document.current_block_index;
            let block_height = block_height(line_count, metrics);
            let block_rect = Rect::new(viewport.x, block_y, viewport.w, block_height);
            if block_rect.bottom() > viewport.y && block_rect.y < viewport.bottom() {
                let block_background = block_fill(palette, block_index);
                frame.rect_clipped(block_rect, block_background, 0.0, viewport);
                if let Some((gutter, gutter_separator)) =
                    block_gutter_rects(block_rect, columns, options.show_line_numbers)
                {
                    frame.rect_clipped(gutter, palette.gutter_tint, 0.0, viewport);
                    frame.rect_clipped(gutter_separator, palette.gutter_separator, 0.0, viewport);
                }
                push_clipped_hit(
                    &mut output.hits,
                    block_rect,
                    viewport,
                    HitTarget::SelectBlock(block_index),
                );
                if !active || editor.is_none() {
                    state.render_caches.borrow_mut().offsets.ensure(block);
                }
                draw_block_lines(
                    frame,
                    layout,
                    block,
                    block_index,
                    active,
                    line_count,
                    block_y + BLOCK_TOP_PAD,
                    editor,
                    state,
                    options,
                    metrics,
                    columns,
                    block_background,
                    palette,
                    viewport,
                    &mut output.hits,
                    &mut output.caret_rect,
                    &mut syntax_budget,
                    &mut output.syntax_pending,
                );
                frame.rect_clipped(
                    Rect::new(
                        block_rect.x,
                        (block_rect.bottom() - 1.0).max(block_rect.y),
                        block_rect.w,
                        1.0,
                    ),
                    palette.block_separator,
                    0.0,
                    viewport,
                );
            }
            block_y += block_height;
        }

        let new_block = Rect::new(
            viewport.x + BLOCK_SIDE_PAD,
            block_y,
            (viewport.w - BLOCK_SIDE_PAD * 2.0).max(0.0),
            new_block_height,
        );
        draw_hover(frame, new_block, state, palette, RADIUS_ROW);
        icons::plus(
            frame,
            (
                new_block.x + layout.metrics.scale(12.0),
                new_block.y + new_block.h / 2.0,
            ),
            layout.metrics.scale(9.0),
            palette.text_dim,
            viewport,
        );
        let new_block_baseline =
            centered_baseline(frame, FontKind::Ui, layout.metrics.ui_font_small, new_block);
        frame.text(
            FontKind::Ui,
            layout.metrics.ui_font_small,
            new_block.x + layout.metrics.scale(24.0),
            new_block_baseline,
            "New block",
            palette.text_dim,
            viewport,
        );
        push_clipped_hit(&mut output.hits, new_block, viewport, HitTarget::NewBlock);
    });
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
    options: EditorOptions,
    metrics: EditorMetrics,
    columns: EditorColumns,
    block_background: Color,
    palette: &Palette,
    clip: Rect,
    hits: &mut Vec<HitRegion>,
    caret_rect: &mut Option<Rect>,
    syntax_budget: &mut usize,
    syntax_pending: &mut bool,
) {
    let text_left = columns.text_left;
    let caret_line = editor.map_or(usize::MAX, |editor| editor.selection.end.line);
    let first_line = first_visible_line(top, clip.y, metrics.line_height, line_count);
    let last_line = last_visible_line(top, clip.bottom(), metrics.line_height, line_count);

    if first_line >= last_line {
        return;
    }

    let live = active && editor.is_some();
    let source = TextSourceKey::new(
        block.id,
        if live {
            TextSourceKind::ActiveEditor
        } else {
            TextSourceKind::StoredBlock
        },
    );
    let source_revision = editor
        .filter(|_| live)
        .map_or(block.revision, |editor| editor.revision);
    let language = syntax_language(block.language);
    let resolved = {
        let mut caches = state.render_caches.borrow_mut();
        if let Some(editor) = editor.filter(|_| live) {
            caches.states.resolve_state(
                &source,
                source_revision,
                language,
                first_line,
                syntax_budget,
                |index| editor.text.syntax_line(index, MAX_LINE_CHARS),
            )
        } else {
            caches.offsets.ensure(block);
            let crate::cache::RenderCaches {
                offsets,
                states: line_states,
                ..
            } = &mut *caches;
            line_states.resolve_state(
                &source,
                source_revision,
                language,
                first_line,
                syntax_budget,
                |index| {
                    Some(SyntaxLine::bounded(
                        Cow::Borrowed(offsets.line(block, index)),
                        MAX_LINE_CHARS,
                    ))
                },
            )
        }
    };
    *syntax_pending |= !resolved.exact;
    let mut input_state = resolved.state;

    for line_index in first_line..last_line {
        let line_top = line_top(top, line_index, metrics.line_height);
        let row = Rect::new(
            layout.editor.x,
            line_top,
            layout.editor.w,
            metrics.line_height,
        );
        if row.bottom() <= clip.y || row.y >= clip.bottom() {
            continue;
        }
        let current = active && line_index == caret_line;
        if current {
            frame.rect_clipped(row, palette.current_line, 0.0, clip);
        }

        let line = if let Some(editor) = editor.filter(|_| active) {
            editor.text.line(line_index).unwrap_or(Cow::Borrowed(""))
        } else {
            let caches = state.render_caches.borrow();
            Cow::Borrowed(caches.offsets.line(block, line_index))
        };
        let visual = cached_line_visual(
            frame,
            state,
            &source,
            source_revision,
            line_index,
            line.as_ref(),
            language,
            input_state,
            options.indent,
            options.clamped_font_size(),
        );
        input_state = visual.next_state;
        if resolved.exact {
            state.render_caches.borrow_mut().states.remember_state(
                &source,
                source_revision,
                language,
                line_index + 1,
                input_state,
            );
        }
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

        if options.show_line_numbers {
            let number = (line_index + 1).to_string();
            let number_width = frame.measure(FontKind::Ui, metrics.number_font_size, &number);
            let number_baseline =
                centered_baseline(frame, FontKind::Ui, metrics.number_font_size, row);
            frame.text(
                FontKind::Ui,
                metrics.number_font_size,
                columns.number_right - number_width,
                number_baseline,
                &number,
                if current {
                    palette.gutter_text_current
                } else {
                    palette.gutter_text
                },
                clip,
            );
        }

        let baseline = centered_baseline(frame, FontKind::Mono, metrics.font_size, row);
        draw_syntax_line(
            frame,
            line.as_ref(),
            &visual,
            text_left,
            baseline,
            metrics.font_size,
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
            options.show_line_numbers,
        );

        if current && state.editor_focused {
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
                let current_background = mix(
                    palette.current_line,
                    block_background,
                    palette.current_line.a,
                );
                draw_preedit(
                    frame,
                    preedit,
                    caret_x,
                    baseline,
                    row,
                    options.indent,
                    metrics.font_size,
                    current_background,
                    palette,
                    clip,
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
    font_size: f32,
    palette: &Palette,
    clip: Rect,
) {
    for run in &visual.runs {
        frame.text(
            FontKind::Mono,
            font_size,
            text_left + visual.positions[run.char_start],
            baseline,
            &line[run.byte_start..run.byte_end],
            palette.token_color(run.kind),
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
    font_size: f32,
    background: Color,
    palette: &Palette,
    clip: Rect,
) {
    let text = preedit.text.replace(['\n', '\r'], " ");
    let positions = line_positions(frame, &text, indent, font_size);
    let width = *positions.last().unwrap_or(&0.0);
    // Composition is an insertion preview. Clear the same span first so the
    // uncommitted glyphs never overprint the original text after the caret.
    frame.rect_clipped(
        Rect::new(x, row.y, width.max(2.0), row.h),
        background,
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
        font_size,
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
    let metrics = layout.metrics;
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
        metrics.small_button_size + 4.0,
    );
    let title_width = frame.measure(FontKind::Ui, metrics.ui_font_size, title);
    frame.text(
        FontKind::Ui,
        metrics.ui_font_size,
        (title_row.x + (title_row.w - title_width) / 2.0).max(title_row.x),
        centered_baseline(frame, FontKind::Ui, metrics.ui_font_size, title_row),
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
        .map(|(label, _)| {
            frame.measure(FontKind::Ui, metrics.ui_font_small, label) + metrics.scale(24.0)
        })
        .sum::<f32>()
        + choices.len().saturating_sub(1) as f32 * metrics.scale(8.0);
    let mut x = (area.x + (area.w - total_width) / 2.0).max(area.x + metrics.scale(8.0));
    for &(label, action) in choices {
        let width = frame.measure(FontKind::Ui, metrics.ui_font_small, label) + metrics.scale(24.0);
        let button = Rect::new(
            x,
            title_row.bottom() + metrics.scale(9.0),
            width,
            metrics.small_button_size + 4.0,
        );
        if hovered(state, button) {
            frame.rect_clipped(button, palette.hover, RADIUS_ROW, area);
        } else {
            frame.rect_clipped(button, palette.selected_unfocused, RADIUS_ROW, area);
        }
        frame.text(
            FontKind::Ui,
            metrics.ui_font_small,
            button.x + metrics.scale(12.0),
            centered_baseline(frame, FontKind::Ui, metrics.ui_font_small, button),
            label,
            palette.text,
            area,
        );
        push_clipped_hit(&mut output.hits, button, area, action);
        x += width + metrics.scale(8.0);
    }
}

pub(crate) fn document_content_height(model: &dyn UiModel, state: &ShellState) -> f32 {
    let shell_metrics = ShellMetrics::new(model.typography().clamped_ui_font_size());
    let Some(document_index) = model.active_document_index() else {
        return new_block_height(shell_metrics);
    };
    let Some(document) = model.document(document_index) else {
        return new_block_height(shell_metrics);
    };
    let metrics = EditorMetrics::new(model.options());
    block_line_counts(
        model,
        document_index,
        document,
        model.active_editor(),
        state,
    )
    .into_iter()
    .map(|lines| block_height(lines, metrics))
    .sum::<f32>()
        + new_block_height(shell_metrics)
}

/// Active caret row in editor-content coordinates, before viewport scrolling.
pub(crate) fn active_caret_content_rect(model: &dyn UiModel, state: &ShellState) -> Option<Rect> {
    let document_index = model.active_document_index()?;
    let document = model.document(document_index)?;
    let editor = model.active_editor()?;
    let active = document.current_block_index;
    model.block(document_index, active)?;
    let metrics = EditorMetrics::new(model.options());
    let preceding = block_line_counts(model, document_index, document, Some(editor), state)
        .into_iter()
        .take(active)
        .map(|lines| block_height(lines, metrics))
        .sum::<f32>();
    let line = editor
        .selection
        .end
        .line
        .min(editor.text.line_count().saturating_sub(1));
    Some(Rect::new(
        0.0,
        preceding + BLOCK_TOP_PAD + line as f32 * metrics.line_height + 2.0,
        1.5,
        (metrics.line_height - 4.0).max(1.0),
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

pub(super) fn language_label(block: BlockView<'_>) -> Cow<'_, str> {
    let detected = Language::from_hint(block.language);
    let effective = if detected == Language::Unknown && !block.language.trim().is_empty() {
        Cow::Borrowed(block.language)
    } else {
        Cow::Borrowed(detected.display_name())
    };
    if block.language_auto {
        Cow::Owned(format!("Auto · {effective}"))
    } else {
        effective
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn block_fill_follows_absolute_block_index_parity() {
        let palette = crate::ThemeMode::Light.palette();

        assert_eq!(block_fill(palette, 0), palette.editor_bg);
        assert_eq!(block_fill(palette, 1), palette.block_alt_bg);
        assert_eq!(block_fill(palette, 2), palette.editor_bg);
        assert_eq!(block_fill(palette, 101), palette.block_alt_bg);
    }

    #[test]
    fn gutter_chrome_follows_line_number_visibility() {
        let block = Rect::new(10.0, 20.0, 300.0, 80.0);
        let columns = EditorColumns {
            number_right: 40.0,
            text_left: 51.0,
        };

        let (tint, separator) = block_gutter_rects(block, columns, true)
            .expect("visible line numbers must paint gutter chrome");
        assert_eq!(tint, Rect::new(10.0, 20.0, 35.5, 80.0));
        assert_eq!(separator, Rect::new(45.5, 20.0, 1.0, 80.0));
        assert_eq!(block_gutter_rects(block, columns, false), None);
    }

    #[test]
    fn semantic_runs_convert_unicode_character_offsets_to_safe_bytes() {
        let line = "a界🙂z";
        let runs = syntax_runs(
            line,
            &[Token {
                start: 1,
                end: 3,
                kind: TokenKind::String,
            }],
        );

        assert!(runs.iter().all(|run| {
            line.is_char_boundary(run.byte_start) && line.is_char_boundary(run.byte_end)
        }));
        let unicode = runs
            .iter()
            .find(|run| run.kind == TokenKind::String)
            .expect("Unicode token run is missing");
        assert_eq!(&line[unicode.byte_start..unicode.byte_end], "界🙂");
        assert_eq!(unicode.char_start, 1);
    }

    #[test]
    fn semantic_runs_skip_tabs_and_clamp_invalid_token_offsets() {
        let line = "界\t🙂z";
        let runs = syntax_runs(
            line,
            &[
                Token {
                    start: 0,
                    end: usize::MAX,
                    kind: TokenKind::Comment,
                },
                Token {
                    start: 4,
                    end: 2,
                    kind: TokenKind::String,
                },
            ],
        );

        assert_eq!(runs.len(), 2);
        assert_eq!(&line[runs[0].byte_start..runs[0].byte_end], "界");
        assert_eq!(&line[runs[1].byte_start..runs[1].byte_end], "🙂z");
        assert!(runs.iter().all(|run| run.kind == TokenKind::Comment));
    }

    #[test]
    fn stateful_runs_cover_block_comments_multiline_strings_and_markdown_fences() {
        let rust_start = jotray_syntax::start_state(Language::Rust);
        let rust_open = highlight_line(Language::Rust, "/* open", rust_start);
        assert!(rust_open.next_state.is_quoted());
        let rust_body = highlight_line(Language::Rust, "still comment", rust_open.next_state);
        assert!(syntax_runs("still comment", &rust_body.tokens)
            .iter()
            .all(|run| run.kind == TokenKind::Comment));

        let python_start = jotray_syntax::start_state(Language::Python);
        let python_open = highlight_line(Language::Python, "\"\"\"doc", python_start);
        assert!(python_open.next_state.is_quoted());
        let python_body = highlight_line(Language::Python, "still doc", python_open.next_state);
        assert!(syntax_runs("still doc", &python_body.tokens)
            .iter()
            .all(|run| run.kind == TokenKind::String));

        let markdown_start = jotray_syntax::start_state(Language::Markdown);
        let fence = highlight_line(Language::Markdown, "```rust", markdown_start);
        assert!(fence.next_state.is_quoted());
        let code = highlight_line(Language::Markdown, "fn main() {}", fence.next_state);
        assert!(syntax_runs("fn main() {}", &code.tokens)
            .iter()
            .any(|run| run.kind == TokenKind::Keyword));
    }

    #[test]
    fn truncated_lines_render_as_plain_text_and_preserve_input_state() {
        let line = "x".repeat(jotray_syntax::MAX_LINE_CHARS + 1);
        let input = jotray_syntax::start_state(Language::Rust);
        let highlighted = highlight_line(Language::Rust, &line, input);
        let runs = syntax_runs(&line, &highlighted.tokens);

        assert!(highlighted.truncated);
        assert_eq!(highlighted.next_state, input);
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].kind, TokenKind::Text);
        assert_eq!(runs[0].byte_end, line.len());
    }

    #[test]
    fn exact_boundary_rounding_advances_the_first_visible_line() {
        let clip_top = 46.0_f32;
        let line_height = 12.0_f32 * LINE_HEIGHT_RATIO;
        let top = clip_top - 561.846_1_f32 + BLOCK_TOP_PAD;

        assert_eq!(
            (((clip_top - top) / line_height).floor() as usize),
            29,
            "the regression requires the quotient to round just below 30"
        );
        assert_eq!(first_visible_line(top, clip_top, line_height, 100), 30);

        let clip_top = 54.0_f32;
        let line_height = 14.0_f32 * LINE_HEIGHT_RATIO;
        let top = clip_top - 51.076_92_f32 + BLOCK_TOP_PAD;
        assert_eq!(
            (((clip_top - top) / line_height).floor() as usize),
            1,
            "the second regression requires the quotient to round just below 2"
        );
        assert_eq!(line_bottom(top, 1, line_height), clip_top);
        assert_eq!(first_visible_line(top, clip_top, line_height, 100), 2);
    }
}
