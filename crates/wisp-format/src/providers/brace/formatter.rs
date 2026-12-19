// SPDX-License-Identifier: GPL-3.0-or-later

//! Structural pretty-printer for brace-delimited programming languages.
//!
//! Designed for developer scratchpad snippets: works on complete files and
//! partial code fragments alike, preserves strings/comments/preprocessors,
//! normalizes indentation and spacing, and is deterministic and idempotent.

use super::dialect::BraceDialect;
use super::lexer::{tokenize, Token, TokenKind};
use crate::support::FormatWriter;
use crate::{CancellationToken, FormatError, IndentStyle};

pub(super) fn format_brace(
    input: &str,
    dialect: &BraceDialect,
    indent: IndentStyle,
    cancel: &CancellationToken,
) -> Result<String, FormatError> {
    let tokens = tokenize(input, dialect, cancel)?;
    if tokens.is_empty() {
        return Ok(String::new());
    }

    let mut state = FormatterState {
        tokens: &tokens,
        dialect,
        writer: FormatWriter::new(indent, input.len() + input.len() / 4),
        brace_depth: 0,
        paren_depth: 0,
        bracket_depth: 0,
        angle_depth: 0,
        last_angle_was_generic: false,
        in_go_for_header: false,
        ternary_stack: Vec::new(),
        prev_significant: None,
    };

    for idx in 0..tokens.len() {
        if idx.is_multiple_of(128) {
            cancel.check()?;
            state.writer.check_budget()?;
        }
        state.emit_token(idx);
    }

    state.writer.check_budget()?;
    Ok(state.writer.finish())
}

struct FormatterState<'a> {
    tokens: &'a [Token<'a>],
    dialect: &'a BraceDialect,
    writer: FormatWriter,
    brace_depth: usize,
    paren_depth: usize,
    bracket_depth: usize,
    angle_depth: usize,
    last_angle_was_generic: bool,
    in_go_for_header: bool,
    ternary_stack: Vec<(usize, usize, usize)>,
    prev_significant: Option<usize>,
}

impl<'a> FormatterState<'a> {
    fn prev_sig(&self) -> Option<&'a Token<'a>> {
        self.prev_significant.map(|idx| &self.tokens[idx])
    }

    fn next_sig(&self, idx: usize) -> Option<&'a Token<'a>> {
        self.tokens[idx + 1..].iter().find(|t| !t.is_comment())
    }

