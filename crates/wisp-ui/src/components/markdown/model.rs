// SPDX-License-Identifier: GPL-3.0-or-later

//! Markdown AST, bidirectional `SourceMap`, and cursor-aware local syntax reveal.
//!
//! This module is purely data-driven (no rendering calls) so it can be unit
//! tested thoroughly and reused across layout, hit testing, and editing.

use std::ops::Range;

use pulldown_cmark::{Alignment, CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};

use crate::TextPosition;

use super::table::{parse_table_row_cells, strip_blockquote_prefix_len};

/// Fast O(log N) converter between UTF-8 byte offsets and logical `(line, column)`.
#[derive(Debug, Clone)]
pub(crate) struct LineIndex {
    line_starts: Vec<usize>,
    source_len: usize,
}

impl LineIndex {
    pub(crate) fn new(source: &str) -> Self {
        let mut line_starts = vec![0];
        for (idx, b) in source.bytes().enumerate() {
            if b == b'\n' {
                line_starts.push(idx + 1);
            }
        }
        Self {
            line_starts,
            source_len: source.len(),
        }
    }

    pub(crate) fn line_count(&self) -> usize {
        self.line_starts.len()
    }

    pub(crate) fn line_range(&self, source: &str, line: usize) -> Range<usize> {
        let start = *self.line_starts.get(line).unwrap_or(&self.source_len);
        let mut end = self
            .line_starts
            .get(line + 1)
            .map_or(self.source_len, |&next| next.saturating_sub(1));
        if end > start && source.as_bytes().get(end - 1) == Some(&b'\r') {
            end -= 1;
        }
        start..end
    }

    pub(crate) fn byte_to_pos(&self, source: &str, byte: usize) -> TextPosition {
        let clamped = byte.min(self.source_len);
        let line = self
            .line_starts
            .partition_point(|&start| start <= clamped)
            .saturating_sub(1);
        let line_range = self.line_range(source, line);
        let end = clamped.clamp(line_range.start, line_range.end);
        // Ensure `end` is on a char boundary.
        let safe_end = floor_char_boundary(source, end);
        let column = source[line_range.start..safe_end].chars().count();
        TextPosition::new(line, column)
    }

    pub(crate) fn pos_to_byte(&self, source: &str, pos: TextPosition) -> usize {
        if self.line_starts.is_empty() {
            return 0;
        }
        let line = pos.line.min(self.line_starts.len() - 1);
        let range = self.line_range(source, line);
        let slice = &source[range.clone()];
        let offset = slice
            .char_indices()
            .nth(pos.column)
            .map_or(slice.len(), |(idx, _)| idx);
        range.start + offset
    }
}

fn floor_char_boundary(s: &str, mut index: usize) -> usize {
    if index >= s.len() {
        return s.len();
    }
    while index > 0 && !s.is_char_boundary(index) {
        index -= 1;
    }
    index
}

/// One contiguous mapping segment between rendered inline text and Markdown source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct SourceAnchor {
    /// Starting byte offset inside `MdInline::text`.
    pub(crate) text_start: usize,
    /// Starting byte offset inside the full Markdown block source.
    pub(crate) source_start: usize,
    /// Byte length where `text` and `source` correspond 1:1 (`0` for synthetic glyphs).
    pub(crate) len: usize,
}

/// Bidirectional map between rendered inline text offsets and Markdown source offsets.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct SourceMap {
    anchors: Vec<SourceAnchor>,
    /// Fallback source byte when `anchors` is empty (e.g., empty table cell or empty line).
    fallback_source: usize,
}

impl SourceMap {
    pub(crate) fn with_fallback(fallback_source: usize) -> Self {
        Self {
            anchors: Vec::new(),
            fallback_source,
        }
    }

    pub(crate) fn push_mapped(&mut self, text_start: usize, source_start: usize, len: usize) {
        if let Some(last) = self.anchors.last_mut() {
            if last.len > 0
                && len > 0
                && last.text_start + last.len == text_start
                && last.source_start + last.len == source_start
            {
                last.len += len;
                return;
            }
        }
        self.anchors.push(SourceAnchor {
            text_start,
            source_start,
            len,
        });
    }

    pub(crate) fn push_point(&mut self, text_start: usize, source_start: usize) {
        self.anchors.push(SourceAnchor {
            text_start,
            source_start,
            len: 0,
        });
    }

    /// Map a rendered byte offset inside `MdInline::text` back to the Markdown source byte offset.
    pub(crate) fn source_at(&self, text_byte: usize) -> usize {
        if self.anchors.is_empty() {
            return self.fallback_source;
        }
        let idx = self.anchors.partition_point(|a| a.text_start <= text_byte);
        if idx == 0 {
            return self.anchors[0].source_start;
        }
        let anchor = self.anchors[idx - 1];
        anchor.source_start + (text_byte - anchor.text_start).min(anchor.len)
    }

    /// Map a Markdown source byte offset to the corresponding rendered byte offset, if covered.
    #[cfg(test)]
    pub(crate) fn text_at(&self, source_byte: usize) -> Option<usize> {
        if self.anchors.is_empty() {
            return (source_byte == self.fallback_source).then_some(0);
        }
        // First try exact containment in a mapped segment.
        for anchor in &self.anchors {
            if anchor.len > 0
                && source_byte >= anchor.source_start
                && source_byte <= anchor.source_start + anchor.len
            {
                return Some(anchor.text_start + (source_byte - anchor.source_start));
            }
        }
        // Otherwise clamp to the nearest preceding anchor's end (or first anchor start).
        let mut best: Option<usize> = None;
        for anchor in &self.anchors {
            if anchor.source_start <= source_byte {
                best = Some(anchor.text_start + anchor.len);
            } else {
                break;
            }
        }
        Some(best.unwrap_or(0))
    }
}

/// Visual style flags for a run of rendered inline text.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct MdStyle {
    pub(crate) bold: bool,
    pub(crate) italic: bool,
    pub(crate) strike: bool,
    pub(crate) subscript: bool,
    pub(crate) superscript: bool,
    pub(crate) code: bool,
    pub(crate) link: bool,
    /// Muted syntax delimiter revealed while the caret touches an inline element.
    pub(crate) syntax_marker: bool,
    /// Active IME preedit text rendered with an underline.
    pub(crate) preedit: bool,
}

impl MdStyle {
    pub(crate) const fn syntax_marker() -> Self {
        Self {
            bold: false,
            italic: false,
            strike: false,
            subscript: false,
            superscript: false,
            code: false,
            link: false,
            syntax_marker: true,
            preedit: false,
        }
    }
}

/// One styled byte range inside `MdInline::text`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MdRun {
    pub(crate) range: Range<usize>,
    pub(crate) style: MdStyle,
}

/// Styled inline text together with its bidirectional `SourceMap`.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct MdInline {
    pub(crate) text: String,
    pub(crate) runs: Vec<MdRun>,
    pub(crate) map: SourceMap,
}

impl MdInline {
    pub(crate) fn empty_at(source_byte: usize) -> Self {
        Self {
            text: String::new(),
            runs: Vec::new(),
            map: SourceMap::with_fallback(source_byte),
        }
    }

    fn push_str(&mut self, slice: &str, style: MdStyle, source_start: Option<usize>) {
        if slice.is_empty() {
            return;
        }
        let text_start = self.text.len();
        self.text.push_str(slice);
        let text_end = self.text.len();
        if let Some(src) = source_start {
            self.map.push_mapped(text_start, src, slice.len());
        } else if let Some(prev) = self.map.anchors.last() {
            self.map
                .push_point(text_start, prev.source_start + prev.len);
        } else {
            self.map.push_point(text_start, self.map.fallback_source);
        }
        self.push_run(text_start, text_end, style);
    }

