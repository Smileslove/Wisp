// SPDX-License-Identifier: GPL-3.0-or-later

//! Uniform-height Markdown live preview and in-place editing block renderer.
//!
//! Parses and lays out each Markdown block once per frame via [`PreparedMarkdown`],
//! reusing the exact same layout for height measurement, offscreen caret-reveal,
//! and visible painting.

pub(crate) mod emoji;
pub(crate) mod image;
pub(crate) mod layout;
pub(crate) mod mermaid;
pub(crate) mod model;
pub mod table;

use std::collections::HashSet;
use std::ops::Range;

use wisp_syntax::{highlight_line, Language, LineState, TokenKind};

use crate::backend::{Color, Faux, FontKind, Painter, Stroke};
use crate::components::common::{centered_baseline, draw_outline, hovered, push_clipped_hit};
use crate::components::editor::{EditorColumns, EditorMetrics, BLOCK_SIDE_PAD};
use crate::icons;
use crate::layout::{Layout, BLOCK_BOTTOM_PAD, BLOCK_TOP_PAD};
use crate::theme::{mix, Palette};
use crate::{
    BlockView, EditorView, HitRegion, HitTarget, MarkdownTableMutation, Rect, ShellState,
    TextPosition,
};

use self::layout::{
    layout_markdown, style_font, LaidBlock, LaidMarkdown, MdLayoutMetrics, VisualLine,
};
use self::model::{parse_markdown, LineIndex, MdStyle};

/// Single-frame parsed and laid-out Markdown block shared between height
/// computation, offscreen caret tracking, and painting.
pub(in crate::components) struct PreparedMarkdown {
    source: String,
    index: LineIndex,
    laid: LaidMarkdown,
    pub(in crate::components) height: f32,
    active_caret_byte: Option<usize>,
    active_caret_line: Option<usize>,
    selection_bytes: Option<Range<usize>>,
}

impl PreparedMarkdown {
    /// Compute active caret `(content_y, height)` relative to the document top,
    /// even when the block is currently scrolled offscreen.
    pub(in crate::components) fn active_caret_content_y(
        &self,
        block_content_y: f32,
    ) -> Option<(f32, f32)> {
        let caret = self.active_caret_byte?;
        find_caret_y_in_blocks(&self.laid.blocks, &self.source, &self.index, caret)
            .map(|(rel_y, h)| (block_content_y + BLOCK_TOP_PAD + rel_y, h))
    }
}

/// Output returned after painting a Markdown live-preview block.
pub(in crate::components) struct MarkdownPaintResult {
    pub(in crate::components) caret_rect: Option<Rect>,
    pub(in crate::components) active_caret_x: Option<f32>,
    pub(in crate::components) active_caret_content_y: Option<(f32, f32)>,
}

/// Extract the full Markdown source string for a block.
pub(crate) fn block_source_text(
    block: BlockView<'_>,
    active: bool,
    editor: Option<EditorView<'_>>,
) -> String {
    if active {
        if let Some(editor) = editor {
            let line_count = editor.text.line_count();
            let mut out = String::new();
            for line_idx in 0..line_count {
                if line_idx > 0 {
                    out.push('\n');
                }
                if let Some(line) = editor.text.line(line_idx) {
                    out.push_str(line.as_ref());
                }
            }
            return out;
        }
    }
    block.stored_text.to_owned()
}

/// Parse and lay out a Markdown block once at local `origin_y = 0.0`, backed by a bounded
/// per-thread FIFO cache so caret blinks, scrolling, and unrelated hovers avoid re-parsing
/// and re-measuring unchanged Markdown blocks every frame.
#[allow(clippy::too_many_arguments)]
pub(in crate::components) fn prepare_markdown_block(
    frame: &mut Painter<'_, '_>,
    block: BlockView<'_>,
    active: bool,
    editor: Option<EditorView<'_>>,
    origin_x: f32,
    content_width: f32,
    metrics: EditorMetrics,
    state: &ShellState,
) -> std::sync::Arc<PreparedMarkdown> {
    use std::cell::RefCell;
    use std::collections::{HashMap, VecDeque};
    use std::sync::Arc;

    #[derive(Debug, Clone, PartialEq, Eq, Hash)]
    struct MdPrepareKey {
        block_id: String,
        revision: u64,
        origin_x_bits: u32,
        content_width_bits: u32,
        font_size_bits: u32,
        line_height_bits: u32,
        font_revision: u64,
        locked: bool,
        active_caret: Option<(usize, usize)>,
        selection: Option<((usize, usize), (usize, usize))>,
        preedit: Option<String>,
    }

    type MdPrepareCache = (
        HashMap<MdPrepareKey, Arc<PreparedMarkdown>>,
        VecDeque<MdPrepareKey>,
    );

    const MAX_PREPARED_MD_CACHE: usize = 32;
    thread_local! {
        static MD_PREPARE_CACHE: RefCell<MdPrepareCache> =
            RefCell::new((HashMap::new(), VecDeque::new()));
    }

    let locked = state.is_markdown_locked(block.id, block.language);
    let active_caret = (!locked && active)
        .then(|| editor.map(|e| (e.selection.end.line, e.selection.end.column)))
        .flatten();
    let selection = active
        .then(|| {
            editor.map(|e| {
                let (s, end) = e.selection.range();
                ((s.line, s.column), (end.line, end.column))
            })
        })
        .flatten();
    let preedit_owned = (!locked && active && state.editor_focused)
        .then(|| state.preedit.as_ref().map(|p| p.text.clone()))
        .flatten();

    let key = MdPrepareKey {
        block_id: block.id.to_owned(),
        revision: block.revision,
        origin_x_bits: origin_x.to_bits(),
        content_width_bits: content_width.max(120.0).to_bits(),
        font_size_bits: metrics.font_size.to_bits(),
        line_height_bits: metrics.line_height.to_bits(),
        font_revision: frame.font_revision(),
        locked,
        active_caret,
        selection,
        preedit: preedit_owned.clone(),
    };

    if let Some(hit) = MD_PREPARE_CACHE.with(|cache| cache.borrow().0.get(&key).cloned()) {
        return hit;
    }

    let source = block_source_text(block, active, editor);
    let index = LineIndex::new(&source);
    let selection_bytes = active
        .then(|| {
            editor.map(|e| {
                let (s, end) = e.selection.range();
                index.pos_to_byte(&source, s)..index.pos_to_byte(&source, end)
            })
        })
        .flatten();
    let active_caret_byte = (!locked && active)
        .then(|| editor.map(|e| index.pos_to_byte(&source, e.selection.end)))
        .flatten();
    let active_caret_line = (!locked && active)
        .then(|| editor.map(|e| e.selection.end.line))
        .flatten();
    let preedit = preedit_owned.as_deref();

    let doc = parse_markdown(&source, &index, active_caret_byte, preedit);
    let md_metrics =
        MdLayoutMetrics::new(metrics.font_size, metrics.line_height, active_caret_byte);
    let laid = layout_markdown(
        frame,
        &doc,
        &source,
        &index,
        origin_x,
        0.0,
        content_width.max(120.0),
        md_metrics,
    );
    let height = (BLOCK_TOP_PAD + laid.total_height + BLOCK_BOTTOM_PAD)
        .max(metrics.line_height + BLOCK_TOP_PAD + BLOCK_BOTTOM_PAD);

    let prepared = Arc::new(PreparedMarkdown {
        source,
        index,
        laid,
        height,
        active_caret_byte,
        active_caret_line,
        selection_bytes,
    });

    MD_PREPARE_CACHE.with(|cache| {
        let mut guard = cache.borrow_mut();
        let (map, order) = &mut *guard;
        if map.len() >= MAX_PREPARED_MD_CACHE {
            if let Some(oldest) = order.pop_front() {
                map.remove(&oldest);
            }
        }
        order.push_back(key.clone());
        map.insert(key, Arc::clone(&prepared));
    });

    prepared
}

