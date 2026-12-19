// SPDX-License-Identifier: GPL-3.0-or-later

//! Clause-aware SQL pretty-printer inspired by DBX's clean layout philosophy:
//! - Major clauses (`SELECT`, `FROM`, `WHERE`, `GROUP BY`, `ORDER BY`, `LIMIT`, ...)
//!   start on their own line at the current block indent.
//! - `JOIN` clauses align with `FROM`; `AND`/`OR` align inside `WHERE`/`HAVING`/`ON`.
//! - Function calls and short parenthesized lists stay compact inline, while
//!   subqueries (`(SELECT ...)`) and `CREATE TABLE (...)` definitions expand cleanly.

use super::lexer::{tokenize, SqlToken, TokenKind};
use crate::{CancellationToken, FormatError, IndentStyle, MAX_FORMAT_OUTPUT_BYTES};

const MAX_SQL_INDENT_DEPTH: usize = 32;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ClauseContext {
    None,
    Select,
    From,
    Where,
    GroupBy,
    OrderBy,
    Set,
    Values,
    InsertInto,
    With,
    CreateTableHeader,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ParenKind {
    /// Inline function call, type argument, or short value list.
    Inline,
    /// Multi-line subquery `(SELECT ...)` or CTE body.
    Subquery,
    /// Multi-line `CREATE TABLE (...)` column/constraint list.
    TableDef,
}

pub(super) fn format_sql(
    input: &str,
    indent_style: IndentStyle,
    cancel: &CancellationToken,
) -> Result<String, FormatError> {
    cancel.check()?;
    let tokens = tokenize(input);
    if tokens.is_empty() {
        return Ok(input.to_owned());
    }

    let indent_unit = match indent_style {
        IndentStyle::Tabs => "\t".to_owned(),
        IndentStyle::Spaces(width) => " ".repeat(usize::from(width.max(1))),
    };

    let mut out = String::with_capacity(input.len() + input.len() / 4);
    let mut base_indent = 0usize;
    let mut clause = ClauseContext::None;
    let mut paren_stack: Vec<(ParenKind, ClauseContext, usize)> = Vec::new();
    let mut case_depth = 0usize;
    let mut between_pending_and = false;

    let mut i = 0usize;
    let len = tokens.len();

    while i < len {
        if i.is_multiple_of(128) {
            cancel.check()?;
            if out.len() > MAX_FORMAT_OUTPUT_BYTES {
                return Err(FormatError::OutputTooLarge {
                    actual_bytes: out.len(),
                    limit_bytes: MAX_FORMAT_OUTPUT_BYTES,
                });
            }
        }

        let tok = &tokens[i];
        let prev = i.checked_sub(1).map(|idx| &tokens[idx]);

        // --- Comments ---
        if tok.kind == TokenKind::LineComment {
            let is_trailing = tok.newlines_before == 0
                && !out.is_empty()
                && !out.ends_with('\n')
                && !is_line_only_indent(&out);
            if is_trailing {
                out.push(' ');
            } else {
                if !out.is_empty() && !out.ends_with('\n') && !is_line_only_indent(&out) {
                    push_newline(
                        &mut out,
                        active_indent(base_indent, clause, &paren_stack),
                        &indent_unit,
                    );
                }
                if tok.newlines_before >= 2 && !out.is_empty() {
                    ensure_blank_line_before_indent(
                        &mut out,
                        active_indent(base_indent, clause, &paren_stack),
                        &indent_unit,
                    );
                }
            }
            out.push_str(&tok.text);
            if i + 1 < len {
                push_newline(
                    &mut out,
                    active_indent(base_indent, clause, &paren_stack),
                    &indent_unit,
                );
            }
            i += 1;
            continue;
        }
        if tok.kind == TokenKind::BlockComment {
            if needs_space_before(&out, prev, tok) {
                out.push(' ');
            }
            out.push_str(&tok.text);
            i += 1;
            continue;
        }

        // --- Statement terminator `;` ---
        if tok.kind == TokenKind::Semicolon {
            trim_trailing_spaces(&mut out);
            out.push(';');
            clause = ClauseContext::None;
            between_pending_and = false;
            i += 1;
            consume_trailing_line_comment(&tokens, &mut i, &mut out);
            if i < len {
                out.push('\n');
                out.push('\n');
                push_indent(&mut out, base_indent, &indent_unit);
            }
            continue;
        }

        // --- Parentheses ---
        if tok.kind == TokenKind::OpenParen {
            let kind = classify_open_paren(&tokens, i, clause);
            match kind {
                ParenKind::Inline => {
                    if needs_space_before_open_paren(&out, prev, clause) {
                        out.push(' ');
                    }
                    out.push('(');
                    paren_stack.push((ParenKind::Inline, clause, base_indent));
                }
                ParenKind::Subquery => {
                    if !out.is_empty()
                        && !out.ends_with('\n')
                        && !out.ends_with(' ')
                        && !out.ends_with('(')
                    {
                        out.push(' ');
                    }
                    out.push('(');
                    paren_stack.push((ParenKind::Subquery, clause, base_indent));
                    base_indent = (base_indent + 1).min(MAX_SQL_INDENT_DEPTH);
                    clause = ClauseContext::None;
                    push_newline(&mut out, base_indent, &indent_unit);
                }
                ParenKind::TableDef => {
                    if !out.is_empty() && !out.ends_with(' ') && !out.ends_with('\n') {
                        out.push(' ');
                    }
                    out.push('(');
                    i += 1;
                    format_table_def_body(
                        &tokens,
                        &mut i,
                        &mut out,
                        base_indent,
                        &indent_unit,
                        cancel,
                    )?;
                    clause = ClauseContext::None;
                    continue;
                }
            }
            i += 1;
            continue;
        }

        if tok.kind == TokenKind::CloseParen {
            if let Some((kind, saved_clause, saved_indent)) = paren_stack.pop() {
                match kind {
                    ParenKind::Inline => {
                        trim_trailing_spaces(&mut out);
                        out.push(')');
                    }
                    ParenKind::Subquery | ParenKind::TableDef => {
                        base_indent = saved_indent;
                        clause = saved_clause;
                        push_newline(&mut out, base_indent, &indent_unit);
                        out.push(')');
                    }
                }
            } else {
                trim_trailing_spaces(&mut out);
                out.push(')');
            }
            i += 1;
            continue;
        }

        // --- Comma ---
        if tok.kind == TokenKind::Comma {
            trim_trailing_spaces(&mut out);
            out.push(',');
            i += 1;
            let in_inline_paren = paren_stack
                .last()
                .is_some_and(|(k, _, _)| *k == ParenKind::Inline);
            let in_table_def = paren_stack
                .last()
                .is_some_and(|(k, _, _)| *k == ParenKind::TableDef);

            if in_table_def || (!in_inline_paren && clause == ClauseContext::With) {
                consume_trailing_line_comment(&tokens, &mut i, &mut out);
                push_newline(&mut out, base_indent, &indent_unit);
            } else if !in_inline_paren
                && matches!(
                    clause,
                    ClauseContext::Select
                        | ClauseContext::Set
                        | ClauseContext::Values
                        | ClauseContext::GroupBy
                        | ClauseContext::OrderBy
                )
            {
                consume_trailing_line_comment(&tokens, &mut i, &mut out);
                push_newline(&mut out, base_indent + 1, &indent_unit);
            } else {
                out.push(' ');
            }
            continue;
        }

        // --- Tight punctuation: `.`, `::`, `->`, `->>` ---
        if matches!(
            tok.kind,
            TokenKind::Dot | TokenKind::DoubleColon | TokenKind::Arrow
        ) {
            trim_trailing_spaces(&mut out);
            out.push_str(&tok.text);
            i += 1;
            continue;
        }

        // --- Multi-word & single-word SQL clause breaks (only outside inline parens) ---
        let in_inline_paren = paren_stack
            .last()
            .is_some_and(|(k, _, _)| *k == ParenKind::Inline);

        if !in_inline_paren && tok.kind == TokenKind::Word {
            let after_dot_or_op =
                prev.is_some_and(|p| matches!(p.kind, TokenKind::Dot | TokenKind::Operator));
            if !after_dot_or_op {
                if let Some((consumed, text, next_clause, indent_body_after)) =
                    match_major_clause(&tokens, i)
                {
                    if !out.is_empty() && !out.ends_with('\n') && !is_line_only_indent(&out) {
                        push_newline(&mut out, base_indent, &indent_unit);
                    }
                    out.push_str(text);
                    clause = next_clause;
                    between_pending_and = false;

                    // For multi-item SELECT / SET / VALUES / GROUP BY / ORDER BY clauses,
                    // break to indented body unless trivial.
                    if indent_body_after && should_break_clause_body(&tokens, i + consumed) {
                        push_newline(&mut out, base_indent + 1, &indent_unit);
                    }
                    i += consumed;
                    continue;
                }
            }

            if let Some((consumed, text)) = match_join_clause(&tokens, i) {
                if !out.is_empty() && !out.ends_with('\n') && !is_line_only_indent(&out) {
                    push_newline(&mut out, base_indent, &indent_unit);
                }
                out.push_str(text);
                clause = ClauseContext::From;
                between_pending_and = false;
                i += consumed;
                continue;
            }

            // `AND` / `OR` inside WHERE / HAVING / ON (skip the `AND` that belongs to `BETWEEN a AND b`).
            if (tok.is_word("AND") || tok.is_word("OR"))
                && matches!(clause, ClauseContext::Where | ClauseContext::From)
            {
                if tok.is_word("AND") && between_pending_and {
                    between_pending_and = false;
                    if needs_space_before(&out, prev, tok) {
                        out.push(' ');
                    }
                    out.push_str("AND");
                    i += 1;
                    continue;
                }
                push_newline(&mut out, base_indent + 1, &indent_unit);
                out.push_str(&tok.upper);
                i += 1;
                continue;
            }

            if tok.is_word("BETWEEN") {
                between_pending_and = true;
            }

            // `CASE ... WHEN ... THEN ... ELSE ... END`
            if tok.is_word("CASE") {
                if needs_space_before(&out, prev, tok) {
                    out.push(' ');
                }
                out.push_str("CASE");
                case_depth += 1;
                i += 1;
                continue;
            }
            if case_depth > 0 && (tok.is_word("WHEN") || tok.is_word("ELSE")) {
                push_newline(&mut out, base_indent + case_depth + 1, &indent_unit);
                out.push_str(&tok.upper);
                i += 1;
                continue;
            }
            if case_depth > 0 && tok.is_word("END") {
                case_depth -= 1;
                push_newline(&mut out, base_indent + case_depth + 1, &indent_unit);
                out.push_str("END");
                i += 1;
                continue;
            }
        }

        // --- Ordinary token ---
        if needs_space_before(&out, prev, tok) {
            out.push(' ');
        }
        let after_dot = prev.is_some_and(|p| p.kind == TokenKind::Dot);
        if tok.kind == TokenKind::Word && !after_dot && is_sql_keyword(&tok.upper) {
            out.push_str(&tok.upper);
        } else {
            out.push_str(&tok.text);
        }
        i += 1;
    }

    // Trim trailing horizontal whitespace on the final line.
    trim_trailing_spaces(&mut out);
    Ok(out)
}

fn consume_trailing_line_comment(tokens: &[SqlToken], i: &mut usize, out: &mut String) {
    if let Some(next) = tokens.get(*i) {
        if next.kind == TokenKind::LineComment && next.newlines_before == 0 {
            out.push(' ');
            out.push_str(&next.text);
            *i += 1;
        }
    }
}

fn ensure_blank_line_before_indent(out: &mut String, indent: usize, indent_unit: &str) {
    trim_trailing_spaces(out);
    if !out.ends_with("\n\n") {
        if !out.ends_with('\n') {
            out.push('\n');
        }
        out.push('\n');
    }
    push_indent(out, indent, indent_unit);
}

enum TableDefEntry<'a> {
    Comment {
        text: &'a str,
        blank_before: bool,
    },
    Definition {
        tokens: &'a [SqlToken],
        has_comma: bool,
        trailing_comment: Option<&'a str>,
        blank_before: bool,
    },
}