    /// Push ordinary Markdown text while recognizing intraword `~sub~` and `^sup^` spans
    /// (such as `H~2~O` or `x^2^`) without interfering with `~~strikethrough~~` or whitespace.
    fn push_text_with_scripts(&mut self, slice: &str, style: MdStyle, source_start: Option<usize>) {
        if style.code
            || style.syntax_marker
            || style.preedit
            || (!slice.contains('~') && !slice.contains('^'))
        {
            self.push_str(slice, style, source_start);
            return;
        }
        let bytes = slice.as_bytes();
        let mut cursor = 0usize;
        let mut i = 0usize;
        while i < bytes.len() {
            let b = bytes[i];
            if b == b'~' || b == b'^' {
                // Skip doubled delimiters (`~~` strikethrough, `^^`).
                if i + 1 < bytes.len() && bytes[i + 1] == b {
                    i += 2;
                    continue;
                }
                let inner_start = i + 1;
                if let Some(close) = find_script_close(slice, inner_start, b) {
                    if i > cursor {
                        self.push_str(&slice[cursor..i], style, source_start.map(|s| s + cursor));
                    }
                    let mut script_style = style;
                    if b == b'~' {
                        script_style.subscript = true;
                    } else {
                        script_style.superscript = true;
                    }
                    self.push_str(
                        &slice[inner_start..close],
                        script_style,
                        source_start.map(|s| s + inner_start),
                    );
                    cursor = close + 1;
                    i = cursor;
                    continue;
                }
            }
            i += 1;
        }
        if cursor < slice.len() {
            self.push_str(&slice[cursor..], style, source_start.map(|s| s + cursor));
        }
    }

    fn push_synthetic_at(&mut self, slice: &str, style: MdStyle, source_byte: usize) {
        if slice.is_empty() {
            return;
        }
        let text_start = self.text.len();
        self.text.push_str(slice);
        let text_end = self.text.len();
        self.map.push_point(text_start, source_byte);
        self.push_run(text_start, text_end, style);
    }

    fn push_run(&mut self, text_start: usize, text_end: usize, style: MdStyle) {
        if let Some(last) = self.runs.last_mut() {
            if last.style == style && last.range.end == text_start {
                last.range.end = text_end;
                return;
            }
        }
        self.runs.push(MdRun {
            range: text_start..text_end,
            style,
        });
    }

    pub(crate) fn style_at(&self, text_byte: usize) -> MdStyle {
        let idx = self.runs.partition_point(|r| r.range.start <= text_byte);
        if idx == 0 {
            return MdStyle::default();
        }
        let run = &self.runs[idx - 1];
        if text_byte < run.range.end {
            run.style
        } else {
            MdStyle::default()
        }
    }
}

/// Column alignment in a GFM table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MdAlign {
    Left,
    Center,
    Right,
}

impl From<Alignment> for MdAlign {
    fn from(value: Alignment) -> Self {
        match value {
            Alignment::Center => Self::Center,
            Alignment::Right => Self::Right,
            Alignment::None | Alignment::Left => Self::Left,
        }
    }
}

/// Checkbox metadata for a GFM task list item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct MdTask {
    pub(crate) checked: bool,
    pub(crate) line: usize,
}

/// One item inside an ordered or unordered list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MdListItem {
    pub(crate) task: Option<MdTask>,
    pub(crate) blocks: Vec<MdBlock>,
    pub(crate) source_range: Range<usize>,
}

/// One cell in a parsed GFM table row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MdTableCell {
    pub(crate) inline: MdInline,
    /// Full source byte range of the cell's trimmed content (relative to full document).
    pub(crate) content_range: Range<usize>,
    /// Full source byte range between the enclosing `|` pipes (relative to full document).
    pub(crate) segment_range: Range<usize>,
}

/// One row (header or body) in a parsed GFM table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MdTableRow {
    pub(crate) is_header: bool,
    pub(crate) line: usize,
    pub(crate) cells: Vec<MdTableCell>,
}

/// Top-level or nested Markdown block node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum MdBlock {
    Heading {
        level: u8,
        inline: MdInline,
        source_range: Range<usize>,
    },
    Paragraph {
        inline: MdInline,
        source_range: Range<usize>,
    },
    BlockQuote {
        blocks: Vec<MdBlock>,
        source_range: Range<usize>,
    },
    List {
        start_number: Option<u64>,
        items: Vec<MdListItem>,
        source_range: Range<usize>,
    },
    CodeBlock {
        language: String,
        /// Start line index in the full Markdown source of the first code content line.
        content_start_line: usize,
        /// Number of lines inside the code block (excluding fence lines).
        content_line_count: usize,
        /// Whether this is a fenced code block (has opening/closing ``` lines).
        fenced: bool,
        source_range: Range<usize>,
    },
    Table {
        alignments: Vec<MdAlign>,
        rows: Vec<MdTableRow>,
        source_range: Range<usize>,
    },
    ThematicBreak {
        source_range: Range<usize>,
    },
    /// Standalone Base64 data-URI image rendered inline when the caret is not on its line.
    Image {
        alt: String,
        url: String,
        source_range: Range<usize>,
    },
    /// Explicit blank line (kept when the caret is on a blank line or document is empty).
    EmptyLine {
        source_byte: usize,
        line: usize,
    },
}

/// Parsed Markdown document ready for layout and interactive editing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MdDoc {
    pub(crate) blocks: Vec<MdBlock>,
}

fn cmark_options() -> Options {
    Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS
}

/// Parse Markdown `source` into structured blocks with `SourceMap` metadata.
///
/// When `active_caret` falls inside a heading, paragraph, or table cell, that
/// specific leaf is rendered with local syntax reveal (showing delimiters touched
/// by the caret) and optional inline IME `preedit`.
pub(crate) fn parse_markdown(
    source: &str,
    index: &LineIndex,
    active_caret: Option<usize>,
    preedit: Option<&str>,
) -> MdDoc {
    if source.is_empty() {
        let mut inline = MdInline::empty_at(0);
        if let Some(p) = preedit.filter(|p| !p.is_empty()) {
            let style = MdStyle {
                preedit: true,
                ..MdStyle::default()
            };
            inline.push_str(p, style, None);
            return MdDoc {
                blocks: vec![MdBlock::Paragraph {
                    inline,
                    source_range: 0..0,
                }],
            };
        }
        return MdDoc {
            blocks: vec![MdBlock::EmptyLine {
                source_byte: 0,
                line: 0,
            }],
        };
    }

    let parser = Parser::new_ext(source, cmark_options()).into_offset_iter();
    let mut builder = DocBuilder::new(source, index, active_caret, preedit);
    for (event, range) in parser {
        builder.push_event(event, range);
    }
    let parsed_blocks = builder.finish();

    // Preserve explicit blank lines outside parsed blocks (leading, between
    // blocks, and trailing) so line numbers never jump and blank lines remain
    // clickable/editable with natural vertical rhythm.
    let mut blocks = Vec::with_capacity(parsed_blocks.len() + 4);
    let mut cursor_line = 0usize;
    let total_lines = index.line_count();
    let caret_line = active_caret.map(|b| index.byte_to_pos(source, b).line);

    let push_blank_lines = |out: &mut Vec<MdBlock>, from: usize, to_exclusive: usize| {
        for line_idx in from..to_exclusive.min(total_lines) {
            let line_range = index.line_range(source, line_idx);
            if !source[line_range.clone()].trim().is_empty() {
                continue;
            }
            let is_caret_line = caret_line == Some(line_idx);
            if is_caret_line {
                if let Some(p) = preedit.filter(|p| !p.is_empty()) {
                    let caret_byte = active_caret.unwrap_or(line_range.start);
                    let mut inline = MdInline::empty_at(caret_byte);
                    inline.push_str(
                        p,
                        MdStyle {
                            preedit: true,
                            ..MdStyle::default()
                        },
                        None,
                    );
                    out.push(MdBlock::Paragraph {
                        inline,
                        source_range: caret_byte..caret_byte,
                    });
                    continue;
                }
            }
            out.push(MdBlock::EmptyLine {
                source_byte: line_range.start,
                line: line_idx,
            });
        }
    };

    for block in parsed_blocks {
        let range = block_source_range(&block);
        let start_line = index.byte_to_pos(source, range.start).line;
        let end_line = index.byte_to_pos(source, range.end).line;
        if start_line > cursor_line {
            push_blank_lines(&mut blocks, cursor_line, start_line);
        }
        blocks.push(block);
        cursor_line = cursor_line.max(end_line + 1);
    }
    if cursor_line < total_lines {
        push_blank_lines(&mut blocks, cursor_line, total_lines);
    }

    if blocks.is_empty() {
        blocks.push(MdBlock::EmptyLine {
            source_byte: 0,
            line: 0,
        });
    }

    MdDoc { blocks }
}