/// Draw a previously prepared Markdown live-preview block without re-parsing.
#[allow(clippy::too_many_arguments)]
pub(in crate::components) fn draw_prepared_markdown_block(
    frame: &mut Painter<'_, '_>,
    layout: &Layout,
    prepared: &PreparedMarkdown,
    block_index: usize,
    active: bool,
    block_rect: Rect,
    block_content_y: f32,
    columns: EditorColumns,
    metrics: EditorMetrics,
    show_line_numbers: bool,
    palette: &Palette,
    viewport: Rect,
    state: &ShellState,
    hits: &mut Vec<HitRegion>,
) -> MarkdownPaintResult {
    let find_matches = if active && state.find_is_open() && !state.find_query().is_empty() {
        find_byte_matches(
            &prepared.source,
            state.find_query(),
            state.find_case_sensitive(),
        )
    } else {
        Vec::new()
    };

    let mut ctx = PaintCtx {
        layout,
        source: &prepared.source,
        index: &prepared.index,
        block_index,
        active,
        caret_visible: active && state.editor_focused && state.caret_visible,
        editor_focused: state.editor_focused,
        active_caret_byte: prepared.active_caret_byte,
        active_caret_line: prepared.active_caret_line,
        selection_bytes: prepared.selection_bytes.clone(),
        find_matches,
        show_line_numbers,
        columns,
        number_font_size: metrics.number_font_size,
        line_height: metrics.line_height,
        drawn_lines: HashSet::new(),
        palette,
        viewport,
        state,
        hits,
        y_offset: block_rect.y + BLOCK_TOP_PAD,
        block_origin_y: block_rect.y,
        block_content_y,
        caret_rect: None,
        active_caret_x: None,
        active_caret_content_y: None,
    };

    for block in &prepared.laid.blocks {
        paint_block(frame, block, &mut ctx);
    }
    ctx.draw_caret_if_visible(frame);

    MarkdownPaintResult {
        caret_rect: ctx.caret_rect,
        active_caret_x: ctx.active_caret_x,
        active_caret_content_y: ctx.active_caret_content_y,
    }
}

fn find_caret_y_in_blocks(
    blocks: &[LaidBlock],
    source: &str,
    index: &LineIndex,
    caret_byte: usize,
) -> Option<(f32, f32)> {
    for block in blocks {
        match block {
            LaidBlock::Heading { lines, .. } | LaidBlock::Paragraph { lines } => {
                for (idx, line) in lines.iter().enumerate() {
                    let is_last = idx + 1 == lines.len();
                    if caret_x_in_visual_line(line, caret_byte, is_last).is_some() {
                        return Some((line.y, line.height));
                    }
                }
            }
            LaidBlock::BlockQuote { children, .. } | LaidBlock::ListItem { children, .. } => {
                if let Some(found) = find_caret_y_in_blocks(children, source, index, caret_byte) {
                    return Some(found);
                }
            }
            LaidBlock::CodeBlock {
                content_start_line,
                content_line_count,
                code_line_height,
                code_origin_y,
                ..
            } => {
                if *content_line_count == 0 {
                    let caret_line = index.byte_to_pos(source, caret_byte).line;
                    if caret_line == *content_start_line || caret_line + 1 == *content_start_line {
                        return Some((*code_origin_y, *code_line_height));
                    }
                } else {
                    for offset in 0..*content_line_count {
                        let line_idx = content_start_line + offset;
                        let r = index.line_range(source, line_idx);
                        if caret_byte >= r.start && caret_byte <= r.end {
                            return Some((
                                code_origin_y + offset as f32 * code_line_height,
                                *code_line_height,
                            ));
                        }
                    }
                }
            }
            LaidBlock::Table { rows, .. } => {
                for row in rows {
                    for cell in &row.cells {
                        if caret_byte >= cell.segment_range.start
                            && caret_byte <= cell.segment_range.end
                        {
                            for (idx, line) in cell.lines.iter().enumerate() {
                                let is_last = idx + 1 == cell.lines.len();
                                if caret_x_in_visual_line(line, caret_byte, is_last).is_some() {
                                    return Some((line.y, line.height));
                                }
                            }
                            return Some((row.y, row.height));
                        }
                    }
                }
            }
            LaidBlock::ThematicBreak {
                y,
                height,
                source_byte,
                ..
            } => {
                let line_idx = index.byte_to_pos(source, *source_byte).line;
                let r = index.line_range(source, line_idx);
                if caret_byte >= r.start && caret_byte <= r.end {
                    return Some((*y, *height));
                }
            }
            LaidBlock::Mermaid {
                rect, source_byte, ..
            } => {
                let line_idx = index.byte_to_pos(source, *source_byte).line;
                let r = index.line_range(source, line_idx);
                if caret_byte >= r.start && caret_byte <= r.end {
                    return Some((rect.y, rect.h));
                }
            }
            LaidBlock::Image {
                rect, source_byte, ..
            } => {
                let line_idx = index.byte_to_pos(source, *source_byte).line;
                let r = index.line_range(source, line_idx);
                if caret_byte >= r.start && caret_byte <= r.end {
                    return Some((rect.y, rect.h));
                }
            }
            LaidBlock::EmptyLine {
                y,
                height,
                source_byte,
                ..
            } => {
                let line_idx = index.byte_to_pos(source, *source_byte).line;
                let r = index.line_range(source, line_idx);
                if caret_byte >= r.start && caret_byte <= r.end {
                    return Some((*y, *height));
                }
            }
        }
    }
    None
}

struct PaintCtx<'a> {
    layout: &'a Layout,
    source: &'a str,
    index: &'a LineIndex,
    block_index: usize,
    active: bool,
    caret_visible: bool,
    editor_focused: bool,
    active_caret_byte: Option<usize>,
    active_caret_line: Option<usize>,
    selection_bytes: Option<Range<usize>>,
    find_matches: Vec<Range<usize>>,
    show_line_numbers: bool,
    columns: EditorColumns,
    number_font_size: f32,
    line_height: f32,
    drawn_lines: HashSet<usize>,
    palette: &'a Palette,
    viewport: Rect,
    state: &'a ShellState,
    hits: &'a mut Vec<HitRegion>,
    y_offset: f32,
    block_origin_y: f32,
    block_content_y: f32,
    caret_rect: Option<Rect>,
    active_caret_x: Option<f32>,
    active_caret_content_y: Option<(f32, f32)>,
}

impl PaintCtx<'_> {
    fn shift_rect(&self, rect: Rect) -> Rect {
        Rect::new(rect.x, rect.y + self.y_offset, rect.w, rect.h)
    }

    fn record_caret(&mut self, x: f32, y: f32, h: f32) {
        let caret_h = (h * 0.84).max(12.0);
        let caret_y = y + (h - caret_h) * 0.5;
        let rect = Rect::new(x.round(), caret_y.round(), 1.5, caret_h.round());
        self.caret_rect = Some(rect);
        // `active_caret_x` is relative to `text_left`, matching `editor.rs`.
        self.active_caret_x = Some((x - self.columns.text_left).max(0.0));
        let rel_y = y - self.block_origin_y;
        self.active_caret_content_y = Some((self.block_content_y + rel_y, h));
    }

    fn draw_caret_if_visible(&self, frame: &mut Painter<'_, '_>) {
        if let Some(rect) = self.caret_rect {
            if self.caret_visible {
                frame.rect_clipped(rect, self.palette.caret, 0.75, self.viewport);
            }
        }
    }

    fn draw_line_number(
        &mut self,
        frame: &mut Painter<'_, '_>,
        line_idx: usize,
        row_y: f32,
        row_h: f32,
    ) {
        if !self.show_line_numbers || !self.drawn_lines.insert(line_idx) {
            return;
        }
        if row_y + row_h < self.viewport.y || row_y > self.viewport.bottom() {
            return;
        }
        let label = (line_idx + 1).to_string();
        let width = frame.measure(FontKind::Mono, self.number_font_size, &label);
        let row = Rect::new(
            self.viewport.x,
            row_y,
            (self.columns.number_right - self.viewport.x).max(0.0),
            row_h,
        );
        let base = centered_baseline(frame, FontKind::Mono, self.number_font_size, row);
        let color = if self.active && self.active_caret_line == Some(line_idx) {
            self.palette.gutter_text_current
        } else {
            self.palette.gutter_text
        };
        frame.text(
            FontKind::Mono,
            self.number_font_size,
            (self.columns.number_right - width).max(self.viewport.x + 2.0),
            base,
            &label,
            color,
            self.viewport,
        );
        let gutter_rect = Rect::new(
            self.viewport.x,
            row_y,
            (self.columns.text_left - self.viewport.x).max(0.0),
            row_h,
        );
        push_clipped_hit(
            self.hits,
            gutter_rect,
            self.viewport,
            HitTarget::EditorGutter {
                block_index: self.block_index,
                line: line_idx,
            },
        );
    }
}