fn is_table_constraint_start(tok: &SqlToken) -> bool {
    tok.kind == TokenKind::Word
        && matches!(
            tok.upper.as_str(),
            "PRIMARY"
                | "UNIQUE"
                | "FOREIGN"
                | "CONSTRAINT"
                | "CHECK"
                | "INDEX"
                | "KEY"
                | "FULLTEXT"
                | "SPATIAL"
                | "PARTITION"
        )
}

fn format_table_def_body(
    tokens: &[SqlToken],
    i: &mut usize,
    out: &mut String,
    base_indent: usize,
    indent_unit: &str,
    cancel: &CancellationToken,
) -> Result<(), FormatError> {
    let mut entries: Vec<TableDefEntry<'_>> = Vec::new();
    let len = tokens.len();
    let mut closed = false;

    while *i < len {
        if (*i).is_multiple_of(128) {
            cancel.check()?;
        }
        let tok = &tokens[*i];
        if tok.kind == TokenKind::CloseParen {
            *i += 1;
            closed = true;
            break;
        }
        if tok.kind == TokenKind::LineComment || tok.kind == TokenKind::BlockComment {
            entries.push(TableDefEntry::Comment {
                text: &tok.text,
                blank_before: tok.newlines_before >= 2,
            });
            *i += 1;
            continue;
        }

        let start = *i;
        let blank_before = tok.newlines_before >= 2;
        let mut depth = 0usize;
        let mut has_comma = false;
        while *i < len {
            match tokens[*i].kind {
                TokenKind::OpenParen => {
                    depth += 1;
                    *i += 1;
                }
                TokenKind::CloseParen => {
                    if depth == 0 {
                        break;
                    }
                    depth -= 1;
                    *i += 1;
                }
                TokenKind::Comma if depth == 0 => {
                    has_comma = true;
                    break;
                }
                TokenKind::LineComment if depth == 0 => {
                    break;
                }
                _ => {
                    *i += 1;
                }
            }
        }
        let def_end = *i;
        if has_comma {
            *i += 1;
        }
        let mut trailing_comment = None;
        if let Some(next) = tokens.get(*i) {
            if next.kind == TokenKind::LineComment && next.newlines_before == 0 {
                trailing_comment = Some(next.text.as_str());
                *i += 1;
            }
        }
        if def_end > start {
            entries.push(TableDefEntry::Definition {
                tokens: &tokens[start..def_end],
                has_comma,
                trailing_comment,
                blank_before,
            });
        }
    }

    if entries.is_empty() {
        if closed {
            out.push(')');
        }
        return Ok(());
    }

    // Compute aligned column-name and column-type widths across ordinary column definitions.
    const MAX_ALIGN_COL_NAME: usize = 24;
    const MAX_ALIGN_TYPE_WIDTH: usize = 18;
    const MAX_ALIGN_INLINE_COMMENT_COL: usize = 108;
    const MAX_ALIGN_COMMENT_COL: usize = 56;
    let mut col_def_count = 0usize;
    let mut max_name_width = 0usize;
    let mut constrained_type_count = 0usize;
    let mut max_type_width = 0usize;

    for entry in &entries {
        if let TableDefEntry::Definition { tokens: def, .. } = entry {
            if def.len() >= 2 && !is_table_constraint_start(&def[0]) {
                let w = display_width(&def[0].text);
                if w <= MAX_ALIGN_COL_NAME {
                    col_def_count += 1;
                    max_name_width = max_name_width.max(w);
                }
                let type_end = column_type_end(def);
                if type_end > 1 && type_end < def.len() {
                    let type_str = render_sql_slice(&def[1..type_end]);
                    let tw = display_width(&type_str);
                    if tw <= MAX_ALIGN_TYPE_WIDTH {
                        constrained_type_count += 1;
                        max_type_width = max_type_width.max(tw);
                    }
                }
            }
        }
    }
    let align_name_to = if col_def_count >= 2 {
        Some(max_name_width + 2)
    } else {
        None
    };
    let align_type_to = if constrained_type_count >= 2 {
        Some(max_type_width + 2)
    } else {
        None
    };

    // Compute aligned inline `COMMENT '...'` column across ordinary column definitions.
    let mut inline_comment_count = 0usize;
    let mut max_inline_comment_prefix_width = 0usize;
    for entry in &entries {
        if let TableDefEntry::Definition { tokens: def, .. } = entry {
            if let Some(prefix_width) =
                table_def_inline_comment_prefix_width(def, align_name_to, align_type_to)
            {
                inline_comment_count += 1;
                if prefix_width <= MAX_ALIGN_INLINE_COMMENT_COL {
                    max_inline_comment_prefix_width =
                        max_inline_comment_prefix_width.max(prefix_width);
                }
            }
        }
    }
    let align_inline_comment_to =
        if inline_comment_count >= 2 && max_inline_comment_prefix_width > 0 {
            Some(max_inline_comment_prefix_width + 2)
        } else {
            None
        };

    // Pre-render each definition body so trailing comments can align cleanly.
    let mut rendered: Vec<Option<String>> = Vec::with_capacity(entries.len());
    let mut trailing_count = 0usize;
    let mut max_comment_body_width = 0usize;
    for entry in &entries {
        match entry {
            TableDefEntry::Comment { .. } => rendered.push(None),
            TableDefEntry::Definition {
                tokens: def,
                has_comma,
                trailing_comment,
                ..
            } => {
                let body = render_table_def_line(
                    def,
                    *has_comma,
                    align_name_to,
                    align_type_to,
                    align_inline_comment_to,
                );
                if trailing_comment.is_some() {
                    trailing_count += 1;
                    let w = display_width(&body);
                    if w <= MAX_ALIGN_COMMENT_COL {
                        max_comment_body_width = max_comment_body_width.max(w);
                    }
                }
                rendered.push(Some(body));
            }
        }
    }
    let align_comment_to = if trailing_count >= 2 && max_comment_body_width > 0 {
        Some(max_comment_body_width + 2)
    } else {
        None
    };

    let body_indent = base_indent + 1;
    for (idx, entry) in entries.iter().enumerate() {
        let blank_before = match entry {
            TableDefEntry::Comment { blank_before, .. }
            | TableDefEntry::Definition { blank_before, .. } => *blank_before,
        };
        if idx > 0 && blank_before {
            out.push('\n');
        }
        push_newline(out, body_indent, indent_unit);
        match entry {
            TableDefEntry::Comment { text, .. } => {
                out.push_str(text);
            }
            TableDefEntry::Definition {
                trailing_comment, ..
            } => {
                let body = rendered[idx].as_deref().unwrap_or("");
                out.push_str(body);
                if let Some(comment) = trailing_comment {
                    let body_len = display_width(body);
                    let pad = match align_comment_to {
                        Some(target) if body_len < target => target - body_len,
                        _ => 2,
                    };
                    for _ in 0..pad {
                        out.push(' ');
                    }
                    out.push_str(comment);
                }
            }
        }
    }

    if closed {
        push_newline(out, base_indent, indent_unit);
        out.push(')');
    }
    Ok(())
}

