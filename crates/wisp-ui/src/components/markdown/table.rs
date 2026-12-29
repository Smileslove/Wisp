// SPDX-License-Identifier: GPL-3.0-or-later

//! Pure-domain Markdown table cell parsing, navigation, list continuation,
//! and task-checkbox toggling.
//!
//! All helpers operate directly on plain UTF-8 Markdown source text so both
//! the UI layout layer and the application keyboard controller share the exact
//! same semantics.

use std::ops::Range;

use crate::{MarkdownTableMutation, TextPosition};

/// Byte spans of a single GFM table cell relative to its line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableCellSpan {
    /// Span between the enclosing `|` delimiters (exclusive of `|`).
    pub segment: Range<usize>,
    /// Trimmed content span inside `segment` (or insertion point for empty cells).
    pub content: Range<usize>,
}

/// Direction for keyboard navigation inside a Markdown table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarkdownTableStep {
    /// `Tab`: move to the next cell, wrapping to the next row or inserting a row at the end.
    Next,
    /// `Shift+Tab`: move to the previous cell, wrapping to the previous row.
    Previous,
    /// `Enter`: move to the same column in the next row, inserting a row if on the last row.
    Down,
}

/// Pure edit plan returned by Markdown keyboard helpers so the application layer
/// can apply it through the normal undoable text editor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarkdownEditPlan {
    /// Optional replacement range in logical `(line, column)` coordinates.
    pub replace: Option<(TextPosition, TextPosition, String)>,
    /// Resulting cursor/selection start after applying `replace`.
    pub selection_start: TextPosition,
    /// Resulting cursor/selection end after applying `replace`.
    pub selection_end: TextPosition,
}

/// Parse a single Markdown table line (without trailing `\n`/`\r`) into cell spans.
pub fn parse_table_row_cells(line: &str) -> Vec<TableCellSpan> {
    let trimmed_start = strip_blockquote_prefix_len(line);
    let trimmed_end = line.trim_end().len();
    if trimmed_start >= trimmed_end {
        return Vec::new();
    }

    let bytes = line.as_bytes();
    let has_leading_pipe = bytes[trimmed_start] == b'|';
    let mut cursor = trimmed_start + usize::from(has_leading_pipe);
    let mut seg_start = cursor;
    let mut in_code_ticks: usize = 0;
    let mut escaped = false;
    let mut segments: Vec<Range<usize>> = Vec::new();
    let mut saw_pipe = has_leading_pipe;

    while cursor < trimmed_end {
        let b = bytes[cursor];
        if in_code_ticks > 0 {
            if b == b'`' {
                let run = bytes[cursor..trimmed_end]
                    .iter()
                    .take_while(|&&c| c == b'`')
                    .count();
                if run == in_code_ticks {
                    in_code_ticks = 0;
                }
                cursor += run;
                continue;
            }
            cursor += 1;
            continue;
        }
        if escaped {
            escaped = false;
            cursor += 1;
            continue;
        }
        if b == b'\\' {
            escaped = true;
            cursor += 1;
            continue;
        }
        if b == b'`' {
            let run = bytes[cursor..trimmed_end]
                .iter()
                .take_while(|&&c| c == b'`')
                .count();
            if has_matching_backticks(&bytes[cursor + run..trimmed_end], run) {
                in_code_ticks = run;
            }
            cursor += run;
            continue;
        }
        if b == b'|' {
            saw_pipe = true;
            segments.push(seg_start..cursor);
            cursor += 1;
            seg_start = cursor;
            continue;
        }
        cursor += 1;
    }

    if !saw_pipe {
        return Vec::new();
    }

    if seg_start < trimmed_end {
        segments.push(seg_start..trimmed_end);
    }

    segments
        .into_iter()
        .map(|segment| {
            let inner = &line[segment.clone()];
            let left_ws = inner.len() - inner.trim_start().len();
            let trimmed = inner.trim();
            let content = if trimmed.is_empty() {
                let first_len = inner.chars().next().map_or(0, char::len_utf8);
                let at = (segment.start + first_len).min(segment.end);
                at..at
            } else {
                let start = segment.start + left_ws;
                let end = segment.start + inner.trim_end().len();
                start..end
            };
            TableCellSpan { segment, content }
        })
        .collect()
}

pub(crate) fn strip_blockquote_prefix_len(line: &str) -> usize {
    let bytes = line.as_bytes();
    let mut i = line.len() - line.trim_start().len();
    while i < bytes.len() && bytes[i] == b'>' {
        i += 1;
        while i < bytes.len() && matches!(bytes[i], b' ' | b'\t') {
            i += 1;
        }
    }
    i
}

fn has_matching_backticks(rest: &[u8], target_run: usize) -> bool {
    let mut i = 0;
    while i < rest.len() {
        if rest[i] == b'`' {
            let run = rest[i..].iter().take_while(|&&c| c == b'`').count();
            if run == target_run {
                return true;
            }
            i += run;
        } else {
            i += 1;
        }
    }
    false
}

/// Whether `line` is a valid GFM table delimiter row (`| --- | :---: | ---: |`).
pub fn is_table_delimiter_line(line: &str) -> bool {
    let cells = parse_table_row_cells(line);
    if cells.is_empty() {
        return false;
    }
    cells.iter().all(|cell| {
        let token = line[cell.segment.clone()].trim();
        let token = token.strip_prefix(':').unwrap_or(token);
        let token = token.strip_suffix(':').unwrap_or(token);
        !token.is_empty() && token.bytes().all(|b| b == b'-')
    })
}

