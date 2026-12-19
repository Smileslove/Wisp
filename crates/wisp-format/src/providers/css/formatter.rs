// SPDX-License-Identifier: GPL-3.0-or-later

//! Structural pretty-printer for CSS, SCSS, and Less.

use super::lexer::{tokenize, CssToken, CssTokenKind};
use crate::support::FormatWriter;
use crate::{CancellationToken, FormatError, IndentStyle};

pub(super) fn format_css(
    input: &str,
    allow_line_comments: bool,
    indent: IndentStyle,
    cancel: &CancellationToken,
) -> Result<String, FormatError> {
    let tokens = tokenize(input, allow_line_comments, cancel)?;
    if tokens.is_empty() {
        return Ok(String::new());
    }

    let mut state = CssFormatterState {
        tokens: &tokens,
        writer: FormatWriter::new(indent, input.len() + input.len() / 4),
        paren_depth: 0,
        bracket_depth: 0,
        in_at_rule_header: false,
        prev_significant: None,
    };

    for idx in 0..tokens.len() {
        if idx.is_multiple_of(128) {
            cancel.check()?;
            state.writer.check_budget()?;
        }
        state.emit(idx);
    }

    state.writer.check_budget()?;
    Ok(state.writer.finish())
}

struct CssFormatterState<'a> {
    tokens: &'a [CssToken<'a>],
    writer: FormatWriter,
    paren_depth: usize,
    bracket_depth: usize,
    in_at_rule_header: bool,
    prev_significant: Option<usize>,
}

impl<'a> CssFormatterState<'a> {
    fn prev_sig(&self) -> Option<&'a CssToken<'a>> {
        self.prev_significant.map(|idx| &self.tokens[idx])
    }

    fn next_sig(&self, idx: usize) -> Option<&'a CssToken<'a>> {
        self.tokens[idx + 1..].iter().find(|t| !t.is_comment())
    }

    fn next_is_inline_comment(&self, idx: usize) -> bool {
        self.tokens
            .get(idx + 1)
            .is_some_and(|t| t.is_comment() && t.newlines_before == 0)
    }