pub(crate) fn block_source_range(block: &MdBlock) -> Range<usize> {
    match block {
        MdBlock::Heading { source_range, .. }
        | MdBlock::Paragraph { source_range, .. }
        | MdBlock::BlockQuote { source_range, .. }
        | MdBlock::List { source_range, .. }
        | MdBlock::CodeBlock { source_range, .. }
        | MdBlock::Table { source_range, .. }
        | MdBlock::ThematicBreak { source_range }
        | MdBlock::Image { source_range, .. } => source_range.clone(),
        MdBlock::EmptyLine { source_byte, .. } => *source_byte..*source_byte,
    }
}

enum ContainerFrame {
    Root(Vec<MdBlock>),
    BlockQuote {
        blocks: Vec<MdBlock>,
        range: Range<usize>,
    },
    List {
        start_number: Option<u64>,
        items: Vec<MdListItem>,
        range: Range<usize>,
    },
    ListItem {
        task: Option<MdTask>,
        blocks: Vec<MdBlock>,
        pending_inline: Option<(MdInline, Range<usize>)>,
        range: Range<usize>,
    },
    Heading {
        level: u8,
        inline: MdInline,
        range: Range<usize>,
    },
    Paragraph {
        inline: MdInline,
        range: Range<usize>,
    },
    CodeBlock {
        language: String,
        fenced: bool,
        range: Range<usize>,
    },
    HtmlBlock {
        inline: MdInline,
        range: Range<usize>,
    },
    Table {
        alignments: Vec<MdAlign>,
        range: Range<usize>,
    },
}

#[derive(Debug, Default, Clone, Copy)]
struct StyleDepth {
    bold: u16,
    italic: u16,
    strike: u16,
    subscript: u16,
    superscript: u16,
    link: u16,
}

impl StyleDepth {
    fn style(self) -> MdStyle {
        MdStyle {
            bold: self.bold > 0,
            italic: self.italic > 0,
            strike: self.strike > 0,
            subscript: self.subscript > 0,
            superscript: self.superscript > 0,
            code: false,
            link: self.link > 0,
            syntax_marker: false,
            preedit: false,
        }
    }
}

struct DocBuilder<'a> {
    source: &'a str,
    index: &'a LineIndex,
    active_caret: Option<usize>,
    preedit: Option<&'a str>,
    stack: Vec<ContainerFrame>,
    depth: StyleDepth,
    in_table_depth: usize,
}

impl<'a> DocBuilder<'a> {
    fn new(
        source: &'a str,
        index: &'a LineIndex,
        active_caret: Option<usize>,
        preedit: Option<&'a str>,
    ) -> Self {
        Self {
            source,
            index,
            active_caret,
            preedit,
            stack: vec![ContainerFrame::Root(Vec::new())],
            depth: StyleDepth::default(),
            in_table_depth: 0,
        }
    }

    fn finish(mut self) -> Vec<MdBlock> {
        match self.stack.drain(..).next() {
            Some(ContainerFrame::Root(blocks)) => blocks,
            _ => Vec::new(),
        }
    }

    fn push_block(&mut self, block: MdBlock) {
        for frame in self.stack.iter_mut().rev() {
            match frame {
                ContainerFrame::Root(blocks)
                | ContainerFrame::BlockQuote { blocks, .. }
                | ContainerFrame::ListItem { blocks, .. } => {
                    blocks.push(block);
                    return;
                }
                _ => {}
            }
        }
    }

    fn extend_list_item_inline_range(&mut self, event_range: &Range<usize>) {
        if let Some(ContainerFrame::ListItem { pending_inline, .. }) = self.stack.last_mut() {
            match pending_inline {
                Some((_, span)) => {
                    span.start = span.start.min(event_range.start);
                    span.end = span.end.max(event_range.end);
                }
                None => {
                    *pending_inline = Some((
                        MdInline::empty_at(event_range.start),
                        event_range.start..event_range.end,
                    ));
                }
            }
        }
    }

    fn current_inline_mut(&mut self, event_range: &Range<usize>) -> Option<&mut MdInline> {
        match self.stack.last_mut()? {
            ContainerFrame::Heading { inline, .. }
            | ContainerFrame::Paragraph { inline, .. }
            | ContainerFrame::HtmlBlock { inline, .. } => Some(inline),
            ContainerFrame::ListItem { pending_inline, .. } => {
                let entry = pending_inline.get_or_insert_with(|| {
                    (
                        MdInline::empty_at(event_range.start),
                        event_range.start..event_range.end,
                    )
                });
                entry.1.start = entry.1.start.min(event_range.start);
                entry.1.end = entry.1.end.max(event_range.end);
                Some(&mut entry.0)
            }
            _ => None,
        }
    }

    fn flush_list_item_inline(&mut self) {
        let taken = match self.stack.last_mut() {
            Some(ContainerFrame::ListItem { pending_inline, .. }) => pending_inline.take(),
            _ => None,
        };
        if let Some((inline, range)) = taken {
            let trimmed = trim_trailing_newline(self.source, range);
            let inline = self.maybe_reveal_block_inline(inline, trimmed.clone());
            if let Some(ContainerFrame::ListItem { blocks, .. }) = self.stack.last_mut() {
                blocks.push(MdBlock::Paragraph {
                    inline,
                    source_range: trimmed,
                });
            }
        }
    }

    fn maybe_reveal_block_inline(&self, parsed: MdInline, range: Range<usize>) -> MdInline {
        let Some(caret) = self.active_caret else {
            return parsed;
        };
        if caret < range.start || caret > range.end {
            return parsed;
        }
        reveal_inline(self.source, range, caret, self.preedit).unwrap_or(parsed)
    }