    fn emit_token(&mut self, idx: usize) {
        let tok = &self.tokens[idx];

        match tok.kind {
            TokenKind::Preprocessor(line) => {
                if !self.writer.is_empty() {
                    if tok.newlines_before >= 2 {
                        self.writer.blank_line();
                    } else {
                        self.writer.newline();
                    }
                }
                self.writer.push_column_zero(line);
                self.writer.newline();
                self.prev_significant = Some(idx);
                return;
            }
            TokenKind::LineComment(text) => {
                if tok.newlines_before == 0 && !self.writer.at_line_start() {
                    self.writer.space();
                } else if !self.writer.is_empty() {
                    if tok.newlines_before >= 2 {
                        self.writer.blank_line();
                    } else {
                        self.writer.newline();
                    }
                }
                self.writer.push_str(text);
                self.writer.newline();
                return;
            }
            TokenKind::BlockComment(text) => {
                if tok.newlines_before == 0 && !self.writer.at_line_start() {
                    self.writer.space();
                    self.writer.push_block_comment(text);
                    if let Some(next) = self.tokens.get(idx + 1) {
                        if next.newlines_before == 0
                            && !matches!(next.kind, TokenKind::Punct(';' | ',' | ')' | ']'))
                        {
                            self.writer.space();
                        }
                    }
                } else {
                    if !self.writer.is_empty() {
                        if tok.newlines_before >= 2 {
                            self.writer.blank_line();
                        } else {
                            self.writer.newline();
                        }
                    }
                    self.writer.push_block_comment(text);
                    self.writer.newline();
                }
                return;
            }
            _ => {}
        }

        // Preserve intentional line breaks / blank lines from the original source.
        if !self.writer.is_empty() && !self.writer.at_line_start() && tok.newlines_before > 0 {
            let is_closing = matches!(tok.kind, TokenKind::Punct('}' | ')' | ']'));
            let is_else_chain = matches!(tok.kind, TokenKind::Ident("else" | "catch" | "finally"))
                && matches!(
                    self.prev_sig().map(|t| &t.kind),
                    Some(TokenKind::Punct('}'))
                );
            if !is_else_chain && (tok.newlines_before >= 2 || !is_closing) {
                if tok.newlines_before >= 2 {
                    self.writer.blank_line();
                } else {
                    self.writer.newline();
                }
            }
        } else if !self.writer.is_empty() && self.writer.at_line_start() && tok.newlines_before >= 2
        {
            let is_closing = matches!(tok.kind, TokenKind::Punct('}' | ')' | ']'));
            if !is_closing {
                self.writer.blank_line();
            }
        }

        match tok.kind {
            TokenKind::Punct('{') => self.emit_lbrace(idx),
            TokenKind::Punct('}') => self.emit_rbrace(idx),
            TokenKind::Punct('(') => {
                if self.needs_space_before_lparen() {
                    self.writer.space();
                }
                self.writer.push_char('(');
                self.paren_depth += 1;
            }
            TokenKind::Punct(')') => {
                self.paren_depth = self.paren_depth.saturating_sub(1);
                self.writer.push_char(')');
            }
            TokenKind::Punct('[') => {
                if self.needs_space_before_lbracket() {
                    self.writer.space();
                }
                self.writer.push_char('[');
                self.bracket_depth += 1;
            }
            TokenKind::Punct(']') => {
                self.bracket_depth = self.bracket_depth.saturating_sub(1);
                self.writer.push_char(']');
            }
            TokenKind::Punct(';') => {
                self.writer.push_char(';');
                if self.paren_depth > 0 || self.in_go_for_header {
                    // `for (int i = 0; i < n; i++)` and Go `for i := 0; i < n; i++ {` stay on one line.
                    if !matches!(
                        self.next_sig(idx).map(|t| &t.kind),
                        Some(TokenKind::Punct(')'))
                    ) {
                        self.writer.space();
                    }
                } else if !self.next_is_inline_comment(idx) {
                    self.writer.newline();
                }
            }
            TokenKind::Punct(',') => {
                self.writer.push_char(',');
                if !self.next_is_inline_comment(idx)
                    && !matches!(
                        self.next_sig(idx).map(|t| &t.kind),
                        Some(TokenKind::Punct(')' | ']' | '}'))
                    )
                {
                    self.writer.space();
                }
            }
            TokenKind::Punct(':') => {
                if self.ternary_stack.last()
                    == Some(&(self.brace_depth, self.paren_depth, self.bracket_depth))
                {
                    self.ternary_stack.pop();
                    self.writer.space();
                    self.writer.push_char(':');
                    self.writer.space();
                } else {
                    self.writer.push_char(':');
                    if self.is_case_or_label_colon(idx) && !self.next_is_inline_comment(idx) {
                        self.writer.newline();
                    } else if !matches!(
                        self.next_sig(idx).map(|t| &t.kind),
                        Some(TokenKind::Punct(')' | ']' | '}'))
                    ) {
                        self.writer.space();
                    }
                }
            }
            TokenKind::Punct('?') => {
                if self.is_ternary_question(idx) {
                    self.ternary_stack.push((
                        self.brace_depth,
                        self.paren_depth,
                        self.bracket_depth,
                    ));
                    self.writer.space();
                    self.writer.push_char('?');
                    self.writer.space();
                } else {
                    // Rust `?` try operator or TS optional property `foo?: string`.
                    self.writer.push_char('?');
                }
            }
            TokenKind::Punct('.') => {
                self.writer.push_char('.');
            }
            TokenKind::Punct('<') => {
                if self.starts_generic_angle(idx) {
                    self.angle_depth += 1;
                    self.writer.push_char('<');
                } else {
                    self.writer.space();
                    self.writer.push_char('<');
                    self.writer.space();
                }
            }
            TokenKind::Punct('>') => {
                if self.angle_depth > 0 {
                    self.angle_depth -= 1;
                    self.last_angle_was_generic = true;
                    self.writer.push_char('>');
                } else {
                    self.last_angle_was_generic = false;
                    self.writer.space();
                    self.writer.push_char('>');
                    self.writer.space();
                }
            }
            TokenKind::Punct(ch @ ('!' | '~' | '@' | '#')) => {
                if self.needs_space_before_value() && (ch != '!' || !self.is_rust_macro_bang(idx)) {
                    self.writer.space();
                }
                self.writer.push_char(ch);
            }
            TokenKind::Punct(ch @ ('+' | '-' | '*' | '&')) => {
                if ch == '*'
                    && matches!(
                        self.prev_sig().map(|t| &t.kind),
                        Some(TokenKind::Ident("function"))
                    )
                {
                    // JS/TS generator `function* name()`
                    self.writer.push_char('*');
                    self.writer.space();
                } else if self.is_unary_position() {
                    if self.needs_space_before_value() {
                        self.writer.space();
                    }
                    self.writer.push_char(ch);
                } else {
                    self.writer.space();
                    self.writer.push_char(ch);
                    self.writer.space();
                }
            }
            TokenKind::Punct(ch @ ('=' | '/' | '%' | '^' | '|')) => {
                self.writer.space();
                self.writer.push_char(ch);
                self.writer.space();
            }
            TokenKind::Op(op) => self.emit_multi_op(op, idx),
            TokenKind::Ident(word) => {
                if self.needs_space_before_value() {
                    self.writer.space();
                }
                if self.dialect.language == wisp_syntax::Language::Go && word == "for" {
                    self.in_go_for_header = true;
                }
                self.writer.push_str(word);
            }
            TokenKind::Number(num) => {
                if self.needs_space_before_value() {
                    self.writer.space();
                }
                self.writer.push_str(num);
            }
            TokenKind::String(s) => {
                if self.needs_space_before_value() {
                    self.writer.space();
                }
                if s.contains('\n') {
                    self.writer.push_multiline_literal(s);
                } else {
                    self.writer.push_str(s);
                }
            }
            TokenKind::Lifetime(lt) => {
                if self.needs_space_before_value() {
                    self.writer.space();
                }
                self.writer.push_str(lt);
            }
            TokenKind::Regex(rx) => {
                if self.needs_space_before_value() {
                    self.writer.space();
                }
                self.writer.push_str(rx);
            }
            TokenKind::Punct(other) => {
                self.writer.push_char(other);
            }
            TokenKind::Preprocessor(_) | TokenKind::LineComment(_) | TokenKind::BlockComment(_) => {
                unreachable!()
            }
        }

        self.prev_significant = Some(idx);
    }