/// Locate the contiguous Markdown table `(first_line, delimiter_line, last_line)`
/// containing `target_line`, if `target_line` belongs to a valid GFM table.
pub fn table_bounds_at_line(lines: &[&str], target_line: usize) -> Option<(usize, usize, usize)> {
    if target_line >= lines.len() || line_is_inside_fenced_code(lines, target_line) {
        return None;
    }
    if parse_table_row_cells(lines[target_line]).is_empty() {
        return None;
    }

    let delimiter_line = if is_table_delimiter_line(lines[target_line]) {
        if target_line == 0 {
            return None;
        }
        target_line
    } else if target_line + 1 < lines.len() && is_table_delimiter_line(lines[target_line + 1]) {
        target_line + 1
    } else {
        let mut probe = target_line;
        let mut found = None;
        while probe > 0 {
            probe -= 1;
            if is_table_delimiter_line(lines[probe]) {
                found = Some(probe);
                break;
            }
            if parse_table_row_cells(lines[probe]).is_empty() {
                break;
            }
        }
        found?
    };

    if delimiter_line == 0 {
        return None;
    }
    let start = delimiter_line - 1;
    let header_cols = parse_table_row_cells(lines[start]).len();
    let delim_cols = parse_table_row_cells(lines[delimiter_line]).len();
    if header_cols == 0 || header_cols != delim_cols {
        return None;
    }

    let mut end = delimiter_line;
    while end + 1 < lines.len()
        && !parse_table_row_cells(lines[end + 1]).is_empty()
        && !is_table_delimiter_line(lines[end + 1])
    {
        end += 1;
    }

    (target_line >= start && target_line <= end).then_some((start, delimiter_line, end))
}

fn line_is_inside_fenced_code(lines: &[&str], target_line: usize) -> bool {
    let mut open_fence: Option<(u8, usize)> = None;
    for (idx, &line) in lines.iter().enumerate() {
        let trimmed = &line[strip_blockquote_prefix_len(line)..];
        let bytes = trimmed.as_bytes();
        let fence = if bytes.starts_with(b"```") {
            Some((b'`', bytes.iter().take_while(|&&b| b == b'`').count()))
        } else if bytes.starts_with(b"~~~") {
            Some((b'~', bytes.iter().take_while(|&&b| b == b'~').count()))
        } else {
            None
        };
        if idx == target_line {
            return open_fence.is_some();
        }
        if let Some((ch, len)) = fence {
            match open_fence {
                None => open_fence = Some((ch, len)),
                Some((open_ch, open_len))
                    if ch == open_ch && len >= open_len && trimmed[len..].trim().is_empty() =>
                {
                    open_fence = None;
                }
                _ => {}
            }
        }
    }
    false
}

/// Whether `cursor` currently sits inside a Markdown table cell (non-delimiter row)
/// and is safe to auto-escape `|` (inside a cell segment and not preceded by odd `\`).
pub fn is_cursor_in_markdown_table(source: &str, cursor: TextPosition) -> bool {
    let lines: Vec<&str> = split_lines_preserve(source);
    let Some((_start, delim, _end)) = table_bounds_at_line(&lines, cursor.line) else {
        return false;
    };
    if cursor.line == delim {
        return false;
    }
    let line = lines[cursor.line];
    let cells = parse_table_row_cells(line);
    let byte = col_to_byte(line, cursor.column);
    let in_segment = cells
        .iter()
        .any(|cell| byte >= cell.segment.start && byte <= cell.segment.end);
    if !in_segment {
        return false;
    }
    let trailing_backslashes = line[..byte]
        .bytes()
        .rev()
        .take_while(|&b| b == b'\\')
        .count();
    trailing_backslashes % 2 == 0
}

/// Compute a navigation or row-insertion edit plan for `Tab` / `Shift+Tab` / `Enter`
/// inside a Markdown table. Returns `None` if `cursor` is not inside a table.
pub fn markdown_table_step(
    source: &str,
    cursor: TextPosition,
    step: MarkdownTableStep,
) -> Option<MarkdownEditPlan> {
    let lines = split_lines_preserve(source);
    let (start, delim, end) = table_bounds_at_line(&lines, cursor.line)?;
    let header_cols = parse_table_row_cells(lines[start]).len().max(1);
    let current_line = lines[cursor.line];
    let current_cells = parse_table_row_cells(current_line);
    if current_cells.is_empty() {
        return None;
    }

    let cursor_byte = col_to_byte(current_line, cursor.column);
    let col_idx = current_cells
        .iter()
        .position(|cell| cursor_byte <= cell.segment.end)
        .unwrap_or_else(|| current_cells.len().saturating_sub(1));

    // Helper to build a selection plan targeting `(row_line, target_col)`.
    let select_cell = |row_line: usize, target_col: usize| -> Option<MarkdownEditPlan> {
        let line_str = lines.get(row_line)?;
        let cells = parse_table_row_cells(line_str);
        if cells.is_empty() {
            return None;
        }
        let cell = &cells[target_col.min(cells.len() - 1)];
        let start_col = byte_to_col(line_str, cell.content.start);
        let end_col = byte_to_col(line_str, cell.content.end);
        Some(MarkdownEditPlan {
            replace: None,
            selection_start: TextPosition::new(row_line, start_col),
            selection_end: TextPosition::new(row_line, end_col),
        })
    };

    // Build an empty row matching the table's leading indentation and column count.
    let build_empty_row = |target_col: usize| -> MarkdownEditPlan {
        let indent_len = lines[start].len() - lines[start].trim_start().len();
        let indent = &lines[start][..indent_len];
        let mut new_row = String::new();
        new_row.push('\n');
        new_row.push_str(indent);
        new_row.push('|');
        for _ in 0..header_cols {
            new_row.push_str("   |");
        }
        let last_line_len = lines[end].chars().count();
        let insert_pos = TextPosition::new(end, last_line_len);
        // Each cell in `|   |   |` has its insertion point at `indent_chars + 1 + col * 4 + 1`.
        let indent_chars = indent.chars().count();
        let clamped_col = target_col.min(header_cols - 1);
        let caret_col = indent_chars + 1 + clamped_col * 4 + 1;
        let caret = TextPosition::new(end + 1, caret_col);
        MarkdownEditPlan {
            replace: Some((insert_pos, insert_pos, new_row)),
            selection_start: caret,
            selection_end: caret,
        }
    };

    match step {
        MarkdownTableStep::Next => {
            if cursor.line == delim {
                return if delim < end {
                    select_cell(delim + 1, 0)
                } else {
                    Some(build_empty_row(0))
                };
            }
            if col_idx + 1 < current_cells.len() {
                select_cell(cursor.line, col_idx + 1)
            } else if current_cells.len() < header_cols {
                // Pad short body rows with missing empty cells so Tab reaches every column.
                let missing = header_cols - current_cells.len();
                let trimmed = current_line.trim_end();
                let has_trailing_pipe = trimmed.ends_with('|');
                let mut suffix = String::new();
                if !has_trailing_pipe {
                    suffix.push_str(" |");
                }
                let first_new_cell_offset = suffix.chars().count() + 1;
                for _ in 0..missing {
                    suffix.push_str("   |");
                }
                let trimmed_chars = trimmed.chars().count();
                let replace_start = TextPosition::new(cursor.line, trimmed_chars);
                let replace_end = TextPosition::new(cursor.line, current_line.chars().count());
                let caret = TextPosition::new(cursor.line, trimmed_chars + first_new_cell_offset);
                Some(MarkdownEditPlan {
                    replace: Some((replace_start, replace_end, suffix)),
                    selection_start: caret,
                    selection_end: caret,
                })
            } else {
                let mut next_row = cursor.line + 1;
                if next_row == delim {
                    next_row += 1;
                }
                if next_row <= end {
                    select_cell(next_row, 0)
                } else {
                    Some(build_empty_row(0))
                }
            }
        }
        MarkdownTableStep::Previous => {
            if cursor.line == delim {
                return select_cell(start, header_cols - 1);
            }
            if col_idx > 0 {
                select_cell(cursor.line, col_idx - 1)
            } else if cursor.line > start {
                let mut prev_row = cursor.line - 1;
                if prev_row == delim {
                    if prev_row > start {
                        prev_row -= 1;
                    } else {
                        return select_cell(start, 0);
                    }
                }
                let prev_cols = parse_table_row_cells(lines[prev_row]).len();
                select_cell(prev_row, prev_cols.saturating_sub(1))
            } else {
                select_cell(start, 0)
            }
        }
        MarkdownTableStep::Down => {
            let mut next_row = cursor.line + 1;
            if next_row == delim {
                next_row += 1;
            }
            if next_row <= end {
                select_cell(next_row, col_idx)
            } else {
                Some(build_empty_row(col_idx))
            }
        }
    }
}