/// Return the exclusive token index where a column's SQL data type ends
/// (starting at `def[1]`), separating type specifications like
/// `BIGINT UNSIGNED`, `DECIMAL(10, 2)`, or `TIMESTAMP WITH TIME ZONE` from
/// column constraints like `NOT NULL`, `DEFAULT`, `PRIMARY KEY`, etc.
fn column_type_end(def: &[SqlToken]) -> usize {
    let len = def.len();
    if len <= 1 {
        return len;
    }
    let mut idx = 1usize;

    // Base type identifier (possibly schema-qualified, e.g. `public.status_enum`).
    idx += 1;
    while idx + 1 < len && def[idx].kind == TokenKind::Dot {
        idx += 2;
    }

    // Consume multi-word type modifiers and parenthesized precision/enum args.
    while idx < len {
        let tok = &def[idx];
        if tok.kind == TokenKind::OpenParen {
            let mut depth = 1usize;
            idx += 1;
            while idx < len && depth > 0 {
                match def[idx].kind {
                    TokenKind::OpenParen => depth += 1,
                    TokenKind::CloseParen => depth -= 1,
                    _ => {}
                }
                idx += 1;
            }
            continue;
        }
        if tok.kind == TokenKind::Word {
            match tok.upper.as_str() {
                "UNSIGNED" | "SIGNED" | "ZEROFILL" | "PRECISION" | "VARYING" => {
                    idx += 1;
                    continue;
                }
                "WITH" | "WITHOUT"
                    if idx + 2 < len
                        && def[idx + 1].is_word("TIME")
                        && def[idx + 2].is_word("ZONE") =>
                {
                    idx += 3;
                    continue;
                }
                _ => {}
            }
        }
        break;
    }

    idx
}