    fn push_event(&mut self, event: Event<'_>, range: Range<usize>) {
        // Inside a GFM table, we build rows directly from the raw source lines when
        // the table ends so cell byte ranges and empty cells stay 100% exact.
        if self.in_table_depth > 0 {
            if let Event::End(TagEnd::Table) = event {
                self.in_table_depth -= 1;
                if self.in_table_depth == 0 {
                    if let Some(ContainerFrame::Table { alignments, range }) = self.stack.pop() {
                        let table = self.build_table(alignments, range);
                        self.push_block(table);
                    }
                }
            }
            return;
        }

        match event {
            Event::Start(Tag::Heading { level, .. }) => {
                self.flush_list_item_inline();
                let lvl = match level {
                    HeadingLevel::H1 => 1,
                    HeadingLevel::H2 => 2,
                    HeadingLevel::H3 => 3,
                    HeadingLevel::H4 => 4,
                    HeadingLevel::H5 => 5,
                    HeadingLevel::H6 => 6,
                };
                self.stack.push(ContainerFrame::Heading {
                    level: lvl,
                    inline: MdInline::empty_at(range.start),
                    range,
                });
            }
            Event::End(TagEnd::Heading(_)) => {
                if let Some(ContainerFrame::Heading {
                    level,
                    inline,
                    range,
                }) = self.stack.pop()
                {
                    let trimmed_range = trim_trailing_newline(self.source, range);
                    let inline = self.maybe_reveal_block_inline(inline, trimmed_range.clone());
                    self.push_block(MdBlock::Heading {
                        level,
                        inline,
                        source_range: trimmed_range,
                    });
                }
            }
            Event::Start(Tag::Paragraph) => {
                self.flush_list_item_inline();
                self.stack.push(ContainerFrame::Paragraph {
                    inline: MdInline::empty_at(range.start),
                    range,
                });
            }
            Event::End(TagEnd::Paragraph) => {
                if let Some(ContainerFrame::Paragraph { inline, range }) = self.stack.pop() {
                    let trimmed_range = trim_trailing_newline(self.source, range);
                    let caret_inside = self
                        .active_caret
                        .is_some_and(|c| c >= trimmed_range.start && c <= trimmed_range.end);
                    if !caret_inside {
                        if let Some((alt, url)) =
                            extract_standalone_data_image(&self.source[trimmed_range.clone()])
                        {
                            self.push_block(MdBlock::Image {
                                alt,
                                url,
                                source_range: trimmed_range,
                            });
                            return;
                        }
                    }
                    let inline = self.maybe_reveal_block_inline(inline, trimmed_range.clone());
                    self.push_block(MdBlock::Paragraph {
                        inline,
                        source_range: trimmed_range,
                    });
                }
            }
            Event::Start(Tag::BlockQuote(_)) => {
                self.flush_list_item_inline();
                self.stack.push(ContainerFrame::BlockQuote {
                    blocks: Vec::new(),
                    range,
                });
            }
            Event::End(TagEnd::BlockQuote(_)) => {
                if let Some(ContainerFrame::BlockQuote { blocks, range }) = self.stack.pop() {
                    self.push_block(MdBlock::BlockQuote {
                        blocks,
                        source_range: trim_trailing_newline(self.source, range),
                    });
                }
            }
            Event::Start(Tag::List(start_number)) => {
                self.flush_list_item_inline();
                self.stack.push(ContainerFrame::List {
                    start_number,
                    items: Vec::new(),
                    range,
                });
            }
            Event::End(TagEnd::List(_)) => {
                if let Some(ContainerFrame::List {
                    start_number,
                    items,
                    range,
                }) = self.stack.pop()
                {
                    self.push_block(MdBlock::List {
                        start_number,
                        items,
                        source_range: trim_trailing_newline(self.source, range),
                    });
                }
            }
            Event::Start(Tag::Item) => {
                self.stack.push(ContainerFrame::ListItem {
                    task: None,
                    blocks: Vec::new(),
                    pending_inline: None,
                    range,
                });
            }
            Event::End(TagEnd::Item) => {
                self.flush_list_item_inline();
                if let Some(ContainerFrame::ListItem {
                    task,
                    blocks,
                    range,
                    ..
                }) = self.stack.pop()
                {
                    if let Some(ContainerFrame::List { items, .. }) = self.stack.last_mut() {
                        items.push(MdListItem {
                            task,
                            blocks,
                            source_range: trim_trailing_newline(self.source, range),
                        });
                    }
                }
            }
            Event::TaskListMarker(checked) => {
                let line = self.index.byte_to_pos(self.source, range.start).line;
                // Loose lists emit `Start(Item) -> Start(Paragraph) -> TaskListMarker`,
                // so walk up to the nearest enclosing `ListItem` without crossing a `List`.
                for frame in self.stack.iter_mut().rev() {
                    match frame {
                        ContainerFrame::ListItem { task, .. } => {
                            *task = Some(MdTask { checked, line });
                            break;
                        }
                        ContainerFrame::List { .. } => break,
                        _ => {}
                    }
                }
            }
            Event::Start(Tag::CodeBlock(kind)) => {
                self.flush_list_item_inline();
                let (language, fenced) = match kind {
                    CodeBlockKind::Fenced(info) => {
                        let lang = info
                            .split_whitespace()
                            .next()
                            .unwrap_or("")
                            .trim()
                            .to_ascii_lowercase();
                        (lang, true)
                    }
                    CodeBlockKind::Indented => (String::new(), false),
                };
                self.stack.push(ContainerFrame::CodeBlock {
                    language,
                    fenced,
                    range,
                });
            }
            Event::End(TagEnd::CodeBlock) => {
                if let Some(ContainerFrame::CodeBlock {
                    language,
                    fenced,
                    range,
                }) = self.stack.pop()
                {
                    let trimmed = trim_trailing_newline(self.source, range);
                    let start_line = self.index.byte_to_pos(self.source, trimmed.start).line;
                    let end_line = self.index.byte_to_pos(self.source, trimmed.end).line;
                    let (content_start_line, content_line_count) = if fenced {
                        let content_start = (start_line + 1).min(self.index.line_count());
                        let last_line_text =
                            &self.source[self.index.line_range(self.source, end_line)];
                        let last_trimmed =
                            &last_line_text[strip_blockquote_prefix_len(last_line_text)..];
                        let has_closing_fence = end_line > start_line
                            && (last_trimmed.starts_with("```") || last_trimmed.starts_with("~~~"));
                        let content_end_exclusive = if has_closing_fence {
                            end_line
                        } else {
                            end_line + 1
                        };
                        (
                            content_start,
                            content_end_exclusive.saturating_sub(content_start),
                        )
                    } else {
                        (start_line, end_line.saturating_sub(start_line) + 1)
                    };
                    self.push_block(MdBlock::CodeBlock {
                        language,
                        content_start_line,
                        content_line_count,
                        fenced,
                        source_range: trimmed,
                    });
                }
            }
            Event::Start(Tag::HtmlBlock) => {
                self.flush_list_item_inline();
                self.stack.push(ContainerFrame::HtmlBlock {
                    inline: MdInline::empty_at(range.start),
                    range,
                });
            }
            Event::End(TagEnd::HtmlBlock) => {
                if let Some(ContainerFrame::HtmlBlock { inline, range }) = self.stack.pop() {
                    let trimmed = trim_trailing_newline(self.source, range);
                    self.push_block(MdBlock::Paragraph {
                        inline,
                        source_range: trimmed,
                    });
                }
            }
            Event::Start(Tag::Table(alignments)) => {
                self.flush_list_item_inline();
                self.in_table_depth = 1;
                self.stack.push(ContainerFrame::Table {
                    alignments: alignments.into_iter().map(MdAlign::from).collect(),
                    range,
                });
            }
            Event::Rule => {
                self.flush_list_item_inline();
                self.push_block(MdBlock::ThematicBreak {
                    source_range: trim_trailing_newline(self.source, range),
                });
            }
            Event::Start(Tag::Strong) => {
                self.extend_list_item_inline_range(&range);
                self.depth.bold = self.depth.bold.saturating_add(1);
            }
            Event::End(TagEnd::Strong) => self.depth.bold = self.depth.bold.saturating_sub(1),
            Event::Start(Tag::Emphasis) => {
                self.extend_list_item_inline_range(&range);
                self.depth.italic = self.depth.italic.saturating_add(1);
            }
            Event::End(TagEnd::Emphasis) => self.depth.italic = self.depth.italic.saturating_sub(1),
            Event::Start(Tag::Strikethrough) => {
                self.extend_list_item_inline_range(&range);
                self.depth.strike = self.depth.strike.saturating_add(1);
            }
            Event::End(TagEnd::Strikethrough) => {
                self.depth.strike = self.depth.strike.saturating_sub(1);
            }
            Event::Start(Tag::Subscript) => {
                self.extend_list_item_inline_range(&range);
                self.depth.subscript = self.depth.subscript.saturating_add(1);
            }
            Event::End(TagEnd::Subscript) => {
                self.depth.subscript = self.depth.subscript.saturating_sub(1);
            }
            Event::Start(Tag::Superscript) => {
                self.extend_list_item_inline_range(&range);
                self.depth.superscript = self.depth.superscript.saturating_add(1);
            }
            Event::End(TagEnd::Superscript) => {
                self.depth.superscript = self.depth.superscript.saturating_sub(1);
            }
            Event::Start(Tag::Link { .. } | Tag::Image { .. }) => {
                self.extend_list_item_inline_range(&range);
                self.depth.link = self.depth.link.saturating_add(1);
            }
            Event::End(TagEnd::Link | TagEnd::Image) => {
                self.depth.link = self.depth.link.saturating_sub(1);
            }
            Event::Code(code) => {
                let mut code_style = self.depth.style();
                code_style.code = true;
                let inner = find_code_inner_range(self.source, range.clone());
                let mapped_start = inner
                    .as_ref()
                    .filter(|r| self.source.get((*r).clone()) == Some(code.as_ref()))
                    .map(|r| r.start);
                if let Some(inline) = self.current_inline_mut(&range) {
                    if let Some(start) = mapped_start {
                        inline.push_str(code.as_ref(), code_style, Some(start));
                    } else {
                        inline.push_synthetic_at(
                            code.as_ref(),
                            code_style,
                            inner.map_or(range.start, |r| r.start),
                        );
                    }
                }
            }
            Event::Text(text) => {
                if matches!(self.stack.last(), Some(ContainerFrame::CodeBlock { .. })) {
                    return;
                }
                let style = self.depth.style();
                let exact_src =
                    (self.source.get(range.clone()) == Some(text.as_ref())).then_some(range.start);
                if let Some(inline) = self.current_inline_mut(&range) {
                    if let Some(src) = exact_src {
                        if !style.code && text.contains(':') {
                            for (piece, rel_start, rel_end) in
                                super::emoji::expand_shortcodes(text.as_ref())
                            {
                                let abs_start = src + rel_start;
                                if text.get(rel_start..rel_end) == Some(piece) {
                                    inline.push_text_with_scripts(piece, style, Some(abs_start));
                                } else {
                                    inline.push_synthetic_at(piece, style, abs_start);
                                }
                            }
                        } else {
                            inline.push_text_with_scripts(text.as_ref(), style, Some(src));
                        }
                    } else {
                        inline.push_synthetic_at(text.as_ref(), style, range.start);
                    }
                }
            }
            Event::SoftBreak => {
                let style = self.depth.style();
                if let Some(inline) = self.current_inline_mut(&range) {
                    inline.push_str("\n", style, Some(range.start));
                }
            }
            Event::HardBreak => {
                let style = self.depth.style();
                if let Some(inline) = self.current_inline_mut(&range) {
                    inline.push_str("\n", style, Some(range.start));
                }
            }
            Event::Html(html) | Event::InlineHtml(html) => {
                let style = self.depth.style();
                let trimmed = html.trim_end_matches(['\n', '\r']);
                let exact =
                    self.source.get(range.start..range.start + trimmed.len()) == Some(trimmed);
                if let Some(inline) = self.current_inline_mut(&range) {
                    if exact {
                        inline.push_str(trimmed, style, Some(range.start));
                    } else {
                        inline.push_synthetic_at(trimmed, style, range.start);
                    }
                }
            }
            _ => {}
        }
    }