/// Export the Markdown GFM table containing `cursor` as `(html, plain_tsv)`.
///
/// The generated HTML uses inline table/cell borders and alignment styles so pasting into
/// Microsoft Word, Excel, Feishu, Notion, or rich email clients preserves the full table
/// structure, while `plain_tsv` provides a clean tab-separated fallback for plain-text targets.
pub fn export_markdown_table_html(source: &str, cursor: TextPosition) -> Option<(String, String)> {
    let lines = split_lines_preserve(source);
    let (start, delim, end) = table_bounds_at_line(&lines, cursor.line)?;
    let header_cells = parse_table_row_cells(lines[start]);
    let col_count = header_cells.len();
    if col_count == 0 {
        return None;
    }

    let delim_cells = parse_table_row_cells(lines[delim]);
    let alignments: Vec<&'static str> = (0..col_count)
        .map(|col| {
            delim_cells
                .get(col)
                .map(|cell| {
                    let raw = lines[delim][cell.content.clone()].trim();
                    let left = raw.starts_with(':');
                    let right = raw.ends_with(':');
                    match (left, right) {
                        (true, true) => "center",
                        (false, true) => "right",
                        _ => "left",
                    }
                })
                .unwrap_or("left")
        })
        .collect();

    let mut html = String::from(
        "<!--StartFragment--><table style=\"border-collapse:collapse;border:1px solid #d0d7de;font-family:sans-serif;font-size:14px;\"><thead><tr>",
    );
    let mut plain_rows: Vec<String> = Vec::with_capacity(end - start);

    let mut header_plain = Vec::with_capacity(col_count);
    for (col, align) in alignments.iter().enumerate() {
        let cell_md = header_cells
            .get(col)
            .map(|c| lines[start][c.content.clone()].trim())
            .unwrap_or("");
        header_plain.push(inline_markdown_to_plain(cell_md));
        html.push_str("<th style=\"border:1px solid #d0d7de;padding:6px 10px;background-color:#f6f8fa;font-weight:600;text-align:");
        html.push_str(align);
        html.push_str(";\">");
        render_inline_markdown_html(cell_md, &mut html);
        html.push_str("</th>");
    }
    html.push_str("</tr></thead><tbody>");
    plain_rows.push(header_plain.join("\t"));

    for &line in &lines[(delim + 1)..=end] {
        let row_cells = parse_table_row_cells(line);
        let mut row_plain = Vec::with_capacity(col_count);
        html.push_str("<tr>");
        for (col, align) in alignments.iter().enumerate() {
            let cell_md = row_cells
                .get(col)
                .map(|c| line[c.content.clone()].trim())
                .unwrap_or("");
            row_plain.push(inline_markdown_to_plain(cell_md));
            html.push_str("<td style=\"border:1px solid #d0d7de;padding:6px 10px;text-align:");
            html.push_str(align);
            html.push_str(";\">");
            render_inline_markdown_html(cell_md, &mut html);
            html.push_str("</td>");
        }
        html.push_str("</tr>");
        plain_rows.push(row_plain.join("\t"));
    }

    html.push_str("</tbody></table><!--EndFragment-->");
    Some((html, plain_rows.join("\n")))
}

fn push_escaped_html(out: &mut String, text: &str) {
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
}

fn render_inline_markdown_html(md: &str, out: &mut String) {
    use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};

    let mut opts = Options::empty();
    opts.insert(
        Options::ENABLE_STRIKETHROUGH | Options::ENABLE_SUBSCRIPT | Options::ENABLE_SUPERSCRIPT,
    );
    for event in Parser::new_ext(md, opts) {
        match event {
            Event::Start(Tag::Strong) => out.push_str("<strong>"),
            Event::End(TagEnd::Strong) => out.push_str("</strong>"),
            Event::Start(Tag::Emphasis) => out.push_str("<em>"),
            Event::End(TagEnd::Emphasis) => out.push_str("</em>"),
            Event::Start(Tag::Strikethrough) => out.push_str("<del>"),
            Event::End(TagEnd::Strikethrough) => out.push_str("</del>"),
            Event::Start(Tag::Subscript) => out.push_str("<sub>"),
            Event::End(TagEnd::Subscript) => out.push_str("</sub>"),
            Event::Start(Tag::Superscript) => out.push_str("<sup>"),
            Event::End(TagEnd::Superscript) => out.push_str("</sup>"),
            Event::Start(Tag::Link { dest_url, .. }) => {
                out.push_str("<a href=\"");
                push_escaped_html(out, &dest_url);
                out.push_str("\">");
            }
            Event::End(TagEnd::Link) => out.push_str("</a>"),
            Event::Code(code) => {
                out.push_str("<code style=\"font-family:monospace;background-color:#f3f4f6;padding:1px 4px;border-radius:3px;\">");
                push_escaped_html(out, &code);
                out.push_str("</code>");
            }
            Event::Text(text) | Event::InlineHtml(text) | Event::Html(text) => {
                push_escaped_html(out, &text);
            }
            Event::SoftBreak => out.push(' '),
            Event::HardBreak => out.push_str("<br>"),
            _ => {}
        }
    }
}