fn render_sql_slice(slice: &[SqlToken]) -> String {
    let mut out = String::new();
    for (idx, tok) in slice.iter().enumerate() {
        let prev = idx.checked_sub(1).map(|p| &slice[p]);
        if idx > 0 {
            match tok.kind {
                TokenKind::OpenParen => {
                    if needs_space_before_open_paren(&out, prev, ClauseContext::None) {
                        out.push(' ');
                    }
                }
                TokenKind::CloseParen
                | TokenKind::Comma
                | TokenKind::Dot
                | TokenKind::DoubleColon
                | TokenKind::Arrow => {
                    trim_trailing_spaces(&mut out);
                }
                _ => {
                    if needs_space_before(&out, prev, tok) {
                        out.push(' ');
                    }
                }
            }
        }
        let after_dot = prev.is_some_and(|p| p.kind == TokenKind::Dot);
        if tok.kind == TokenKind::Word && !after_dot && is_sql_keyword(&tok.upper) {
            out.push_str(&tok.upper);
        } else {
            out.push_str(&tok.text);
        }
        if tok.kind == TokenKind::Comma {
            out.push(' ');
        }
    }
    trim_trailing_spaces(&mut out);
    out
}

/// Return the token index of a top-level inline `COMMENT` clause inside a column definition
/// (starting at `type_end`), e.g. `NOT NULL DEFAULT 0 COMMENT '数量'`.
fn find_inline_comment_start(def: &[SqlToken], type_end: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (offset, tok) in def.get(type_end..)?.iter().enumerate() {
        match tok.kind {
            TokenKind::OpenParen => depth += 1,
            TokenKind::CloseParen => depth = depth.saturating_sub(1),
            TokenKind::Word if depth == 0 && tok.is_word("COMMENT") => {
                let idx = type_end + offset;
                if idx + 1 < def.len() {
                    return Some(idx);
                }
            }
            _ => {}
        }
    }
    None
}