fn paint_block(frame: &mut Painter<'_, '_>, block: &LaidBlock, ctx: &mut PaintCtx<'_>) {
    let default_max_right = (ctx.viewport.right() - BLOCK_SIDE_PAD).max(ctx.columns.text_left);
    match block {
        LaidBlock::Heading {
            level,
            badge_rect,
            badge_source_byte,
            lines,
        } => {
            let badge_rect = ctx.shift_rect(*badge_rect);
            let level_clamped = (*level).clamp(1, 6);
            if badge_rect.bottom() >= ctx.viewport.y && badge_rect.y <= ctx.viewport.bottom() {
                let (badge_bg, badge_border, badge_text) = match level_clamped {
                    1 => (
                        mix(ctx.palette.accent, ctx.palette.editor_bg, 0.16),
                        mix(ctx.palette.accent, ctx.palette.border, 0.45),
                        ctx.palette.accent,
                    ),
                    2 => (
                        mix(ctx.palette.accent, ctx.palette.editor_bg, 0.10),
                        mix(ctx.palette.accent, ctx.palette.border, 0.25),
                        ctx.palette.accent,
                    ),
                    3 => (
                        mix(ctx.palette.group_bg, ctx.palette.editor_bg, 0.85),
                        ctx.palette.border,
                        ctx.palette.text,
                    ),
                    _ => (
                        mix(ctx.palette.group_bg, ctx.palette.editor_bg, 0.55),
                        ctx.palette.border,
                        ctx.palette.text_muted,
                    ),
                };
                let badge_radius = 4.0;
                frame.rect_clipped(badge_rect, badge_bg, badge_radius, ctx.viewport);
                draw_outline(frame, badge_rect, badge_border, badge_radius, ctx.viewport);
                let badge_font =
                    (lines.first().map_or(14.0, |l| l.font_size) * 0.72).clamp(9.0, 14.0);
                let badge_label = format!("H{level_clamped}");
                let label_w = frame.measure(FontKind::Mono, badge_font, &badge_label);
                let base = centered_baseline(frame, FontKind::Mono, badge_font, badge_rect);
                frame.text_faux(
                    FontKind::Mono,
                    Faux {
                        bold: true,
                        italic: false,
                    },
                    badge_font,
                    badge_rect.x + (badge_rect.w - label_w) * 0.5,
                    base,
                    &badge_label,
                    badge_text,
                    ctx.viewport,
                );
                let badge_pos = ctx.index.byte_to_pos(ctx.source, *badge_source_byte);
                push_clipped_hit(
                    ctx.hits,
                    badge_rect,
                    ctx.viewport,
                    HitTarget::EditorPosition {
                        block_index: ctx.block_index,
                        line: badge_pos.line,
                        column: badge_pos.column,
                    },
                );
            }

            let heading_color = if level_clamped >= 6 {
                ctx.palette.text_muted
            } else {
                ctx.palette.text
            };
            for (idx, line) in lines.iter().enumerate() {
                paint_visual_line(
                    frame,
                    line,
                    heading_color,
                    ctx.viewport,
                    default_max_right,
                    idx + 1 == lines.len(),
                    ctx,
                );
            }
        }
        LaidBlock::Paragraph { lines } => {
            for (idx, line) in lines.iter().enumerate() {
                paint_visual_line(
                    frame,
                    line,
                    ctx.palette.text,
                    ctx.viewport,
                    default_max_right,
                    idx + 1 == lines.len(),
                    ctx,
                );
            }
        }
        LaidBlock::BlockQuote {
            rect,
            bar_rect,
            children,
        } => {
            let rect = ctx.shift_rect(*rect);
            let bar_rect = ctx.shift_rect(*bar_rect);
            if rect.bottom() >= ctx.viewport.y && rect.y <= ctx.viewport.bottom() {
                let bg = mix(ctx.palette.group_bg, ctx.palette.editor_bg, 0.55);
                frame.rect_clipped(rect, bg, 4.0, ctx.viewport);
                let bar_color = mix(ctx.palette.accent, ctx.palette.border, 0.35);
                frame.rect_clipped(bar_rect, bar_color, 1.5, ctx.viewport);
            }
            for child in children {
                paint_block(frame, child, ctx);
            }
        }
        LaidBlock::ListItem {
            marker_x,
            marker_y,
            marker_h,
            marker_text,
            task,
            children,
        } => {
            let marker_y = *marker_y + ctx.y_offset;
            if marker_y + *marker_h >= ctx.viewport.y && marker_y <= ctx.viewport.bottom() {
                if let Some(task) = task {
                    let box_size = ctx.layout.metrics.scale(14.0).clamp(12.0, 18.0);
                    let box_rect = Rect::new(
                        *marker_x + 2.0,
                        marker_y + (*marker_h - box_size) * 0.5,
                        box_size,
                        box_size,
                    );
                    let is_hovered = hovered(ctx.state, box_rect.intersect(ctx.viewport));
                    if task.checked {
                        frame.rect_clipped(box_rect, ctx.palette.accent, 3.5, ctx.viewport);
                        icons::check(
                            frame,
                            (box_rect.x + box_rect.w * 0.5, box_rect.y + box_rect.h * 0.5),
                            ctx.palette.editor_bg,
                            ctx.viewport,
                        );
                    } else {
                        let fill = if is_hovered {
                            ctx.palette.hover
                        } else {
                            ctx.palette.editor_bg
                        };
                        frame.rect_clipped(box_rect, fill, 3.5, ctx.viewport);
                        draw_outline(
                            frame,
                            box_rect,
                            if is_hovered {
                                ctx.palette.accent
                            } else {
                                ctx.palette.text_dim
                            },
                            3.5,
                            ctx.viewport,
                        );
                    }
                    push_clipped_hit(
                        ctx.hits,
                        box_rect,
                        ctx.viewport,
                        HitTarget::ToggleMarkdownTask {
                            block_index: ctx.block_index,
                            line: task.line,
                        },
                    );
                } else if let Some(marker) = marker_text {
                    let font_size = ctx.layout.metrics.scale(13.0).max(11.0);
                    let row = Rect::new(*marker_x, marker_y, 20.0, *marker_h);
                    let base = centered_baseline(frame, FontKind::Ui, font_size, row);
                    frame.text(
                        FontKind::Ui,
                        font_size,
                        *marker_x + 2.0,
                        base,
                        marker,
                        ctx.palette.text_dim,
                        ctx.viewport,
                    );
                }
            }
            for child in children {
                paint_block(frame, child, ctx);
            }
        }
        LaidBlock::CodeBlock {
            rect,
            language,
            content_start_line,
            content_line_count,
            code_font_size,
            code_line_height,
            code_origin_x,
            code_origin_y,
        } => {
            paint_code_block(
                frame,
                ctx.shift_rect(*rect),
                language,
                *content_start_line,
                *content_line_count,
                *code_font_size,
                *code_line_height,
                *code_origin_x,
                *code_origin_y + ctx.y_offset,
                ctx,
            );
        }
        LaidBlock::Table { rect, rows } => {
            paint_table(frame, ctx.shift_rect(*rect), rows, ctx);
        }
        LaidBlock::Mermaid {
            rect,
            prepared,
            content_start_line,
            content_line_count,
            source_byte,
        } => {
            paint_mermaid_block(
                frame,
                ctx.shift_rect(*rect),
                prepared,
                *content_start_line,
                *content_line_count,
                *source_byte,
                ctx,
            );
        }
        LaidBlock::Image {
            rect,
            alt,
            url,
            source_byte,
        } => {
            paint_image_block(frame, ctx.shift_rect(*rect), alt, url, *source_byte, ctx);
        }
        LaidBlock::ThematicBreak {
            y,
            x,
            width,
            height,
            source_byte,
        } => {
            let y = *y + ctx.y_offset;
            let pos = ctx.index.byte_to_pos(ctx.source, *source_byte);
            let line_range = ctx.index.line_range(ctx.source, pos.line);
            if let Some(caret) = ctx.active_caret_byte {
                if caret >= line_range.start && caret <= line_range.end {
                    ctx.record_caret(*x, y, *height);
                }
            }
            if y + *height < ctx.viewport.y || y > ctx.viewport.bottom() {
                return;
            }
            let mid_y = (y + *height * 0.5).round();
            frame.rect_clipped(
                Rect::new(*x, mid_y, *width, 1.0),
                ctx.palette.border,
                0.0,
                ctx.viewport,
            );
            ctx.draw_line_number(frame, pos.line, y, *height);
            push_clipped_hit(
                ctx.hits,
                Rect::new(*x, y, *width, *height),
                ctx.viewport,
                HitTarget::EditorPosition {
                    block_index: ctx.block_index,
                    line: pos.line,
                    column: pos.column,
                },
            );
        }
        LaidBlock::EmptyLine {
            y,
            x,
            width,
            height,
            source_byte,
        } => {
            let y = *y + ctx.y_offset;
            let pos = ctx.index.byte_to_pos(ctx.source, *source_byte);
            let line_range = ctx.index.line_range(ctx.source, pos.line);
            if let Some(caret) = ctx.active_caret_byte {
                if caret >= line_range.start && caret <= line_range.end {
                    ctx.record_caret(*x, y, *height);
                }
            }
            if y + *height < ctx.viewport.y || y > ctx.viewport.bottom() {
                return;
            }
            ctx.draw_line_number(frame, pos.line, y, *height);
            push_clipped_hit(
                ctx.hits,
                Rect::new(*x, y, *width, *height),
                ctx.viewport,
                HitTarget::EditorPosition {
                    block_index: ctx.block_index,
                    line: pos.line,
                    column: pos.column,
                },
            );
        }
    }
}