    fn emit_lbrace(&mut self, idx: usize) {
        self.in_go_for_header = false;
        if self.needs_space_before_lbrace() {
            self.writer.space();
        }
        self.writer.push_char('{');
        self.brace_depth += 1;

        // Empty block `{}` stays compact on one line.
        if matches!(
            self.tokens.get(idx + 1).map(|t| &t.kind),
            Some(TokenKind::Punct('}'))
        ) {
            return;
        }

        self.writer.indent();
        if !self.next_is_inline_comment(idx) {
            self.writer.newline();
        }
    }

    fn emit_rbrace(&mut self, idx: usize) {
        self.brace_depth = self.brace_depth.saturating_sub(1);
        let is_empty_pair = matches!(
            self.prev_sig().map(|t| &t.kind),
            Some(TokenKind::Punct('{'))
        ) && self.tokens[idx.saturating_sub(1)].kind == TokenKind::Punct('{');

        if is_empty_pair {
            self.writer.push_char('}');
        } else {
            self.writer.dedent();
            self.writer.newline();
            self.writer.push_char('}');
        }

        let stay_same_line = matches!(
            self.next_sig(idx).map(|t| &t.kind),
            Some(
                TokenKind::Punct(';' | ',' | ')' | ']' | '.' | ':')
                    | TokenKind::Ident("else" | "catch" | "finally" | "while")
            )
        );
        if !stay_same_line && !self.next_is_inline_comment(idx) {
            self.writer.newline();
        }
    }

