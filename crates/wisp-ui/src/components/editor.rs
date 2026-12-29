// SPDX-License-Identifier: GPL-3.0-or-later
// Adapted from Winc's workspace panel painting at commit
// d92e169e1ad59ee0512ce444d9adfd29a1ac541d for Wisp block editors. Heynote's
// continuous editing surface informs the block hierarchy; Wisp keeps Winc's
// compact geometry and uses flat fills, a quiet gutter, and no card headers.

//! Editor line geometry, highlighting, and pointer-region construction.

use std::borrow::Cow;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use wisp_syntax::{highlight_line, Language, LineState, Token, TokenKind, MAX_LINE_CHARS};

use crate::backend::{Color, Faux, FontKind, Painter, Stroke};
use crate::cache::{LineVisual, LineVisualKey, SyntaxRun, TextSourceKey, TextSourceKind};
use crate::icons::{self, Direction};
use crate::layout::{Layout, BLOCK_BOTTOM_PAD, BLOCK_TOP_PAD, RADIUS_ROW};
use crate::theme::{mix, Palette};
use crate::{
    BlockView, DocumentView, EditorOptions, EditorView, HitRegion, HitTarget, IndentStyle, Preedit,
    Rect, SelectionView, ShellState, SyntaxLine, TextPosition, UiModel,
};

use super::common::{
    centered_baseline, draw_elided, draw_hover, draw_outline, hovered, push_clipped_hit,
};
use super::markdown::{draw_prepared_markdown_block, prepare_markdown_block, PreparedMarkdown};
use super::tabs::document_is_open;
use super::todo_block::{draw_todo_block, todo_block_height};
use super::DrawOutput;

pub(super) const BLOCK_SIDE_PAD: f32 = 14.0;
const GUTTER_LEFT_PAD: f32 = 8.0;
const NUMBER_TEXT_GAP: f32 = 11.0;
const DIGITS: [&str; 10] = ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"];
/// Maximum number of offscreen lines whose lexical state one frame advances.
pub(crate) const SYNTAX_STATE_BUDGET_PER_FRAME: usize = 80;
/// Blocks with at most this many logical lines compute exact wrapped row heights
/// for every line; larger virtual/huge blocks estimate offscreen lines as 1 row
/// to preserve O(visible) rendering contracts.
const MAX_EXACT_WRAP_LINES: usize = 2000;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct WrapSegment {
    pub(super) char_start: usize,
    pub(super) char_end: usize,
    pub(super) start_x: f32,
}

pub(super) fn wrap_line_segments(
    positions: &[f32],
    max_width: f32,
    word_wrap: bool,
) -> Vec<WrapSegment> {
    let char_count = positions.len().saturating_sub(1);
    let total_width = *positions.last().unwrap_or(&0.0);
    if !word_wrap || max_width <= 0.0 || char_count == 0 || total_width <= max_width {
        return vec![WrapSegment {
            char_start: 0,
            char_end: char_count,
            start_x: 0.0,
        }];
    }
    let mut segments = Vec::new();
    let mut start = 0;
    while start < char_count {
        let base_x = positions[start];
        let remaining = &positions[start + 1..=char_count];
        let fit = remaining.partition_point(|&x| x - base_x <= max_width);
        let end = (start + fit.max(1)).min(char_count);
        segments.push(WrapSegment {
            char_start: start,
            char_end: end,
            start_x: base_x,
        });
        start = end;
    }
    segments
}