    fn build_table(&self, alignments: Vec<MdAlign>, range: Range<usize>) -> MdBlock {
        let trimmed = trim_trailing_newline(self.source, range);
        let start_line = self.index.byte_to_pos(self.source, trimmed.start).line;
        let end_line = self.index.byte_to_pos(self.source, trimmed.end).line;
        let col_count = alignments.len().max(1);
        let mut rows = Vec::new();

        for (row_offset, line_idx) in (start_line..=end_line).enumerate() {
            // Row offset 1 is always the GFM delimiter row (`| --- | --- |`).
            if row_offset == 1 {
                continue;
            }
            let line_range = self.index.line_range(self.source, line_idx);
            let line_str = &self.source[line_range.clone()];
            let parsed_cells = parse_table_row_cells(line_str);
            let mut cells = Vec::with_capacity(col_count);

            for col_idx in 0..col_count {
                if let Some(span) = parsed_cells.get(col_idx) {
                    let content_range = (line_range.start + span.content.start)
                        ..(line_range.start + span.content.end);
                    let segment_range = (line_range.start + span.segment.start)
                        ..(line_range.start + span.segment.end);
                    let inline =
                        self.parse_cell_inline(content_range.clone(), segment_range.clone());
                    cells.push(MdTableCell {
                        inline,
                        content_range,
                        segment_range,
                    });
                } else {
                    let fallback = line_range.end;
                    cells.push(MdTableCell {
                        inline: MdInline::empty_at(fallback),
                        content_range: fallback..fallback,
                        segment_range: fallback..fallback,
                    });
                }
            }

            rows.push(MdTableRow {
                is_header: row_offset == 0,
                line: line_idx,
                cells,
            });
        }

        MdBlock::Table {
            alignments,
            rows,
            source_range: trimmed,
        }
    }

    fn parse_cell_inline(
        &self,
        content_range: Range<usize>,
        segment_range: Range<usize>,
    ) -> MdInline {
        let active_in_cell = self
            .active_caret
            .filter(|&c| c >= segment_range.start && c <= segment_range.end);
        if content_range.is_empty() {
            let mut inline = MdInline::empty_at(content_range.start);
            if active_in_cell.is_some() {
                if let Some(p) = self.preedit.filter(|p| !p.is_empty()) {
                    inline.push_str(
                        p,
                        MdStyle {
                            preedit: true,
                            ..MdStyle::default()
                        },
                        None,
                    );
                }
            }
            return inline;
        }
        if let Some(caret) = active_in_cell {
            if let Some(revealed) =
                reveal_inline(self.source, content_range.clone(), caret, self.preedit)
            {
                return revealed;
            }
        }
        parse_inline_slice(self.source, content_range)
    }
}

fn extract_standalone_data_image(raw: &str) -> Option<(String, String)> {
    let trimmed = raw.trim();
    let rest = trimmed.strip_prefix("![")?;
    let close_bracket = rest.find("](")?;
    let alt = rest[..close_bracket].to_owned();
    let after = &rest[close_bracket + 2..];
    let inner = after.strip_suffix(')')?.trim();
    let url = inner.split_whitespace().next().unwrap_or("");
    let url = url
        .strip_prefix('<')
        .and_then(|u| u.strip_suffix('>'))
        .unwrap_or(url);
    if !super::image::is_data_image_uri(url) {
        return None;
    }
    Some((alt, url.to_owned()))
}

fn trim_trailing_newline(source: &str, mut range: Range<usize>) -> Range<usize> {
    while range.end > range.start && matches!(source.as_bytes()[range.end - 1], b'\n' | b'\r') {
        range.end -= 1;
    }
    range
}

fn find_code_inner_range(source: &str, range: Range<usize>) -> Option<Range<usize>> {
    let raw = source.get(range.clone())?;
    let open_ticks = raw.bytes().take_while(|&b| b == b'`').count();
    let close_ticks = raw.bytes().rev().take_while(|&b| b == b'`').count();
    if open_ticks == 0 || open_ticks + close_ticks > raw.len() {
        return None;
    }
    let mut inner_start = open_ticks;
    let mut inner_end = raw.len() - close_ticks;
    // CommonMark strips one leading and one trailing space if both are present and inner is not all spaces.
    if inner_end > inner_start + 1
        && raw.as_bytes()[inner_start] == b' '
        && raw.as_bytes()[inner_end - 1] == b' '
        && raw[inner_start..inner_end].bytes().any(|b| b != b' ')
    {
        inner_start += 1;
        inner_end -= 1;
    }
    Some((range.start + inner_start)..(range.start + inner_end))
}