    fn emit_multi_op(&mut self, op: &str, idx: usize) {
        match op {
            "::" | "?." | ".*" | "->*" => {
                self.writer.push_str(op);
            }
            "->" => {
                if self.dialect.spaced_arrow {
                    self.writer.space();
                    self.writer.push_str(op);
                    self.writer.space();
                } else {
                    self.writer.push_str(op);
                }
            }
            "++" | "--" => {
                if self.is_unary_position() && self.needs_space_before_value() {
                    self.writer.space();
                }
                self.writer.push_str(op);
            }
            "..." | ".." | "..=" => {
                if op == "..." && self.needs_space_before_value() {
                    self.writer.space();
                }
                self.writer.push_str(op);
            }
            "<-" => {
                // Go directional channel types `chan<- int` / `<-chan int` vs receive/send.
                if self.dialect.language == wisp_syntax::Language::Go
                    && matches!(
                        self.prev_sig().map(|t| &t.kind),
                        Some(TokenKind::Ident("chan"))
                    )
                {
                    self.writer.push_str(op);
                    self.writer.space();
                } else if (self.dialect.language == wisp_syntax::Language::Go
                    && matches!(
                        self.next_sig(idx).map(|t| &t.kind),
                        Some(TokenKind::Ident("chan"))
                    ))
                    || self.is_unary_position()
                {
                    if self.needs_space_before_value() {
                        self.writer.space();
                    }
                    self.writer.push_str(op);
                } else {
                    self.writer.space();
                    self.writer.push_str(op);
                    self.writer.space();
                }
            }
            ">>" if self.angle_depth >= 2 => {
                // Nested generics like `Vec<Vec<i32>>` or `Map<String, List<Integer>>`.
                self.angle_depth -= 2;
                self.last_angle_was_generic = true;
                self.writer.push_str(">>");
            }
            ">=" if self.angle_depth >= 1 => {
                // Compact generic followed by `=`, e.g. `type Foo<T>=Bar`.
                self.angle_depth -= 1;
                self.last_angle_was_generic = true;
                self.writer.push_char('>');
                self.writer.space();
                self.writer.push_char('=');
                if !self.next_is_inline_comment(idx) {
                    self.writer.space();
                }
            }
            ">>=" if self.angle_depth >= 2 => {
                // Compact nested generic followed by `=`, e.g. `type Foo<A<B>>=C`.
                self.angle_depth -= 2;
                self.last_angle_was_generic = true;
                self.writer.push_str(">>");
                self.writer.space();
                self.writer.push_char('=');
                if !self.next_is_inline_comment(idx) {
                    self.writer.space();
                }
            }
            _ => {
                self.writer.space();
                self.writer.push_str(op);
                if !self.next_is_inline_comment(idx) {
                    self.writer.space();
                }
            }
        }
    }

    fn next_is_inline_comment(&self, idx: usize) -> bool {
        self.tokens
            .get(idx + 1)
            .is_some_and(|next| next.is_comment() && next.newlines_before == 0)
    }

