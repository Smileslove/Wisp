// SPDX-License-Identifier: GPL-3.0-or-later

//! Variable-height Markdown flow layout engine.
//!
//! Measures and lays out headings, paragraphs, blockquotes, lists, task items,
//! code blocks, GFM tables, and horizontal rules into concrete visual lines and
//! geometry while preserving exact `SourceMap` character slots for editing.

use std::ops::Range;

use crate::backend::{Faux, FontKind, Painter};
use crate::Rect;

use super::model::{
    LineIndex, MdAlign, MdBlock, MdDoc, MdInline, MdListItem, MdStyle, MdTableCell, MdTableRow,
    MdTask,
};

/// Positioned single character (or grapheme-ish scalar) slot inside a visual line.
#[derive(Debug, Clone)]
pub(crate) struct CharSlot {
    pub(crate) ch: char,
    pub(crate) x: f32,
    pub(crate) width: f32,
    pub(crate) style: MdStyle,
    /// Byte offset in the full Markdown source corresponding to this character.
    pub(crate) source_byte: usize,
    /// Whether this character belongs to synthetic IME preedit (no real source bytes).
    pub(crate) is_preedit: bool,
}

/// One wrapped visual line of styled inline text.
#[derive(Debug, Clone)]
pub(crate) struct VisualLine {
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) width: f32,
    pub(crate) height: f32,
    pub(crate) baseline: f32,
    pub(crate) font_size: f32,
    pub(crate) force_bold: bool,
    pub(crate) slots: Vec<CharSlot>,
    /// Source byte offset representing the end of this visual line.
    pub(crate) end_source_byte: usize,
    /// Source byte offset representing the start of this visual line.
    pub(crate) start_source_byte: usize,
}

/// Laid-out table cell with its outer box and wrapped visual lines.
#[derive(Debug, Clone)]
pub(crate) struct LaidTableCell {
    pub(crate) rect: Rect,
    pub(crate) lines: Vec<VisualLine>,
    pub(crate) content_range: Range<usize>,
    pub(crate) segment_range: Range<usize>,
}

/// Laid-out table row.
#[derive(Debug, Clone)]
pub(crate) struct LaidTableRow {
    pub(crate) y: f32,
    pub(crate) height: f32,
    pub(crate) is_header: bool,
    pub(crate) source_line: usize,
    pub(crate) cells: Vec<LaidTableCell>,
}

/// Laid-out block element ready to paint.
#[derive(Debug, Clone)]
pub(crate) enum LaidBlock {
    Heading {
        level: u8,
        badge_rect: Rect,
        badge_source_byte: usize,
        lines: Vec<VisualLine>,
    },
    Paragraph {
        lines: Vec<VisualLine>,
    },
    BlockQuote {
        rect: Rect,
        bar_rect: Rect,
        children: Vec<LaidBlock>,
    },
    ListItem {
        marker_x: f32,
        marker_y: f32,
        marker_h: f32,
        marker_text: Option<String>,
        task: Option<MdTask>,
        children: Vec<LaidBlock>,
    },
    CodeBlock {
        rect: Rect,
        language: String,
        content_start_line: usize,
        content_line_count: usize,
        code_font_size: f32,
        code_line_height: f32,
        code_origin_x: f32,
        code_origin_y: f32,
    },
    Mermaid {
        rect: Rect,
        prepared: super::mermaid::PreparedMermaid,
        content_start_line: usize,
        content_line_count: usize,
        source_byte: usize,
    },
    Table {
        rect: Rect,
        rows: Vec<LaidTableRow>,
    },
    ThematicBreak {
        y: f32,
        x: f32,
        width: f32,
        height: f32,
        source_byte: usize,
    },
    Image {
        rect: Rect,
        alt: String,
        url: String,
        source_byte: usize,
    },
    EmptyLine {
        y: f32,
        x: f32,
        width: f32,
        height: f32,
        source_byte: usize,
    },
}