fn render_table_def_prefix(
    def: &[SqlToken],
    type_end: usize,
    constraint_end: usize,
    align_name_to: Option<usize>,
    align_type_to: Option<usize>,
) -> String {
    let mut line = String::new();
    let name_text = &def[0].text;
    line.push_str(name_text);
    let name_len = display_width(name_text);
    let name_pad = match align_name_to {
        Some(target) if name_len < target => target - name_len,
        _ => 1,
    };
    for _ in 0..name_pad {
        line.push(' ');
    }

    let type_str = render_sql_slice(&def[1..type_end]);
    line.push_str(&type_str);

    if type_end < constraint_end {
        let type_len = display_width(&type_str);
        let type_pad = match align_type_to {
            Some(target) if type_len < target => target - type_len,
            _ => 1,
        };
        for _ in 0..type_pad {
            line.push(' ');
        }
        line.push_str(&render_sql_slice(&def[type_end..constraint_end]));
    }

    trim_trailing_spaces(&mut line);
    line
}

fn table_def_inline_comment_prefix_width(
    def: &[SqlToken],
    align_name_to: Option<usize>,
    align_type_to: Option<usize>,
) -> Option<usize> {
    if def.len() < 2 || is_table_constraint_start(&def[0]) {
        return None;
    }
    let type_end = column_type_end(def);
    let comment_start = find_inline_comment_start(def, type_end)?;
    let prefix =
        render_table_def_prefix(def, type_end, comment_start, align_name_to, align_type_to);
    Some(display_width(&prefix))
}