/// Parse an inline-only slice (such as a table cell) into styled runs with `SourceMap`.
pub(crate) fn parse_inline_slice(source: &str, range: Range<usize>) -> MdInline {
    let slice = &source[range.clone()];
    let mut inline = MdInline::empty_at(range.start);
    let mut depth = StyleDepth::default();
    for (event, rel) in Parser::new_ext(slice, cmark_options()).into_offset_iter() {
        let abs = (range.start + rel.start)..(range.start + rel.end);
        match event {
            Event::Start(Tag::Strong) => depth.bold = depth.bold.saturating_add(1),
            Event::End(TagEnd::Strong) => depth.bold = depth.bold.saturating_sub(1),
            Event::Start(Tag::Emphasis) => depth.italic = depth.italic.saturating_add(1),
            Event::End(TagEnd::Emphasis) => depth.italic = depth.italic.saturating_sub(1),
            Event::Start(Tag::Strikethrough) => depth.strike = depth.strike.saturating_add(1),
            Event::End(TagEnd::Strikethrough) => depth.strike = depth.strike.saturating_sub(1),
            Event::Start(Tag::Subscript) => depth.subscript = depth.subscript.saturating_add(1),
            Event::End(TagEnd::Subscript) => depth.subscript = depth.subscript.saturating_sub(1),
            Event::Start(Tag::Superscript) => {
                depth.superscript = depth.superscript.saturating_add(1);
            }
            Event::End(TagEnd::Superscript) => {
                depth.superscript = depth.superscript.saturating_sub(1);
            }
            Event::Start(Tag::Link { .. } | Tag::Image { .. }) => {
                depth.link = depth.link.saturating_add(1);
            }
            Event::End(TagEnd::Link | TagEnd::Image) => {
                depth.link = depth.link.saturating_sub(1);
            }
            Event::Code(code) => {
                let mut cs = depth.style();
                cs.code = true;
                let inner = find_code_inner_range(source, abs.clone());
                let mapped = inner
                    .as_ref()
                    .filter(|r| source.get((*r).clone()) == Some(code.as_ref()))
                    .map(|r| r.start);
                if let Some(start) = mapped {
                    inline.push_str(code.as_ref(), cs, Some(start));
                } else {
                    inline.push_synthetic_at(
                        code.as_ref(),
                        cs,
                        inner.map_or(abs.start, |r| r.start),
                    );
                }
            }
            Event::Text(text) => {
                let style = depth.style();
                if source.get(abs.clone()) == Some(text.as_ref()) {
                    if !style.code && text.contains(':') {
                        for (piece, rel_start, rel_end) in
                            super::emoji::expand_shortcodes(text.as_ref())
                        {
                            let piece_start = abs.start + rel_start;
                            if text.get(rel_start..rel_end) == Some(piece) {
                                inline.push_text_with_scripts(piece, style, Some(piece_start));
                            } else {
                                inline.push_synthetic_at(piece, style, piece_start);
                            }
                        }
                    } else {
                        inline.push_text_with_scripts(text.as_ref(), style, Some(abs.start));
                    }
                } else {
                    inline.push_synthetic_at(text.as_ref(), style, abs.start);
                }
            }
            Event::Html(html) | Event::InlineHtml(html) => {
                let style = depth.style();
                if source.get(abs.clone()) == Some(html.as_ref()) {
                    inline.push_str(html.as_ref(), style, Some(abs.start));
                } else {
                    inline.push_synthetic_at(html.as_ref(), style, abs.start);
                }
            }
            Event::SoftBreak | Event::HardBreak => {
                inline.push_str(" ", depth.style(), Some(abs.start));
            }
            _ => {}
        }
    }
    inline
}

#[derive(Debug, Clone)]
struct InlineElementSpan {
    /// Full Markdown source span including delimiters (relative to `plain`).
    outer: Range<usize>,
}

/// Strip blockquote continuation `> ` markers on lines after line 0, returning
/// the cleaned text and a per-byte mapping back to offsets in `slice`.
fn strip_blockquote_continuations(slice: &str) -> (String, Vec<usize>) {
    if !slice.contains('\n') || !slice.contains('>') {
        return (slice.to_owned(), (0..=slice.len()).collect());
    }
    let mut plain = String::with_capacity(slice.len());
    let mut map = Vec::with_capacity(slice.len() + 1);
    let bytes = slice.as_bytes();
    let mut i = 0;
    let mut line_idx = 0usize;
    while i < bytes.len() {
        if line_idx > 0 {
            let line_rest = &slice[i..];
            let skip = strip_blockquote_prefix_len(line_rest);
            if skip > 0 && line_rest.trim_start().starts_with('>') {
                i += skip;
            }
        }
        let line_end = bytes[i..]
            .iter()
            .position(|&b| b == b'\n')
            .map_or(bytes.len(), |off| i + off + 1);
        for b_idx in i..line_end {
            map.push(b_idx);
        }
        plain.push_str(&slice[i..line_end]);
        i = line_end;
        line_idx += 1;
    }
    map.push(bytes.len());
    (plain, map)
}