    fn needs_space_before_lbrace(&self) -> bool {
        let Some(prev) = self.prev_sig() else {
            return false;
        };
        !matches!(
            prev.kind,
            TokenKind::Punct('(' | '[' | '{' | '.' | '!' | '#') | TokenKind::Op("::")
        )
    }

    fn needs_space_before_lparen(&self) -> bool {
        let Some(prev) = self.prev_sig() else {
            return false;
        };
        match prev.kind {
            TokenKind::Ident(word) => self.dialect.control_keywords.contains(&word),
            TokenKind::Punct('>') | TokenKind::Op(">>") => !self.last_angle_was_generic,
            TokenKind::Punct(';' | ',' | ':' | '=' | '?' | '}') => true,
            TokenKind::Op(op) => !matches!(op, "::" | "?." | "++" | "--" | "->"),
            _ => false,
        }
    }

    fn needs_space_before_lbracket(&self) -> bool {
        let Some(prev) = self.prev_sig() else {
            return false;
        };
        match prev.kind {
            TokenKind::Punct('#') if self.dialect.has_rust_attributes => false,
            TokenKind::Punct('!' | '(' | '[' | '.' | ']') => false,
            TokenKind::Ident(word) => self.dialect.control_keywords.contains(&word),
            TokenKind::Punct(',' | ';' | ':' | '=' | '?') | TokenKind::Op(_) => true,
            _ => false,
        }
    }

    fn needs_space_before_value(&self) -> bool {
        let Some(prev) = self.prev_sig() else {
            return false;
        };
        match prev.kind {
            TokenKind::Ident(_)
            | TokenKind::Number(_)
            | TokenKind::String(_)
            | TokenKind::Lifetime(_)
            | TokenKind::Regex(_)
            | TokenKind::Punct(')' | ']' | '}' | '>' | ',' | ';') => true,
            TokenKind::Punct('!') => self.is_rust_macro_bang_at(self.prev_significant.unwrap_or(0)),
            TokenKind::Punct('(' | '[' | '{' | '.' | '@' | '#' | '~' | '<') => false,
            TokenKind::Punct('+' | '-' | '*' | '&') => {
                // Already emitted trailing space when binary; no space when unary.
                false
            }
            TokenKind::Op(op) => !matches!(
                op,
                "::" | "?." | ".*" | "->*" | ".." | "..=" | "..." | "->" | "<-" | "++" | "--"
            ),
            _ => false,
        }
    }

    fn is_unary_position(&self) -> bool {
        let Some(prev) = self.prev_sig() else {
            return true;
        };
        match prev.kind {
            TokenKind::Ident(word) => matches!(
                word,
                "return"
                    | "case"
                    | "throw"
                    | "in"
                    | "of"
                    | "new"
                    | "delete"
                    | "typeof"
                    | "void"
                    | "await"
                    | "yield"
                    | "mut"
                    | "const"
                    | "ref"
                    | "match"
                    | "if"
                    | "while"
                    | "for"
            ),
            TokenKind::Punct(
                '(' | '[' | '{' | ',' | ';' | ':' | '?' | '=' | '!' | '~' | '<' | '+' | '-' | '*'
                | '&' | '/' | '%' | '^' | '|',
            ) => true,
            TokenKind::Punct('>') => !self.last_angle_was_generic,
            TokenKind::Op(op) => !matches!(op, "++" | "--"),
            _ => false,
        }
    }

    fn is_rust_macro_bang(&self, idx: usize) -> bool {
        self.dialect.has_rust_attributes
            && (matches!(
                self.prev_sig().map(|t| &t.kind),
                Some(TokenKind::Ident(_) | TokenKind::Punct('#'))
            ) && matches!(
                self.tokens.get(idx + 1).map(|t| &t.kind),
                Some(TokenKind::Punct('(' | '[' | '{'))
            ))
    }