fn render_table_def_line(
    def: &[SqlToken],
    has_comma: bool,
    align_name_to: Option<usize>,
    align_type_to: Option<usize>,
    align_inline_comment_to: Option<usize>,
) -> String {
    let is_col_def = def.len() >= 2 && !is_table_constraint_start(&def[0]);
    if !is_col_def {
        let mut line = render_sql_slice(def);
        if has_comma {
            line.push(',');
        }
        return line;
    }

    let type_end = column_type_end(def);
    let inline_comment = find_inline_comment_start(def, type_end);
    let constraint_end = inline_comment.unwrap_or(def.len());
    let mut line =
        render_table_def_prefix(def, type_end, constraint_end, align_name_to, align_type_to);

    if let Some(comment_start) = inline_comment {
        let prefix_len = display_width(&line);
        let comment_pad = match align_inline_comment_to {
            Some(target) if prefix_len < target => target - prefix_len,
            _ if type_end == comment_start => {
                let type_str = render_sql_slice(&def[1..type_end]);
                let type_len = display_width(&type_str);
                match align_type_to {
                    Some(target) if type_len < target => target - type_len,
                    _ => 1,
                }
            }
            _ => 2,
        };
        for _ in 0..comment_pad {
            line.push(' ');
        }
        line.push_str(&render_sql_slice(&def[comment_start..]));
    }

    trim_trailing_spaces(&mut line);
    if has_comma {
        line.push(',');
    }
    line
}

fn active_indent(
    base_indent: usize,
    clause: ClauseContext,
    paren_stack: &[(ParenKind, ClauseContext, usize)],
) -> usize {
    if paren_stack
        .last()
        .is_some_and(|(k, _, _)| *k == ParenKind::TableDef)
    {
        return base_indent;
    }
    match clause {
        ClauseContext::Select
        | ClauseContext::Where
        | ClauseContext::Set
        | ClauseContext::Values
        | ClauseContext::GroupBy
        | ClauseContext::OrderBy => base_indent + 1,
        _ => base_indent,
    }
}

fn classify_open_paren(tokens: &[SqlToken], open_idx: usize, clause: ClauseContext) -> ParenKind {
    if clause == ClauseContext::CreateTableHeader {
        return ParenKind::TableDef;
    }
    if let Some(next) = tokens.get(open_idx + 1) {
        if next.is_word("SELECT") || next.is_word("WITH") {
            return ParenKind::Subquery;
        }
    }
    ParenKind::Inline
}

/// Break after `SELECT` / `SET` when there are multiple comma-separated items
/// before the next major clause (keeps `SELECT *` and `SELECT COUNT(*)` compact).
fn should_break_clause_body(tokens: &[SqlToken], start: usize) -> bool {
    let mut depth = 0usize;
    let mut commas = 0usize;
    let mut count = 0usize;
    for tok in &tokens[start..] {
        match tok.kind {
            TokenKind::OpenParen => depth += 1,
            TokenKind::CloseParen => {
                if depth == 0 {
                    break;
                }
                depth -= 1;
            }
            TokenKind::Semicolon if depth == 0 => break,
            TokenKind::Comma if depth == 0 => commas += 1,
            TokenKind::Word if depth == 0 => {
                if matches!(
                    tok.upper.as_str(),
                    "FROM"
                        | "WHERE"
                        | "GROUP"
                        | "ORDER"
                        | "HAVING"
                        | "LIMIT"
                        | "UNION"
                        | "RETURNING"
                        | "ON"
                ) {
                    break;
                }
            }
            _ => {}
        }
        count += 1;
        if commas >= 1 {
            return true;
        }
        if count > 256 {
            break;
        }
    }
    false
}