fn paint_visual_line(
    frame: &mut Painter<'_, '_>,
    line: &VisualLine,
    base_color: Color,
    container_clip: Rect,
    hit_max_right: f32,
    is_last_line: bool,
    ctx: &mut PaintCtx<'_>,
) {
    let line_y = line.y + ctx.y_offset;
    let baseline = line.baseline + ctx.y_offset;
    let line_idx = ctx
        .index
        .byte_to_pos(ctx.source, line.start_source_byte)
        .line;

    // Record line number (and mark drawn even if scrolled above viewport so
    // wrapped continuation lines never hijack the logical line number).
    if line_y + line.height < ctx.viewport.y || line_y > ctx.viewport.bottom() {
        ctx.drawn_lines.insert(line_idx);
        if let Some(caret) = ctx.active_caret_byte {
            if let Some(cx) = caret_x_in_visual_line(line, caret, is_last_line) {
                ctx.record_caret(cx, line_y, line.height);
            }
        }
        return;
    }

    ctx.draw_line_number(frame, line_idx, line_y, line.height);

    // 0. Selection highlight behind find matches & characters (so find hits stay legible inside a selection).
    if let Some(sel) = &ctx.selection_bytes {
        if sel.start < sel.end {
            let sel_color = if ctx.editor_focused {
                ctx.palette.selection
            } else {
                ctx.palette.selection_inactive
            };
            let mut run_start: Option<f32> = None;
            let mut run_end: f32 = 0.0;
            for slot in &line.slots {
                if slot.is_preedit {
                    continue;
                }
                let selected = slot.source_byte >= sel.start && slot.source_byte < sel.end;
                if selected {
                    if run_start.is_none() {
                        run_start = Some(slot.x);
                    }
                    run_end = slot.x + slot.width;
                } else if let Some(sx) = run_start.take() {
                    frame.rect_clipped(
                        Rect::new(sx, line_y, (run_end - sx).max(2.0), line.height),
                        sel_color,
                        2.0,
                        container_clip,
                    );
                }
            }
            if let Some(sx) = run_start {
                frame.rect_clipped(
                    Rect::new(sx, line_y, (run_end - sx).max(2.0), line.height),
                    sel_color,
                    2.0,
                    container_clip,
                );
            }
        }
    }

    // 1. In-block find match highlights above selection and behind characters.
    if !ctx.find_matches.is_empty() && !line.slots.is_empty() {
        let first_idx = ctx
            .find_matches
            .partition_point(|m| m.end <= line.start_source_byte);
        let fill = ctx.palette.find_match_bg();
        let current_fill = ctx.palette.find_current_bg();
        let current_border = ctx.palette.find_current_border();
        for m in &ctx.find_matches[first_idx..] {
            if m.start >= line.end_source_byte {
                break;
            }
            let is_current = ctx
                .selection_bytes
                .as_ref()
                .is_some_and(|sel| sel.start == m.start && sel.end == m.end);
            let mut run_start: Option<f32> = None;
            let mut run_end: f32 = 0.0;
            for slot in &line.slots {
                if slot.is_preedit {
                    continue;
                }
                let hit = slot.source_byte >= m.start && slot.source_byte < m.end;
                if hit {
                    if run_start.is_none() {
                        run_start = Some(slot.x);
                    }
                    run_end = slot.x + slot.width;
                } else if let Some(sx) = run_start.take() {
                    let rect = Rect::new(
                        sx,
                        line_y + 1.0,
                        (run_end - sx).max(3.0),
                        (line.height - 2.0).max(2.0),
                    );
                    frame.rect_clipped(
                        rect,
                        if is_current { current_fill } else { fill },
                        3.0,
                        container_clip,
                    );
                    if is_current {
                        draw_outline(frame, rect, current_border, 3.0, container_clip);
                    }
                }
            }
            if let Some(sx) = run_start {
                let rect = Rect::new(
                    sx,
                    line_y + 1.0,
                    (run_end - sx).max(3.0),
                    (line.height - 2.0).max(2.0),
                );
                frame.rect_clipped(
                    rect,
                    if is_current { current_fill } else { fill },
                    3.0,
                    container_clip,
                );
                if is_current {
                    draw_outline(frame, rect, current_border, 3.0, container_clip);
                }
            }
        }
    }

    // 2. Inline code capsule backgrounds (contiguous slots with `style.code`).
    let mut code_start: Option<f32> = None;
    let mut code_end: f32 = 0.0;
    for slot in &line.slots {
        if slot.style.code && !slot.style.syntax_marker {
            if code_start.is_none() {
                code_start = Some(slot.x);
            }
            code_end = slot.x + slot.width;
        } else if let Some(cx) = code_start.take() {
            let bg = mix(ctx.palette.border, ctx.palette.group_bg, 0.20);
            let pill = Rect::new(
                cx - 2.0,
                line_y + 2.0,
                (code_end - cx) + 4.0,
                (line.height - 4.0).max(10.0),
            );
            frame.rect_clipped(pill, bg, 4.0, container_clip);
        }
    }
    if let Some(cx) = code_start {
        let bg = mix(ctx.palette.border, ctx.palette.group_bg, 0.20);
        let pill = Rect::new(
            cx - 2.0,
            line_y + 2.0,
            (code_end - cx) + 4.0,
            (line.height - 4.0).max(10.0),
        );
        frame.rect_clipped(pill, bg, 4.0, container_clip);
    }

    // 3. Draw contiguous runs with matching style.
    let mut run_text = String::new();
    let mut run_x = 0.0f32;
    let mut run_w = 0.0f32;
    let mut run_style: Option<MdStyle> = None;

    let flush_run =
        |frame: &mut Painter<'_, '_>, text: &mut String, x: f32, w: f32, style: MdStyle| {
            if text.is_empty() {
                return;
            }
            let (kind, size, faux) = style_font(style, line.font_size, line.force_bold);
            let color = if style.syntax_marker {
                ctx.palette.text_dim
            } else if style.link {
                ctx.palette.accent
            } else if style.code {
                ctx.palette.token_color(TokenKind::String)
            } else if style.strike {
                ctx.palette.text_muted
            } else {
                base_color
            };
            let draw_baseline = if style.superscript {
                baseline - (line.font_size * 0.28).round()
            } else if style.subscript {
                baseline + (line.font_size * 0.18).round()
            } else {
                baseline
            };
            frame.text_faux(
                kind,
                faux,
                size,
                x,
                draw_baseline,
                text,
                color,
                container_clip,
            );
            if style.strike {
                let strike_y = (line_y + line.height * 0.52).round();
                frame.rect_clipped(Rect::new(x, strike_y, w, 1.0), color, 0.0, container_clip);
            }
            if style.link || style.preedit {
                let ul_y = (baseline + 2.5).round();
                let ul_color = if style.preedit {
                    ctx.palette.accent
                } else {
                    color.alpha(0.55)
                };
                frame.rect_clipped(Rect::new(x, ul_y, w, 1.0), ul_color, 0.0, container_clip);
            }
            text.clear();
        };

    for slot in &line.slots {
        if run_style != Some(slot.style) {
            if let Some(prev) = run_style {
                flush_run(frame, &mut run_text, run_x, run_w, prev);
            }
            run_style = Some(slot.style);
            run_x = slot.x;
            run_w = 0.0;
        }
        run_text.push(slot.ch);
        run_w += slot.width;
    }
    if let Some(prev) = run_style {
        flush_run(frame, &mut run_text, run_x, run_w, prev);
    }

    // 4. Push EditorPosition hit regions in O(L) using incremental `(byte -> TextPosition)`.
    let mut cached_byte: Option<usize> = None;
    let mut cached_pos = TextPosition::new(0, 0);
    let mut pos_for_byte = |byte: usize| -> TextPosition {
        let clamped = ctx.source.floor_char_boundary(byte.min(ctx.source.len()));
        if let Some(prev_b) = cached_byte {
            if clamped >= prev_b {
                let slice = &ctx.source[prev_b..clamped];
                if !slice.contains('\n') {
                    let delta = slice.chars().count();
                    cached_byte = Some(clamped);
                    cached_pos.column += delta;
                    return cached_pos;
                }
            }
        }
        let pos = ctx.index.byte_to_pos(ctx.source, clamped);
        cached_byte = Some(clamped);
        cached_pos = pos;
        pos
    };

    for slot in &line.slots {
        if slot.is_preedit {
            continue;
        }
        let base_byte = ctx
            .source
            .floor_char_boundary(slot.source_byte.min(ctx.source.len()));
        let pos = pos_for_byte(base_byte);
        let half = (slot.width * 0.5).max(1.0);
        push_clipped_hit(
            ctx.hits,
            Rect::new(slot.x, line_y, half, line.height),
            container_clip,
            HitTarget::EditorPosition {
                block_index: ctx.block_index,
                line: pos.line,
                column: pos.column,
            },
        );
        let next_byte = ctx.source[base_byte..]
            .chars()
            .next()
            .map_or(base_byte, |c| base_byte + c.len_utf8());
        let next_pos = pos_for_byte(next_byte);
        push_clipped_hit(
            ctx.hits,
            Rect::new(
                slot.x + half,
                line_y,
                (slot.width - half).max(1.0),
                line.height,
            ),
            container_clip,
            HitTarget::EditorPosition {
                block_index: ctx.block_index,
                line: next_pos.line,
                column: next_pos.column,
            },
        );
    }

    // Trailing hit region clamped strictly to `hit_max_right` (never bleeds across table columns).
    let end_pos = pos_for_byte(line.end_source_byte);
    let trail_x = line.x + line.width;
    let trail_w = (hit_max_right - trail_x).max(0.0);
    if trail_w > 0.5 {
        push_clipped_hit(
            ctx.hits,
            Rect::new(trail_x, line_y, trail_w, line.height),
            container_clip,
            HitTarget::EditorPosition {
                block_index: ctx.block_index,
                line: end_pos.line,
                column: end_pos.column,
            },
        );
    }

    // 5. Record active caret position (allowing multi-line preedit to update to the final wrapped line).
    let has_preedit = line.slots.iter().any(|s| s.is_preedit);
    if ctx.caret_rect.is_none() || has_preedit {
        if let Some(caret) = ctx.active_caret_byte {
            if let Some(cx) = caret_x_in_visual_line(line, caret, is_last_line) {
                ctx.record_caret(cx, line_y, line.height);
            }
        }
    }
}