fn inline_markdown_to_plain(md: &str) -> String {
    use pulldown_cmark::{Event, Options, Parser};

    let mut opts = Options::empty();
    opts.insert(
        Options::ENABLE_STRIKETHROUGH | Options::ENABLE_SUBSCRIPT | Options::ENABLE_SUPERSCRIPT,
    );
    let mut out = String::new();
    for event in Parser::new_ext(md, opts) {
        match event {
            Event::Text(t) | Event::Code(t) | Event::InlineHtml(t) | Event::Html(t) => {
                out.push_str(&t);
            }
            Event::SoftBreak | Event::HardBreak => out.push(' '),
            _ => {}
        }
    }
    out.replace(['\t', '\n', '\r'], " ")
}

/// Compute an atomic, undoable edit plan to insert or delete a row or column in
/// the Markdown GFM table containing `cursor`.
pub fn mutate_markdown_table(
    source: &str,
    cursor: TextPosition,
    mutation: MarkdownTableMutation,
) -> Option<MarkdownEditPlan> {
    let lines = split_lines_preserve(source);
    let (start, delim, end) = table_bounds_at_line(&lines, cursor.line)?;
    let header_cols = parse_table_row_cells(lines[start]).len();
    if header_cols == 0 {
        return None;
    }

    let current_line = lines[cursor.line];
    let current_cells = parse_table_row_cells(current_line);
    let cursor_byte = col_to_byte(current_line, cursor.column);
    let col_idx = current_cells
        .iter()
        .position(|cell| cursor_byte <= cell.segment.end)
        .unwrap_or_else(|| current_cells.len().saturating_sub(1))
        .min(header_cols - 1);

    let table_prefix = &lines[start][..strip_blockquote_prefix_len(lines[start])];

    match mutation {
        MarkdownTableMutation::InsertRowBelow => {
            let insert_after = if cursor.line <= delim {
                delim
            } else {
                cursor.line
            };
            let mut new_row = String::new();
            new_row.push('\n');
            new_row.push_str(table_prefix);
            new_row.push('|');
            for _ in 0..header_cols {
                new_row.push_str("   |");
            }
            let after_chars = lines[insert_after].chars().count();
            let insert_pos = TextPosition::new(insert_after, after_chars);
            let caret_col = table_prefix.chars().count() + 1 + col_idx * 4 + 1;
            let caret = TextPosition::new(insert_after + 1, caret_col);
            Some(MarkdownEditPlan {
                replace: Some((insert_pos, insert_pos, new_row)),
                selection_start: caret,
                selection_end: caret,
            })
        }
        MarkdownTableMutation::DeleteRow => {
            if cursor.line <= delim {
                return None;
            }
            // `cursor.line > delim >= 1`, so `cursor.line - 1` always exists.
            let prev_line = cursor.line - 1;
            let del_start = TextPosition::new(prev_line, lines[prev_line].chars().count());
            let del_end = TextPosition::new(cursor.line, lines[cursor.line].chars().count());

            // Determine which surviving row gets the caret after deletion.
            let (orig_target_line, new_target_line) = if cursor.line < end {
                (cursor.line + 1, cursor.line)
            } else if prev_line > delim {
                (prev_line, prev_line)
            } else {
                (start, start)
            };
            let target_line_str = lines[orig_target_line];
            let target_cells = parse_table_row_cells(target_line_str);
            let caret_col = target_cells
                .get(col_idx.min(target_cells.len().saturating_sub(1)))
                .map_or(0, |c| byte_to_col(target_line_str, c.content.end));
            let caret = TextPosition::new(new_target_line, caret_col);

            Some(MarkdownEditPlan {
                replace: Some((del_start, del_end, String::new())),
                selection_start: caret,
                selection_end: caret,
            })
        }
        MarkdownTableMutation::InsertColumnRight => {
            let insert_col = col_idx + 1;
            let mut rebuilt_lines = Vec::with_capacity(end - start + 1);
            for (offset, &line) in lines[start..=end].iter().enumerate() {
                let row_idx = start + offset;
                let row_prefix = &line[..strip_blockquote_prefix_len(line)];
                let cells = parse_table_row_cells(line);
                let mut raw: Vec<&str> = cells
                    .iter()
                    .take(header_cols)
                    .map(|c| &line[c.segment.clone()])
                    .collect();
                while raw.len() < header_cols {
                    raw.push(if row_idx == delim { " --- " } else { "   " });
                }
                let new_cell = if row_idx == delim { " --- " } else { "   " };
                raw.insert(insert_col.min(raw.len()), new_cell);
                let mut row_out = String::with_capacity(line.len() + 8);
                row_out.push_str(row_prefix);
                row_out.push('|');
                for seg in &raw {
                    row_out.push_str(seg);
                    row_out.push('|');
                }
                rebuilt_lines.push(row_out);
            }
            let target_line = if cursor.line == delim {
                start
            } else {
                cursor.line
            };
            let target_str = &rebuilt_lines[target_line - start];
            let target_cells = parse_table_row_cells(target_str);
            let caret_col = target_cells
                .get(insert_col.min(target_cells.len().saturating_sub(1)))
                .map_or(0, |c| byte_to_col(target_str, c.content.start));
            let caret = TextPosition::new(target_line, caret_col);

            Some(MarkdownEditPlan {
                replace: Some((
                    TextPosition::new(start, 0),
                    TextPosition::new(end, lines[end].chars().count()),
                    rebuilt_lines.join("\n"),
                )),
                selection_start: caret,
                selection_end: caret,
            })
        }
        MarkdownTableMutation::DeleteColumn => {
            if header_cols <= 1 {
                return None;
            }
            let del_col = col_idx.min(header_cols - 1);
            let mut rebuilt_lines = Vec::with_capacity(end - start + 1);
            for (offset, &line) in lines[start..=end].iter().enumerate() {
                let row_idx = start + offset;
                let row_prefix = &line[..strip_blockquote_prefix_len(line)];
                let cells = parse_table_row_cells(line);
                let mut raw: Vec<&str> = cells
                    .iter()
                    .take(header_cols)
                    .map(|c| &line[c.segment.clone()])
                    .collect();
                while raw.len() < header_cols {
                    raw.push(if row_idx == delim { " --- " } else { "   " });
                }
                raw.remove(del_col);
                let mut row_out = String::with_capacity(line.len());
                row_out.push_str(row_prefix);
                row_out.push('|');
                for seg in &raw {
                    row_out.push_str(seg);
                    row_out.push('|');
                }
                rebuilt_lines.push(row_out);
            }
            let target_line = if cursor.line == delim {
                start
            } else {
                cursor.line
            };
            let target_col = del_col.min(header_cols - 2);
            let target_str = &rebuilt_lines[target_line - start];
            let target_cells = parse_table_row_cells(target_str);
            let caret_col = target_cells
                .get(target_col.min(target_cells.len().saturating_sub(1)))
                .map_or(0, |c| byte_to_col(target_str, c.content.end));
            let caret = TextPosition::new(target_line, caret_col);

            Some(MarkdownEditPlan {
                replace: Some((
                    TextPosition::new(start, 0),
                    TextPosition::new(end, lines[end].chars().count()),
                    rebuilt_lines.join("\n"),
                )),
                selection_start: caret,
                selection_end: caret,
            })
        }
        MarkdownTableMutation::SortColumnAsc | MarkdownTableMutation::SortColumnDesc => {
            let body_start = delim + 1;
            if body_start >= end {
                return None;
            }
            let sort_col = col_idx.min(header_cols.saturating_sub(1));
            let ascending = matches!(mutation, MarkdownTableMutation::SortColumnAsc);
            let mut body_rows: Vec<(usize, &str, String)> = lines[body_start..=end]
                .iter()
                .enumerate()
                .map(|(idx, &line)| {
                    let cells = parse_table_row_cells(line);
                    let key = cells
                        .get(sort_col)
                        .map(|c| line[c.content.clone()].trim().to_owned())
                        .unwrap_or_default();
                    (idx, line, key)
                })
                .collect();
            body_rows.sort_by(|a, b| {
                let ord = compare_table_cell_keys(&a.2, &b.2);
                let ord = if ascending { ord } else { ord.reverse() };
                ord.then_with(|| a.0.cmp(&b.0))
            });
            let mut rebuilt: Vec<&str> = Vec::with_capacity(end - start + 1);
            rebuilt.extend_from_slice(&lines[start..body_start]);
            for (_, line, _) in &body_rows {
                rebuilt.push(line);
            }
            let new_text = rebuilt.join("\n");
            let old_text = lines[start..=end].join("\n");
            if new_text == old_text {
                return None;
            }
            let caret = TextPosition::new(cursor.line.min(end), cursor.column);
            Some(MarkdownEditPlan {
                replace: Some((
                    TextPosition::new(start, 0),
                    TextPosition::new(end, lines[end].chars().count()),
                    new_text,
                )),
                selection_start: caret,
                selection_end: caret,
            })
        }
    }
}