/// Match a top-level clause starting at `tokens[i]`.
/// Returns `(tokens_consumed, canonical_text, next_clause_context, break_body_if_multi)`.
fn match_major_clause(
    tokens: &[SqlToken],
    i: usize,
) -> Option<(usize, &'static str, ClauseContext, bool)> {
    let w0 = tokens.get(i)?.upper.as_str();
    let w1 = tokens.get(i + 1).map(|t| t.upper.as_str());
    let w2 = tokens.get(i + 2).map(|t| t.upper.as_str());

    match (w0, w1, w2) {
        ("CREATE", Some("OR"), Some("REPLACE")) => {
            Some((3, "CREATE OR REPLACE", ClauseContext::None, false))
        }
        ("CREATE", Some("TEMP" | "TEMPORARY"), Some("TABLE")) => Some((
            3,
            "CREATE TEMPORARY TABLE",
            ClauseContext::CreateTableHeader,
            false,
        )),
        ("CREATE", Some("TABLE"), _) => {
            Some((2, "CREATE TABLE", ClauseContext::CreateTableHeader, false))
        }
        ("INSERT", Some("INTO"), _) => Some((2, "INSERT INTO", ClauseContext::InsertInto, false)),
        ("DELETE", Some("FROM"), _) => Some((2, "DELETE FROM", ClauseContext::From, false)),
        ("GROUP", Some("BY"), _) => Some((2, "GROUP BY", ClauseContext::GroupBy, true)),
        ("ORDER", Some("BY"), _) => Some((2, "ORDER BY", ClauseContext::OrderBy, true)),
        ("UNION", Some("ALL"), _) => Some((2, "UNION ALL", ClauseContext::None, false)),
        ("INTERSECT", Some("ALL"), _) => Some((2, "INTERSECT ALL", ClauseContext::None, false)),
        ("EXCEPT", Some("ALL"), _) => Some((2, "EXCEPT ALL", ClauseContext::None, false)),
        ("ON", Some("DUPLICATE"), Some("KEY"))
            if tokens.get(i + 3).is_some_and(|t| t.is_word("UPDATE")) =>
        {
            Some((4, "ON DUPLICATE KEY UPDATE", ClauseContext::Set, true))
        }
        ("ON", Some("CONFLICT"), _) => Some((2, "ON CONFLICT", ClauseContext::None, false)),
        ("DO", Some("UPDATE"), _) => Some((2, "DO UPDATE", ClauseContext::None, false)),
        ("DO", Some("NOTHING"), _) => Some((2, "DO NOTHING", ClauseContext::None, false)),
        ("SELECT", Some("DISTINCT"), _) => {
            Some((2, "SELECT DISTINCT", ClauseContext::Select, true))
        }
        ("SELECT", _, _) => Some((1, "SELECT", ClauseContext::Select, true)),
        ("FROM", _, _) => Some((1, "FROM", ClauseContext::From, false)),
        ("WHERE", _, _) => Some((1, "WHERE", ClauseContext::Where, false)),
        ("HAVING", _, _) => Some((1, "HAVING", ClauseContext::Where, false)),
        ("LIMIT", _, _) => Some((1, "LIMIT", ClauseContext::None, false)),
        ("OFFSET", _, _) => Some((1, "OFFSET", ClauseContext::None, false)),
        ("RETURNING", _, _) => Some((1, "RETURNING", ClauseContext::Select, true)),
        ("VALUES", _, _) => Some((1, "VALUES", ClauseContext::Values, true)),
        ("UPDATE", _, _) => Some((1, "UPDATE", ClauseContext::None, false)),
        ("SET", _, _) => Some((1, "SET", ClauseContext::Set, true)),
        ("WITH", Some("RECURSIVE"), _) => Some((2, "WITH RECURSIVE", ClauseContext::With, false)),
        ("WITH", _, _) => Some((1, "WITH", ClauseContext::With, false)),
        ("UNION", _, _) => Some((1, "UNION", ClauseContext::None, false)),
        ("INTERSECT", _, _) => Some((1, "INTERSECT", ClauseContext::None, false)),
        ("EXCEPT", _, _) => Some((1, "EXCEPT", ClauseContext::None, false)),
        _ => None,
    }
}

fn match_join_clause(tokens: &[SqlToken], i: usize) -> Option<(usize, &'static str)> {
    let w0 = tokens.get(i)?.upper.as_str();
    let w1 = tokens.get(i + 1).map(|t| t.upper.as_str());
    let w2 = tokens.get(i + 2).map(|t| t.upper.as_str());

    match (w0, w1, w2) {
        ("LEFT", Some("OUTER"), Some("JOIN")) => Some((3, "LEFT OUTER JOIN")),
        ("RIGHT", Some("OUTER"), Some("JOIN")) => Some((3, "RIGHT OUTER JOIN")),
        ("FULL", Some("OUTER"), Some("JOIN")) => Some((3, "FULL OUTER JOIN")),
        ("LEFT", Some("JOIN"), _) => Some((2, "LEFT JOIN")),
        ("RIGHT", Some("JOIN"), _) => Some((2, "RIGHT JOIN")),
        ("INNER", Some("JOIN"), _) => Some((2, "INNER JOIN")),
        ("FULL", Some("JOIN"), _) => Some((2, "FULL JOIN")),
        ("CROSS", Some("JOIN"), _) => Some((2, "CROSS JOIN")),
        ("NATURAL", Some("JOIN"), _) => Some((2, "NATURAL JOIN")),
        ("JOIN", _, _) => Some((1, "JOIN")),
        _ => None,
    }
}

fn needs_space_before_open_paren(
    out: &str,
    prev: Option<&SqlToken>,
    clause: ClauseContext,
) -> bool {
    if out.is_empty()
        || out.ends_with('\n')
        || out.ends_with(' ')
        || out.ends_with('\t')
        || out.ends_with('(')
    {
        return false;
    }
    let Some(prev) = prev else {
        return false;
    };
    // Function call `COUNT(...)`, `COALESCE(...)` has no space before `(`.
    // Keywords like `IN (...)`, `VALUES (...)`, `EXISTS (...)`, `AND (...)` do.
    match prev.kind {
        TokenKind::Word => {
            if clause == ClauseContext::InsertInto {
                return true;
            }
            if prev.upper == "VALUES" && clause == ClauseContext::Set {
                return false;
            }
            matches!(
                prev.upper.as_str(),
                "IN" | "NOT"
                    | "AND"
                    | "OR"
                    | "VALUES"
                    | "AS"
                    | "ON"
                    | "USING"
                    | "OVER"
                    | "WHERE"
                    | "HAVING"
                    | "CASE"
                    | "WHEN"
                    | "THEN"
                    | "ELSE"
            )
        }
        TokenKind::Operator | TokenKind::Comma => true,
        _ => false,
    }
}