/// Complete laid-out Markdown block.
#[derive(Debug, Clone)]
pub(crate) struct LaidMarkdown {
    pub(crate) blocks: Vec<LaidBlock>,
    pub(crate) total_height: f32,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct MdLayoutMetrics {
    pub(crate) base_font: f32,
    pub(crate) base_line_height: f32,
    pub(crate) active_caret_byte: Option<usize>,
}

impl MdLayoutMetrics {
    pub(crate) fn new(
        editor_font_size: f32,
        editor_line_height: f32,
        active_caret_byte: Option<usize>,
    ) -> Self {
        let base_font = editor_font_size.clamp(10.0, 32.0);
        Self {
            base_font,
            base_line_height: editor_line_height.max(base_font + 4.0),
            active_caret_byte,
        }
    }
}

/// Lay out an entire `MdDoc` starting at local `(origin_x, origin_y)` within `max_width`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn layout_markdown(
    frame: &mut Painter<'_, '_>,
    doc: &MdDoc,
    source: &str,
    index: &LineIndex,
    origin_x: f32,
    origin_y: f32,
    max_width: f32,
    metrics: MdLayoutMetrics,
) -> LaidMarkdown {
    let mut y = origin_y;
    let mut laid = Vec::with_capacity(doc.blocks.len());
    let usable_width = max_width.max(80.0);

    for block in &doc.blocks {
        layout_block(
            frame,
            block,
            source,
            index,
            origin_x,
            &mut y,
            usable_width,
            metrics,
            &mut laid,
        );
    }

    LaidMarkdown {
        blocks: laid,
        total_height: (y - origin_y).max(metrics.base_line_height),
    }
}

