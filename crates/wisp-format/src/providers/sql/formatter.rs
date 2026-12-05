// SPDX-License-Identifier: MIT OR Apache-2.0

//! Clause-aware SQL pretty-printer inspired by DBX's clean layout philosophy:
//! - Major clauses (`SELECT`, `FROM`, `WHERE`, `GROUP BY`, `ORDER BY`, `LIMIT`, ...)
//!   start on their own line at the current block indent.
//! - `JOIN` clauses align with `FROM`; `AND`/`OR` align inside `WHERE`/`HAVING`/`ON`.
//! - Function calls and short parenthesized lists stay compact inline, while
//!   subqueries (`(SELECT ...)`) and `CREATE TABLE (...)` definitions expand cleanly.

use super::lexer::{tokenize, SqlToken, TokenKind};
use crate::{CancellationToken, FormatError, IndentStyle};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ClauseContext {
    None,
    Select,
    From,
    Where,
    GroupBy,
    OrderBy,
    Set,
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
        }

        let tok = &tokens[i];
        let prev = i.checked_sub(1).map(|idx| &tokens[idx]);

        // --- Comments ---
        if tok.kind == TokenKind::LineComment {
            if !out.is_empty() && !out.ends_with('\n') {
                out.push(' ');
            }
            out.push_str(&tok.text);
            push_newline(
                &mut out,
                active_indent(base_indent, clause, &paren_stack),
                &indent_unit,
            );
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
            if i + 1 < len {
                out.push('\n');
                out.push('\n');
                push_indent(&mut out, base_indent, &indent_unit);
            }
            i += 1;
            continue;
        }

        // --- Parentheses ---
        if tok.kind == TokenKind::OpenParen {
            let kind = classify_open_paren(&tokens, i, clause);
            match kind {
                ParenKind::Inline => {
                    if needs_space_before_open_paren(&out, prev) {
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
                    base_indent += 1;
                    clause = ClauseContext::None;
                    push_newline(&mut out, base_indent, &indent_unit);
                }
                ParenKind::TableDef => {
                    if !out.is_empty() && !out.ends_with(' ') && !out.ends_with('\n') {
                        out.push(' ');
                    }
                    out.push('(');
                    paren_stack.push((ParenKind::TableDef, clause, base_indent));
                    base_indent += 1;
                    clause = ClauseContext::None;
                    push_newline(&mut out, base_indent, &indent_unit);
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
            let in_inline_paren = paren_stack
                .last()
                .is_some_and(|(k, _, _)| *k == ParenKind::Inline);
            let in_table_def = paren_stack
                .last()
                .is_some_and(|(k, _, _)| *k == ParenKind::TableDef);

            if in_table_def {
                push_newline(&mut out, base_indent, &indent_unit);
            } else if !in_inline_paren
                && matches!(
                    clause,
                    ClauseContext::Select
                        | ClauseContext::Set
                        | ClauseContext::GroupBy
                        | ClauseContext::OrderBy
                )
            {
                push_newline(&mut out, base_indent + 1, &indent_unit);
            } else {
                out.push(' ');
            }
            i += 1;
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
            if let Some((consumed, text, next_clause, indent_body_after)) =
                match_major_clause(&tokens, i)
            {
                if !out.is_empty() && !out.ends_with('\n') && !is_line_only_indent(&out) {
                    push_newline(&mut out, base_indent, &indent_unit);
                }
                out.push_str(text);
                clause = next_clause;
                between_pending_and = false;

                // For multi-item SELECT / SET clauses, break to indented body unless trivial.
                if indent_body_after && should_break_clause_body(&tokens, i + consumed) {
                    push_newline(&mut out, base_indent + 1, &indent_unit);
                }
                i += consumed;
                continue;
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
        if tok.kind == TokenKind::Word && is_sql_keyword(&tok.upper) {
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
        if count > 24 {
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
        ("INSERT", Some("INTO"), _) => Some((2, "INSERT INTO", ClauseContext::None, false)),
        ("DELETE", Some("FROM"), _) => Some((2, "DELETE FROM", ClauseContext::From, false)),
        ("GROUP", Some("BY"), _) => Some((2, "GROUP BY", ClauseContext::GroupBy, false)),
        ("ORDER", Some("BY"), _) => Some((2, "ORDER BY", ClauseContext::OrderBy, false)),
        ("UNION", Some("ALL"), _) => Some((2, "UNION ALL", ClauseContext::None, false)),
        ("INTERSECT", Some("ALL"), _) => Some((2, "INTERSECT ALL", ClauseContext::None, false)),
        ("EXCEPT", Some("ALL"), _) => Some((2, "EXCEPT ALL", ClauseContext::None, false)),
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
        ("VALUES", _, _) => Some((1, "VALUES", ClauseContext::None, false)),
        ("UPDATE", _, _) => Some((1, "UPDATE", ClauseContext::None, false)),
        ("SET", _, _) => Some((1, "SET", ClauseContext::Set, true)),
        ("WITH", Some("RECURSIVE"), _) => Some((2, "WITH RECURSIVE", ClauseContext::None, false)),
        ("WITH", _, _) => Some((1, "WITH", ClauseContext::None, false)),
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

fn needs_space_before_open_paren(out: &str, prev: Option<&SqlToken>) -> bool {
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
        TokenKind::Word => matches!(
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
        ),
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
    )
}