/// Render an active heading, paragraph, or table cell with cursor-aware local syntax reveal.
///
/// All styled runs keep their typography (bold/italic/code/link); syntax delimiters
/// (`# `, `**`, `*`, `~~`, `` ` ``, `[](url)`, `![alt](url)`, escapes) are revealed in
/// muted color ONLY when `caret_byte` touches that element's outer range. Optional
/// `preedit` is injected directly at `caret_byte` with an underline style.
pub(crate) fn reveal_inline(
    source: &str,
    range: Range<usize>,
    caret_byte: usize,
    preedit: Option<&str>,
) -> Option<MdInline> {
    let raw_slice = source.get(range.clone())?;
    if raw_slice.is_empty() {
        return None;
    }
    let raw_rel_caret = floor_char_boundary(
        raw_slice,
        caret_byte.saturating_sub(range.start).min(raw_slice.len()),
    );
    let (plain_owned, plain_to_raw) = strip_blockquote_continuations(raw_slice);
    let slice = plain_owned.as_str();
    let rel_caret = floor_char_boundary(
        slice,
        plain_to_raw
            .partition_point(|&raw_off| raw_off < raw_rel_caret)
            .min(slice.len()),
    );
    let preedit = preedit.filter(|p| !p.is_empty());

    let heading_prefix_len = detect_heading_prefix_len(slice);
    let reveal_heading_prefix = heading_prefix_len > 0 && rel_caret <= heading_prefix_len;

    let mut spans: Vec<InlineElementSpan> = Vec::new();
    let mut open_stack: Vec<usize> = Vec::new();
    let mut text_segments: Vec<(Range<usize>, MdStyle)> = Vec::new();
    let mut transformed: Vec<(Range<usize>, String, MdStyle)> = Vec::new();
    let mut depth = StyleDepth::default();

    for (event, rel) in Parser::new_ext(slice, cmark_options()).into_offset_iter() {
        match event {
            Event::Start(Tag::Strong) => {
                depth.bold = depth.bold.saturating_add(1);
                open_stack.push(rel.start);
            }
            Event::End(TagEnd::Strong) => {
                depth.bold = depth.bold.saturating_sub(1);
                if let Some(start) = open_stack.pop() {
                    spans.push(InlineElementSpan {
                        outer: start..rel.end,
                    });
                }
            }
            Event::Start(Tag::Emphasis) => {
                depth.italic = depth.italic.saturating_add(1);
                open_stack.push(rel.start);
            }
            Event::End(TagEnd::Emphasis) => {
                depth.italic = depth.italic.saturating_sub(1);
                if let Some(start) = open_stack.pop() {
                    spans.push(InlineElementSpan {
                        outer: start..rel.end,
                    });
                }
            }
            Event::Start(Tag::Strikethrough) => {
                depth.strike = depth.strike.saturating_add(1);
                open_stack.push(rel.start);
            }
            Event::End(TagEnd::Strikethrough) => {
                depth.strike = depth.strike.saturating_sub(1);
                if let Some(start) = open_stack.pop() {
                    spans.push(InlineElementSpan {
                        outer: start..rel.end,
                    });
                }
            }
            Event::Start(Tag::Subscript) => {
                depth.subscript = depth.subscript.saturating_add(1);
                open_stack.push(rel.start);
            }
            Event::End(TagEnd::Subscript) => {
                depth.subscript = depth.subscript.saturating_sub(1);
                if let Some(start) = open_stack.pop() {
                    spans.push(InlineElementSpan {
                        outer: start..rel.end,
                    });
                }
            }
            Event::Start(Tag::Superscript) => {
                depth.superscript = depth.superscript.saturating_add(1);
                open_stack.push(rel.start);
            }
            Event::End(TagEnd::Superscript) => {
                depth.superscript = depth.superscript.saturating_sub(1);
                if let Some(start) = open_stack.pop() {
                    spans.push(InlineElementSpan {
                        outer: start..rel.end,
                    });
                }
            }
            Event::Start(Tag::Link { .. } | Tag::Image { .. }) => {
                depth.link = depth.link.saturating_add(1);
                open_stack.push(rel.start);
            }
            Event::End(TagEnd::Link | TagEnd::Image) => {
                depth.link = depth.link.saturating_sub(1);
                if let Some(start) = open_stack.pop() {
                    spans.push(InlineElementSpan {
                        outer: start..rel.end,
                    });
                }
            }
            Event::Code(_) => {
                spans.push(InlineElementSpan { outer: rel.clone() });
                let mut cs = depth.style();
                cs.code = true;
                if let Some(inner) = find_code_inner_range(slice, rel) {
                    text_segments.push((inner, cs));
                }
            }
            Event::Text(text) => {
                let st = depth.style();
                if slice.get(rel.clone()) == Some(text.as_ref()) {
                    if !st.code && text.contains(':') {
                        for (piece, local_start, local_end) in
                            super::emoji::expand_shortcodes(text.as_ref())
                        {
                            let seg_range = (rel.start + local_start)..(rel.start + local_end);
                            if text.get(local_start..local_end) == Some(piece) {
                                text_segments.push((seg_range, st));
                            } else {
                                transformed.push((seg_range, piece.to_owned(), st));
                            }
                        }
                    } else {
                        text_segments.push((rel, st));
                    }
                } else {
                    // Escapes (`\*`, `\\`, `\|`) and HTML entities (`&amp;`):
                    // reveal raw bytes when caret touches them, otherwise show rendered text.
                    transformed.push((rel, text.into_string(), st));
                }
            }
            Event::Html(html) | Event::InlineHtml(html) => {
                let st = depth.style();
                if slice.get(rel.clone()) == Some(html.as_ref()) {
                    text_segments.push((rel, st));
                } else {
                    transformed.push((rel, html.into_string(), st));
                }
            }
            Event::SoftBreak => {
                text_segments.push((rel, depth.style()));
            }
            Event::HardBreak => {
                // Only keep the newline visible by default; reveal `\` / trailing spaces if touched.
                if rel.end > rel.start && slice.as_bytes()[rel.end - 1] == b'\n' {
                    spans.push(InlineElementSpan { outer: rel.clone() });
                    text_segments.push(((rel.end - 1)..rel.end, depth.style()));
                } else {
                    text_segments.push((rel, depth.style()));
                }
            }
            _ => {}
        }
    }

    let len = slice.len();
    let mut visible = vec![false; len];
    let mut styles = vec![MdStyle::default(); len];

    for (seg, style) in &text_segments {
        for idx in seg.start..seg.end.min(len) {
            visible[idx] = true;
            styles[idx] = *style;
        }
    }

    if reveal_heading_prefix {
        for idx in 0..heading_prefix_len.min(len) {
            visible[idx] = true;
            styles[idx] = MdStyle::syntax_marker();
        }
    }

    // Transformed spans (escapes / entities): if caret touches them, reveal raw source bytes;
    // otherwise remember them so the emit loop outputs the unescaped character.
    let mut untouched_transformed: Vec<(Range<usize>, String, MdStyle)> = Vec::new();
    for (seg, rendered, style) in transformed {
        let touched = rel_caret >= seg.start && rel_caret <= seg.end;
        if touched {
            for idx in seg.start..seg.end.min(len) {
                visible[idx] = true;
                styles[idx] = style;
            }
        } else {
            untouched_transformed.push((seg, rendered, style));
        }
    }
    untouched_transformed.sort_by_key(|(r, _, _)| r.start);

    for span in &spans {
        let touched = rel_caret >= span.outer.start && rel_caret <= span.outer.end;
        if !touched {
            continue;
        }
        for idx in span.outer.start..span.outer.end.min(len) {
            if !visible[idx] {
                visible[idx] = true;
                styles[idx] = MdStyle::syntax_marker();
            }
        }
    }

    let mut out = MdInline::empty_at(range.start);
    let mut preedit_emitted = false;
    let mut tr_idx = 0usize;
    let mut i = 0;

    let emit_preedit = |out: &mut MdInline, emitted: &mut bool| {
        if !*emitted {
            if let Some(p) = preedit {
                out.push_synthetic_at(
                    p,
                    MdStyle {
                        preedit: true,
                        ..MdStyle::default()
                    },
                    range.start + raw_rel_caret,
                );
            }
            *emitted = true;
        }
    };

    while i < len {
        if i == rel_caret {
            emit_preedit(&mut out, &mut preedit_emitted);
        }
        if let Some((seg, rendered, st)) = untouched_transformed.get(tr_idx) {
            if i == seg.start {
                let raw_src = range.start + plain_to_raw[i];
                out.push_synthetic_at(rendered, *st, raw_src);
                i = seg.end.max(i + 1);
                tr_idx += 1;
                continue;
            } else if i > seg.start {
                tr_idx += 1;
                continue;
            }
        }
        let ch = slice[i..].chars().next()?;
        let ch_len = ch.len_utf8();
        if visible[i] {
            let st = styles[i];
            if ch == '\r' && slice.as_bytes().get(i + 1) == Some(&b'\n') {
                i += 1;
                continue;
            }
            let raw_src = range.start + plain_to_raw[i];
            out.push_str(&slice[i..i + ch_len], st, Some(raw_src));
        }
        i += ch_len;
    }

    if rel_caret >= len {
        emit_preedit(&mut out, &mut preedit_emitted);
    }

    Some(out)
}

fn find_script_close(slice: &str, inner_start: usize, delim: u8) -> Option<usize> {
    let bytes = slice.as_bytes();
    if inner_start >= bytes.len() {
        return None;
    }
    let mut j = inner_start;
    while j < bytes.len() {
        let ch = bytes[j];
        if ch.is_ascii_whitespace() {
            return None;
        }
        if ch == delim {
            if j == inner_start {
                return None;
            }
            if j + 1 < bytes.len() && bytes[j + 1] == delim {
                return None;
            }
            let inner = &slice[inner_start..j];
            if inner.chars().any(char::is_whitespace) {
                return None;
            }
            return Some(j);
        }
        j += 1;
    }
    None
}