#[allow(clippy::too_many_arguments)]
fn layout_block(
    frame: &mut Painter<'_, '_>,
    block: &MdBlock,
    source: &str,
    index: &LineIndex,
    x: f32,
    y: &mut f32,
    width: f32,
    metrics: MdLayoutMetrics,
    out: &mut Vec<LaidBlock>,
) {
    match block {
        MdBlock::Heading {
            level,
            inline,
            source_range,
        } => {
            let line_h = metrics.base_line_height;
            let badge_font = (metrics.base_font * 0.72).clamp(9.0, 14.0);
            let badge_label = format!("H{}", (*level).clamp(1, 6));
            let badge_w = (frame.measure(FontKind::Mono, badge_font, &badge_label) + 10.0).ceil();
            let badge_h = (metrics.base_font * 1.18)
                .round()
                .min((line_h - 4.0).max(12.0));
            let badge_y = *y + ((line_h - badge_h) * 0.5).round();
            let badge_rect = Rect::new(x, badge_y, badge_w, badge_h);
            let text_x = x + badge_w + 8.0;
            let text_w = (width - badge_w - 8.0).max(60.0);

            let lines = wrap_inline(
                frame,
                inline,
                source_range.start,
                source_range.end,
                text_x,
                *y,
                text_w,
                metrics.base_font,
                line_h,
                true,
                MdAlign::Left,
            );
            *y += lines.len().max(1) as f32 * line_h;
            out.push(LaidBlock::Heading {
                level: *level,
                badge_rect,
                badge_source_byte: source_range.start,
                lines,
            });
        }
        MdBlock::Paragraph {
            inline,
            source_range,
        } => {
            let lines = wrap_inline(
                frame,
                inline,
                source_range.start,
                source_range.end,
                x,
                *y,
                width,
                metrics.base_font,
                metrics.base_line_height,
                false,
                MdAlign::Left,
            );
            *y += lines.len().max(1) as f32 * metrics.base_line_height;
            out.push(LaidBlock::Paragraph { lines });
        }
        MdBlock::BlockQuote { blocks, .. } => {
            let pad_x = 12.0;
            let start_y = *y;
            let mut inner_y = start_y;
            let inner_x = x + pad_x + 4.0;
            let inner_w = (width - pad_x - 10.0).max(60.0);
            let mut children = Vec::new();
            for child in blocks {
                layout_block(
                    frame,
                    child,
                    source,
                    index,
                    inner_x,
                    &mut inner_y,
                    inner_w,
                    metrics,
                    &mut children,
                );
            }
            let total_h = (inner_y - start_y).max(metrics.base_line_height);
            *y = start_y + total_h;
            out.push(LaidBlock::BlockQuote {
                rect: Rect::new(x, start_y, width, total_h),
                bar_rect: Rect::new(x, start_y + 2.0, 3.0, (total_h - 4.0).max(4.0)),
                children,
            });
        }
        MdBlock::List {
            start_number,
            items,
            ..
        } => {
            let indent = 22.0;
            for (idx, item) in items.iter().enumerate() {
                layout_list_item(
                    frame,
                    item,
                    source,
                    index,
                    *start_number,
                    idx,
                    x,
                    y,
                    width,
                    indent,
                    metrics,
                    out,
                );
            }
        }
        MdBlock::CodeBlock {
            language,
            content_start_line,
            content_line_count,
            source_range,
            ..
        } => {
            let caret_inside = metrics
                .active_caret_byte
                .is_some_and(|b| b >= source_range.start && b <= source_range.end);
            if !caret_inside && language.eq_ignore_ascii_case("mermaid") && *content_line_count > 0
            {
                let mut body = String::new();
                for offset in 0..*content_line_count {
                    if offset > 0 {
                        body.push('\n');
                    }
                    let lr = index.line_range(source, content_start_line + offset);
                    if let Some(s) = source.get(lr) {
                        body.push_str(s);
                    }
                }
                if let Some(prepared) =
                    super::mermaid::prepare_mermaid(&body, width, metrics.base_font)
                {
                    let rows = (prepared.height / metrics.base_line_height).ceil().max(3.0);
                    let total_h = rows * metrics.base_line_height;
                    let rect = Rect::new(x, *y, width, total_h);
                    out.push(LaidBlock::Mermaid {
                        rect,
                        prepared,
                        content_start_line: *content_start_line,
                        content_line_count: *content_line_count,
                        source_byte: source_range.start,
                    });
                    *y += total_h;
                    return;
                }
            }
            let code_font = (metrics.base_font * 0.94).round().max(10.0);
            let code_line_h = metrics.base_line_height;
            let pad_x = 12.0;
            let visible_lines = (*content_line_count).max(1);
            let total_h = visible_lines as f32 * code_line_h;
            let rect = Rect::new(x, *y, width, total_h);
            out.push(LaidBlock::CodeBlock {
                rect,
                language: language.clone(),
                content_start_line: *content_start_line,
                content_line_count: *content_line_count,
                code_font_size: code_font,
                code_line_height: code_line_h,
                code_origin_x: x + pad_x,
                code_origin_y: *y,
            });
            *y += total_h;
        }
        MdBlock::Table {
            alignments, rows, ..
        } => {
            let laid_table = layout_table(frame, alignments, rows, x, *y, width, metrics);
            if let LaidBlock::Table { rect, .. } = &laid_table {
                *y = rect.bottom();
            }
            out.push(laid_table);
        }
        MdBlock::ThematicBreak { source_range } => {
            let line_h = metrics.base_line_height;
            out.push(LaidBlock::ThematicBreak {
                y: *y,
                x,
                width,
                height: line_h,
                source_byte: source_range.start,
            });
            *y += line_h;
        }
        MdBlock::Image {
            alt,
            url,
            source_range,
        } => {
            let max_w = width.clamp(80.0, 560.0);
            let max_h = 280.0_f32;
            let (img_w, img_h) = match super::image::resolve_data_uri_image(url) {
                super::image::DataUriImage::Ready(decoded) => {
                    let nat_w = decoded.width as f32;
                    let nat_h = decoded.height as f32;
                    let scale = (max_w / nat_w).min(max_h / nat_h).min(1.0);
                    let w = (nat_w * scale).round().max(16.0);
                    let h = (nat_h * scale).round().max(metrics.base_line_height);
                    (w, h)
                }
                _ => (width.clamp(120.0, 340.0), metrics.base_line_height + 10.0),
            };
            let pad_y = 6.0;
            let total_h = (img_h + pad_y * 2.0).max(metrics.base_line_height);
            out.push(LaidBlock::Image {
                rect: Rect::new(x, *y + pad_y, img_w, img_h),
                alt: alt.clone(),
                url: url.clone(),
                source_byte: source_range.start,
            });
            *y += total_h;
        }
        MdBlock::EmptyLine { source_byte, .. } => {
            let h = metrics.base_line_height;
            out.push(LaidBlock::EmptyLine {
                y: *y,
                x,
                width,
                height: h,
                source_byte: *source_byte,
            });
            *y += h;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn layout_list_item(
    frame: &mut Painter<'_, '_>,
    item: &MdListItem,
    source: &str,
    index: &LineIndex,
    start_number: Option<u64>,
    idx: usize,
    x: f32,
    y: &mut f32,
    width: f32,
    indent: f32,
    metrics: MdLayoutMetrics,
    out: &mut Vec<LaidBlock>,
) {
    let start_y = *y;
    let inner_x = x + indent;
    let inner_w = (width - indent).max(60.0);
    let mut children = Vec::new();
    let mut inner_y = start_y;

    for child in &item.blocks {
        layout_block(
            frame,
            child,
            source,
            index,
            inner_x,
            &mut inner_y,
            inner_w,
            metrics,
            &mut children,
        );
    }

    if children.is_empty() {
        inner_y += metrics.base_line_height;
        children.push(LaidBlock::EmptyLine {
            y: start_y,
            x: inner_x,
            width: inner_w,
            height: metrics.base_line_height,
            source_byte: item.source_range.end,
        });
    }

    let marker_text = if item.task.is_some() {
        None
    } else if let Some(start) = start_number {
        Some(format!("{}.", start.saturating_add(idx as u64)))
    } else {
        Some("•".to_owned())
    };

    *y = inner_y;
    out.push(LaidBlock::ListItem {
        marker_x: x,
        marker_y: start_y,
        marker_h: metrics.base_line_height,
        marker_text,
        task: item.task,
        children,
    });
}

fn layout_table(
    frame: &mut Painter<'_, '_>,
    alignments: &[MdAlign],
    rows: &[MdTableRow],
    x: f32,
    start_y: f32,
    max_width: f32,
    metrics: MdLayoutMetrics,
) -> LaidBlock {
    let col_count = alignments
        .len()
        .max(rows.iter().map(|r| r.cells.len()).max().unwrap_or(1))
        .max(1);
    let cell_pad_x = 10.0;
    let font_size = (metrics.base_font * 0.94).round().max(10.0);
    let line_h = metrics.base_line_height;

    // Measure natural width of each column.
    let mut natural = vec![44.0f32; col_count];
    for row in rows {
        for (col_idx, cell) in row.cells.iter().enumerate().take(col_count) {
            let text_w =
                measure_inline_natural_width(frame, &cell.inline, font_size, row.is_header);
            natural[col_idx] = natural[col_idx].max(text_w + cell_pad_x * 2.0 + 4.0);
        }
    }

    // Fit column widths proportionally into `max_width` while keeping a readable floor.
    let total_natural: f32 = natural.iter().sum();
    let table_width = total_natural
        .min(max_width)
        .max((max_width * 0.55).min(max_width));
    let min_col = (table_width / col_count as f32).min(56.0);
    let mut col_widths = vec![min_col; col_count];
    if total_natural <= table_width {
        // Distribute spare width gently if table is slightly below target, or keep natural.
        let extra = (table_width - total_natural).min(col_count as f32 * 24.0);
        for (idx, nat) in natural.iter().enumerate() {
            col_widths[idx] = *nat + extra / col_count as f32;
        }
    } else {
        let floor_sum = min_col * col_count as f32;
        let distributable = (table_width - floor_sum).max(0.0);
        let excess: Vec<f32> = natural.iter().map(|&w| (w - min_col).max(0.0)).collect();
        let excess_sum: f32 = excess.iter().sum();
        for idx in 0..col_count {
            let share = if excess_sum > 0.0 {
                distributable * (excess[idx] / excess_sum)
            } else {
                distributable / col_count as f32
            };
            col_widths[idx] = min_col + share;
        }
    }

    let final_table_w: f32 = col_widths.iter().sum();
    let mut laid_rows = Vec::with_capacity(rows.len());
    let mut row_y = start_y;

    for row in rows {
        let mut cell_x = x;
        let mut temp_cells: Vec<(Rect, Vec<VisualLine>, &MdTableCell)> =
            Vec::with_capacity(col_count);
        let mut max_row_h = line_h;

        for (col_idx, &col_w) in col_widths.iter().enumerate() {
            let align = alignments.get(col_idx).copied().unwrap_or(MdAlign::Left);
            if let Some(cell) = row.cells.get(col_idx) {
                let inner_w = (col_w - cell_pad_x * 2.0).max(20.0);
                let lines = wrap_inline(
                    frame,
                    &cell.inline,
                    cell.content_range.start,
                    cell.content_range.end,
                    cell_x + cell_pad_x,
                    row_y,
                    inner_w,
                    font_size,
                    line_h,
                    row.is_header,
                    align,
                );
                let h = lines.len().max(1) as f32 * line_h;
                max_row_h = max_row_h.max(h);
                temp_cells.push((Rect::new(cell_x, row_y, col_w, h), lines, cell));
            }
            cell_x += col_w;
        }

        let laid_cells = temp_cells
            .into_iter()
            .map(|(mut rect, lines, cell)| {
                rect.h = max_row_h;
                LaidTableCell {
                    rect,
                    lines,
                    content_range: cell.content_range.clone(),
                    segment_range: cell.segment_range.clone(),
                }
            })
            .collect();

        laid_rows.push(LaidTableRow {
            y: row_y,
            height: max_row_h,
            is_header: row.is_header,
            source_line: row.line,
            cells: laid_cells,
        });
        row_y += max_row_h;
    }

    LaidBlock::Table {
        rect: Rect::new(x, start_y, final_table_w, (row_y - start_y).max(line_h)),
        rows: laid_rows,
    }
}

fn measure_inline_natural_width(
    frame: &mut Painter<'_, '_>,
    inline: &MdInline,
    font_size: f32,
    force_bold: bool,
) -> f32 {
    if inline.text.is_empty() {
        return 0.0;
    }
    let mut total = 0.0f32;
    for run in &inline.runs {
        let slice = &inline.text[run.range.clone()];
        let (kind, size, faux) = style_font(run.style, font_size, force_bold);
        total += frame.measure_faux(kind, faux, size, slice);
        if run.style.code {
            total += 8.0;
        }
    }
    total
}

pub(crate) fn style_font(
    style: MdStyle,
    base_size: f32,
    force_bold: bool,
) -> (FontKind, f32, Faux) {
    if style.code {
        (
            FontKind::Mono,
            (base_size * 0.90).round().max(10.0),
            Faux {
                bold: force_bold || style.bold,
                italic: style.italic,
            },
        )
    } else {
        (
            FontKind::Ui,
            base_size,
            Faux {
                bold: force_bold || style.bold,
                italic: style.italic,
            },
        )
    }
}

#[allow(clippy::too_many_arguments)]
fn wrap_inline(
    frame: &mut Painter<'_, '_>,
    inline: &MdInline,
    fallback_start: usize,
    fallback_end: usize,
    origin_x: f32,
    origin_y: f32,
    max_width: f32,
    font_size: f32,
    line_height: f32,
    force_bold: bool,
    align: MdAlign,
) -> Vec<VisualLine> {
    let font_metrics = frame.metrics(FontKind::Ui, font_size);
    let baseline_offset =
        ((line_height + font_metrics.ascent - font_metrics.descent) * 0.5).round();

    if inline.text.is_empty() {
        return vec![VisualLine {
            x: origin_x,
            y: origin_y,
            width: 0.0,
            height: line_height,
            baseline: origin_y + baseline_offset,
            font_size,
            force_bold,
            slots: Vec::new(),
            start_source_byte: fallback_start,
            end_source_byte: fallback_end,
        }];
    }

    // Measure every character with its style.
    let mut raw_slots: Vec<CharSlot> = Vec::with_capacity(inline.text.chars().count());
    let mut buf = [0u8; 4];
    for (byte_idx, ch) in inline.text.char_indices() {
        let style = inline.style_at(byte_idx);
        let source_byte = inline.map.source_at(byte_idx);
        let width = if ch == '\n' {
            0.0
        } else {
            let (kind, size, faux) = style_font(style, font_size, force_bold);
            let s = ch.encode_utf8(&mut buf);
            frame.measure_faux(kind, faux, size, s)
        };
        raw_slots.push(CharSlot {
            ch,
            x: 0.0,
            width,
            style,
            source_byte,
            is_preedit: style.preedit,
        });
    }

    // Greedy line wrapping with explicit `\n` breaks and word-friendly wrap for ASCII.
    let mut lines: Vec<VisualLine> = Vec::new();
    let mut cur: Vec<CharSlot> = Vec::new();
    let mut cur_w = 0.0f32;
    let mut line_y = origin_y;

    let finish_line = |lines: &mut Vec<VisualLine>,
                       cur: &mut Vec<CharSlot>,
                       cur_w: &mut f32,
                       line_y: &mut f32,
                       end_src: usize| {
        let align_offset = match align {
            MdAlign::Left => 0.0,
            MdAlign::Center => ((max_width - *cur_w) * 0.5).max(0.0),
            MdAlign::Right => (max_width - *cur_w).max(0.0),
        };
        let mut pen_x = origin_x + align_offset;
        for slot in cur.iter_mut() {
            slot.x = pen_x;
            pen_x += slot.width;
        }
        let start_src = cur.first().map_or(end_src, |s| s.source_byte);
        lines.push(VisualLine {
            x: origin_x + align_offset,
            y: *line_y,
            width: *cur_w,
            height: line_height,
            baseline: *line_y + baseline_offset,
            font_size,
            force_bold,
            slots: std::mem::take(cur),
            start_source_byte: start_src,
            end_source_byte: end_src,
        });
        *cur_w = 0.0;
        *line_y += line_height;
    };

    for idx in 0..raw_slots.len() {
        let slot = raw_slots[idx].clone();
        if slot.ch == '\n' {
            let end_src = slot.source_byte;
            finish_line(&mut lines, &mut cur, &mut cur_w, &mut line_y, end_src);
            continue;
        }
        if !cur.is_empty() && cur_w + slot.width > max_width {
            if let Some(split_at) =
                find_wrap_break_index(&cur, &slot, &raw_slots[idx + 1..], max_width)
            {
                let mut carry = cur.split_off(split_at);
                let carry_w: f32 = carry.iter().map(|s| s.width).sum();
                cur_w = (cur_w - carry_w).max(0.0);
                let end_src = carry.first().map_or(slot.source_byte, |s| s.source_byte);
                finish_line(&mut lines, &mut cur, &mut cur_w, &mut line_y, end_src);
                carry.push(slot);
                cur_w = carry.iter().map(|s| s.width).sum();
                cur = carry;
                continue;
            }
            let end_src = slot.source_byte;
            finish_line(&mut lines, &mut cur, &mut cur_w, &mut line_y, end_src);
        }
        cur_w += slot.width;
        cur.push(slot);
    }

    let final_end = inline.map.source_at(inline.text.len()).max(fallback_end);
    finish_line(&mut lines, &mut cur, &mut cur_w, &mut line_y, final_end);

    lines
}

fn is_cjk_or_wide(ch: char) -> bool {
    matches!(
        ch as u32,
        0x3000..=0x303F // CJK Symbols and Punctuation
            | 0x3040..=0x30FF // Hiragana & Katakana
            | 0x3400..=0x4DBF // CJK Unified Ideographs Extension A
            | 0x4E00..=0x9FFF // CJK Unified Ideographs
            | 0xAC00..=0xD7AF // Hangul Syllables
            | 0xF900..=0xFAFF // CJK Compatibility Ideographs
            | 0xFE30..=0xFE4F // CJK Compatibility Forms
            | 0xFF00..=0xFFEF // Halfwidth and Fullwidth Forms
            | 0x20000..=0x2A6DF // CJK Unified Ideographs Extension B
    )
}

fn is_no_line_start(ch: char) -> bool {
    matches!(
        ch,
        '，' | '。'
            | '、'
            | '；'
            | '：'
            | '！'
            | '？'
            | '）'
            | '】'
            | '》'
            | '」'
            | '』'
            | '”'
            | '’'
            | '…'
            | ','
            | '.'
            | ';'
            | ':'
            | '!'
            | '?'
            | ')'
            | ']'
            | '}'
    )
}

fn is_no_line_end(ch: char) -> bool {
    matches!(
        ch,
        '（' | '【' | '《' | '「' | '『' | '“' | '‘' | '(' | '[' | '{'
    )
}

fn can_break_between(left: char, right: char) -> bool {
    if right.is_whitespace() {
        return true;
    }
    if is_no_line_end(left) || is_no_line_start(right) {
        return false;
    }
    left.is_whitespace()
        || matches!(left, '-' | '/' | '\\' | '—' | '–')
        || is_cjk_or_wide(left)
        || is_cjk_or_wide(right)
}

/// Find the rightmost clean line-break split index in `cur` when appending
/// `next_slot` would exceed `max_width`.
///
/// Returns `None` when breaking immediately before `next_slot` is already clean
/// (e.g. between CJK characters or after whitespace) or when the full
/// unbreakable token exceeds `max_width` (so breaking in place avoids stranding
/// a short prefix on the current line).
fn find_wrap_break_index(
    cur: &[CharSlot],
    next_slot: &CharSlot,
    upcoming: &[CharSlot],
    max_width: f32,
) -> Option<usize> {
    let last = cur.last()?;
    if can_break_between(last.ch, next_slot.ch) {
        return None;
    }
    let mut token_tail_w = next_slot.width;
    let mut prev_ch = next_slot.ch;
    for s in upcoming {
        if s.ch == '\n' || can_break_between(prev_ch, s.ch) {
            break;
        }
        token_tail_w += s.width;
        if token_tail_w > max_width {
            return None;
        }
        prev_ch = s.ch;
    }
    let mut carry_w = token_tail_w;
    for split_at in (1..cur.len()).rev() {
        carry_w += cur[split_at].width;
        if carry_w > max_width {
            return None;
        }
        if can_break_between(cur[split_at - 1].ch, cur[split_at].ch) {
            return Some(split_at);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_slots(text: &str) -> Vec<CharSlot> {
        text.char_indices()
            .map(|(byte_idx, ch)| CharSlot {
                ch,
                x: 0.0,
                width: if is_cjk_or_wide(ch) { 14.0 } else { 8.0 },
                style: MdStyle::default(),
                source_byte: byte_idx,
                is_preedit: false,
            })
            .collect()
    }

    fn simulate_wrap(text: &str, max_width: f32) -> Vec<String> {
        let raw_slots = make_slots(text);
        let mut lines: Vec<String> = Vec::new();
        let mut cur: Vec<CharSlot> = Vec::new();
        let mut cur_w = 0.0f32;
        for idx in 0..raw_slots.len() {
            let slot = raw_slots[idx].clone();
            if !cur.is_empty() && cur_w + slot.width > max_width {
                if let Some(split_at) =
                    find_wrap_break_index(&cur, &slot, &raw_slots[idx + 1..], max_width)
                {
                    let mut carry = cur.split_off(split_at);
                    lines.push(cur.iter().map(|s| s.ch).collect());
                    carry.push(slot);
                    cur_w = carry.iter().map(|s| s.width).sum();
                    cur = carry;
                    continue;
                }
                lines.push(cur.iter().map(|s| s.ch).collect());
                cur.clear();
                cur_w = 0.0;
            }
            cur_w += slot.width;
            cur.push(slot);
        }
        if !cur.is_empty() {
            lines.push(cur.iter().map(|s| s.ch).collect());
        }
        lines
    }

    #[test]
    fn mixed_cjk_after_ascii_does_not_backtrack_to_earlier_space() {
        let text = "切片 panic 风险、表格拖拽选区命中冲突、每帧重复解析等";
        // Width fits "切片 panic 风险、表格拖拽选区命中" (approx 232px) without leaving huge trailing gap.
        let lines = simulate_wrap(text, 240.0);
        assert!(
            lines[0].contains("风险、表格"),
            "CJK text after space should fill the line instead of backtracking to 'panic': {lines:?}"
        );
    }

    #[test]
    fn ascii_words_still_wrap_whole_when_fitting() {
        let lines = simulate_wrap("hello world again", 72.0);
        assert_eq!(lines, vec!["hello ", "world ", "again"]);
    }

    #[test]
    fn cjk_closing_punctuation_does_not_start_new_line() {
        // "中文测试" = 4 * 14 = 56px; "。" overflows 60px, so "试" moves with "。".
        let lines = simulate_wrap("中文测试。", 60.0);
        assert_eq!(lines, vec!["中文测", "试。"]);
    }

    #[test]
    fn cjk_opening_punctuation_does_not_strand_at_line_end() {
        // "中文（" = 42px; "测" overflows 48px, so "（" moves with "测".
        let lines = simulate_wrap("中文（测试）", 48.0);
        assert_eq!(lines[0], "中文");
        assert!(lines[1].starts_with('（'), "got {lines:?}");
    }

    #[test]
    fn overly_long_ascii_token_breaks_in_place() {
        let lines = simulate_wrap("a superlongidentifierwithoutspaces", 80.0);
        assert!(
            lines[0].len() > 2,
            "should not strand 'a ' alone when the token exceeds max_width: {lines:?}"
        );
    }
}