fn caret_x_in_visual_line(line: &VisualLine, caret_byte: usize, is_last_line: bool) -> Option<f32> {
    if line.slots.is_empty() {
        return (caret_byte >= line.start_source_byte && caret_byte <= line.end_source_byte)
            .then_some(line.x);
    }
    if let Some(last_preedit) = line.slots.iter().rfind(|s| s.is_preedit) {
        return Some(last_preedit.x + last_preedit.width);
    }
    for slot in &line.slots {
        if caret_byte == slot.source_byte {
            return Some(slot.x);
        }
        let slot_end = slot.source_byte + slot.ch.len_utf8();
        if caret_byte > slot.source_byte && caret_byte < slot_end {
            return Some(slot.x + slot.width * 0.5);
        }
    }
    // Non-final wrapped lines use strict `< end_source_byte` so a caret at the start
    // of the next wrapped line lands on line `i + 1` instead of sticking to line `i`.
    let in_bounds = if is_last_line {
        caret_byte >= line.start_source_byte && caret_byte <= line.end_source_byte
    } else {
        caret_byte >= line.start_source_byte && caret_byte < line.end_source_byte
    };
    if in_bounds {
        if let Some(last) = line.slots.last() {
            if caret_byte >= last.source_byte {
                return Some(last.x + last.width);
            }
        }
        return Some(line.x);
    }
    None
}