    fn is_rust_macro_bang_at(&self, idx: usize) -> bool {
        if !self.dialect.has_rust_attributes
            || idx == 0
            || self.tokens[idx].had_space_before
            || !matches!(self.tokens[idx].kind, TokenKind::Punct('!'))
        {
            return false;
        }
        let TokenKind::Ident(word) = self.tokens[idx - 1].kind else {
            return false;
        };
        !matches!(
            word,
            "if" | "while"
                | "match"
                | "return"
                | "let"
                | "in"
                | "as"
                | "ref"
                | "mut"
                | "const"
                | "pub"
                | "fn"
                | "where"
                | "else"
                | "loop"
                | "for"
        )
    }

    fn is_case_or_label_colon(&self, idx: usize) -> bool {
        if self.paren_depth > 0 || self.bracket_depth > 0 {
            return false;
        }
        // Scan backwards to the start of the current statement/line.
        let mut cursor = idx;
        while cursor > 0 {
            cursor -= 1;
            let tok = &self.tokens[cursor];
            if tok.is_comment() {
                continue;
            }
            if matches!(tok.kind, TokenKind::Ident("case" | "default")) {
                return true;
            }
            if matches!(tok.kind, TokenKind::Punct(';' | '{' | '}')) {
                return false;
            }
            if tok.newlines_before > 0 {
                return matches!(tok.kind, TokenKind::Ident("case" | "default"));
            }
        }
        false
    }

    fn is_ternary_question(&self, idx: usize) -> bool {
        // Rust `?` is error propagation, never ternary.
        if self.dialect.language == wisp_syntax::Language::Rust {
            return false;
        }
        // TS optional property `foo?: string` or `foo?:`
        if matches!(
            self.next_sig(idx).map(|t| &t.kind),
            Some(TokenKind::Punct(':' | ')' | ',' | ';'))
        ) {
            return false;
        }
        // Java wildcard `<?>` / `<? extends T>`
        if self.angle_depth > 0 {
            return false;
        }
        true
    }

    fn starts_generic_angle(&self, idx: usize) -> bool {
        let Some(prev) = self.prev_sig() else {
            return false;
        };
        let valid_prefix = match prev.kind {
            TokenKind::Op("::") => self.dialect.has_double_colon,
            TokenKind::Ident(word) => {
                // `template<typename T>`, `Vec<T>`, `Map<K, V>`, `std::vector<int>`, `fn foo<T>`
                !self.dialect.control_keywords.contains(&word)
                    && !matches!(word, "return" | "case" | "in" | "of")
                    && (!self.tokens[idx].had_space_before || word == "template")
            }
            _ => false,
        };
        if !valid_prefix {
            return false;
        }

        // Look ahead to verify there is a balanced `>` containing only type-like tokens.
        // Bound the scan so degenerate inputs with many unclosed `<` cannot degrade to O(N^2).
        const MAX_GENERIC_LOOKAHEAD: usize = 256;
        let mut depth = 1usize;
        for tok in self.tokens[idx + 1..].iter().take(MAX_GENERIC_LOOKAHEAD) {
            match tok.kind {
                TokenKind::Punct('<') => depth += 1,
                TokenKind::Punct('>') => {
                    depth -= 1;
                    if depth == 0 {
                        return true;
                    }
                }
                TokenKind::Op(">>") => {
                    if depth >= 2 {
                        depth -= 2;
                        if depth == 0 {
                            return true;
                        }
                    } else {
                        return self.angle_depth >= 1;
                    }
                }
                TokenKind::Op(">=") => {
                    return depth == 1;
                }
                TokenKind::Op(">>=") => {
                    return depth == 2 || (depth == 1 && self.angle_depth >= 1);
                }
                TokenKind::Ident(_)
                | TokenKind::Lifetime(_)
                | TokenKind::Number(_)
                | TokenKind::Punct(
                    ',' | '?' | '&' | '*' | '[' | ']' | '(' | ')' | '=' | '+' | ':',
                )
                | TokenKind::Op("::" | "->") => {}
                _ => return false,
            }
        }
        false
    }
}