fn detect_heading_prefix_len(slice: &str) -> usize {
    let lead = slice.bytes().take_while(|&b| b == b' ').count().min(3);
    let rest = &slice[lead..];
    let hashes = rest.bytes().take_while(|&b| b == b'#').count();
    if hashes == 0 || hashes > 6 {
        return 0;
    }
    let after_hashes = &rest[hashes..];
    if after_hashes.is_empty() {
        return lead + hashes;
    }
    let ws = after_hashes
        .bytes()
        .take_while(|&b| matches!(b, b' ' | b'\t'))
        .count();
    if ws > 0 {
        lead + hashes + ws
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_intraword_subscripts_and_superscripts() {
        let src = "Water is H~2~O and area is x^2^.";
        let idx = LineIndex::new(src);
        let doc = parse_markdown(src, &idx, None, None);
        let MdBlock::Paragraph { inline, .. } = &doc.blocks[0] else {
            panic!("expected paragraph");
        };
        assert_eq!(inline.text, "Water is H2O and area is x2.");
        assert!(inline
            .runs
            .iter()
            .any(|run| run.style.subscript && &inline.text[run.range.clone()] == "2"));
        assert!(inline
            .runs
            .iter()
            .any(|run| run.style.superscript && &inline.text[run.range.clone()] == "2"));
    }

    #[test]
    fn line_index_roundtrips_multibyte_positions() {
        let src = "# 标题\nhello 世界\n";
        let idx = LineIndex::new(src);
        assert_eq!(idx.line_count(), 3);
        let byte = idx.pos_to_byte(src, TextPosition::new(1, 7));
        assert_eq!(&src[byte..], "界\n");
        assert_eq!(idx.byte_to_pos(src, byte), TextPosition::new(1, 7));
    }

    #[test]
    fn parses_headings_lists_tasks_tables_and_code_blocks() {
        let md = "\
# Title

Hello **bold** and `code`.

- [x] Done
- [ ] Todo

| Col A | Col B |
| :--- | ---: |
| 1 |  |

```rust
let x = 1;
```
";
        let idx = LineIndex::new(md);
        let doc = parse_markdown(md, &idx, None, None);
        // Blank lines between blocks are preserved so rendered line numbers stay continuous.
        assert!(doc
            .blocks
            .iter()
            .any(|b| matches!(b, MdBlock::EmptyLine { line: 1, .. })));
        let non_empty: Vec<&MdBlock> = doc
            .blocks
            .iter()
            .filter(|b| !matches!(b, MdBlock::EmptyLine { .. }))
            .collect();
        assert!(matches!(non_empty[0], MdBlock::Heading { level: 1, .. }));
        assert!(matches!(non_empty[1], MdBlock::Paragraph { .. }));
        assert!(matches!(non_empty[2], MdBlock::List { .. }));
        assert!(matches!(non_empty[3], MdBlock::Table { .. }));
        assert!(matches!(non_empty[4], MdBlock::CodeBlock { .. }));

        if let MdBlock::Table {
            alignments, rows, ..
        } = non_empty[3]
        {
            assert_eq!(alignments, &[MdAlign::Left, MdAlign::Right]);
            assert_eq!(rows.len(), 2);
            assert!(rows[0].is_header);
            assert_eq!(rows[0].cells[0].inline.text, "Col A");
            assert_eq!(rows[1].cells[1].inline.text, "");
            assert!(!rows[1].cells[1].segment_range.is_empty());
        } else {
            panic!("expected table");
        }
    }

    #[test]
    fn local_reveal_shows_delimiters_only_when_caret_touches_element() {
        let md = "Hello **world** and `code`";
        let idx = LineIndex::new(md);

        // Caret on "Hello" -> ** and ` remain hidden.
        let doc_plain = parse_markdown(md, &idx, Some(2), None);
        let MdBlock::Paragraph { inline, .. } = &doc_plain.blocks[0] else {
            panic!("expected paragraph");
        };
        assert_eq!(inline.text, "Hello world and code");

        // Caret inside "**world**" -> ** revealed, ` still hidden.
        let bold_caret = md.find("world").unwrap() + 2;
        let doc_bold = parse_markdown(md, &idx, Some(bold_caret), None);
        let MdBlock::Paragraph { inline, .. } = &doc_bold.blocks[0] else {
            panic!("expected paragraph");
        };
        assert_eq!(inline.text, "Hello **world** and code");
        // Verify source map maps back accurately.
        let mapped = inline.map.text_at(bold_caret).expect("mapped caret");
        assert_eq!(inline.map.source_at(mapped), bold_caret);
    }

    #[test]
    fn local_reveal_injects_ime_preedit_at_caret() {
        let md = "## 标题";
        let idx = LineIndex::new(md);
        let caret = md.len();
        let doc = parse_markdown(md, &idx, Some(caret), Some("ce'shi"));
        let MdBlock::Heading { inline, .. } = &doc.blocks[0] else {
            panic!("expected heading");
        };
        assert_eq!(inline.text, "标题ce'shi");
        assert!(inline.runs.iter().any(|r| r.style.preedit));
    }

    #[test]
    fn nested_list_item_reveal_stays_scoped_to_clicked_child_only() {
        let md = "\
- **父项**：
  - **表格**：值 `line_height`
  - **代码块**：每行 `line_height`";
        let idx = LineIndex::new(md);
        // Place caret inside the second child item's `line_height`.
        let caret = md.rfind("line_height").unwrap() + 2;
        let doc = parse_markdown(md, &idx, Some(caret), None);

        let MdBlock::List { items, .. } = &doc.blocks[0] else {
            panic!("expected outer list");
        };
        let parent = &items[0];
        let MdBlock::Paragraph {
            inline: parent_inline,
            ..
        } = &parent.blocks[0]
        else {
            panic!("expected parent inline paragraph");
        };
        // Parent item must keep ONLY its own text without duplicating children or revealing `**`.
        assert_eq!(parent_inline.text, "父项：");

        let MdBlock::List {
            items: child_items, ..
        } = &parent.blocks[1]
        else {
            panic!("expected nested child list");
        };
        let MdBlock::Paragraph {
            inline: first_child,
            ..
        } = &child_items[0].blocks[0]
        else {
            panic!("expected first child paragraph");
        };
        // First child is untouched by caret: no backticks or `**` revealed.
        assert_eq!(first_child.text, "表格：值 line_height");

        let MdBlock::Paragraph {
            inline: second_child,
            ..
        } = &child_items[1].blocks[0]
        else {
            panic!("expected second child paragraph");
        };
        // Second child has caret inside `line_height`: only backticks revealed, `**` stays hidden.
        assert_eq!(second_child.text, "代码块：每行 `line_height`");
    }

    #[test]
    fn reveal_preserves_escapes_loose_tasks_nested_styles_and_multiline_quotes() {
        // 1. Escapes and HTML entities must not vanish during local reveal.
        let esc = "Hello \\*world\\* &amp; <span>hi</span>";
        let idx = LineIndex::new(esc);
        let doc = parse_markdown(esc, &idx, Some(2), None);
        let MdBlock::Paragraph { inline, .. } = &doc.blocks[0] else {
            panic!("expected paragraph");
        };
        assert_eq!(inline.text, "Hello *world* & <span>hi</span>");

        // 2. Loose task list preserves checkboxes on both items.
        let loose = "- [x] Done\n\n- [ ] Todo";
        let idx = LineIndex::new(loose);
        let doc = parse_markdown(loose, &idx, None, None);
        let MdBlock::List { items, .. } = &doc.blocks[0] else {
            panic!("expected list");
        };
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].task.map(|t| t.checked), Some(true));
        assert_eq!(items[1].task.map(|t| t.checked), Some(false));

        // 3. Same-kind nested styles keep outer italic after inner emphasis closes.
        let nested = "*outer _inner_ tail*";
        let idx = LineIndex::new(nested);
        let doc = parse_markdown(nested, &idx, None, None);
        let MdBlock::Paragraph { inline, .. } = &doc.blocks[0] else {
            panic!("expected paragraph");
        };
        let tail_start = inline.text.find("tail").unwrap();
        assert!(inline.style_at(tail_start).italic);

        // 4. Multi-line blockquote paragraph keeps newline during local reveal.
        let quote = "> line 1\n> line 2";
        let idx = LineIndex::new(quote);
        let doc = parse_markdown(quote, &idx, Some(4), None);
        let MdBlock::BlockQuote { blocks, .. } = &doc.blocks[0] else {
            panic!("expected blockquote");
        };
        let MdBlock::Paragraph { inline, .. } = &blocks[0] else {
            panic!("expected paragraph in quote");
        };
        assert_eq!(inline.text, "line 1\nline 2");
    }
}