fn needs_space_before(out: &str, prev: Option<&SqlToken>, current: &SqlToken) -> bool {
    if out.is_empty() || out.ends_with('\n') || out.ends_with(' ') || out.ends_with('\t') {
        return false;
    }
    let Some(prev) = prev else {
        return false;
    };
    if matches!(
        prev.kind,
        TokenKind::OpenParen | TokenKind::Dot | TokenKind::DoubleColon | TokenKind::Arrow
    ) {
        return false;
    }
    // Unary minus after `(` or operator/comma/keyword.
    if prev.kind == TokenKind::Operator && prev.text == "-" && current.kind == TokenKind::Number {
        // Keep `-1` tight when `-` immediately followed a space or `(`.
        if out.ends_with(" -") || out.ends_with("(-") || out.ends_with("\n-") {
            return false;
        }
    }
    true
}

fn push_newline(out: &mut String, indent: usize, unit: &str) {
    trim_trailing_spaces(out);
    out.push('\n');
    push_indent(out, indent, unit);
}

fn push_indent(out: &mut String, indent: usize, unit: &str) {
    for _ in 0..indent {
        out.push_str(unit);
    }
}

fn trim_trailing_spaces(out: &mut String) {
    while out.ends_with(' ') || out.ends_with('\t') {
        out.pop();
    }
}

fn is_line_only_indent(out: &str) -> bool {
    match out.rfind('\n') {
        Some(pos) => out[pos + 1..].bytes().all(|b| b == b' ' || b == b'\t'),
        None => out.bytes().all(|b| b == b' ' || b == b'\t'),
    }
}

/// Approximate monospace display column width (CJK / fullwidth characters = 2 columns).
fn display_width(text: &str) -> usize {
    text.chars().map(char_display_width).sum()
}

fn char_display_width(ch: char) -> usize {
    if ch.is_ascii() {
        return 1;
    }
    let code = ch as u32;
    if matches!(
        code,
        0x1100..=0x115F
            | 0x2E80..=0x303E
            | 0x3040..=0xA4CF
            | 0xAC00..=0xD7A3
            | 0xF900..=0xFAFF
            | 0xFE10..=0xFE19
            | 0xFE30..=0xFE6F
            | 0xFF01..=0xFF60
            | 0xFFE0..=0xFFE6
            | 0x20000..=0x3FFFD
    ) {
        2
    } else {
        1
    }
}

fn is_sql_keyword(upper: &str) -> bool {
    matches!(
        upper,
        "SELECT"
            | "DISTINCT"
            | "FROM"
            | "WHERE"
            | "AND"
            | "OR"
            | "NOT"
            | "IN"
            | "IS"
            | "NULL"
            | "TRUE"
            | "FALSE"
            | "AS"
            | "ON"
            | "USING"
            | "JOIN"
            | "INNER"
            | "LEFT"
            | "RIGHT"
            | "FULL"
            | "OUTER"
            | "CROSS"
            | "NATURAL"
            | "GROUP"
            | "BY"
            | "HAVING"
            | "ORDER"
            | "ASC"
            | "DESC"
            | "NULLS"
            | "FIRST"
            | "LAST"
            | "LIMIT"
            | "OFFSET"
            | "FETCH"
            | "NEXT"
            | "ROWS"
            | "ONLY"
            | "UNION"
            | "ALL"
            | "INTERSECT"
            | "EXCEPT"
            | "INSERT"
            | "INTO"
            | "VALUES"
            | "UPDATE"
            | "SET"
            | "DELETE"
            | "RETURNING"
            | "WITH"
            | "RECURSIVE"
            | "CREATE"
            | "ALTER"
            | "DROP"
            | "TABLE"
            | "INDEX"
            | "VIEW"
            | "IF"
            | "EXISTS"
            | "PRIMARY"
            | "FOREIGN"
            | "KEY"
            | "REFERENCES"
            | "UNIQUE"
            | "DEFAULT"
            | "CHECK"
            | "CONSTRAINT"
            | "CASE"
            | "WHEN"
            | "THEN"
            | "ELSE"
            | "END"
            | "BETWEEN"
            | "LIKE"
            | "ILIKE"
            | "CAST"
            | "OVER"
            | "PARTITION"
            | "WINDOW"
            | "CONFLICT"
            | "DO"
            | "NOTHING"
            | "CASCADE"
            | "RESTRICT"
            | "TEMPORARY"
            | "TEMP"
            | "REPLACE"
            | "ADD"
            | "COLUMN"
            | "RENAME"
            | "TO"
            | "COMMENT"
            | "AUTO_INCREMENT"
            | "UNSIGNED"
            | "SIGNED"
            | "ZEROFILL"
            | "CURRENT_TIMESTAMP"
            | "CURRENT_DATE"
            | "CURRENT_TIME"
            | "COLLATE"
            | "CHARACTER"
            | "CHARSET"
            | "ENGINE"
            | "GENERATED"
            | "ALWAYS"
            | "STORED"
            | "VIRTUAL"
            | "DUPLICATE"
            | "PRECISION"
            | "VARYING"
            | "WITHOUT"
    )
}