fn compare_table_cell_keys(a: &str, b: &str) -> std::cmp::Ordering {
    let parse_num = |s: &str| -> Option<f64> {
        let cleaned = s.trim().trim_end_matches('%').replace(',', "");
        cleaned.parse::<f64>().ok().filter(|v| v.is_finite())
    };
    match (parse_num(a), parse_num(b)) {
        (Some(na), Some(nb)) => na.total_cmp(&nb),
        _ => a
            .to_lowercase()
            .cmp(&b.to_lowercase())
            .then_with(|| a.cmp(b)),
    }
}

/// Smart `Enter` continuation for Markdown lists, task lists, and blockquotes.
///
/// - On a non-empty list/task/quote line: inserts `\n` plus the next item prefix
///   (incrementing ordered list numbers; task lists continue with `- [ ] `).
/// - On an empty list/task/quote line (prefix only): clears the prefix to exit the list.
pub fn markdown_list_or_quote_enter(
    source: &str,
    cursor: TextPosition,
) -> Option<MarkdownEditPlan> {
    let lines = split_lines_preserve(source);
    let line = *lines.get(cursor.line)?;
    let line_chars = line.chars().count();
    let col = cursor.column.min(line_chars);

    let (prefix_chars, next_prefix) = detect_continuation_prefix(line)?;
    if col < prefix_chars {
        return None;
    }

    let rest = &line[col_to_byte(line, prefix_chars)..];
    if rest.trim().is_empty() {
        // Exit the list/quote by removing the empty prefix (even with trailing spaces).
        let start = TextPosition::new(cursor.line, 0);
        let end = TextPosition::new(cursor.line, line_chars);
        return Some(MarkdownEditPlan {
            replace: Some((start, end, String::new())),
            selection_start: start,
            selection_end: start,
        });
    }

    let insert = format!("\n{next_prefix}");
    let caret = TextPosition::new(cursor.line + 1, next_prefix.chars().count());
    Some(MarkdownEditPlan {
        replace: Some((
            TextPosition::new(cursor.line, col),
            TextPosition::new(cursor.line, col),
            insert,
        )),
        selection_start: caret,
        selection_end: caret,
    })
}