fn wrapped_row_count(
    frame: &mut Painter<'_, '_>,
    line: &str,
    indent: IndentStyle,
    font_size: f32,
    wrap_width: f32,
) -> usize {
    if line.is_empty() || wrap_width <= 0.0 {
        return 1;
    }
    // Fast conservative upper bound: each UTF-8 byte is at most one glyph of
    // width `font_size * 2.0` (covers wide CJK/emoji). Lines without tabs that
    // fit within this bound cannot wrap, avoiding glyph shaping offscreen.
    if !line.contains('\t') && (line.len() as f32) * (font_size * 2.0) <= wrap_width {
        return 1;
    }
    let positions = line_positions(frame, line, indent, font_size);
    wrap_line_segments(&positions, wrap_width, true)
        .len()
        .max(1)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct EditorColumns {
    pub(super) number_right: f32,
    pub(super) text_left: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct EditorMetrics {
    pub(super) font_size: f32,
    pub(super) line_height: f32,
    pub(super) number_font_size: f32,
}

impl EditorMetrics {
    pub(super) fn new(options: EditorOptions) -> Self {
        let font_size = options.clamped_font_size() as f32;
        Self {
            font_size,
            line_height: font_size * options.line_height_ratio(),
            number_font_size: (font_size - 1.0).max(9.0),
        }
    }
}

fn new_block_height(metrics: EditorMetrics) -> f32 {
    block_height(1, metrics)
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
        .map(|digit| frame.measure(FontKind::Mono, metrics.number_font_size, digit))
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

pub(super) fn block_gutter_rects(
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

/// Content area clip for edge-to-edge selections (all-blocks and multiline
/// flush-left rows): starts immediately after the gutter separator when line
/// numbers are visible, or at the viewport left edge when hidden, eliminating
/// the empty gap between the gutter and `columns.text_left`.
fn editor_selection_clip(viewport: Rect, columns: EditorColumns, show_line_numbers: bool) -> Rect {
    let left = if let Some((_, gutter_separator)) =
        block_gutter_rects(viewport, columns, show_line_numbers)
    {
        gutter_separator.right().min(viewport.right())
    } else {
        viewport.x
    };
    Rect::new(
        left,
        viewport.y,
        (viewport.right() - left).max(0.0),
        viewport.h,
    )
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
    precomputed_tokens: Option<&[Token]>,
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
            if let Some(tokens) = precomputed_tokens {
                let positions = line_positions(frame, line, indent, font_size as f32);
                let runs = syntax_runs(line, tokens);
                LineVisual {
                    positions,
                    runs,
                    next_state: input_state,
                }
            } else {
                build_line_visual(frame, line, language, input_state, indent, font_size as f32)
            }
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
            char_end: end,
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
    text_clip: Rect,
    row: Rect,
    text_origin: f32,
    positions: &[f32],
    segment: WrapSegment,
    block_index: usize,
    line: usize,
    show_line_numbers: bool,
) {
    let line_clip = row.intersect(clip);
    if line_clip.w <= 0.0 || line_clip.h <= 0.0 {
        return;
    }
    if show_line_numbers {
        let gutter = Rect::new(row.x, row.y, (text_clip.x - row.x).max(0.0), row.h);
        push_clipped_hit(
            hits,
            gutter,
            clip,
            HitTarget::EditorGutter { block_index, line },
        );
    }
    let seg_x = |column: usize| text_origin + (positions[column] - segment.start_x);
    for column in segment.char_start..=segment.char_end {
        let left = if column == segment.char_start {
            text_origin
        } else {
            (seg_x(column - 1) + seg_x(column)) / 2.0
        };
        let right = if column < segment.char_end {
            (seg_x(column) + seg_x(column + 1)) / 2.0
        } else {
            text_clip.right()
        };
        if left >= text_clip.right() {
            break;
        }
        if right <= text_clip.x || right <= left {
            continue;
        }
        push_clipped_hit(
            hits,
            Rect::new(left, row.y, right - left, row.h),
            text_clip,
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

struct BlockWrapLayout {
    visual_rows: usize,
    /// Prefix sums of visual rows per logical line when exact wrapping is active
    /// (`len() == line_count + 1`). `None` means 1 visual row per logical line.
    row_offsets: Option<std::sync::Arc<Vec<usize>>>,
}

#[allow(clippy::too_many_arguments)]
fn compute_block_wrap_layout(
    frame: &mut Painter<'_, '_>,
    block: BlockView<'_>,
    active: bool,
    line_count: usize,
    editor: Option<EditorView<'_>>,
    state: &ShellState,
    options: EditorOptions,
    metrics: EditorMetrics,
    wrap_width: f32,
) -> BlockWrapLayout {
    use std::cell::RefCell;
    use std::collections::{HashMap, VecDeque};
    use std::sync::Arc;

    if !options.word_wrap || line_count > MAX_EXACT_WRAP_LINES || wrap_width <= 0.0 {
        return BlockWrapLayout {
            visual_rows: line_count.max(1),
            row_offsets: None,
        };
    }

    #[derive(Debug, Clone, PartialEq, Eq, Hash)]
    struct WrapCacheKey {
        block_id: String,
        revision: u64,
        line_count: usize,
        wrap_width_bits: u32,
        font_size_bits: u32,
        font_revision: u64,
        indent: IndentStyle,
    }

    type WrapCacheMap = (
        HashMap<WrapCacheKey, (usize, Arc<Vec<usize>>)>,
        VecDeque<WrapCacheKey>,
    );

    const MAX_WRAP_CACHE: usize = 64;
    thread_local! {
        static WRAP_LAYOUT_CACHE: RefCell<WrapCacheMap> =
            RefCell::new((HashMap::new(), VecDeque::new()));
    }

    let key = WrapCacheKey {
        block_id: block.id.to_owned(),
        revision: block.revision,
        line_count,
        wrap_width_bits: wrap_width.to_bits(),
        font_size_bits: metrics.font_size.to_bits(),
        font_revision: frame.font_revision(),
        indent: options.indent,
    };

    if let Some((visual_rows, offsets)) =
        WRAP_LAYOUT_CACHE.with(|cache| cache.borrow().0.get(&key).cloned())
    {
        return BlockWrapLayout {
            visual_rows,
            row_offsets: Some(offsets),
        };
    }

    let live = active && editor.is_some();
    if !live {
        state.render_caches.borrow_mut().offsets.ensure(block);
    }
    let mut offsets = Vec::with_capacity(line_count + 1);
    offsets.push(0);
    let mut total = 0usize;
    for line_index in 0..line_count {
        let rows = if let Some(editor) = editor.filter(|_| live) {
            let line = editor.text.line(line_index).unwrap_or(Cow::Borrowed(""));
            wrapped_row_count(
                frame,
                line.as_ref(),
                options.indent,
                metrics.font_size,
                wrap_width,
            )
        } else {
            let line = {
                let caches = state.render_caches.borrow();
                caches.offsets.line(block, line_index)
            };
            wrapped_row_count(frame, line, options.indent, metrics.font_size, wrap_width)
        };
        total += rows;
        offsets.push(total);
    }
    let visual_rows = total.max(1);
    let offsets = Arc::new(offsets);
    WRAP_LAYOUT_CACHE.with(|cache| {
        let mut guard = cache.borrow_mut();
        let (map, order) = &mut *guard;
        if map.len() >= MAX_WRAP_CACHE {
            if let Some(oldest) = order.pop_front() {
                map.remove(&oldest);
            }
        }
        order.push_back(key.clone());
        map.insert(key, (visual_rows, Arc::clone(&offsets)));
    });
    BlockWrapLayout {
        visual_rows,
        row_offsets: Some(offsets),
    }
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
        output.max_scroll_x = 0.0;
        draw_empty_editor(frame, layout, model, state, palette, output);
        return;
    };
    let Some(document) = model.document(document_index) else {
        output.max_scroll_y = 0.0;
        output.max_scroll_x = 0.0;
        draw_empty_editor(frame, layout, model, state, palette, output);
        return;
    };
    if !document_is_open(model, document_index) {
        output.max_scroll_y = 0.0;
        output.max_scroll_x = 0.0;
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
    let viewport = layout.editor_viewport;
    let text_clip = Rect::new(
        columns.text_left,
        viewport.y,
        (viewport.right() - columns.text_left).max(0.0),
        viewport.h,
    );
    let selection_clip = editor_selection_clip(viewport, columns, options.show_line_numbers);
    output.text_clip = text_clip;
    let wrap_width = (text_clip.w - BLOCK_SIDE_PAD).max(1.0);

    let mut block_layouts = Vec::with_capacity(line_counts.len());
    let mut todo_views = Vec::with_capacity(line_counts.len());
    let mut md_prepared: Vec<Option<std::sync::Arc<PreparedMarkdown>>> =
        Vec::with_capacity(line_counts.len());
    let mut block_heights = Vec::with_capacity(line_counts.len());
    let md_content_width = (viewport.right() - columns.text_left - BLOCK_SIDE_PAD).max(120.0);
    for (block_index, &line_count) in line_counts.iter().enumerate() {
        let active = block_index == document.current_block_index;
        let block_opt = model.block(document_index, block_index);
        let collapsed = block_opt.is_some_and(|block| state.is_block_collapsed(block.id));
        let todo_view = if !collapsed {
            block_opt.and_then(|block| {
                if block
                    .language
                    .trim()
                    .eq_ignore_ascii_case(crate::state::TODO_LANGUAGE_HINT)
                {
                    model.todo_block_view(document_index, block_index)
                } else {
                    None
                }
            })
        } else {
            None
        };
        let md_preview = !collapsed
            && todo_view.is_none()
            && line_count <= MAX_EXACT_WRAP_LINES
            && block_opt
                .is_some_and(|block| state.is_markdown_preview_active(block.id, block.language));
        let wrap_layout = if todo_view.is_some() || collapsed || md_preview {
            BlockWrapLayout {
                visual_rows: 1,
                row_offsets: None,
            }
        } else if let Some(block) = block_opt {
            compute_block_wrap_layout(
                frame, block, active, line_count, editor, state, options, metrics, wrap_width,
            )
        } else {
            BlockWrapLayout {
                visual_rows: line_count.max(1),
                row_offsets: None,
            }
        };
        let prepared = if md_preview {
            block_opt.map(|block| {
                prepare_markdown_block(
                    frame,
                    block,
                    active,
                    editor,
                    columns.text_left,
                    md_content_width,
                    metrics,
                    state,
                )
            })
        } else {
            None
        };
        let height = if let (Some(block), Some(view)) = (block_opt, todo_view.as_ref()) {
            todo_block_height(block.id, view, metrics, state)
        } else if let Some(prep) = prepared.as_ref() {
            prep.height
        } else {
            block_height(wrap_layout.visual_rows, metrics)
        };
        block_layouts.push(wrap_layout);
        todo_views.push(todo_view);
        md_prepared.push(prepared);
        block_heights.push(height);
    }

    let new_block_height = new_block_height(metrics);
    let content_height = block_heights.iter().copied().sum::<f32>() + new_block_height;
    output.max_scroll_y = (content_height - viewport.h).max(0.0);
    let scroll = state.scroll_y.min(output.max_scroll_y).max(0.0);
    let scroll_x = if options.word_wrap {
        0.0
    } else {
        state.scroll_x.max(0.0)
    };
    let mut content_y = 0.0f32;
    let mut block_y = viewport.y - scroll;
    let mut syntax_budget = SYNTAX_STATE_BUDGET_PER_FRAME;
    let mut max_line_width = 0.0f32;

    frame.within(viewport, |frame| {
        for (block_index, (&line_count, wrap_layout)) in
            line_counts.iter().zip(block_layouts.iter()).enumerate()
        {
            let Some(block) = model.block(document_index, block_index) else {
                continue;
            };
            let active = block_index == document.current_block_index;
            let collapsed = state.is_block_collapsed(block.id);
            let todo_view = todo_views.get(block_index).and_then(Option::as_ref);
            let prepared_md = md_prepared.get(block_index).and_then(Option::as_ref);
            let md_preview = prepared_md.is_some();
            let block_height = block_heights
                .get(block_index)
                .copied()
                .unwrap_or_else(|| block_height(wrap_layout.visual_rows, metrics));
            let block_rect = Rect::new(viewport.x, block_y, viewport.w, block_height);

            // Compute exact active caret content Y even if currently scrolled offscreen.
            if active && !collapsed && todo_view.is_none() {
                if let Some(prepared) = prepared_md {
                    output.active_caret_content_y = prepared.active_caret_content_y(content_y);
                } else if let Some(editor) = editor {
                    let caret_line = editor.selection.end.line.min(line_count.saturating_sub(1));
                    let base_visual_row = wrap_layout
                        .row_offsets
                        .as_ref()
                        .and_then(|offsets| offsets.get(caret_line).copied())
                        .unwrap_or(caret_line);
                    let line = editor.text.line(caret_line).unwrap_or(Cow::Borrowed(""));
                    let positions =
                        line_positions(frame, line.as_ref(), options.indent, metrics.font_size);
                    let col = editor
                        .selection
                        .end
                        .column
                        .min(positions.len().saturating_sub(1));
                    output.active_caret_x = Some(positions[col]);
                    let seg_offset = if options.word_wrap {
                        let segments = wrap_line_segments(&positions, wrap_width, true);
                        caret_segment_index(&segments, col)
                    } else {
                        0
                    };
                    let caret_y = content_y
                        + BLOCK_TOP_PAD
                        + (base_visual_row + seg_offset) as f32 * metrics.line_height;
                    output.active_caret_content_y = Some((caret_y, metrics.line_height));
                }
            }

            if block_rect.bottom() > viewport.y && block_rect.y < viewport.bottom() {
                let block_background = block_fill(palette, block_index);
                frame.rect_clipped(block_rect, block_background, 0.0, viewport);
                if state.all_blocks_selected {
                    let selection_color = if state.editor_focused {
                        palette.selection
                    } else {
                        palette.selection_inactive
                    };
                    frame.rect_clipped(
                        block_rect.intersect(selection_clip),
                        selection_color,
                        0.0,
                        viewport,
                    );
                }
                if let Some((gutter, gutter_separator)) =
                    block_gutter_rects(block_rect, columns, options.show_line_numbers)
                {
                    frame.rect_clipped(gutter, palette.gutter_tint, 0.0, viewport);
                    frame.rect_clipped(gutter_separator, palette.gutter_separator, 0.0, viewport);
                }
                if collapsed {
                    draw_collapsed_block_summary(
                        frame,
                        layout,
                        model,
                        document_index,
                        block,
                        block_index,
                        active,
                        line_count,
                        editor,
                        block_rect,
                        columns,
                        metrics,
                        palette,
                        viewport,
                        &mut output.hits,
                    );
                } else if let Some(todo_view) = todo_view {
                    push_clipped_hit(
                        &mut output.hits,
                        block_rect,
                        viewport,
                        HitTarget::SelectBlock(block_index),
                    );
                    draw_todo_block(
                        frame,
                        layout,
                        block,
                        block_index,
                        todo_view,
                        block_rect,
                        columns,
                        metrics,
                        options.show_line_numbers,
                        block_background,
                        palette,
                        viewport,
                        state,
                        &mut output.hits,
                        &mut output.caret_rect,
                        &mut output.todo_input_char_edges,
                    );
                } else if let Some(prepared) = prepared_md {
                    push_clipped_hit(
                        &mut output.hits,
                        block_rect,
                        viewport,
                        HitTarget::SelectBlock(block_index),
                    );
                    let md_result = draw_prepared_markdown_block(
                        frame,
                        layout,
                        prepared,
                        block_index,
                        active,
                        block_rect,
                        content_y,
                        columns,
                        metrics,
                        options.show_line_numbers,
                        palette,
                        viewport,
                        state,
                        &mut output.hits,
                    );
                    if active {
                        if md_result.caret_rect.is_some() {
                            output.caret_rect = md_result.caret_rect;
                        }
                        if md_result.active_caret_x.is_some() {
                            output.active_caret_x = md_result.active_caret_x;
                        }
                        if md_result.active_caret_content_y.is_some() {
                            output.active_caret_content_y = md_result.active_caret_content_y;
                        }
                    }
                } else {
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
                        model,
                        block,
                        block_index,
                        active,
                        line_count,
                        wrap_layout,
                        block_y + BLOCK_TOP_PAD,
                        wrap_width,
                        scroll_x,
                        editor,
                        state,
                        options,
                        metrics,
                        columns,
                        palette,
                        viewport,
                        text_clip,
                        &mut output.hits,
                        &mut output.caret_rect,
                        &mut syntax_budget,
                        &mut output.syntax_pending,
                        &mut max_line_width,
                    );
                }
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
                if active {
                    let indicator_color = if state.editor_focused {
                        palette.accent
                    } else {
                        palette.accent.alpha(0.45)
                    };
                    frame.rect_clipped(
                        Rect::new(block_rect.x, block_rect.y, 2.0, block_rect.h),
                        indicator_color,
                        0.0,
                        viewport,
                    );
                }
                let menu_open_for_block =
                    state.open_menu == Some(crate::state::OpenMenu::BlockActions(block_index));
                let md_locked = md_preview && state.is_markdown_locked(block.id, block.language);
                if hovered(state, block_rect.intersect(viewport))
                    || menu_open_for_block
                    || md_locked
                {
                    let md_toggle = (!collapsed
                        && block.language.trim().eq_ignore_ascii_case("markdown"))
                    .then_some(md_preview);
                    draw_block_quick_actions(
                        frame,
                        layout,
                        block_rect,
                        viewport,
                        columns,
                        block_index,
                        document.block_count,
                        collapsed,
                        md_toggle,
                        md_locked,
                        menu_open_for_block,
                        state,
                        palette,
                        &mut output.hits,
                    );
                }
            }
            content_y += block_height;
            block_y += block_height;
        }

        let new_block = Rect::new(viewport.x, block_y, viewport.w, new_block_height);
        if new_block.bottom() > viewport.y && new_block.y < viewport.bottom() {
            let plus_size = (metrics.font_size * 0.62).clamp(8.0, 12.0);
            let label_font_size = layout.metrics.ui_font_small.min(metrics.font_size);
            let todo_label = "+ 待办块";
            let todo_btn_w = frame.measure(FontKind::Ui, label_font_size, todo_label) + 16.0;
            let todo_btn = if viewport.w > todo_btn_w + 180.0 {
                let btn_h = (new_block.h - 4.0).max(18.0);
                Some(Rect::new(
                    new_block.right() - BLOCK_SIDE_PAD - todo_btn_w,
                    new_block.y + (new_block.h - btn_h) / 2.0,
                    todo_btn_w,
                    btn_h,
                ))
            } else {
                None
            };
            let todo_btn_hovered = todo_btn.is_some_and(|rect| hovered(state, rect));
            if !todo_btn_hovered {
                draw_hover(frame, new_block, state, palette, 0.0);
            }
            let (plus_x, label_x) = if let Some((gutter, _)) =
                block_gutter_rects(new_block, columns, options.show_line_numbers)
            {
                (gutter.x + gutter.w / 2.0, columns.text_left)
            } else {
                (
                    columns.text_left + plus_size / 2.0,
                    columns.text_left + plus_size + layout.metrics.scale(8.0),
                )
            };
            icons::plus(
                frame,
                (plus_x, new_block.y + new_block.h / 2.0),
                plus_size,
                palette.text_dim,
                viewport,
            );
            let new_block_baseline =
                centered_baseline(frame, FontKind::Ui, label_font_size, new_block);
            let new_block_label = "New block";
            frame.text(
                FontKind::Ui,
                label_font_size,
                label_x,
                new_block_baseline,
                new_block_label,
                palette.text_dim,
                viewport,
            );
            let shortcut_hint = if cfg!(target_os = "macos") {
                "⌘↵"
            } else {
                "Ctrl+Enter"
            };
            let label_width = frame.measure(FontKind::Ui, label_font_size, new_block_label);
            frame.text(
                FontKind::Ui,
                label_font_size,
                label_x + label_width + layout.metrics.scale(8.0),
                new_block_baseline,
                shortcut_hint,
                palette.gutter_text,
                viewport,
            );
            push_clipped_hit(&mut output.hits, new_block, viewport, HitTarget::NewBlock);
            if let Some(btn) = todo_btn {
                if todo_btn_hovered {
                    frame.rect_clipped(btn, palette.hover, RADIUS_ROW, viewport);
                }
                let todo_baseline = centered_baseline(frame, FontKind::Ui, label_font_size, btn);
                frame.text(
                    FontKind::Ui,
                    label_font_size,
                    btn.x + 8.0,
                    todo_baseline,
                    todo_label,
                    if todo_btn_hovered {
                        palette.accent
                    } else {
                        palette.text_dim
                    },
                    viewport,
                );
                push_clipped_hit(&mut output.hits, btn, viewport, HitTarget::NewTodoBlock);
            }
        }
    });

    output.max_scroll_x = if options.word_wrap {
        0.0
    } else {
        (max_line_width + BLOCK_SIDE_PAD - text_clip.w).max(0.0)
    };
}

fn draw_collapsed_block_summary(
    frame: &mut Painter<'_, '_>,
    layout: &Layout,
    model: &dyn UiModel,
    document_index: usize,
    block: BlockView<'_>,
    block_index: usize,
    active: bool,
    line_count: usize,
    editor: Option<EditorView<'_>>,
    block_rect: Rect,
    columns: EditorColumns,
    metrics: EditorMetrics,
    palette: &Palette,
    viewport: Rect,
    hits: &mut Vec<HitRegion>,
) {
    let row = Rect::new(
        columns.text_left,
        block_rect.y + BLOCK_TOP_PAD,
        (viewport.right() - columns.text_left - BLOCK_SIDE_PAD).max(0.0),
        metrics.line_height,
    );
    let mut x = row.x;

    // Expand chevron
    let chevron_size = layout.metrics.scale(8.0);
    icons::chevron(
        frame,
        (x + chevron_size * 0.5, row.y + row.h * 0.5),
        chevron_size,
        Direction::Right,
        palette.text_muted,
        viewport,
    );
    x += chevron_size + layout.metrics.scale(8.0);

    // Language badge pill
    let lang = language_label(block);
    let badge_font = layout.metrics.ui_font_small;
    let badge_text_w = frame.measure(FontKind::Ui, badge_font, lang.as_ref());
    let badge_w = badge_text_w + layout.metrics.scale(10.0);
    let badge_h = (row.h - 2.0).min(layout.metrics.scale(20.0)).max(14.0);
    let badge = Rect::new(x, row.y + (row.h - badge_h) * 0.5, badge_w, badge_h);
    frame.rect_clipped(badge, palette.group_bg, 4.0, viewport);
    let badge_base = centered_baseline(frame, FontKind::Ui, badge_font, badge);
    frame.text(
        FontKind::Ui,
        badge_font,
        badge.x + layout.metrics.scale(5.0),
        badge_base,
        lang.as_ref(),
        palette.text_muted,
        viewport,
    );
    x = badge.right() + layout.metrics.scale(8.0);

    let todo_view = block
        .language
        .trim()
        .eq_ignore_ascii_case(crate::state::TODO_LANGUAGE_HINT)
        .then(|| model.todo_block_view(document_index, block_index))
        .flatten();

    // Count indicator (todo progress or line count)
    let count_label = if let Some(view) = &todo_view {
        let total = view.items.len();
        if total == 0 {
            "暂无待办".to_owned()
        } else {
            let done = view.items.iter().filter(|item| item.done).count();
            format!("已完成 {done}/{total}")
        }
    } else {
        format!("{line_count} 行")
    };
    let count_w = frame.measure(FontKind::Ui, badge_font, &count_label);
    let count_base = centered_baseline(frame, FontKind::Ui, badge_font, row);
    frame.text(
        FontKind::Ui,
        badge_font,
        x,
        count_base,
        &count_label,
        palette.text_dim,
        viewport,
    );
    x += count_w + layout.metrics.scale(10.0);

    // First non-empty line or first open todo preview
    let preview = if let Some(view) = &todo_view {
        view.items
            .iter()
            .find(|item| !item.done)
            .or_else(|| view.items.first())
            .map(|item| item.text.clone())
            .unwrap_or_default()
    } else {
        collapsed_preview_line(block, active, editor)
    };
    if !preview.is_empty() && x < row.right() {
        let preview_base = centered_baseline(frame, FontKind::Mono, metrics.font_size, row);
        draw_elided(
            frame,
            FontKind::Mono,
            metrics.font_size,
            x,
            preview_base,
            &preview,
            (row.right() - x).max(0.0),
            palette.text_dim,
            viewport,
        );
    }

    push_clipped_hit(
        hits,
        block_rect,
        viewport,
        HitTarget::ToggleCollapseBlock(block_index),
    );
}

fn collapsed_preview_line(
    block: BlockView<'_>,
    active: bool,
    editor: Option<EditorView<'_>>,
) -> String {
    if let Some(editor) = editor.filter(|_| active) {
        let limit = editor.text.line_count().min(16);
        for idx in 0..limit {
            if let Some(line) = editor.text.line(idx) {
                let trimmed = line.trim();
                if !trimmed.is_empty() {
                    return trimmed.chars().take(120).collect();
                }
            }
        }
        return String::new();
    }
    block
        .stored_text
        .lines()
        .take(16)
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(|line| line.chars().take(120).collect())
        .unwrap_or_default()
}

fn draw_block_quick_actions(
    frame: &mut Painter<'_, '_>,
    layout: &Layout,
    block_rect: Rect,
    viewport: Rect,
    columns: EditorColumns,
    block_index: usize,
    block_count: usize,
    collapsed: bool,
    markdown_preview: Option<bool>,
    markdown_locked: bool,
    menu_open: bool,
    state: &ShellState,
    palette: &Palette,
    hits: &mut Vec<HitRegion>,
) {
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum QuickIcon {
        Lock(bool),
        More,
        Collapse,
        Expand,
        Copy,
        Delete,
    }

    let mut buttons: Vec<(QuickIcon, HitTarget)> = Vec::with_capacity(5);
    if markdown_preview == Some(true) {
        buttons.push((
            QuickIcon::Lock(markdown_locked),
            HitTarget::ToggleMarkdownLock(block_index),
        ));
    }
    buttons.push((
        QuickIcon::More,
        HitTarget::ToggleBlockActionMenu(block_index),
    ));
    buttons.push((
        if collapsed {
            QuickIcon::Expand
        } else {
            QuickIcon::Collapse
        },
        HitTarget::ToggleCollapseBlock(block_index),
    ));
    buttons.push((QuickIcon::Copy, HitTarget::CopyBlock(block_index)));
    if block_count > 1 {
        buttons.push((QuickIcon::Delete, HitTarget::DeleteBlock(block_index)));
    }

    let base_btn_size = layout.metrics.scale(20.0);
    let gap = layout.metrics.scale(2.0);
    let base_pad = layout.metrics.scale(3.0);
    let visible_top = block_rect.y.max(viewport.y);
    let visible_bottom = block_rect.bottom().min(viewport.bottom());
    let visible_h = (visible_bottom - visible_top).max(0.0);
    let base_bar_h = base_pad * 2.0 + base_btn_size;
    let base_margin = layout.metrics.scale(4.0);

    let (btn_size, pad, bar_y) = if visible_h >= base_bar_h + base_margin * 2.0 {
        (base_btn_size, base_pad, visible_top + base_margin)
    } else {
        let compact_pad = layout.metrics.scale(1.0).min(base_pad);
        let compact_btn = (visible_h - compact_pad * 2.0 - 2.0).min(base_btn_size);
        if compact_btn < 14.0 {
            return;
        }
        let compact_h = compact_pad * 2.0 + compact_btn;
        (
            compact_btn,
            compact_pad,
            visible_top + ((visible_h - compact_h) * 0.5).max(0.0),
        )
    };
    let md_pill_font = layout.metrics.scale(10.5).max(10.0);
    let md_label = markdown_preview.map(|preview| if preview { "源码" } else { "预览" });
    let md_pill_w = md_label.map_or(0.0, |label| {
        frame.measure(FontKind::Ui, md_pill_font, label) + layout.metrics.scale(10.0)
    });
    let md_extra_w = if md_pill_w > 0.0 {
        md_pill_w + gap
    } else {
        0.0
    };
    let bar_w = pad * 2.0
        + md_extra_w
        + buttons.len() as f32 * btn_size
        + buttons.len().saturating_sub(1) as f32 * gap;
    let bar_h = pad * 2.0 + btn_size;
    let bar = Rect::new(
        viewport.right() - bar_w - layout.metrics.scale(8.0),
        bar_y,
        bar_w,
        bar_h,
    );
    if bar.bottom() > block_rect.bottom() + 2.0 || bar.x <= columns.text_left {
        return;
    }

    let bar_radius = layout.metrics.scale(6.0);
    frame.rect_clipped(bar, palette.group_bg, bar_radius, viewport);
    draw_outline(frame, bar, palette.border, bar_radius, viewport);

    let mut next_x = bar.x + pad;
    if let Some(label) = md_label {
        let pill = Rect::new(next_x, bar.y + pad, md_pill_w, btn_size);
        let is_hovered = hovered(state, pill.intersect(viewport));
        if is_hovered {
            frame.rect_clipped(pill, palette.hover, RADIUS_ROW, viewport);
        }
        let color = if is_hovered {
            palette.text
        } else {
            palette.accent
        };
        let label_w = frame.measure(FontKind::Ui, md_pill_font, label);
        let base = centered_baseline(frame, FontKind::Ui, md_pill_font, pill);
        frame.text(
            FontKind::Ui,
            md_pill_font,
            pill.x + (pill.w - label_w) * 0.5,
            base,
            label,
            color,
            viewport,
        );
        push_clipped_hit(
            hits,
            pill,
            viewport,
            HitTarget::ToggleMarkdownPreview(block_index),
        );
        next_x += md_pill_w + gap;
    }

    let icon_size = layout.metrics.scale(9.0);
    for (idx, (icon, target)) in buttons.into_iter().enumerate() {
        let btn = Rect::new(
            next_x + idx as f32 * (btn_size + gap),
            bar.y + pad,
            btn_size,
            btn_size,
        );
        let is_hovered =
            hovered(state, btn.intersect(viewport)) || (menu_open && icon == QuickIcon::More);
        let is_active_lock = matches!(icon, QuickIcon::Lock(true));
        if is_hovered {
            frame.rect_clipped(btn, palette.hover, RADIUS_ROW, viewport);
        } else if is_active_lock {
            frame.rect_clipped(
                btn,
                mix(palette.accent, palette.group_bg, 0.16),
                RADIUS_ROW,
                viewport,
            );
        }
        let color = if is_active_lock {
            palette.accent
        } else if is_hovered {
            palette.text
        } else {
            palette.text_muted
        };
        let center_pt = super::common::center(btn);
        match icon {
            QuickIcon::Lock(locked) => {
                icons::lock(frame, center_pt, icon_size, locked, color, viewport)
            }
            QuickIcon::More => {
                let dot = layout.metrics.scale(2.2).max(2.0);
                let step = layout.metrics.scale(3.8).max(3.5);
                let half = dot * 0.5;
                for offset in [-step, 0.0, step] {
                    frame.rect_clipped(
                        Rect::new(center_pt.0 + offset - half, center_pt.1 - half, dot, dot),
                        color,
                        half,
                        viewport,
                    );
                }
            }
            QuickIcon::Collapse => icons::chevron(
                frame,
                center_pt,
                icon_size,
                Direction::Down,
                color,
                viewport,
            ),
            QuickIcon::Expand => icons::chevron(
                frame,
                center_pt,
                icon_size,
                Direction::Right,
                color,
                viewport,
            ),
            QuickIcon::Copy => icons::copy(frame, center_pt, icon_size, color, viewport),
            QuickIcon::Delete => {
                icons::close(frame, center_pt, layout.metrics.scale(8.0), color, viewport)
            }
        }
        push_clipped_hit(hits, btn, viewport, target);
    }
}

fn caret_segment_index(segments: &[WrapSegment], column: usize) -> usize {
    for (index, segment) in segments.iter().enumerate() {
        if column < segment.char_end || index + 1 == segments.len() {
            return index;
        }
    }
    0
}

fn draw_block_lines(
    frame: &mut Painter<'_, '_>,
    layout: &Layout,
    model: &dyn UiModel,
    block: BlockView<'_>,
    block_index: usize,
    active: bool,
    line_count: usize,
    wrap_layout: &BlockWrapLayout,
    top: f32,
    wrap_width: f32,
    scroll_x: f32,
    editor: Option<EditorView<'_>>,
    state: &ShellState,
    options: EditorOptions,
    metrics: EditorMetrics,
    columns: EditorColumns,
    palette: &Palette,
    clip: Rect,
    text_clip: Rect,
    hits: &mut Vec<HitRegion>,
    caret_rect: &mut Option<Rect>,
    syntax_budget: &mut usize,
    syntax_pending: &mut bool,
    max_line_width: &mut f32,
) {
    let text_origin = columns.text_left - scroll_x;
    let selection_clip = editor_selection_clip(clip, columns, options.show_line_numbers);
    let caret_line = editor.map_or(usize::MAX, |editor| editor.selection.end.line);
    let first_visual =
        first_visible_line(top, clip.y, metrics.line_height, wrap_layout.visual_rows);
    let last_visual = last_visible_line(
        top,
        clip.bottom(),
        metrics.line_height,
        wrap_layout.visual_rows,
    );

    if first_visual >= last_visual {
        return;
    }

    let (first_line, last_line) = if let Some(offsets) = wrap_layout.row_offsets.as_ref() {
        // Find the first logical line whose visual end row > first_visual.
        let first = offsets
            .partition_point(|&row_start| row_start <= first_visual)
            .saturating_sub(1)
            .min(line_count);
        // Find the first logical line whose visual start row >= last_visual.
        let last = offsets
            .partition_point(|&row_start| row_start < last_visual)
            .min(line_count);
        (first, last)
    } else {
        (first_visual.min(line_count), last_visual.min(line_count))
    };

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
    let block_highlight = {
        let mut caches = state.render_caches.borrow_mut();
        if let Some(editor) = editor.filter(|_| live) {
            caches.blocks.get_or_build_active(
                &source,
                source_revision,
                language,
                line_count,
                |index| editor.text.line(index),
            )
        } else {
            caches.offsets.ensure(block);
            caches
                .blocks
                .get_or_build_stored(&source, source_revision, language, block.stored_text)
        }
    };
    let (resolved_exact, mut input_state) = if block_highlight.is_some() {
        (true, LineState::default())
    } else {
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
        (resolved.exact, resolved.state)
    };

    let rainbow_enabled = options.rainbow_brackets && rainbow_brackets_enabled(language);
    let mut bracket_depth = if rainbow_enabled
        && block_highlight.is_none()
        && first_line > 0
        && line_count <= MAX_EXACT_WRAP_LINES
    {
        initial_bracket_depth(first_line, |index| {
            if let Some(editor) = editor.filter(|_| active) {
                editor.text.line(index).unwrap_or(Cow::Borrowed(""))
            } else {
                let caches = state.render_caches.borrow();
                Cow::Owned(caches.offsets.line(block, index).to_owned())
            }
        })
    } else {
        0
    };
    let matching_brackets = if active && state.editor_focused && !state.all_blocks_selected {
        model.active_matching_brackets()
    } else {
        None
    };
    let occurrence_needle = if active && !state.all_blocks_selected {
        editor.and_then(|ed| active_occurrence_needle(ed, state))
    } else {
        None
    };

    for line_index in first_line..last_line {
        let line = if let Some(editor) = editor.filter(|_| active) {
            editor.text.line(line_index).unwrap_or(Cow::Borrowed(""))
        } else {
            let caches = state.render_caches.borrow();
            Cow::Borrowed(caches.offsets.line(block, line_index))
        };
        let precomputed_tokens = block_highlight
            .as_deref()
            .map(|doc| doc.line_tokens(line_index));
        let visual = cached_line_visual(
            frame,
            state,
            &source,
            source_revision,
            line_index,
            line.as_ref(),
            language,
            input_state,
            precomputed_tokens,
            options.indent,
            options.clamped_font_size(),
        );
        if block_highlight.is_none() {
            input_state = visual.next_state;
            if resolved_exact {
                state.render_caches.borrow_mut().states.remember_state(
                    &source,
                    source_revision,
                    language,
                    line_index + 1,
                    input_state,
                );
            }
        }
        let positions = &visual.positions;
        let current = active && line_index == caret_line;
        let caret_col = editor
            .map(|editor| editor.selection.end.column)
            .unwrap_or(0)
            .min(positions.len().saturating_sub(1));
        let preedit_layout = if current && state.editor_focused && !state.all_blocks_selected {
            state
                .preedit
                .as_ref()
                .filter(|value| !value.text.is_empty())
                .map(|preedit| {
                    let text = preedit.text.replace(['\n', '\r'], " ");
                    let preedit_positions =
                        line_positions(frame, &text, options.indent, metrics.font_size);
                    let width = *preedit_positions.last().unwrap_or(&0.0);
                    (preedit, text, preedit_positions, width)
                })
        } else {
            None
        };
        if !options.word_wrap {
            let preedit_extra = preedit_layout.as_ref().map_or(0.0, |(_, _, _, w)| *w);
            *max_line_width = max_line_width.max(*positions.last().unwrap_or(&0.0) + preedit_extra);
        }

        let bracket_colors = if rainbow_enabled {
            if let Some(doc) = block_highlight.as_deref() {
                doc.line_brackets(line_index)
                    .iter()
                    .map(|b| {
                        let color = if b.paired {
                            palette.rainbow_bracket_color(b.level as usize)
                        } else {
                            palette.error
                        };
                        (b.col, color)
                    })
                    .collect()
            } else {
                line_bracket_colors(line.as_ref(), &visual.runs, &mut bracket_depth, palette)
            }
        } else {
            Vec::new()
        };
        let line_occurrences = occurrence_needle
            .as_ref()
            .map(|needle| find_line_occurrences(line.as_ref(), needle, line_index))
            .unwrap_or_default();
        let line_find_matches = if active && state.find_is_open() && !state.find_query().is_empty()
        {
            let active_selection = editor.filter(|_| !state.all_blocks_selected).map(|ed| {
                let (start, end) = ed.selection.range();
                ((start.line, start.column), (end.line, end.column))
            });
            find_line_matches(
                line.as_ref(),
                state.find_query(),
                state.find_case_sensitive(),
                line_index,
                active_selection,
            )
        } else {
            Vec::new()
        };

        let segments = wrap_line_segments(positions, wrap_width, options.word_wrap);
        let base_visual_row = wrap_layout
            .row_offsets
            .as_ref()
            .and_then(|offsets| offsets.get(line_index).copied())
            .unwrap_or(line_index);
        let active_seg_index = if current {
            Some(caret_segment_index(&segments, caret_col))
        } else {
            None
        };

        for (seg_index, &segment) in segments.iter().enumerate() {
            let seg_top = line_top(top, base_visual_row + seg_index, metrics.line_height);
            let row = Rect::new(
                layout.editor.x,
                seg_top,
                layout.editor.w,
                metrics.line_height,
            );
            if row.bottom() <= clip.y || row.y >= clip.bottom() {
                continue;
            }
            if current {
                frame.rect_clipped(row, palette.current_line, 0.0, clip);
            }

            let seg_preedit_gap = if active_seg_index == Some(seg_index) {
                preedit_layout.as_ref().map(|(_, _, _, width)| PreeditGap {
                    col: caret_col,
                    width: *width,
                })
            } else {
                None
            };

            if !line_find_matches.is_empty() {
                draw_line_find_matches(
                    frame,
                    row,
                    text_origin,
                    positions,
                    segment,
                    &line_find_matches,
                    seg_preedit_gap,
                    palette,
                    text_clip,
                );
            }
            if !line_occurrences.is_empty() {
                draw_line_occurrences(
                    frame,
                    row,
                    text_origin,
                    positions,
                    segment,
                    &line_occurrences,
                    seg_preedit_gap,
                    palette,
                    text_clip,
                );
            }
            if let Some(pair) = matching_brackets {
                draw_matching_brackets(
                    frame,
                    row,
                    text_origin,
                    positions,
                    segment,
                    line_index,
                    pair,
                    seg_preedit_gap,
                    palette,
                    text_clip,
                );
            }

            let is_last_segment = seg_index + 1 == segments.len();
            if !state.all_blocks_selected {
                if let Some(editor) = editor.filter(|_| active) {
                    draw_selection(
                        frame,
                        row,
                        text_origin,
                        positions,
                        segment,
                        seg_index,
                        is_last_segment,
                        line_index,
                        line_count,
                        positions.len().saturating_sub(1),
                        editor.selection,
                        state.editor_focused,
                        palette,
                        selection_clip,
                        text_clip,
                    );
                }
            }

            let baseline = centered_baseline(frame, FontKind::Mono, metrics.font_size, row);

            if options.show_line_numbers && seg_index == 0 {
                let number = (line_index + 1).to_string();
                let number_width = frame.measure(FontKind::Mono, metrics.number_font_size, &number);
                frame.text(
                    FontKind::Mono,
                    metrics.number_font_size,
                    columns.number_right - number_width,
                    baseline,
                    &number,
                    if current {
                        palette.gutter_text_current
                    } else {
                        palette.gutter_text
                    },
                    clip,
                );
            }

            if options.show_boundary_whitespace {
                draw_boundary_whitespace(
                    frame,
                    line.as_ref(),
                    positions,
                    segment,
                    text_origin,
                    row,
                    seg_preedit_gap,
                    palette,
                    text_clip,
                );
            }
            if options.show_control_characters {
                draw_control_characters(
                    frame,
                    line.as_ref(),
                    positions,
                    segment,
                    text_origin,
                    row,
                    metrics.font_size,
                    seg_preedit_gap,
                    palette,
                    text_clip,
                );
            }

            draw_syntax_line(
                frame,
                line.as_ref(),
                &visual,
                &bracket_colors,
                text_origin,
                segment,
                baseline,
                metrics.font_size,
                seg_preedit_gap,
                palette,
                text_clip,
            );

            push_editor_hits(
                hits,
                clip,
                text_clip,
                row,
                text_origin,
                positions,
                segment,
                block_index,
                line_index,
                options.show_line_numbers,
            );

            if options.show_color_swatches {
                draw_color_swatches(
                    frame,
                    line.as_ref(),
                    positions,
                    segment,
                    text_origin,
                    baseline,
                    row,
                    block_index,
                    line_index,
                    seg_preedit_gap,
                    palette,
                    text_clip,
                    hits,
                );
            }

            if seg_index + 1 == segments.len() {
                if let Some(annotation) = model.block_line_annotation(block_index, line_index) {
                    let preedit_shift = seg_preedit_gap.map_or(0.0, |gap| gap.width);
                    let line_end_x = text_origin
                        + (positions[segment.char_end] - segment.start_x)
                        + preedit_shift;
                    let pad_x = 6.0_f32;
                    let gap_x = if annotation.starts_with('=') {
                        16.0
                    } else if line.as_ref().ends_with(' ') {
                        4.0
                    } else {
                        8.0
                    };
                    let pill_x = (line_end_x + gap_x).max(text_origin + 24.0);
                    let text_w = frame.measure(FontKind::Mono, metrics.font_size, annotation);
                    let pill_h = (row.h - 4.0).max(metrics.font_size + 4.0);
                    let pill_rect = Rect::new(
                        pill_x - pad_x,
                        row.y + (row.h - pill_h) * 0.5,
                        text_w + pad_x * 2.0,
                        pill_h,
                    );
                    let is_hovered = hovered(state, pill_rect.intersect(text_clip));
                    if is_hovered {
                        frame.rect_clipped(pill_rect, palette.hover, 4.0, text_clip);
                    }
                    let color = if is_hovered {
                        palette.accent
                    } else {
                        palette.text_dim
                    };
                    frame.text(
                        FontKind::Mono,
                        metrics.font_size,
                        pill_x,
                        baseline,
                        annotation,
                        color,
                        text_clip,
                    );
                    *max_line_width =
                        max_line_width.max((pill_rect.right() - text_origin).max(0.0));
                    push_clipped_hit(
                        hits,
                        pill_rect,
                        text_clip,
                        HitTarget::CopyLineAnnotation {
                            block_index,
                            line: line_index,
                        },
                    );
                }
            }

            if current
                && state.editor_focused
                && !state.all_blocks_selected
                && active_seg_index == Some(seg_index)
            {
                let caret_x = text_origin + (positions[caret_col] - segment.start_x);
                if caret_x >= text_clip.x - 1.0 && caret_x <= text_clip.right() + 1.0 {
                    *caret_rect =
                        Some(Rect::new(caret_x, row.y + 2.0, 1.5, (row.h - 4.0).max(1.0)));
                    if let Some((preedit, preedit_text, preedit_positions, preedit_width)) =
                        preedit_layout.as_ref()
                    {
                        if let Some(ime_caret_x) = draw_preedit(
                            frame,
                            preedit,
                            preedit_text,
                            preedit_positions,
                            *preedit_width,
                            caret_x,
                            baseline,
                            row,
                            metrics.font_size,
                            palette,
                            text_clip,
                        ) {
                            *caret_rect = Some(Rect::new(
                                ime_caret_x,
                                row.y + 2.0,
                                1.5,
                                (row.h - 4.0).max(1.0),
                            ));
                        }
                    } else if state.caret_visible || !options.caret_blink {
                        frame.rect_clipped(
                            Rect::new(caret_x, row.y + 2.0, 1.5, (row.h - 4.0).max(1.0)),
                            palette.caret,
                            0.75,
                            text_clip,
                        );
                    }
                }
            }
        }
    }
}

fn control_character_label(ch: char) -> Option<&'static str> {
    match ch {
        '\u{200B}' => Some("ZWSP"),
        '\u{200C}' => Some("ZWNJ"),
        '\u{200D}' => Some("ZWJ"),
        '\u{FEFF}' => Some("BOM"),
        '\u{00A0}' => Some("NBSP"),
        '\u{00AD}' => Some("SHY"),
        '\u{200E}' => Some("LRM"),
        '\u{200F}' => Some("RLM"),
        '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' => Some("BIDI"),
        c if c.is_control() && c != '\t' && c != '\n' && c != '\r' => Some("CTRL"),
        _ => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct PreeditGap {
    col: usize,
    width: f32,
}

impl PreeditGap {
    fn offset_for_char(self, char_idx: usize) -> f32 {
        if char_idx >= self.col {
            self.width
        } else {
            0.0
        }
    }

    fn offset_for_end(self, end_col: usize) -> f32 {
        if end_col > self.col {
            self.width
        } else {
            0.0
        }
    }

    fn split_range(self, start: usize, end: usize) -> [(usize, usize, f32); 2] {
        if start >= end {
            return [(0, 0, 0.0), (0, 0, 0.0)];
        }
        if start < self.col && self.col < end {
            [(start, self.col, 0.0), (self.col, end, self.width)]
        } else if start >= self.col {
            [(start, end, self.width), (0, 0, 0.0)]
        } else {
            [(start, end, 0.0), (0, 0, 0.0)]
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_control_characters(
    frame: &mut Painter<'_, '_>,
    line: &str,
    positions: &[f32],
    segment: WrapSegment,
    text_origin: f32,
    row: Rect,
    font_size: f32,
    preedit_gap: Option<PreeditGap>,
    palette: &Palette,
    text_clip: Rect,
) {
    if line.is_empty() || positions.is_empty() {
        return;
    }
    let badge_font = (font_size * 0.64).round().max(8.0);
    let badge_h = (row.h - 4.0).clamp(11.0, 16.0);
    let badge_y = row.y + ((row.h - badge_h) * 0.5).round();
    let bg = mix(palette.accent, palette.editor_bg, 0.22);
    let fg = palette.accent;
    let mut drawn = 0usize;
    for (char_idx, ch) in line.chars().enumerate() {
        if char_idx < segment.char_start {
            continue;
        }
        if char_idx >= segment.char_end || drawn >= 32 {
            break;
        }
        let Some(label) = control_character_label(ch) else {
            continue;
        };
        let Some(&x0) = positions.get(char_idx) else {
            continue;
        };
        let dx = preedit_gap.map_or(0.0, |gap| gap.offset_for_char(char_idx));
        let x = text_origin + x0 - segment.start_x + dx;
        if x > text_clip.right() {
            break;
        }
        let w = frame.measure(FontKind::Mono, badge_font, label) + 4.0;
        if x + w < text_clip.x {
            continue;
        }
        let pill = Rect::new(x.round(), badge_y, w.ceil(), badge_h);
        frame.rect_clipped(pill, bg, 3.0, text_clip);
        draw_outline(frame, pill, fg.alpha(0.55), 3.0, text_clip);
        let base = centered_baseline(frame, FontKind::Mono, badge_font, pill);
        frame.text(
            FontKind::Mono,
            badge_font,
            pill.x + 2.0,
            base,
            label,
            fg,
            text_clip,
        );
        drawn += 1;
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_boundary_whitespace(
    frame: &mut Painter<'_, '_>,
    line: &str,
    positions: &[f32],
    segment: WrapSegment,
    text_origin: f32,
    row: Rect,
    preedit_gap: Option<PreeditGap>,
    palette: &Palette,
    text_clip: Rect,
) {
    let char_count = positions.len().saturating_sub(1);
    if char_count == 0 || segment.char_start >= segment.char_end {
        return;
    }
    let mut first_non_ws: Option<usize> = None;
    let mut last_non_ws: Option<usize> = None;
    for (idx, ch) in line.chars().enumerate() {
        if !matches!(ch, ' ' | '\t') {
            first_non_ws.get_or_insert(idx);
            last_non_ws = Some(idx);
        }
    }
    let leading_end = first_non_ws.unwrap_or(char_count);
    let trailing_start = last_non_ws.map_or(char_count, |idx| idx + 1);
    let marker_color = palette.text_dim.alpha(0.55);
    let mid_y = row.y + row.h * 0.5;

    for (idx, ch) in line
        .chars()
        .enumerate()
        .skip(segment.char_start)
        .take(segment.char_end - segment.char_start)
    {
        if idx >= leading_end && idx < trailing_start {
            continue;
        }
        let Some(&x0) = positions.get(idx) else {
            break;
        };
        let Some(&x1) = positions.get(idx + 1) else {
            break;
        };
        let dx = preedit_gap.map_or(0.0, |gap| gap.offset_for_char(idx));
        let left = text_origin + (x0 - segment.start_x) + dx;
        let right = text_origin + (x1 - segment.start_x) + dx;
        if right < text_clip.x || left > text_clip.right() {
            continue;
        }
        match ch {
            ' ' => {
                let cx = (left + right) * 0.5;
                frame.rect_clipped(
                    Rect::new(cx - 1.0, mid_y - 1.0, 2.0, 2.0),
                    marker_color,
                    1.0,
                    text_clip,
                );
            }
            '\t' => {
                let bar_left = left + 2.5;
                let bar_w = (right - left - 5.0).max(2.0);
                frame.rect_clipped(
                    Rect::new(bar_left, mid_y - 0.6, bar_w, 1.2),
                    marker_color,
                    0.6,
                    text_clip,
                );
            }
            _ => {}
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_color_swatches(
    frame: &mut Painter<'_, '_>,
    line: &str,
    positions: &[f32],
    segment: WrapSegment,
    text_origin: f32,
    baseline: f32,
    row: Rect,
    block_index: usize,
    line_index: usize,
    preedit_gap: Option<PreeditGap>,
    palette: &Palette,
    text_clip: Rect,
    hits: &mut Vec<HitRegion>,
) {
    let swatches = super::color_swatch::scan_line_colors(line);
    if swatches.is_empty() {
        return;
    }
    let bar_h = 2.5_f32;
    let bar_y = (baseline + 2.5).min((row.bottom() - bar_h - 1.0).max(row.y));
    let rim_color = palette.border.alpha(0.5);

    for swatch in swatches {
        let start = swatch.char_start.max(segment.char_start);
        let end = swatch.char_end.min(segment.char_end);
        if start >= end {
            continue;
        }
        let Some(&x0) = positions.get(start) else {
            continue;
        };
        let Some(&x1) = positions.get(end) else {
            continue;
        };
        let left_dx = preedit_gap.map_or(0.0, |gap| gap.offset_for_char(start));
        let right_dx = preedit_gap.map_or(0.0, |gap| gap.offset_for_end(end));
        let left = text_origin + (x0 - segment.start_x) + left_dx;
        let width = ((x1 + right_dx) - (x0 + left_dx)).max(4.0);
        if left + width < text_clip.x || left > text_clip.right() {
            continue;
        }
        let rect = Rect::new(left, bar_y, width, bar_h);
        if swatch.color.a < 0.85 {
            frame.rect_clipped(
                Rect::new(rect.x - 0.5, rect.y - 0.5, rect.w + 1.0, rect.h + 1.0),
                rim_color,
                1.5,
                text_clip,
            );
        }
        frame.rect_clipped(rect, swatch.color, 1.25, text_clip);
        let hit_top = (bar_y - 3.0).max(row.y);
        let hit_rect = Rect::new(left, hit_top, width, (row.bottom() - hit_top).max(6.0));
        push_clipped_hit(
            hits,
            hit_rect,
            text_clip,
            HitTarget::OpenColorPicker {
                block_index,
                line: line_index,
                char_start: swatch.char_start,
                char_end: swatch.char_end,
                rgba: swatch.rgba,
                is_rgb_fn: swatch.is_rgb_fn,
            },
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn selection_segment_rect(
    row: Rect,
    text_origin: f32,
    positions: &[f32],
    segment: WrapSegment,
    seg_index: usize,
    is_last_segment: bool,
    line_index: usize,
    line_count: usize,
    line_len: usize,
    selection: SelectionView,
    selection_clip: Rect,
) -> Option<(Rect, f32, bool)> {
    if selection.is_cursor() {
        return None;
    }
    let (start, end) = selection.range();
    if line_index < start.line || line_index > end.line {
        return None;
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
    if from > segment.char_end || (line_index == end.line && to < segment.char_start) {
        return None;
    }
    let seg_from = from.max(segment.char_start);
    let seg_to = to.min(segment.char_end);

    let is_multiline = start.line < end.line;
    let is_full_block = is_multiline
        && start.line == 0
        && start.column == 0
        && end.line + 1 >= line_count
        && (line_index != end.line || end.column >= line_len);
    let extends_to_next_segment =
        !is_last_segment && (line_index < end.line || to > segment.char_end);
    let extends_past_line = (line_index < end.line && is_last_segment) || is_full_block;
    let extends_right = extends_past_line || extends_to_next_segment;

    if seg_from == seg_to && !extends_right {
        return None;
    }

    let is_multi_visual_row =
        is_multiline || extends_to_next_segment || (seg_index > 0 && from < segment.char_start);
    let flush_left = is_multi_visual_row
        && (line_index > start.line
            || (seg_index > 0 && from < segment.char_start)
            || (line_index == start.line && seg_index == 0 && start.column == 0));

    let x0 = if flush_left {
        selection_clip.x
    } else {
        text_origin + (positions[seg_from] - segment.start_x)
    };
    let x1 = if extends_right {
        selection_clip.right()
    } else {
        text_origin + (positions[seg_to] - segment.start_x)
    };
    if x1 <= x0 {
        return None;
    }
    let radius = if is_multi_visual_row { 0.0 } else { 2.5 };
    Some((
        Rect::new(x0, row.y, (x1 - x0).max(2.0), row.h.max(1.0)),
        radius,
        flush_left,
    ))
}

#[allow(clippy::too_many_arguments)]
fn draw_selection(
    frame: &mut Painter<'_, '_>,
    row: Rect,
    text_origin: f32,
    positions: &[f32],
    segment: WrapSegment,
    seg_index: usize,
    is_last_segment: bool,
    line_index: usize,
    line_count: usize,
    line_len: usize,
    selection: SelectionView,
    focused: bool,
    palette: &Palette,
    selection_clip: Rect,
    text_clip: Rect,
) {
    let Some((rect, radius, flush_left)) = selection_segment_rect(
        row,
        text_origin,
        positions,
        segment,
        seg_index,
        is_last_segment,
        line_index,
        line_count,
        line_len,
        selection,
        selection_clip,
    ) else {
        return;
    };
    let color = if focused {
        palette.selection
    } else {
        palette.selection_inactive
    };
    let clip = if flush_left {
        selection_clip
    } else {
        text_clip
    };
    frame.rect_clipped(rect, color, radius, clip);
}

fn slice_chars(text: &str, start_char: usize, end_char: usize) -> &str {
    let mut byte_start = text.len();
    let mut byte_end = text.len();
    for (index, (byte, _)) in text.char_indices().enumerate() {
        if index == start_char {
            byte_start = byte;
        }
        if index == end_char {
            byte_end = byte;
            break;
        }
    }
    if start_char >= end_char || byte_start >= byte_end {
        ""
    } else {
        &text[byte_start..byte_end]
    }
}

fn rainbow_brackets_enabled(language: Language) -> bool {
    !matches!(
        language,
        Language::Text | Language::Markdown | Language::Unknown
    )
}

fn is_bracket_skip_token(kind: TokenKind) -> bool {
    matches!(
        kind,
        TokenKind::String | TokenKind::Escape | TokenKind::Comment
    )
}

fn initial_bracket_depth<'a>(
    first_line: usize,
    mut read_line: impl FnMut(usize) -> Cow<'a, str>,
) -> usize {
    const RAINBOW_LOOKBACK_LINES: usize = 256;
    let start = first_line.saturating_sub(RAINBOW_LOOKBACK_LINES);
    let mut depth = 0usize;
    for index in start..first_line {
        let line = read_line(index);
        let mut quote: Option<char> = None;
        let mut escaped = false;
        let mut prev = '\0';
        for ch in line.chars() {
            if let Some(q) = quote {
                if escaped {
                    escaped = false;
                } else if ch == '\\' {
                    escaped = true;
                } else if ch == q {
                    quote = None;
                }
                prev = ch;
                continue;
            }
            if (prev == '/' && ch == '/') || (prev == '-' && ch == '-') {
                break;
            }
            match ch {
                '"' | '\'' | '`' => quote = Some(ch),
                '(' | '[' | '{' => depth += 1,
                ')' | ']' | '}' => depth = depth.saturating_sub(1),
                _ => {}
            }
            prev = ch;
        }
    }
    depth
}

fn line_bracket_colors(
    line: &str,
    runs: &[SyntaxRun],
    depth: &mut usize,
    palette: &Palette,
) -> Vec<(usize, Color)> {
    let mut colors = Vec::new();
    for run in runs {
        if is_bracket_skip_token(run.kind) {
            continue;
        }
        let text = &line[run.byte_start..run.byte_end];
        if !text
            .bytes()
            .any(|b| matches!(b, b'(' | b')' | b'[' | b']' | b'{' | b'}'))
        {
            continue;
        }
        for (offset, ch) in text.chars().enumerate() {
            let color = match ch {
                '(' | '[' | '{' => {
                    let c = palette.rainbow_bracket_color(*depth);
                    *depth += 1;
                    Some(c)
                }
                ')' | ']' | '}' => {
                    if *depth > 0 {
                        *depth -= 1;
                        Some(palette.rainbow_bracket_color(*depth))
                    } else {
                        Some(palette.error)
                    }
                }
                _ => None,
            };
            if let Some(color) = color {
                colors.push((run.char_start + offset, color));
            }
        }
    }
    colors
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct OccurrenceNeedle {
    text: String,
    whole_word: bool,
    skip_line: usize,
    skip_range: (usize, usize),
}

fn is_word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

fn active_occurrence_needle(
    editor: EditorView<'_>,
    state: &ShellState,
) -> Option<OccurrenceNeedle> {
    if state.find_is_open() && !state.find_query().is_empty() {
        return None;
    }
    let (start, end) = editor.selection.range();
    if start.line != end.line || start.column >= end.column {
        return None;
    }
    let len = end.column - start.column;
    if !(2..=128).contains(&len) {
        return None;
    }
    let line = editor.text.line(start.line)?;
    let selected = slice_chars(line.as_ref(), start.column, end.column);
    if selected.is_empty() || selected.trim() != selected {
        return None;
    }
    let left_char = (start.column > 0)
        .then(|| line.chars().nth(start.column - 1))
        .flatten();
    let right_char = line.chars().nth(end.column);
    let whole_word = selected.chars().all(is_word_char)
        && left_char.is_none_or(|c| !is_word_char(c))
        && right_char.is_none_or(|c| !is_word_char(c));
    Some(OccurrenceNeedle {
        text: selected.to_owned(),
        whole_word,
        skip_line: start.line,
        skip_range: (start.column, end.column),
    })
}

fn find_line_occurrences(
    line: &str,
    needle: &OccurrenceNeedle,
    line_index: usize,
) -> Vec<(usize, usize)> {
    const MAX_OCCURRENCES_PER_LINE: usize = 64;
    if needle.text.is_empty() || line.len() < needle.text.len() {
        return Vec::new();
    }
    let needle_chars = needle.text.chars().count();
    let mut matches = Vec::new();
    for (byte_start, _) in line.match_indices(&needle.text) {
        if matches.len() >= MAX_OCCURRENCES_PER_LINE {
            break;
        }
        let byte_end = byte_start + needle.text.len();
        if needle.whole_word {
            let left_ok = line[..byte_start]
                .chars()
                .next_back()
                .is_none_or(|c| !is_word_char(c));
            let right_ok = line[byte_end..]
                .chars()
                .next()
                .is_none_or(|c| !is_word_char(c));
            if !left_ok || !right_ok {
                continue;
            }
        }
        let char_start = byte_to_char_index(line, byte_start);
        let char_end = char_start + needle_chars;
        if line_index == needle.skip_line && (char_start, char_end) == needle.skip_range {
            continue;
        }
        matches.push((char_start, char_end));
    }
    matches
}

#[allow(clippy::too_many_arguments)]
fn draw_line_occurrences(
    frame: &mut Painter<'_, '_>,
    row: Rect,
    text_origin: f32,
    positions: &[f32],
    segment: WrapSegment,
    occurrences: &[(usize, usize)],
    preedit_gap: Option<PreeditGap>,
    palette: &Palette,
    text_clip: Rect,
) {
    let max_col = positions.len().saturating_sub(1);
    let fill = palette.occurrence_bg();
    let border = palette.occurrence_border();
    for &(start, end) in occurrences {
        if end <= segment.char_start || start >= segment.char_end {
            continue;
        }
        let draw_start = start.max(segment.char_start).min(max_col);
        let draw_end = end.min(segment.char_end).min(max_col);
        if draw_start >= draw_end {
            continue;
        }
        let left_dx = preedit_gap.map_or(0.0, |gap| gap.offset_for_char(draw_start));
        let right_dx = preedit_gap.map_or(0.0, |gap| gap.offset_for_end(draw_end));
        let left = text_origin + (positions[draw_start] - segment.start_x) + left_dx;
        let right = text_origin + (positions[draw_end] - segment.start_x) + right_dx;
        let rect = Rect::new(
            left,
            row.y + 1.0,
            (right - left).max(4.0),
            (row.h - 2.0).max(2.0),
        );
        frame.rect_clipped(rect, fill, 3.0, text_clip);
        draw_outline(frame, rect, border, 3.0, text_clip);
    }
}

fn find_line_matches(
    line: &str,
    query: &str,
    case_sensitive: bool,
    line_index: usize,
    selection: Option<((usize, usize), (usize, usize))>,
) -> Vec<(usize, usize, bool)> {
    const MAX_MATCHES_PER_LINE: usize = 128;
    if query.is_empty() || query.contains('\n') || query.contains('\r') || line.is_empty() {
        return Vec::new();
    }
    let current_range = selection.and_then(|(start, end)| {
        (start.0 == line_index && end.0 == line_index && start.1 < end.1)
            .then_some((start.1, end.1))
    });
    let mut matches = Vec::new();
    if case_sensitive {
        let query_chars = query.chars().count();
        for (byte_start, _) in line.match_indices(query) {
            if matches.len() >= MAX_MATCHES_PER_LINE {
                break;
            }
            let char_start = byte_to_char_index(line, byte_start);
            let char_end = char_start + query_chars;
            let is_current = current_range == Some((char_start, char_end));
            matches.push((char_start, char_end, is_current));
        }
    } else {
        let lower_line = line.to_lowercase();
        let lower_query = query.to_lowercase();
        if lower_query.is_empty() {
            return Vec::new();
        }
        let query_chars = lower_query.chars().count();
        for (byte_start, _) in lower_line.match_indices(&lower_query) {
            if matches.len() >= MAX_MATCHES_PER_LINE {
                break;
            }
            let char_start = byte_to_char_index(&lower_line, byte_start);
            let char_end = char_start + query_chars;
            let is_current = current_range == Some((char_start, char_end));
            matches.push((char_start, char_end, is_current));
        }
    }
    matches
}

#[allow(clippy::too_many_arguments)]
fn draw_line_find_matches(
    frame: &mut Painter<'_, '_>,
    row: Rect,
    text_origin: f32,
    positions: &[f32],
    segment: WrapSegment,
    matches: &[(usize, usize, bool)],
    preedit_gap: Option<PreeditGap>,
    palette: &Palette,
    text_clip: Rect,
) {
    let max_col = positions.len().saturating_sub(1);
    let fill = palette.find_match_bg();
    let current_fill = palette.find_current_bg();
    let current_border = palette.find_current_border();
    for &(start, end, is_current) in matches {
        if end <= segment.char_start || start >= segment.char_end {
            continue;
        }
        let draw_start = start.max(segment.char_start).min(max_col);
        let draw_end = end.min(segment.char_end).min(max_col);
        if draw_start >= draw_end {
            continue;
        }
        let left_dx = preedit_gap.map_or(0.0, |gap| gap.offset_for_char(draw_start));
        let right_dx = preedit_gap.map_or(0.0, |gap| gap.offset_for_end(draw_end));
        let left = text_origin + (positions[draw_start] - segment.start_x) + left_dx;
        let right = text_origin + (positions[draw_end] - segment.start_x) + right_dx;
        let rect = Rect::new(
            left,
            row.y + 1.0,
            (right - left).max(4.0),
            (row.h - 2.0).max(2.0),
        );
        frame.rect_clipped(
            rect,
            if is_current { current_fill } else { fill },
            3.0,
            text_clip,
        );
        if is_current {
            draw_outline(frame, rect, current_border, 3.0, text_clip);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_matching_brackets(
    frame: &mut Painter<'_, '_>,
    row: Rect,
    text_origin: f32,
    positions: &[f32],
    segment: WrapSegment,
    line_index: usize,
    pair: (TextPosition, TextPosition),
    preedit_gap: Option<PreeditGap>,
    palette: &Palette,
    text_clip: Rect,
) {
    let max_col = positions.len().saturating_sub(1);
    let fill = palette.bracket_match_bg();
    let border = palette.bracket_match_border();
    for pos in [pair.0, pair.1] {
        if pos.line != line_index
            || pos.column < segment.char_start
            || pos.column >= segment.char_end
            || pos.column >= max_col
        {
            continue;
        }
        let dx = preedit_gap.map_or(0.0, |gap| gap.offset_for_char(pos.column));
        let left = text_origin + (positions[pos.column] - segment.start_x) + dx;
        let right = text_origin + (positions[pos.column + 1] - segment.start_x) + dx;
        let rect = Rect::new(
            left,
            row.y + 1.0,
            (right - left).max(4.0),
            (row.h - 2.0).max(2.0),
        );
        frame.rect_clipped(rect, fill, 3.0, text_clip);
        draw_outline(frame, rect, border, 3.0, text_clip);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_syntax_line(
    frame: &mut Painter<'_, '_>,
    line: &str,
    visual: &LineVisual,
    bracket_colors: &[(usize, Color)],
    text_origin: f32,
    segment: WrapSegment,
    baseline: f32,
    font_size: f32,
    preedit_gap: Option<PreeditGap>,
    palette: &Palette,
    text_clip: Rect,
) {
    for run in &visual.runs {
        if run.char_end <= segment.char_start || run.char_start >= segment.char_end {
            continue;
        }
        let run_sub_start = run.char_start.max(segment.char_start);
        let run_sub_end = run.char_end.min(segment.char_end);
        let base_color = palette.token_color(run.kind);
        let pieces = match preedit_gap {
            Some(gap) => gap.split_range(run_sub_start, run_sub_end),
            None => [(run_sub_start, run_sub_end, 0.0), (0, 0, 0.0)],
        };

        for (sub_start, sub_end, dx) in pieces {
            if sub_start >= sub_end {
                continue;
            }
            let first_override = bracket_colors.partition_point(|&(idx, _)| idx < sub_start);
            let has_override = bracket_colors
                .get(first_override)
                .is_some_and(|&(idx, _)| idx < sub_end);
            if !has_override {
                let text = if sub_start == run.char_start && sub_end == run.char_end {
                    &line[run.byte_start..run.byte_end]
                } else {
                    slice_chars(
                        &line[run.byte_start..run.byte_end],
                        sub_start - run.char_start,
                        sub_end - run.char_start,
                    )
                };
                if text.is_empty() {
                    continue;
                }
                frame.text(
                    FontKind::Mono,
                    font_size,
                    text_origin + (visual.positions[sub_start] - segment.start_x) + dx,
                    baseline,
                    text,
                    base_color,
                    text_clip,
                );
                continue;
            }

            let run_text = &line[run.byte_start..run.byte_end];
            let mut cursor = sub_start;
            for &(char_idx, bracket_color) in &bracket_colors[first_override..] {
                if char_idx >= sub_end {
                    break;
                }
                if char_idx > cursor {
                    let prefix =
                        slice_chars(run_text, cursor - run.char_start, char_idx - run.char_start);
                    if !prefix.is_empty() {
                        frame.text(
                            FontKind::Mono,
                            font_size,
                            text_origin + (visual.positions[cursor] - segment.start_x) + dx,
                            baseline,
                            prefix,
                            base_color,
                            text_clip,
                        );
                    }
                }
                let glyph = slice_chars(
                    run_text,
                    char_idx - run.char_start,
                    char_idx + 1 - run.char_start,
                );
                if !glyph.is_empty() {
                    frame.text(
                        FontKind::Mono,
                        font_size,
                        text_origin + (visual.positions[char_idx] - segment.start_x) + dx,
                        baseline,
                        glyph,
                        bracket_color,
                        text_clip,
                    );
                }
                cursor = char_idx + 1;
            }
            if cursor < sub_end {
                let tail = slice_chars(run_text, cursor - run.char_start, sub_end - run.char_start);
                if !tail.is_empty() {
                    frame.text(
                        FontKind::Mono,
                        font_size,
                        text_origin + (visual.positions[cursor] - segment.start_x) + dx,
                        baseline,
                        tail,
                        base_color,
                        text_clip,
                    );
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_preedit(
    frame: &mut Painter<'_, '_>,
    preedit: &Preedit,
    text: &str,
    positions: &[f32],
    width: f32,
    x: f32,
    baseline: f32,
    row: Rect,
    font_size: f32,
    palette: &Palette,
    clip: Rect,
) -> Option<f32> {
    if let Some((start, end)) = preedit.cursor {
        let start = byte_to_char_index(text, start).min(positions.len().saturating_sub(1));
        let end = byte_to_char_index(text, end).min(positions.len().saturating_sub(1));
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
        text,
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
        let cursor = byte_to_char_index(text, cursor_byte).min(positions.len().saturating_sub(1));
        let cursor_x = x + positions[cursor];
        frame.rect_clipped(
            Rect::new(cursor_x, row.y + 2.0, 1.5, (row.h - 4.0).max(1.0)),
            palette.caret,
            0.75,
            clip,
        );
        Some(cursor_x)
    } else {
        None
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

fn block_rendered_height(
    model: &dyn UiModel,
    document_index: usize,
    block_index: usize,
    lines: usize,
    metrics: EditorMetrics,
    state: &ShellState,
) -> f32 {
    if let Some(block) = model.block(document_index, block_index) {
        if state.is_block_collapsed(block.id) {
            return block_height(1, metrics);
        }
        if block
            .language
            .trim()
            .eq_ignore_ascii_case(crate::state::TODO_LANGUAGE_HINT)
        {
            if let Some(view) = model.todo_block_view(document_index, block_index) {
                return todo_block_height(block.id, &view, metrics, state);
            }
        }
    }
    block_height(lines, metrics)
}

pub(crate) fn document_content_height(model: &dyn UiModel, state: &ShellState) -> f32 {
    let metrics = EditorMetrics::new(model.options());
    let Some(document_index) = model.active_document_index() else {
        return new_block_height(metrics);
    };
    let Some(document) = model.document(document_index) else {
        return new_block_height(metrics);
    };
    block_line_counts(
        model,
        document_index,
        document,
        model.active_editor(),
        state,
    )
    .into_iter()
    .enumerate()
    .map(|(block_index, lines)| {
        block_rendered_height(model, document_index, block_index, lines, metrics, state)
    })
    .sum::<f32>()
        + new_block_height(metrics)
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
        .enumerate()
        .take(active)
        .map(|(block_index, lines)| {
            block_rendered_height(model, document_index, block_index, lines, metrics, state)
        })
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
    if block.language.trim().eq_ignore_ascii_case("math") {
        return Cow::Borrowed("Math");
    }
    if block
        .language
        .trim()
        .eq_ignore_ascii_case(crate::state::TODO_LANGUAGE_HINT)
    {
        return Cow::Borrowed("Todo");
    }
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
    fn document_highlight_runs_cover_block_comments_multiline_strings_and_markdown_fences() {
        let rust_doc =
            wisp_syntax::highlight_document(Language::Rust, "/* open\nstill comment\n*/")
                .expect("rust document highlight");
        assert!(syntax_runs("still comment", rust_doc.line_tokens(1))
            .iter()
            .all(|run| run.kind == TokenKind::Comment));

        let python_doc =
            wisp_syntax::highlight_document(Language::Python, "\"\"\"doc\nstill doc\n\"\"\"")
                .expect("python document highlight");
        assert!(syntax_runs("still doc", python_doc.line_tokens(1))
            .iter()
            .all(|run| run.kind == TokenKind::String));

        let md_doc =
            wisp_syntax::highlight_document(Language::Markdown, "```rust\nfn main() {}\n```")
                .expect("markdown document highlight");
        assert!(syntax_runs("fn main() {}", md_doc.line_tokens(1))
            .iter()
            .any(|run| run.kind == TokenKind::Keyword));
    }

    #[test]
    fn truncated_lines_render_as_plain_text_and_preserve_input_state() {
        let line = "x".repeat(wisp_syntax::MAX_LINE_CHARS + 1);
        let input = wisp_syntax::start_state(Language::Rust);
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
        const WINC_RATIO: f32 = 20.0 / 13.0;
        let clip_top = 46.0_f32;
        let line_height = 12.0_f32 * WINC_RATIO;
        let top = clip_top - 561.846_1_f32 + 8.0;

        assert_eq!(
            (((clip_top - top) / line_height).floor() as usize),
            29,
            "the regression requires the quotient to round just below 30"
        );
        assert_eq!(first_visible_line(top, clip_top, line_height, 100), 30);

        let clip_top = 54.0_f32;
        let line_height = 14.0_f32 * WINC_RATIO;
        let top = clip_top - 51.076_92_f32 + 8.0;
        assert_eq!(
            (((clip_top - top) / line_height).floor() as usize),
            1,
            "the second regression requires the quotient to round just below 2"
        );
        assert_eq!(line_bottom(top, 1, line_height), clip_top);
        assert_eq!(first_visible_line(top, clip_top, line_height, 100), 2);
    }

    #[test]
    fn wrap_line_segments_splits_long_lines_and_respects_toggle() {
        let positions = vec![0.0, 10.0, 20.0, 30.0, 40.0, 50.0];
        let unwrapped = wrap_line_segments(&positions, 25.0, false);
        assert_eq!(unwrapped.len(), 1);
        assert_eq!((unwrapped[0].char_start, unwrapped[0].char_end), (0, 5));

        let wrapped = wrap_line_segments(&positions, 25.0, true);
        assert_eq!(wrapped.len(), 3);
        assert_eq!((wrapped[0].char_start, wrapped[0].char_end), (0, 2));
        assert_eq!((wrapped[1].char_start, wrapped[1].char_end), (2, 4));
        assert_eq!((wrapped[2].char_start, wrapped[2].char_end), (4, 5));

        // Narrower than a single glyph must still advance by at least 1 char.
        let narrow = wrap_line_segments(&positions, 4.0, true);
        assert_eq!(narrow.len(), 5);
        for (index, segment) in narrow.iter().enumerate() {
            assert_eq!((segment.char_start, segment.char_end), (index, index + 1));
        }
    }

    #[test]
    fn selection_segment_rect_fills_full_rows_for_multiline_and_block_select_all() {
        use crate::TextPosition;
        let row = Rect::new(0.0, 100.0, 400.0, 24.0);
        let text_clip = Rect::new(40.0, 0.0, 360.0, 500.0);
        let text_origin = 52.0;
        let positions = vec![0.0, 10.0, 20.0, 30.0, 40.0];
        let seg = WrapSegment {
            char_start: 0,
            char_end: 4,
            start_x: 0.0,
        };

        // Single-line partial selection stays tightly bounded with subtle rounding.
        let single = SelectionView {
            start: TextPosition { line: 1, column: 1 },
            end: TextPosition { line: 1, column: 3 },
        };
        let (rect, radius, flush_left) = selection_segment_rect(
            row,
            text_origin,
            &positions,
            seg,
            0,
            true,
            1,
            5,
            4,
            single,
            text_clip,
        )
        .expect("single-line selection should render");
        assert_eq!(rect, Rect::new(62.0, 100.0, 20.0, 24.0));
        assert!(radius > 0.0);
        assert!(!flush_left);

        // Full-block selection spans edge-to-edge on every line (including empty trailing lines)
        // with full row height and square corners so rows form one continuous block.
        let select_all = SelectionView {
            start: TextPosition { line: 0, column: 0 },
            end: TextPosition { line: 2, column: 0 },
        };
        let (first_rect, first_radius, first_flush) = selection_segment_rect(
            row,
            text_origin,
            &positions,
            seg,
            0,
            true,
            0,
            3,
            4,
            select_all,
            text_clip,
        )
        .expect("first line of full-block selection");
        assert_eq!(first_rect, Rect::new(40.0, 100.0, 360.0, 24.0));
        assert_eq!(first_radius, 0.0);
        assert!(first_flush);

        let empty_positions = vec![0.0];
        let empty_seg = WrapSegment {
            char_start: 0,
            char_end: 0,
            start_x: 0.0,
        };
        let (last_empty_rect, last_empty_radius, last_flush) = selection_segment_rect(
            row,
            text_origin,
            &empty_positions,
            empty_seg,
            0,
            true,
            2,
            3,
            0,
            select_all,
            text_clip,
        )
        .expect("trailing empty line of full-block selection");
        assert_eq!(last_empty_rect, Rect::new(40.0, 100.0, 360.0, 24.0));
        assert_eq!(last_empty_radius, 0.0);
        assert!(last_flush);

        // Multi-line drag ending at column 0 on a middle line must not highlight that next line.
        let partial_multi = SelectionView {
            start: TextPosition { line: 0, column: 2 },
            end: TextPosition { line: 1, column: 0 },
        };
        let (drag_first, drag_radius, drag_flush) = selection_segment_rect(
            row,
            text_origin,
            &positions,
            seg,
            0,
            true,
            0,
            4,
            4,
            partial_multi,
            text_clip,
        )
        .expect("first line of partial multi-line drag");
        assert_eq!(drag_first, Rect::new(72.0, 100.0, 328.0, 24.0));
        assert_eq!(drag_radius, 0.0);
        assert!(!drag_flush);
        assert!(selection_segment_rect(
            row,
            text_origin,
            &positions,
            seg,
            0,
            true,
            1,
            4,
            4,
            partial_multi,
            text_clip,
        )
        .is_none());
    }

    #[test]
    fn editor_selection_clip_flushes_against_gutter_separator_without_gap() {
        let viewport = Rect::new(20.0, 0.0, 300.0, 400.0);
        let columns = EditorColumns {
            number_right: 40.0,
            text_left: 51.0,
        };
        let (_, separator) = block_gutter_rects(viewport, columns, true)
            .expect("gutter separator should exist when line numbers are visible");
        let clip_with_gutter = editor_selection_clip(viewport, columns, true);
        assert_eq!(clip_with_gutter.x, separator.right());
        assert_eq!(clip_with_gutter.right(), viewport.right());
        assert!(clip_with_gutter.x < columns.text_left);

        let clip_without_gutter = editor_selection_clip(viewport, columns, false);
        assert_eq!(clip_without_gutter, viewport);
    }

    #[test]
    fn rainbow_brackets_cycle_depth_skip_strings_and_flag_unmatched_closers() {
        let palette = crate::ThemeMode::Dark.palette();
        assert!(rainbow_brackets_enabled(Language::Json));
        assert!(rainbow_brackets_enabled(Language::Rust));
        assert!(!rainbow_brackets_enabled(Language::Text));
        assert!(!rainbow_brackets_enabled(Language::Markdown));

        let line = "{\"k\": [(\"(ignored)\")]}]";
        let highlight = highlight_line(Language::Json, line, LineState::default());
        let runs = syntax_runs(line, &highlight.tokens);
        let mut depth = 0;
        let colors = line_bracket_colors(line, &runs, &mut depth, palette);

        // Expect 7 structural brackets: `{`, `[`, `(`, `)`, `]`, `}`, and extra unmatched `]`.
        // The `(` and `)` inside `"(ignored)"` must be skipped because they are string tokens.
        assert_eq!(colors.len(), 7);
        assert_eq!(colors[0].1, palette.rainbow_bracket_color(0)); // `{`
        assert_eq!(colors[1].1, palette.rainbow_bracket_color(1)); // `[`
        assert_eq!(colors[2].1, palette.rainbow_bracket_color(2)); // `(`
        assert_eq!(colors[3].1, palette.rainbow_bracket_color(2)); // `)`
        assert_eq!(colors[4].1, palette.rainbow_bracket_color(1)); // `]`
        assert_eq!(colors[5].1, palette.rainbow_bracket_color(0)); // `}`
        assert_eq!(colors[6].1, palette.error); // unmatched `]`
        assert_eq!(depth, 0);
    }

    #[test]
    fn selection_occurrences_respect_word_boundaries_and_skip_active_selection() {
        let needle = OccurrenceNeedle {
            text: "id".to_owned(),
            whole_word: true,
            skip_line: 0,
            skip_range: (7, 9),
        };
        let line0 = "SELECT id, valid, user_id, id FROM items";
        let matches0 = find_line_occurrences(line0, &needle, 0);
        // First `id` at (7, 9) is skipped (active selection); `valid` and `user_id` do not match;
        // second standalone `id` at (27, 29) matches.
        assert_eq!(matches0, vec![(27, 29)]);

        // Literal non-word selection matches exact substring without word boundaries.
        let literal = OccurrenceNeedle {
            text: "a.b".to_owned(),
            whole_word: false,
            skip_line: 0,
            skip_range: (0, 3),
        };
        assert_eq!(
            find_line_occurrences("a.b + xa.by", &literal, 0),
            vec![(7, 10)]
        );
    }

    #[test]
    fn preedit_gap_splits_runs_and_shifts_trailing_content_only() {
        let gap = PreeditGap {
            col: 3,
            width: 14.0,
        };
        // Characters before the caret stay put; characters at/after the caret shift right.
        assert_eq!(gap.offset_for_char(0), 0.0);
        assert_eq!(gap.offset_for_char(2), 0.0);
        assert_eq!(gap.offset_for_char(3), 14.0);
        assert_eq!(gap.offset_for_char(4), 14.0);
        // Right edge of char 2 (end=3) is not shifted so char 2 keeps its exact width.
        assert_eq!(gap.offset_for_end(3), 0.0);
        assert_eq!(gap.offset_for_end(4), 14.0);

        // Run straddling the caret splits into unshifted prefix and shifted suffix.
        assert_eq!(gap.split_range(0, 5), [(0, 3, 0.0), (3, 5, 14.0)]);
        // Run wholly before the caret stays unshifted.
        assert_eq!(gap.split_range(0, 3), [(0, 3, 0.0), (0, 0, 0.0)]);
        // Run wholly at/after the caret shifts right.
        assert_eq!(gap.split_range(3, 5), [(3, 5, 14.0), (0, 0, 0.0)]);
    }
}