    fn emit(&mut self, idx: usize) {
        let tok = &self.tokens[idx];

        match tok.kind {
            CssTokenKind::LineComment(text) => {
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
            CssTokenKind::BlockComment(text) => {
                if tok.newlines_before == 0 && !self.writer.at_line_start() {
                    self.writer.space();
                    self.writer.push_block_comment(text);
                    let prev_ended_stmt = matches!(
                        self.prev_sig().map(|t| &t.kind),
                        Some(CssTokenKind::Punct('{' | '}' | ';'))
                    );
                    let next = self.tokens.get(idx + 1);
                    if prev_ended_stmt || next.is_some_and(|n| n.newlines_before > 0) {
                        if matches!(
                            self.prev_sig().map(|t| &t.kind),
                            Some(CssTokenKind::Punct('}'))
                        ) && !matches!(
                            self.next_sig(idx).map(|t| &t.kind),
                            Some(CssTokenKind::Punct('}')) | None
                        ) {
                            self.writer.blank_line();
                        } else {
                            self.writer.newline();
                        }
                    } else if let Some(n) = next {
                        if !matches!(n.kind, CssTokenKind::Punct(';' | ',' | ')' | ']')) {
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

        if !self.writer.is_empty()
            && self.writer.at_line_start()
            && tok.newlines_before >= 2
            && !matches!(tok.kind, CssTokenKind::Punct('}'))
        {
            self.writer.blank_line();
        }

        match tok.kind {
            CssTokenKind::Punct('{') => {
                self.in_at_rule_header = false;
                if !self.writer.at_line_start() {
                    self.writer.space();
                }
                self.writer.push_char('{');
                if matches!(
                    self.tokens.get(idx + 1).map(|t| &t.kind),
                    Some(CssTokenKind::Punct('}'))
                ) {
                    self.prev_significant = Some(idx);
                    return;
                }
                self.writer.indent();
                if !self.next_is_inline_comment(idx) {
                    self.writer.newline();
                }
            }
            CssTokenKind::Punct('}') => {
                let is_empty_pair = matches!(
                    self.prev_sig().map(|t| &t.kind),
                    Some(CssTokenKind::Punct('{'))
                ) && self.tokens[idx.saturating_sub(1)].kind
                    == CssTokenKind::Punct('{');

                if is_empty_pair {
                    self.writer.push_char('}');
                } else {
                    self.writer.dedent();
                    self.writer.newline();
                    self.writer.push_char('}');
                }
                if !self.next_is_inline_comment(idx) {
                    if matches!(
                        self.next_sig(idx).map(|t| &t.kind),
                        Some(CssTokenKind::Punct('}')) | None
                    ) {
                        self.writer.newline();
                    } else {
                        self.writer.blank_line();
                    }
                }
            }
            CssTokenKind::Punct(';') => {
                self.in_at_rule_header = false;
                self.writer.push_char(';');
                if !self.next_is_inline_comment(idx) {
                    self.writer.newline();
                }
            }
            CssTokenKind::Punct(',') => {
                self.writer.push_char(',');
                if !self.next_is_inline_comment(idx) {
                    self.writer.space();
                }
            }
            CssTokenKind::Punct(':') => {
                let is_decl = self.is_declaration_colon(idx);
                if !is_decl
                    && tok.had_space_before
                    && matches!(
                        self.prev_sig().map(|t| &t.kind),
                        Some(CssTokenKind::Word(_) | CssTokenKind::Punct(')' | ']' | '*'))
                    )
                {
                    self.writer.space();
                }
                self.writer.push_char(':');
                if is_decl {
                    self.writer.space();
                }
            }
            CssTokenKind::DoubleColon => {
                if tok.had_space_before
                    && matches!(
                        self.prev_sig().map(|t| &t.kind),
                        Some(CssTokenKind::Word(_) | CssTokenKind::Punct(')' | ']' | '*'))
                    )
                {
                    self.writer.space();
                }
                self.writer.push_str("::");
            }
            CssTokenKind::Op(op) => {
                if self.bracket_depth > 0 && matches!(op, "~=" | "|=" | "^=" | "$=" | "*=") {
                    self.writer.push_str(op);
                } else {
                    self.writer.space();
                    self.writer.push_str(op);
                    self.writer.space();
                }
            }
            CssTokenKind::Punct('(') => {
                if self.needs_space_before_lparen(tok) {
                    self.writer.space();
                }
                self.writer.push_char('(');
                self.paren_depth += 1;
            }
            CssTokenKind::Punct(')') => {
                self.paren_depth = self.paren_depth.saturating_sub(1);
                self.writer.push_char(')');
            }
            CssTokenKind::Punct('[') => {
                if tok.had_space_before && self.needs_space_before_word(tok) {
                    self.writer.space();
                }
                self.writer.push_char('[');
                self.bracket_depth += 1;
            }
            CssTokenKind::Punct(']') => {
                self.bracket_depth = self.bracket_depth.saturating_sub(1);
                self.writer.push_char(']');
            }
            CssTokenKind::Punct('!') => {
                self.writer.space();
                self.writer.push_char('!');
            }
            CssTokenKind::Punct(ch @ ('>' | '+' | '~' | '-')) => {
                if !matches!(
                    self.prev_sig().map(|t| &t.kind),
                    Some(CssTokenKind::Punct('('))
                ) {
                    self.writer.space();
                }
                self.writer.push_char(ch);
                self.writer.space();
            }
            CssTokenKind::Punct('/') => {
                if self.paren_depth > 0 || tok.had_space_before {
                    self.writer.space();
                    self.writer.push_char('/');
                    self.writer.space();
                } else {
                    self.writer.push_char('/');
                }
            }
            CssTokenKind::Punct(ch @ ('=' | '*')) => {
                if ch == '*' && self.bracket_depth == 0 {
                    if self.needs_space_before_word(tok) {
                        self.writer.space();
                    }
                    self.writer.push_char('*');
                } else {
                    self.writer.push_char(ch);
                }
            }
            CssTokenKind::Word(word) => {
                if word.starts_with('@') && self.paren_depth == 0 && self.writer.at_line_start() {
                    self.in_at_rule_header = true;
                }
                if self.needs_space_before_word(tok) {
                    self.writer.space();
                }
                self.writer.push_str(word);
            }
            CssTokenKind::String(s) | CssTokenKind::Url(s) => {
                if self.needs_space_before_word(tok) {
                    self.writer.space();
                }
                self.writer.push_str(s);
            }
            CssTokenKind::Punct(other) => {
                self.writer.push_char(other);
            }
            CssTokenKind::LineComment(_) | CssTokenKind::BlockComment(_) => unreachable!(),
        }

        self.prev_significant = Some(idx);
    }

    fn is_declaration_colon(&self, idx: usize) -> bool {
        // Pseudo-class after `(` or `,` (e.g. `:not(:hover)`) or Less `&:extend(.a)`
        if matches!(
            self.prev_sig().map(|t| &t.kind),
            Some(CssTokenKind::Punct('(' | ',') | CssTokenKind::Word("&"))
        ) {
            return false;
        }
        if matches!(
            self.next_sig(idx).map(|t| &t.kind),
            Some(CssTokenKind::Word("extend"))
        ) {
            return false;
        }
        // Inside `(...)`: declaration-style `: ` for `@media (min-width: 768px)` or
        // Less/SCSS default params `.mixin(@a: 10px)`, but NOT for `:is(a:hover)`.
        if self.paren_depth > 0 {
            if self.in_at_rule_header {
                return true;
            }
            return matches!(
                self.prev_sig().map(|t| &t.kind),
                Some(CssTokenKind::Word(w)) if w.starts_with('@') || w.starts_with('$')
            );
        }
        // Scan forward ignoring balanced `(...)` / `[...]`:
        // if `{` appears before `;` / `}`, this is a selector (`a:hover {`).
        const MAX_COLON_LOOKAHEAD: usize = 256;
        let mut paren = 0usize;
        let mut bracket = 0usize;
        for tok in self.tokens[idx + 1..].iter().take(MAX_COLON_LOOKAHEAD) {
            match tok.kind {
                CssTokenKind::Punct('(') => paren += 1,
                CssTokenKind::Punct(')') => paren = paren.saturating_sub(1),
                CssTokenKind::Punct('[') => bracket += 1,
                CssTokenKind::Punct(']') => bracket = bracket.saturating_sub(1),
                CssTokenKind::Punct('{') if paren == 0 && bracket == 0 => return false,
                CssTokenKind::Punct(';' | '}') if paren == 0 && bracket == 0 => return true,
                _ => {}
            }
        }
        // Partial declaration snippet without trailing `;` (e.g. `color: red`).
        true
    }

    fn needs_space_before_lparen(&self, tok: &CssToken<'_>) -> bool {
        let Some(prev) = self.prev_sig() else {
            return false;
        };
        match prev.kind {
            CssTokenKind::Word(word) => {
                // `@media (`, `@media not (`, `and (` have a space; `:not(`, `rgb(`, `calc(`, `var(` do not.
                word.starts_with('@')
                    || (self.in_at_rule_header && matches!(word, "and" | "or" | "not" | "when"))
                    || (tok.had_space_before && word.ends_with(':'))
            }
            CssTokenKind::Punct(',' | ':' | ')') => true,
            _ => false,
        }
    }

    fn needs_space_before_word(&self, tok: &CssToken<'_>) -> bool {
        let Some(prev) = self.prev_sig() else {
            return false;
        };
        match prev.kind {
            CssTokenKind::Punct('(' | '[' | '!' | '/' | '=')
            | CssTokenKind::DoubleColon
            | CssTokenKind::Op(_) => false,
            CssTokenKind::Punct(':') => false,
            CssTokenKind::Punct(')' | ']') => tok.had_space_before,
            CssTokenKind::Word(word) => {
                // Keep compound selectors like `div.card` or `&.active` glued if no space in source.
                if matches!(tok.kind, CssTokenKind::Word(w) if w.starts_with('.') || w.starts_with('#'))
                {
                    tok.had_space_before
                } else {
                    !word.ends_with(':')
                }
            }
            CssTokenKind::String(_) | CssTokenKind::Url(_) => true,
            CssTokenKind::Punct('*') => self.paren_depth > 0 || tok.had_space_before,
            _ => false,
        }
    }
}