/// Compute a minimal single-character edit `(start_col, end_col, new_char)` to toggle
/// a GFM task-list checkbox (`[ ]` <-> `[x]`) on a single line.
pub fn toggle_markdown_task_edit(line: &str) -> Option<(usize, usize, char)> {
    let bytes = line.as_bytes();
    let indent_len = line.len() - line.trim_start_matches([' ', '\t']).len();
    let mut i = indent_len;
    // Allow optional blockquote prefix `> `.
    while i < bytes.len() && bytes[i] == b'>' {
        i += 1;
        while i < bytes.len() && bytes[i] == b' ' {
            i += 1;
        }
    }
    if i >= bytes.len() {
        return None;
    }
    // Bullet `- `, `* `, `+ ` or ordered `1. ` / `1) `.
    if matches!(bytes[i], b'-' | b'*' | b'+') {
        i += 1;
    } else if bytes[i].is_ascii_digit() {
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
        if i >= bytes.len() || !matches!(bytes[i], b'.' | b')') {
            return None;
        }
        i += 1;
    } else {
        return None;
    }
    let space_start = i;
    while i < bytes.len() && matches!(bytes[i], b' ' | b'\t') {
        i += 1;
    }
    if i == space_start || i + 3 > bytes.len() {
        return None;
    }
    if bytes[i] == b'['
        && bytes[i + 2] == b']'
        && (i + 3 == bytes.len() || matches!(bytes[i + 3], b' ' | b'\t'))
    {
        let replacement = match bytes[i + 1] {
            b' ' => 'x',
            b'x' | b'X' => ' ',
            _ => return None,
        };
        let col = byte_to_col(line, i + 1);
        return Some((col, col + 1, replacement));
    }
    None
}

/// Toggle a GFM task-list checkbox (`[ ]` <-> `[x]`) on a single line.
pub fn toggle_markdown_task_line(line: &str) -> Option<String> {
    let (start_col, end_col, replacement) = toggle_markdown_task_edit(line)?;
    let start_byte = col_to_byte(line, start_col);
    let end_byte = col_to_byte(line, end_col);
    let mut updated = String::with_capacity(line.len());
    updated.push_str(&line[..start_byte]);
    updated.push(replacement);
    updated.push_str(&line[end_byte..]);
    Some(updated)
}

fn detect_continuation_prefix(line: &str) -> Option<(usize, String)> {
    let indent_len = line.len() - line.trim_start_matches([' ', '\t']).len();
    let indent = &line[..indent_len];
    let mut rest = &line[indent_len..];

    let mut quote_prefix = String::new();
    while let Some(after) = rest.strip_prefix("> ") {
        quote_prefix.push_str("> ");
        rest = after;
    }

    for bullet in ["- ", "* ", "+ "] {
        if let Some(after_bullet) = rest.strip_prefix(bullet) {
            if after_bullet.starts_with("[ ] ")
                || after_bullet.starts_with("[x] ")
                || after_bullet.starts_with("[X] ")
            {
                let prefix = format!("{indent}{quote_prefix}{bullet}[ ] ");
                return Some((prefix.chars().count(), prefix));
            }
            let prefix = format!("{indent}{quote_prefix}{bullet}");
            return Some((prefix.chars().count(), prefix));
        }
    }

    let digit_len = rest.bytes().take_while(|b| b.is_ascii_digit()).count();
    if digit_len > 0 && digit_len <= 9 {
        let after_digits = &rest[digit_len..];
        let sep = if after_digits.starts_with(". ") {
            Some(". ")
        } else if after_digits.starts_with(") ") {
            Some(") ")
        } else {
            None
        };
        if let Some(sep) = sep {
            let num: u64 = rest[..digit_len].parse().ok()?;
            let after_sep = &after_digits[2..];
            let has_task = after_sep.starts_with("[ ] ")
                || after_sep.starts_with("[x] ")
                || after_sep.starts_with("[X] ");
            let current_chars = indent.chars().count()
                + quote_prefix.chars().count()
                + digit_len
                + 2
                + if has_task { 4 } else { 0 };
            let next = if has_task {
                format!("{indent}{quote_prefix}{}{sep}[ ] ", num.saturating_add(1))
            } else {
                format!("{indent}{quote_prefix}{}{sep}", num.saturating_add(1))
            };
            return Some((current_chars, next));
        }
    }

    if !quote_prefix.is_empty() {
        let prefix = format!("{indent}{quote_prefix}");
        return Some((prefix.chars().count(), prefix));
    }

    None
}

pub(crate) fn split_lines_preserve(source: &str) -> Vec<&str> {
    if source.is_empty() {
        return vec![""];
    }
    source
        .split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .collect()
}

pub(crate) fn col_to_byte(line: &str, col: usize) -> usize {
    line.char_indices()
        .nth(col)
        .map_or(line.len(), |(idx, _)| idx)
}

pub(crate) fn byte_to_col(line: &str, byte: usize) -> usize {
    let mut clamped = byte.min(line.len());
    while clamped > 0 && !line.is_char_boundary(clamped) {
        clamped -= 1;
    }
    line[..clamped].chars().count()
}

/// If `cursor` lies inside a fenced Markdown code block (between its opening
/// and closing fence lines, inclusive of the inner content lines), return the
/// `(start, end)` `TextPosition` covering the inner code content.
pub fn markdown_fenced_code_inner_range(
    source: &str,
    cursor: TextPosition,
) -> Option<(TextPosition, TextPosition)> {
    let lines: Vec<&str> = source.split('\n').collect();
    let mut open: Option<(char, usize, usize)> = None; // (fence_ch, fence_len, open_line)
    for (idx, raw) in lines.iter().enumerate() {
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        let trimmed = &line[strip_blockquote_prefix_len(line)..];
        if let Some((open_ch, open_len, open_line)) = open {
            if is_closing_fence(trimmed, open_ch, open_len) {
                let first_content = open_line + 1;
                if cursor.line >= open_line && cursor.line <= idx && first_content < idx {
                    let last_content = idx - 1;
                    let last_line = lines[last_content]
                        .strip_suffix('\r')
                        .unwrap_or(lines[last_content]);
                    return Some((
                        TextPosition::new(first_content, 0),
                        TextPosition::new(last_content, last_line.chars().count()),
                    ));
                }
                open = None;
            }
        } else if let Some((ch, len)) = parse_opening_fence(trimmed) {
            open = Some((ch, len, idx));
        }
    }
    // Handle an unclosed fenced block reaching EOF.
    if let Some((_, _, open_line)) = open {
        let first_content = open_line + 1;
        if cursor.line >= open_line && first_content < lines.len() {
            let last_content = lines.len() - 1;
            let last_line = lines[last_content]
                .strip_suffix('\r')
                .unwrap_or(lines[last_content]);
            return Some((
                TextPosition::new(first_content, 0),
                TextPosition::new(last_content, last_line.chars().count()),
            ));
        }
    }
    None
}