#[allow(clippy::too_many_arguments)]
fn paint_code_block(
    frame: &mut Painter<'_, '_>,
    rect: Rect,
    language: &str,
    content_start_line: usize,
    content_line_count: usize,
    code_font_size: f32,
    code_line_height: f32,
    code_origin_x: f32,
    code_origin_y: f32,
    ctx: &mut PaintCtx<'_>,
) {
    let visible_in_vp = rect.bottom() >= ctx.viewport.y && rect.y <= ctx.viewport.bottom();
    let inner_clip =
        Rect::new(rect.x + 2.0, rect.y, (rect.w - 4.0).max(0.0), rect.h).intersect(ctx.viewport);

    if visible_in_vp {
        let bg = mix(ctx.palette.group_bg, ctx.palette.editor_bg, 0.35);
        frame.rect_clipped(rect, bg, 6.0, ctx.viewport);
        draw_outline(frame, rect, ctx.palette.border, 6.0, ctx.viewport);
    }

    // Empty fenced code block: paint a single empty row without reading the closing fence line.
    if content_line_count == 0 {
        let row_y = code_origin_y;
        if let Some(caret) = ctx.active_caret_byte {
            let caret_line = ctx.index.byte_to_pos(ctx.source, caret).line;
            if caret_line == content_start_line || caret_line + 1 == content_start_line {
                ctx.record_caret(code_origin_x, row_y, code_line_height);
            }
        }
        if visible_in_vp {
            push_clipped_hit(
                ctx.hits,
                Rect::new(
                    code_origin_x,
                    row_y,
                    (rect.right() - code_origin_x).max(8.0),
                    code_line_height,
                ),
                inner_clip,
                HitTarget::EditorPosition {
                    block_index: ctx.block_index,
                    line: content_start_line.saturating_sub(1),
                    column: 0,
                },
            );
        }
        paint_code_overlay_controls(
            frame,
            rect,
            language,
            content_start_line,
            content_line_count,
            code_font_size,
            code_line_height,
            ctx,
        );
        return;
    }

    let syntax_lang = Language::from_hint(language);
    let mut line_state = LineState::default();
    let font_metrics = frame.metrics(FontKind::Mono, code_font_size);
    let baseline_offset =
        ((code_line_height + font_metrics.ascent - font_metrics.descent) * 0.5).round();

    for offset in 0..content_line_count {
        let line_idx = content_start_line + offset;
        let row_y = code_origin_y + offset as f32 * code_line_height;
        let line_range = if line_idx < ctx.index.line_count() {
            ctx.index.line_range(ctx.source, line_idx)
        } else {
            ctx.source.len()..ctx.source.len()
        };
        let line_text = &ctx.source[line_range.clone()];

        if row_y > ctx.viewport.bottom() {
            if let Some(caret) = ctx.active_caret_byte {
                if caret >= line_range.start && caret <= line_range.end {
                    let prefix = &ctx.source[line_range.start..caret];
                    let cx = code_origin_x + frame.measure(FontKind::Mono, code_font_size, prefix);
                    ctx.record_caret(cx, row_y, code_line_height);
                }
            }
            if ctx.active_caret_byte.is_none() || ctx.caret_rect.is_some() {
                break;
            }
            continue;
        }

        let highlighted = highlight_line(syntax_lang, line_text, line_state);
        line_state = highlighted.next_state;

        if row_y + code_line_height < ctx.viewport.y {
            if let Some(caret) = ctx.active_caret_byte {
                if caret >= line_range.start && caret <= line_range.end {
                    let prefix = &ctx.source[line_range.start..caret];
                    let cx = code_origin_x + frame.measure(FontKind::Mono, code_font_size, prefix);
                    ctx.record_caret(cx, row_y, code_line_height);
                }
            }
            continue;
        }

        ctx.draw_line_number(frame, line_idx, row_y, code_line_height);

        // In-block find match highlights inside fenced code block.
        if !ctx.find_matches.is_empty() {
            let first_idx = ctx
                .find_matches
                .partition_point(|m| m.end <= line_range.start);
            let fill = ctx.palette.find_match_bg();
            let current_fill = ctx.palette.find_current_bg();
            let current_border = ctx.palette.find_current_border();
            for m in &ctx.find_matches[first_idx..] {
                if m.start >= line_range.end {
                    break;
                }
                let s = m.start.max(line_range.start);
                let e = m.end.min(line_range.end);
                if s < e && ctx.source.is_char_boundary(s) && ctx.source.is_char_boundary(e) {
                    let x0 = code_origin_x
                        + frame.measure(
                            FontKind::Mono,
                            code_font_size,
                            &ctx.source[line_range.start..s],
                        );
                    let x1 = code_origin_x
                        + frame.measure(
                            FontKind::Mono,
                            code_font_size,
                            &ctx.source[line_range.start..e],
                        );
                    let is_current = ctx
                        .selection_bytes
                        .as_ref()
                        .is_some_and(|sel| sel.start == m.start && sel.end == m.end);
                    let hl = Rect::new(
                        x0,
                        row_y + 1.0,
                        (x1 - x0).max(4.0),
                        (code_line_height - 2.0).max(2.0),
                    );
                    frame.rect_clipped(
                        hl,
                        if is_current { current_fill } else { fill },
                        3.0,
                        inner_clip,
                    );
                    if is_current {
                        draw_outline(frame, hl, current_border, 3.0, inner_clip);
                    }
                }
            }
        }

        // Selection background.
        if let Some(sel) = &ctx.selection_bytes {
            let s = sel.start.max(line_range.start);
            let e = sel.end.min(line_range.end);
            if s < e {
                let x0 = code_origin_x
                    + frame.measure(
                        FontKind::Mono,
                        code_font_size,
                        &ctx.source[line_range.start..s],
                    );
                let x1 = code_origin_x
                    + frame.measure(
                        FontKind::Mono,
                        code_font_size,
                        &ctx.source[line_range.start..e],
                    );
                let sel_color = if ctx.editor_focused {
                    ctx.palette.selection
                } else {
                    ctx.palette.selection_inactive
                };
                frame.rect_clipped(
                    Rect::new(x0, row_y, (x1 - x0).max(4.0), code_line_height),
                    sel_color,
                    2.0,
                    inner_clip,
                );
            }
        }

        // Map char indices from `wisp_syntax::Token` to UTF-8 byte offsets safely.
        let mut char_to_byte: Vec<usize> = line_text.char_indices().map(|(b, _)| b).collect();
        char_to_byte.push(line_text.len());
        let char_len = char_to_byte.len() - 1;

        let mut pen_x = code_origin_x;
        let mut byte_cursor = 0usize;
        for token in &highlighted.tokens {
            let t_start = char_to_byte[token.start.min(char_len)];
            let t_end = char_to_byte[token.end.min(char_len)];
            if t_start > byte_cursor {
                let plain = &line_text[byte_cursor..t_start];
                frame.text(
                    FontKind::Mono,
                    code_font_size,
                    pen_x,
                    row_y + baseline_offset,
                    plain,
                    ctx.palette.text,
                    inner_clip,
                );
                pen_x += frame.measure(FontKind::Mono, code_font_size, plain);
            }
            if t_end > t_start {
                let slice = &line_text[t_start..t_end];
                let color = ctx.palette.token_color(token.kind);
                frame.text(
                    FontKind::Mono,
                    code_font_size,
                    pen_x,
                    row_y + baseline_offset,
                    slice,
                    color,
                    inner_clip,
                );
                pen_x += frame.measure(FontKind::Mono, code_font_size, slice);
            }
            byte_cursor = byte_cursor.max(t_end);
        }
        if byte_cursor < line_text.len() {
            let tail = &line_text[byte_cursor..];
            frame.text(
                FontKind::Mono,
                code_font_size,
                pen_x,
                row_y + baseline_offset,
                tail,
                ctx.palette.text,
                inner_clip,
            );
        }

        // Character hit regions inside code block, clipped to `inner_clip`.
        let mut hit_x = code_origin_x;
        let mut buf = [0u8; 4];
        for (col, ch) in line_text.chars().enumerate() {
            let w = frame.measure(FontKind::Mono, code_font_size, ch.encode_utf8(&mut buf));
            if hit_x > inner_clip.right() {
                break;
            }
            let half = (w * 0.5).max(1.0);
            push_clipped_hit(
                ctx.hits,
                Rect::new(hit_x, row_y, half, code_line_height),
                inner_clip,
                HitTarget::EditorPosition {
                    block_index: ctx.block_index,
                    line: line_idx,
                    column: col,
                },
            );
            push_clipped_hit(
                ctx.hits,
                Rect::new(hit_x + half, row_y, (w - half).max(1.0), code_line_height),
                inner_clip,
                HitTarget::EditorPosition {
                    block_index: ctx.block_index,
                    line: line_idx,
                    column: col + 1,
                },
            );
            hit_x += w;
        }
        if hit_x < inner_clip.right() {
            push_clipped_hit(
                ctx.hits,
                Rect::new(
                    hit_x,
                    row_y,
                    (inner_clip.right() - hit_x).max(4.0),
                    code_line_height,
                ),
                inner_clip,
                HitTarget::EditorPosition {
                    block_index: ctx.block_index,
                    line: line_idx,
                    column: char_len,
                },
            );
        }

        if let Some(caret) = ctx.active_caret_byte {
            if caret >= line_range.start && caret <= line_range.end {
                let prefix = &ctx.source[line_range.start..caret];
                let cx = code_origin_x + frame.measure(FontKind::Mono, code_font_size, prefix);
                ctx.record_caret(cx, row_y, code_line_height);
            }
        }
    }

    if visible_in_vp {
        paint_code_overlay_controls(
            frame,
            rect,
            language,
            content_start_line,
            content_line_count,
            code_font_size,
            code_line_height,
            ctx,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_code_overlay_controls(
    frame: &mut Painter<'_, '_>,
    rect: Rect,
    language: &str,
    content_start_line: usize,
    content_line_count: usize,
    code_font_size: f32,
    code_line_height: f32,
    ctx: &mut PaintCtx<'_>,
) {
    if rect.w <= 100.0 {
        return;
    }
    let pill_h = (code_line_height - 4.0).clamp(14.0, 20.0);
    let pill_y = rect.y + ((code_line_height - pill_h) * 0.5).round();
    let copy_w = (pill_h + 4.0).clamp(18.0, 24.0);
    let copy_rect = Rect::new(rect.right() - copy_w - 6.0, pill_y, copy_w, pill_h);

    let copied = ctx
        .state
        .is_markdown_code_copied(ctx.block_index, content_start_line);
    let block_hovered = hovered(ctx.state, rect.intersect(ctx.viewport));
    let copy_hovered = hovered(ctx.state, copy_rect.intersect(ctx.viewport));

    let copy_bg = if copied {
        mix(ctx.palette.accent, ctx.palette.editor_bg, 0.22)
    } else if copy_hovered {
        mix(ctx.palette.accent, ctx.palette.editor_bg, 0.16)
    } else if block_hovered {
        mix(ctx.palette.group_bg, ctx.palette.editor_bg, 0.72)
    } else {
        mix(ctx.palette.group_bg, ctx.palette.editor_bg, 0.35)
    };
    let copy_border = if copied || copy_hovered {
        mix(ctx.palette.accent, ctx.palette.border, 0.55)
    } else {
        ctx.palette.border
    };
    let copy_icon_color = if copied || copy_hovered {
        ctx.palette.accent
    } else if block_hovered {
        ctx.palette.text
    } else {
        ctx.palette.text_dim.alpha(0.70)
    };

    if copied || block_hovered || copy_hovered {
        frame.rect_clipped(copy_rect, copy_bg, 4.0, ctx.viewport);
        draw_outline(frame, copy_rect, copy_border, 4.0, ctx.viewport);
    }
    if copied {
        icons::check(
            frame,
            (
                copy_rect.x + copy_rect.w * 0.5,
                copy_rect.y + copy_rect.h * 0.5,
            ),
            copy_icon_color,
            ctx.viewport,
        );
    } else {
        icons::copy(
            frame,
            (
                copy_rect.x + copy_rect.w * 0.5,
                copy_rect.y + copy_rect.h * 0.5,
            ),
            (pill_h * 0.62).clamp(9.0, 12.0),
            copy_icon_color,
            ctx.viewport,
        );
    }
    push_clipped_hit(
        ctx.hits,
        copy_rect,
        ctx.viewport,
        HitTarget::CopyMarkdownCodeBlock {
            block_index: ctx.block_index,
            start_line: content_start_line,
            line_count: content_line_count,
        },
    );

    if !language.is_empty() && rect.w > 150.0 {
        let label_font = (code_font_size * 0.78).round().max(9.0);
        let label_w = frame.measure(FontKind::Ui, label_font, language);
        let pill_w = label_w + 10.0;
        let lang_h = (code_line_height - 6.0).clamp(13.0, 18.0);
        let pill = Rect::new(
            copy_rect.x - pill_w - 4.0,
            rect.y + ((code_line_height - lang_h) * 0.5).round(),
            pill_w,
            lang_h,
        );
        if pill.x > rect.x + 24.0 {
            let pill_bg = mix(ctx.palette.group_bg, ctx.palette.editor_bg, 0.25);
            frame.rect_clipped(pill, pill_bg, 4.0, ctx.viewport);
            let base = centered_baseline(frame, FontKind::Ui, label_font, pill);
            frame.text(
                FontKind::Ui,
                label_font,
                pill.x + 5.0,
                base,
                language,
                ctx.palette.text_dim,
                ctx.viewport,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_mermaid_block(
    frame: &mut Painter<'_, '_>,
    rect: Rect,
    prepared: &self::mermaid::PreparedMermaid,
    content_start_line: usize,
    content_line_count: usize,
    source_byte: usize,
    ctx: &mut PaintCtx<'_>,
) {
    let pos = ctx.index.byte_to_pos(ctx.source, source_byte);
    ctx.draw_line_number(frame, pos.line, rect.y, ctx.line_height);
    if rect.bottom() < ctx.viewport.y || rect.y > ctx.viewport.bottom() {
        return;
    }

    let bg = mix(ctx.palette.group_bg, ctx.palette.editor_bg, 0.55);
    frame.rect_clipped(rect, bg, 8.0, ctx.viewport);
    draw_outline(frame, rect, ctx.palette.border, 8.0, ctx.viewport);

    // Paint the pure-Rust Mermaid vector diagram inside the card.
    self::mermaid::paint_mermaid(frame, prepared, rect, ctx.palette, ctx.viewport);

    // Click anywhere on the diagram card to place caret and reveal editable source.
    push_clipped_hit(
        ctx.hits,
        rect,
        ctx.viewport,
        HitTarget::EditorPosition {
            block_index: ctx.block_index,
            line: content_start_line,
            column: 0,
        },
    );

    // Reuse the standard top-right language badge & copy-source button overlay.
    paint_code_overlay_controls(
        frame,
        rect,
        "mermaid",
        content_start_line,
        content_line_count,
        prepared.font_size,
        ctx.line_height,
        ctx,
    );
}

fn paint_image_block(
    frame: &mut Painter<'_, '_>,
    rect: Rect,
    alt: &str,
    url: &str,
    source_byte: usize,
    ctx: &mut PaintCtx<'_>,
) {
    let pos = ctx.index.byte_to_pos(ctx.source, source_byte);
    ctx.draw_line_number(frame, pos.line, rect.y, ctx.line_height);
    if rect.bottom() < ctx.viewport.y || rect.y > ctx.viewport.bottom() {
        return;
    }

    match self::image::resolve_data_uri_image(url) {
        self::image::DataUriImage::Ready(decoded) => {
            let checker_a = mix(ctx.palette.group_bg, ctx.palette.editor_bg, 0.60);
            let checker_b = mix(ctx.palette.border, ctx.palette.editor_bg, 0.28);
            frame.checker(rect, 8.0, checker_a, checker_b, ctx.viewport);
            frame.pixels_scaled(
                rect,
                decoded.width,
                decoded.height,
                &decoded.rgba,
                ctx.viewport,
            );
            draw_outline(frame, rect, ctx.palette.border, 4.0, ctx.viewport);
        }
        self::image::DataUriImage::UnsupportedFormat(fmt) => {
            let bg = mix(ctx.palette.group_bg, ctx.palette.editor_bg, 0.50);
            frame.rect_clipped(rect, bg, 6.0, ctx.viewport);
            draw_outline(frame, rect, ctx.palette.border, 6.0, ctx.viewport);
            let label = if alt.trim().is_empty() {
                format!("图片 ({fmt})")
            } else {
                format!("{} ({fmt})", alt.trim())
            };
            let font_size = ctx.layout.metrics.scale(12.0).max(10.5);
            let base = centered_baseline(frame, FontKind::Ui, font_size, rect);
            frame.text(
                FontKind::Ui,
                font_size,
                rect.x + 10.0,
                base,
                &label,
                ctx.palette.text_dim,
                rect.intersect(ctx.viewport),
            );
        }
        self::image::DataUriImage::Invalid => {
            let bg = mix(ctx.palette.group_bg, ctx.palette.editor_bg, 0.45);
            frame.rect_clipped(rect, bg, 6.0, ctx.viewport);
            draw_outline(frame, rect, ctx.palette.border, 6.0, ctx.viewport);
            let label = if alt.trim().is_empty() {
                "无效内联图片".to_owned()
            } else {
                format!("{} (无效图片)", alt.trim())
            };
            let font_size = ctx.layout.metrics.scale(12.0).max(10.5);
            let base = centered_baseline(frame, FontKind::Ui, font_size, rect);
            frame.text(
                FontKind::Ui,
                font_size,
                rect.x + 10.0,
                base,
                &label,
                ctx.palette.text_dim,
                rect.intersect(ctx.viewport),
            );
        }
    }

    push_clipped_hit(
        ctx.hits,
        rect,
        ctx.viewport,
        HitTarget::EditorPosition {
            block_index: ctx.block_index,
            line: pos.line,
            column: pos.column,
        },
    );
}

fn paint_table(
    frame: &mut Painter<'_, '_>,
    rect: Rect,
    rows: &[self::layout::LaidTableRow],
    ctx: &mut PaintCtx<'_>,
) {
    let visible_in_vp = rect.bottom() >= ctx.viewport.y && rect.y <= ctx.viewport.bottom();
    let table_bg = mix(ctx.palette.group_bg, ctx.palette.editor_bg, 0.55);
    let header_bg = mix(ctx.palette.border, ctx.palette.group_bg, 0.22);
    let stripe_bg = mix(ctx.palette.group_bg, ctx.palette.editor_bg, 0.30);
    let grid_color = mix(ctx.palette.border, ctx.palette.editor_bg, 0.65);

    if visible_in_vp {
        frame.rect_clipped(rect, table_bg, 6.0, ctx.viewport);
    }

    let mut active_table_anchor: Option<(TextPosition, bool)> = None;
    let col_count = rows.first().map_or(0, |r| r.cells.len());

    for (row_idx, row) in rows.iter().enumerate() {
        let row_y = row.y + ctx.y_offset;
        let row_visible = row_y + row.height >= ctx.viewport.y && row_y <= ctx.viewport.bottom();

        if row_visible {
            // Align gutter line number with the first visual line of the row.
            ctx.draw_line_number(frame, row.source_line, row_y, ctx.line_height);
            let row_rect = Rect::new(rect.x, row_y, rect.w, row.height);
            if row.is_header {
                frame.rect_clipped(row_rect, header_bg, 0.0, ctx.viewport);
            } else if row_idx % 2 == 0 {
                frame.rect_clipped(row_rect, stripe_bg, 0.0, ctx.viewport);
            }
        }

        for cell in &row.cells {
            let cell_rect = ctx.shift_rect(cell.rect);
            let cell_clip = cell_rect.intersect(ctx.viewport);
            let cell_active = ctx
                .active_caret_byte
                .is_some_and(|c| c >= cell.segment_range.start && c <= cell.segment_range.end);
            if cell_active && ctx.active {
                if let Some(caret) = ctx.active_caret_byte {
                    let pos = ctx.index.byte_to_pos(ctx.source, caret);
                    active_table_anchor = Some((pos, row.is_header));
                }
            }

            if row_visible {
                if cell_active && ctx.active {
                    let focus_bg = mix(ctx.palette.accent, ctx.palette.editor_bg, 0.12);
                    frame.rect_clipped(cell_rect, focus_bg, 2.0, ctx.viewport);
                }

                // Fallback hit for cell padding; reverse-order lookup ensures character hits win.
                let cell_pos = ctx.index.byte_to_pos(ctx.source, cell.content_range.end);
                push_clipped_hit(
                    ctx.hits,
                    cell_rect,
                    ctx.viewport,
                    HitTarget::EditorPosition {
                        block_index: ctx.block_index,
                        line: cell_pos.line,
                        column: cell_pos.column,
                    },
                );
            }

            let caret_before = ctx.caret_rect.is_some();
            for (idx, line) in cell.lines.iter().enumerate() {
                paint_visual_line(
                    frame,
                    line,
                    ctx.palette.text,
                    cell_clip,
                    cell_rect.right(),
                    idx + 1 == cell.lines.len(),
                    ctx,
                );
            }
            // If caret is in the whitespace padding between `|` and trimmed content,
            // clamp it visibly to the start/end of the cell's text.
            if cell_active && !caret_before && ctx.caret_rect.is_none() {
                if let (Some(caret), Some(first_line)) = (ctx.active_caret_byte, cell.lines.first())
                {
                    let cx = if caret <= cell.content_range.start {
                        first_line.x
                    } else {
                        cell.lines.last().map_or(first_line.x, |l| l.x + l.width)
                    };
                    let cy = if caret <= cell.content_range.start {
                        first_line.y + ctx.y_offset
                    } else {
                        cell.lines.last().map_or(first_line.y, |l| l.y) + ctx.y_offset
                    };
                    ctx.record_caret(cx, cy, first_line.height);
                }
            }

            if row_visible && cell_active && ctx.active {
                draw_outline(
                    frame,
                    cell_rect,
                    ctx.palette.accent.alpha(0.75),
                    2.0,
                    ctx.viewport,
                );
            }
        }

        if row_visible && row_idx > 0 {
            let sep_color = if row_idx == 1 {
                ctx.palette.border
            } else {
                grid_color
            };
            frame.stroke(
                &[Stroke::Line(rect.x, row_y, rect.right(), row_y)],
                1.0,
                sep_color,
                ctx.viewport,
            );
        }
    }

    if visible_in_vp {
        if let Some(first_row) = rows.first() {
            for cell in first_row.cells.iter().skip(1) {
                frame.stroke(
                    &[Stroke::Line(
                        cell.rect.x,
                        rect.y,
                        cell.rect.x,
                        rect.bottom(),
                    )],
                    1.0,
                    grid_color,
                    ctx.viewport,
                );
            }
        }
        draw_outline(frame, rect, ctx.palette.border, 6.0, ctx.viewport);

        if let Some((anchor_pos, is_header)) = active_table_anchor {
            if let Some(first_row) = rows.first() {
                paint_table_overlay_controls(
                    frame,
                    rect,
                    first_row.height,
                    anchor_pos,
                    is_header,
                    col_count,
                    ctx,
                );
            }
        }
    }
}

fn paint_table_overlay_controls(
    frame: &mut Painter<'_, '_>,
    table_rect: Rect,
    header_height: f32,
    anchor_pos: TextPosition,
    is_header: bool,
    col_count: usize,
    ctx: &mut PaintCtx<'_>,
) {
    let font_size = (ctx.layout.metrics.scale(11.0)).clamp(9.5, 12.0);
    let btn_h = (header_height - 4.0).clamp(15.0, 20.0);
    let pad_x = 5.0;
    let gap = 2.0;

    enum TableBarAction {
        Mutate(MarkdownTableMutation),
        CopyHtml,
    }

    let copied = ctx
        .state
        .is_markdown_code_copied(ctx.block_index, anchor_pos.line);
    let copy_label = if copied { "已复制" } else { "复制" };
    let items = [
        (
            "+行",
            TableBarAction::Mutate(MarkdownTableMutation::InsertRowBelow),
            true,
        ),
        (
            "−行",
            TableBarAction::Mutate(MarkdownTableMutation::DeleteRow),
            !is_header,
        ),
        (
            "+列",
            TableBarAction::Mutate(MarkdownTableMutation::InsertColumnRight),
            true,
        ),
        (
            "−列",
            TableBarAction::Mutate(MarkdownTableMutation::DeleteColumn),
            col_count > 1,
        ),
        (
            "↑",
            TableBarAction::Mutate(MarkdownTableMutation::SortColumnAsc),
            true,
        ),
        (
            "↓",
            TableBarAction::Mutate(MarkdownTableMutation::SortColumnDesc),
            true,
        ),
        (copy_label, TableBarAction::CopyHtml, true),
    ];

    let mut widths = [0.0f32; 7];
    let mut total_w = 4.0; // inner left + right padding
    for (i, (label, _, _)) in items.iter().enumerate() {
        let w = (frame.measure(FontKind::Ui, font_size, label) + pad_x * 2.0).ceil();
        widths[i] = w;
        total_w += w;
        if i + 1 < items.len() {
            total_w += gap;
        }
    }

    let max_right = (ctx.viewport.right() - BLOCK_SIDE_PAD).max(table_rect.right());
    let available_right_space = max_right - (table_rect.right() + 6.0);
    let bar_x = if available_right_space >= total_w {
        // Place neatly outside the top-right of narrow tables so header text is never covered.
        table_rect.right() + 6.0
    } else if table_rect.w >= total_w + 16.0 {
        // Wide table: tuck inside the top-right of the header row.
        table_rect.right() - total_w - 4.0
    } else {
        return;
    };

    let bar_h = btn_h + 2.0;
    let bar_rect = Rect::new(
        bar_x,
        table_rect.y + ((header_height - bar_h) * 0.5).round(),
        total_w,
        bar_h,
    );
    if bar_rect.bottom() < ctx.viewport.y || bar_rect.y > ctx.viewport.bottom() {
        return;
    }

    let bar_bg = mix(ctx.palette.group_bg, ctx.palette.editor_bg, 0.88);
    frame.rect_clipped(bar_rect, bar_bg, 5.0, ctx.viewport);
    draw_outline(frame, bar_rect, ctx.palette.border, 5.0, ctx.viewport);

    let mut x = bar_rect.x + 2.0;
    let y = bar_rect.y + 1.0;
    for (i, (label, action, enabled)) in items.iter().enumerate() {
        let btn_rect = Rect::new(x, y, widths[i], btn_h);
        let is_hovered = *enabled && hovered(ctx.state, btn_rect.intersect(ctx.viewport));
        if is_hovered {
            let hover_bg = mix(ctx.palette.accent, ctx.palette.editor_bg, 0.16);
            frame.rect_clipped(btn_rect, hover_bg, 3.5, ctx.viewport);
        }
        let color = if !*enabled {
            ctx.palette.text_dim.alpha(0.42)
        } else if is_hovered {
            ctx.palette.accent
        } else {
            ctx.palette.text_muted
        };
        let label_w = frame.measure(FontKind::Ui, font_size, label);
        let base = centered_baseline(frame, FontKind::Ui, font_size, btn_rect);
        frame.text(
            FontKind::Ui,
            font_size,
            btn_rect.x + (btn_rect.w - label_w) * 0.5,
            base,
            label,
            color,
            ctx.viewport,
        );
        if *enabled {
            let target = match action {
                TableBarAction::Mutate(mutation) => HitTarget::MutateMarkdownTable {
                    block_index: ctx.block_index,
                    line: anchor_pos.line,
                    column: anchor_pos.column,
                    mutation: *mutation,
                },
                TableBarAction::CopyHtml => HitTarget::CopyMarkdownTable {
                    block_index: ctx.block_index,
                    line: anchor_pos.line,
                    column: anchor_pos.column,
                },
            };
            push_clipped_hit(ctx.hits, btn_rect, ctx.viewport, target);
        }
        x += widths[i] + gap;
    }
}

/// Find all non-overlapping UTF-8 byte ranges matching `query` in `source`
/// (capped to keep huge blocks responsive).
fn find_byte_matches(source: &str, query: &str, case_sensitive: bool) -> Vec<Range<usize>> {
    const MAX_FIND_HIGHLIGHTS: usize = 2000;
    if query.is_empty() || source.is_empty() {
        return Vec::new();
    }
    if case_sensitive {
        return source
            .match_indices(query)
            .take(MAX_FIND_HIGHLIGHTS)
            .map(|(start, slice)| start..start + slice.len())
            .collect();
    }

    let needle: Vec<char> = query.chars().flat_map(char::to_lowercase).collect();
    if needle.is_empty() {
        return Vec::new();
    }
    let mut lowered: Vec<(char, usize, usize)> = Vec::with_capacity(source.len());
    for (byte_start, ch) in source.char_indices() {
        let byte_end = byte_start + ch.len_utf8();
        for lc in ch.to_lowercase() {
            lowered.push((lc, byte_start, byte_end));
        }
    }
    if lowered.len() < needle.len() {
        return Vec::new();
    }

    let mut out = Vec::new();
    let mut idx = 0;
    let limit = lowered.len() - needle.len();
    while idx <= limit && out.len() < MAX_FIND_HIGHLIGHTS {
        let matched = needle
            .iter()
            .enumerate()
            .all(|(k, &nc)| lowered[idx + k].0 == nc);
        if matched {
            let start = lowered[idx].1;
            let end = lowered[idx + needle.len() - 1].2;
            out.push(start..end);
            idx += needle.len();
        } else {
            idx += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn find_byte_matches_handles_case_and_unicode() {
        let src = "Hello 世界 hello HELLO";
        assert_eq!(find_byte_matches(src, "hello", true), vec![13..18]);
        assert_eq!(
            find_byte_matches(src, "hello", false),
            vec![0..5, 13..18, 19..24]
        );
        assert_eq!(find_byte_matches(src, "世界", false), vec![6..12]);
        assert!(find_byte_matches(src, "", false).is_empty());
    }
}