fn is_closing_fence(trimmed: &str, open_ch: char, open_len: usize) -> bool {
    let bytes = trimmed.as_bytes();
    let mut i = 0;
    while i < bytes.len() && i < 3 && bytes[i] == b' ' {
        i += 1;
    }
    let ch_byte = open_ch as u8;
    let mut count = 0;
    while i + count < bytes.len() && bytes[i + count] == ch_byte {
        count += 1;
    }
    count >= open_len && trimmed[i + count..].trim().is_empty()
}

fn parse_opening_fence(trimmed: &str) -> Option<(char, usize)> {
    let bytes = trimmed.as_bytes();
    let mut i = 0;
    while i < bytes.len() && i < 3 && bytes[i] == b' ' {
        i += 1;
    }
    let &first = bytes.get(i)?;
    if first != b'`' && first != b'~' {
        return None;
    }
    let mut count = 0;
    while i + count < bytes.len() && bytes[i + count] == first {
        count += 1;
    }
    if count < 3 {
        return None;
    }
    let rest = &trimmed[i + count..];
    if first == b'`' && rest.contains('`') {
        return None;
    }
    Some((first as char, count))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_table_cells_with_escapes_and_inline_code() {
        let line = "| Name | `a|b` | x\\|y |  |";
        let cells = parse_table_row_cells(line);
        assert_eq!(cells.len(), 4);
        assert_eq!(&line[cells[0].content.clone()], "Name");
        assert_eq!(&line[cells[1].content.clone()], "`a|b`");
        assert_eq!(&line[cells[2].content.clone()], "x\\|y");
        assert_eq!(&line[cells[3].content.clone()], "");
        assert!(cells[3].content.start >= cells[3].segment.start);
    }

    #[test]
    fn recognizes_table_delimiters() {
        assert!(is_table_delimiter_line("| --- | :---: | ---: |"));
        assert!(is_table_delimiter_line("---|---"));
        assert!(!is_table_delimiter_line("| a | b |"));
        assert!(!is_table_delimiter_line("plain text"));
    }

    #[test]
    fn tab_and_enter_navigate_and_append_table_rows() {
        let md = "| A | B |\n|---|---|\n| 1 | 2 |";
        // From cell (0, 0) `A` -> Tab -> `B`
        let next = markdown_table_step(md, TextPosition::new(0, 2), MarkdownTableStep::Next)
            .expect("tab in header");
        assert!(next.replace.is_none());
        assert_eq!(next.selection_start, TextPosition::new(0, 6));
        assert_eq!(next.selection_end, TextPosition::new(0, 7));

        // From cell (0, 1) `B` -> Tab skips delimiter -> `1`
        let wrap = markdown_table_step(md, TextPosition::new(0, 6), MarkdownTableStep::Next)
            .expect("tab across delimiter");
        assert!(wrap.replace.is_none());
        assert_eq!(wrap.selection_start, TextPosition::new(2, 2));
        assert_eq!(wrap.selection_end, TextPosition::new(2, 3));

        // From last cell (2, 1) `2` -> Tab appends a new row
        let append = markdown_table_step(md, TextPosition::new(2, 6), MarkdownTableStep::Next)
            .expect("tab at table end");
        let (_, _, inserted) = append.replace.expect("should insert new row");
        assert_eq!(inserted, "\n|   |   |");
        assert_eq!(append.selection_start, TextPosition::new(3, 2));

        // Shift+Tab from (2, 0) skips delimiter back to (0, 1)
        let prev = markdown_table_step(md, TextPosition::new(2, 2), MarkdownTableStep::Previous)
            .expect("shift-tab across delimiter");
        assert_eq!(prev.selection_start, TextPosition::new(0, 6));
        assert_eq!(prev.selection_end, TextPosition::new(0, 7));

        // Enter from (2, 1) appends row and lands in column 1
        let down = markdown_table_step(md, TextPosition::new(2, 6), MarkdownTableStep::Down)
            .expect("enter at last row");
        assert!(down.replace.is_some());
        assert_eq!(down.selection_start, TextPosition::new(3, 6));
    }

    #[test]
    fn list_and_task_continuation_and_exit() {
        let md = "- [x] Done task";
        let plan = markdown_list_or_quote_enter(md, TextPosition::new(0, md.chars().count()))
            .expect("continue task");
        assert_eq!(plan.replace.unwrap().2, "\n- [ ] ");

        let ordered = "  2. Second";
        let plan =
            markdown_list_or_quote_enter(ordered, TextPosition::new(0, ordered.chars().count()))
                .expect("continue ordered");
        assert_eq!(plan.replace.unwrap().2, "\n  3. ");

        let empty_item = "- ";
        let exit = markdown_list_or_quote_enter(empty_item, TextPosition::new(0, 2))
            .expect("exit empty list");
        assert_eq!(
            exit.replace,
            Some((
                TextPosition::new(0, 0),
                TextPosition::new(0, 2),
                String::new()
            ))
        );
    }

    #[test]
    fn toggles_task_checkboxes_cleanly() {
        assert_eq!(
            toggle_markdown_task_line("  - [ ] Buy milk").as_deref(),
            Some("  - [x] Buy milk")
        );
        assert_eq!(
            toggle_markdown_task_line("- [X] Ship v0.3").as_deref(),
            Some("- [ ] Ship v0.3")
        );
        assert_eq!(
            toggle_markdown_task_line("1. [ ] Step one").as_deref(),
            Some("1. [x] Step one")
        );
        // Must NOT corrupt Markdown links inside list items.
        assert_eq!(
            toggle_markdown_task_line("- [x](https://example.com)"),
            None
        );
        assert_eq!(toggle_markdown_task_line("regular line"), None);
    }

    #[test]
    fn fullwidth_whitespace_empty_table_cell_does_not_panic() {
        let md = "| A | B |\n|---|---|\n|\u{3000}|\u{00A0}|";
        let plan = markdown_table_step(md, TextPosition::new(0, 6), MarkdownTableStep::Next)
            .expect("tab into fullwidth-space empty cell");
        assert_eq!(plan.selection_start.line, 2);
        // Must not panic when slicing or computing columns on multibyte whitespace.
        let line = md.lines().nth(2).unwrap();
        let cells = parse_table_row_cells(line);
        assert_eq!(cells.len(), 2);
        assert!(line.is_char_boundary(cells[0].content.start));
        assert!(line.is_char_boundary(cells[1].content.start));
    }

    #[test]
    fn blockquote_table_and_fenced_code_table_boundaries() {
        let quoted = "> | A | B |\n> |---|---|\n> | 1 | 2 |";
        let cells = parse_table_row_cells("> | A | B |");
        assert_eq!(cells.len(), 2);
        assert_eq!(&"> | A | B |"[cells[0].content.clone()], "A");
        assert_eq!(&"> | A | B |"[cells[1].content.clone()], "B");
        assert!(is_cursor_in_markdown_table(quoted, TextPosition::new(2, 4)));

        let fenced = "```markdown\n| A | B |\n|---|---|\n| 1 | 2 |\n```";
        assert!(!is_cursor_in_markdown_table(
            fenced,
            TextPosition::new(3, 2)
        ));
    }

    #[test]
    fn toggle_task_edit_returns_single_character_column_span() {
        assert_eq!(toggle_markdown_task_edit("- [ ] todo"), Some((3, 4, 'x')));
        assert_eq!(toggle_markdown_task_edit("  - [X] done"), Some((5, 6, ' ')));
        assert_eq!(toggle_markdown_task_edit("- [x](https://a.b)"), None);
    }

    #[test]
    fn mutate_markdown_table_handles_rows_and_columns() {
        let md = "| A | B |\n|---|---|\n| 1 | 2 |\n| 3 | 4 |";

        // InsertRowBelow on header inserts as first body row (after delimiter).
        let ins_hdr = mutate_markdown_table(
            md,
            TextPosition::new(0, 2),
            MarkdownTableMutation::InsertRowBelow,
        )
        .expect("insert row below header");
        assert_eq!(
            ins_hdr.replace,
            Some((
                TextPosition::new(1, 9),
                TextPosition::new(1, 9),
                "\n|   |   |".to_owned()
            ))
        );
        assert_eq!(ins_hdr.selection_start, TextPosition::new(2, 2));

        // DeleteRow is rejected on header/delimiter, allowed on body row.
        assert!(mutate_markdown_table(
            md,
            TextPosition::new(0, 2),
            MarkdownTableMutation::DeleteRow
        )
        .is_none());
        let del_row = mutate_markdown_table(
            md,
            TextPosition::new(2, 2),
            MarkdownTableMutation::DeleteRow,
        )
        .expect("delete body row");
        assert_eq!(
            del_row.replace,
            Some((
                TextPosition::new(1, 9),
                TextPosition::new(2, 9),
                String::new()
            ))
        );
        assert_eq!(del_row.selection_start.line, 2);

        // InsertColumnRight inserts a column across header, delimiter, and body rows.
        let ins_col = mutate_markdown_table(
            md,
            TextPosition::new(2, 2),
            MarkdownTableMutation::InsertColumnRight,
        )
        .expect("insert column right");
        let (_, _, replaced) = ins_col.replace.expect("table replacement");
        assert_eq!(
            replaced,
            "| A |   | B |\n|---| --- |---|\n| 1 |   | 2 |\n| 3 |   | 4 |"
        );
        assert_eq!(ins_col.selection_start.line, 2);

        // DeleteColumn removes the targeted column, and refuses when only 1 column exists.
        let del_col = mutate_markdown_table(
            md,
            TextPosition::new(2, 6),
            MarkdownTableMutation::DeleteColumn,
        )
        .expect("delete column");
        let (_, _, replaced) = del_col.replace.expect("table replacement");
        assert_eq!(replaced, "| A |\n|---|\n| 1 |\n| 3 |");

        let single_col = "| A |\n|---|\n| 1 |";
        assert!(mutate_markdown_table(
            single_col,
            TextPosition::new(2, 2),
            MarkdownTableMutation::DeleteColumn
        )
        .is_none());
    }

    #[test]
    fn fenced_code_inner_range_finds_active_code_block_body() {
        let md = "intro\n```rust\nlet x = 1;\nlet y = 2;\n```\noutro";
        assert_eq!(
            markdown_fenced_code_inner_range(md, TextPosition::new(0, 0)),
            None
        );
        assert_eq!(
            markdown_fenced_code_inner_range(md, TextPosition::new(2, 4)),
            Some((TextPosition::new(2, 0), TextPosition::new(3, 10)))
        );
        assert_eq!(
            markdown_fenced_code_inner_range(md, TextPosition::new(5, 0)),
            None
        );
    }

    #[test]
    fn table_tab_pads_short_body_row_to_header_columns() {
        let md = "| A | B | C |\n|---|---|---|\n| 1 |";
        let plan = markdown_table_step(md, TextPosition::new(2, 2), MarkdownTableStep::Next)
            .expect("pad short row on Tab");
        let (start, end, suffix) = plan.replace.expect("padding replacement");
        assert_eq!(start, TextPosition::new(2, 5));
        assert_eq!(end, TextPosition::new(2, 5));
        assert_eq!(suffix, "   |   |");
        assert_eq!(plan.selection_start, TextPosition::new(2, 6));
        assert_eq!(plan.selection_end, TextPosition::new(2, 6));
    }

    #[test]
    fn exports_markdown_table_as_office_compatible_html_and_tsv() {
        let md = "| Name | Score | Notes |\n|:---|:---:|---:|\n| **Ada** | `98` | <ok> & [link](https://example.com) |\n| Bob | 85 | ~~old~~ |";
        let (html, tsv) =
            export_markdown_table_html(md, TextPosition::new(2, 3)).expect("table html");
        assert!(html.contains("border-collapse:collapse"));
        assert!(html.contains("text-align:left;"));
        assert!(html.contains("text-align:center;"));
        assert!(html.contains("text-align:right;"));
        assert!(html.contains("<strong>Ada</strong>"));
        assert!(html.contains("<code "));
        assert!(html.contains("&lt;ok&gt; &amp; <a href=\"https://example.com\">link</a>"));
        assert!(html.contains("<del>old</del>"));
        assert_eq!(
            tsv,
            "Name\tScore\tNotes\nAda\t98\t<ok> & link\nBob\t85\told"
        );
    }
}
