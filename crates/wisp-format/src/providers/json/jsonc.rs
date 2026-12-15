// SPDX-License-Identifier: MIT OR Apache-2.0

//! Pure-Rust JSONC (JSON with comments and trailing commas) formatter.
//!
//! Invoked when strict RFC 8259 parsing fails on input that contains `//` or
//! `/* */` comments or trailing commas. Preserves comments, normalizes
//! indentation, strips redundant trailing commas, and validates JSONC syntax.

use crate::support::{FormatWriter, Scanner};
use crate::{CancellationToken, FormatError, IndentStyle};

const MAX_DEPTH: usize = 128;

#[derive(Debug, Clone, PartialEq, Eq)]
enum TokenKind<'a> {
    LBrace,
    RBrace,
    LBracket,
    RBracket,
    Colon,
    Comma,
    String(&'a str),
    Number(&'a str),
    Literal(&'a str),
    LineComment(&'a str),
    BlockComment(&'a str),
}

#[derive(Debug, Clone)]
struct Token<'a> {
    kind: TokenKind<'a>,
    /// Number of line breaks between the previous token and this token.
    newlines_before: usize,
    /// Byte offset in the input (used for error reporting).
    offset: usize,
}

impl Token<'_> {
    fn is_comment(&self) -> bool {
        matches!(
            self.kind,
            TokenKind::LineComment(_) | TokenKind::BlockComment(_)
        )
    }
}

/// Quick pre-check to decide whether a strict-JSON failure might be valid JSONC.
pub(super) fn looks_like_jsonc(input: &str) -> bool {
    let mut in_string = false;
    let mut escaped = false;
    let bytes = input.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if in_string {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_string = false;
            }
            i += 1;
            continue;
        }
        match b {
            b'"' => in_string = true,
            b'/' if i + 1 < bytes.len() && (bytes[i + 1] == b'/' || bytes[i + 1] == b'*') => {
                return true;
            }
            b',' => {
                // Check if only whitespace/comments sit between `,` and `}` / `]`.
                let mut j = i + 1;
                while j < bytes.len() && matches!(bytes[j], b' ' | b'\t' | b'\r' | b'\n') {
                    j += 1;
                }
                if j < bytes.len() && matches!(bytes[j], b'}' | b']') {
                    return true;
                }
            }
            _ => {}
        }
        i += 1;
    }
    false
}

pub(super) fn format_jsonc(
    input: &str,
    indent: IndentStyle,
    cancel: &CancellationToken,
) -> Result<String, FormatError> {
    let tokens = tokenize(input, cancel)?;
    if tokens.iter().all(Token::is_comment) {
        return Err(FormatError::JsonNotFound);
    }

    let mut parser = Parser {
        input,
        tokens: &tokens,
        pos: 0,
        depth: 0,
        writer: FormatWriter::new(indent, input.len() + input.len() / 4),
        cancel,
    };

    parser.emit_leading_comments(false);
    parser.parse_value()?;
    parser.emit_trailing_comments_after_value();
    parser.emit_leading_comments(true);

    if parser.pos < parser.tokens.len() {
        return Err(FormatError::InvalidJson {
            offset: char_offset(input, parser.tokens[parser.pos].offset),
        });
    }

    parser.writer.check_budget()?;
    Ok(parser.writer.finish())
}

fn tokenize<'a>(input: &'a str, cancel: &CancellationToken) -> Result<Vec<Token<'a>>, FormatError> {
    let mut scanner = Scanner::new(input);
    let mut tokens = Vec::new();
    let mut newlines = 0usize;

    while !scanner.is_eof() {
        scanner.tick(cancel)?;
        let Some(ch) = scanner.peek() else {
            break;
        };
        match ch {
            ' ' | '\t' | '\r' => {
                scanner.bump();
            }
            '\n' => {
                scanner.bump();
                newlines += 1;
            }
            '{' => {
                let offset = scanner.pos();
                scanner.bump();
                tokens.push(Token {
                    kind: TokenKind::LBrace,
                    newlines_before: newlines,
                    offset,
                });
                newlines = 0;
            }
            '}' => {
                let offset = scanner.pos();
                scanner.bump();
                tokens.push(Token {
                    kind: TokenKind::RBrace,
                    newlines_before: newlines,
                    offset,
                });
                newlines = 0;
            }
            '[' => {
                let offset = scanner.pos();
                scanner.bump();
                tokens.push(Token {
                    kind: TokenKind::LBracket,
                    newlines_before: newlines,
                    offset,
                });
                newlines = 0;
            }
            ']' => {
                let offset = scanner.pos();
                scanner.bump();
                tokens.push(Token {
                    kind: TokenKind::RBracket,
                    newlines_before: newlines,
                    offset,
                });
                newlines = 0;
            }
            ':' => {
                let offset = scanner.pos();
                scanner.bump();
                tokens.push(Token {
                    kind: TokenKind::Colon,
                    newlines_before: newlines,
                    offset,
                });
                newlines = 0;
            }
            ',' => {
                let offset = scanner.pos();
                scanner.bump();
                tokens.push(Token {
                    kind: TokenKind::Comma,
                    newlines_before: newlines,
                    offset,
                });
                newlines = 0;
            }
            '"' => {
                let start = scanner.pos();
                scanner.bump();
                let mut escaped = false;
                let mut closed = false;
                while let Some(c) = scanner.bump() {
                    if escaped {
                        escaped = false;
                    } else if c == '\\' {
                        escaped = true;
                    } else if c == '"' {
                        closed = true;
                        break;
                    } else if c == '\n' {
                        return Err(FormatError::InvalidJson {
                            offset: char_offset(input, start),
                        });
                    }
                }
                if !closed {
                    return Err(FormatError::IncompleteJson);
                }
                tokens.push(Token {
                    kind: TokenKind::String(scanner.slice_from(start)),
                    newlines_before: newlines,
                    offset: start,
                });
                newlines = 0;
            }
            '/' if scanner.starts_with("//") => {
                let start = scanner.pos();
                scanner.eat_while(|c| c != '\n');
                let text = scanner.slice_from(start).trim_end_matches([' ', '\t']);
                tokens.push(Token {
                    kind: TokenKind::LineComment(text),
                    newlines_before: newlines,
                    offset: start,
                });
                newlines = 0;
            }
            '/' if scanner.starts_with("/*") => {
                let start = scanner.pos();
                scanner.advance_bytes(2);
                let mut closed = false;
                while !scanner.is_eof() {
                    if scanner.starts_with("*/") {
                        scanner.advance_bytes(2);
                        closed = true;
                        break;
                    }
                    scanner.bump();
                }
                if !closed {
                    return Err(FormatError::IncompleteJson);
                }
                tokens.push(Token {
                    kind: TokenKind::BlockComment(scanner.slice_from(start)),
                    newlines_before: newlines,
                    offset: start,
                });
                newlines = 0;
            }
            '-' | '0'..='9' => {
                let start = scanner.pos();
                scan_number(&mut scanner, input, start)?;
                tokens.push(Token {
                    kind: TokenKind::Number(scanner.slice_from(start)),
                    newlines_before: newlines,
                    offset: start,
                });
                newlines = 0;
            }
            't' | 'f' | 'n' => {
                let start = scanner.pos();
                let word = scanner.eat_while(|c| c.is_ascii_alphabetic());
                if !matches!(word, "true" | "false" | "null") {
                    return Err(FormatError::InvalidJson {
                        offset: char_offset(input, start),
                    });
                }
                tokens.push(Token {
                    kind: TokenKind::Literal(word),
                    newlines_before: newlines,
                    offset: start,
                });
                newlines = 0;
            }
            _ => {
                return Err(FormatError::InvalidJson {
                    offset: char_offset(input, scanner.pos()),
                });
            }
        }
    }

    Ok(tokens)
}

fn scan_number(scanner: &mut Scanner<'_>, input: &str, start: usize) -> Result<(), FormatError> {
    if scanner.peek() == Some('-') {
        scanner.bump();
    }
    match scanner.peek() {
        Some('0') => {
            scanner.bump();
        }
        Some('1'..='9') => {
            scanner.eat_while(|c| c.is_ascii_digit());
        }
        _ => {
            return Err(FormatError::InvalidJson {
                offset: char_offset(input, start),
            });
        }
    }
    if scanner.peek() == Some('.') {
        scanner.bump();
        let frac = scanner.eat_while(|c| c.is_ascii_digit());
        if frac.is_empty() {
            return Err(FormatError::InvalidJson {
                offset: char_offset(input, start),
            });
        }
    }
    if matches!(scanner.peek(), Some('e' | 'E')) {
        scanner.bump();
        if matches!(scanner.peek(), Some('+' | '-')) {
            scanner.bump();
        }
        let exp = scanner.eat_while(|c| c.is_ascii_digit());
        if exp.is_empty() {
            return Err(FormatError::InvalidJson {
                offset: char_offset(input, start),
            });
        }
    }
    Ok(())
}

struct Parser<'a> {
    input: &'a str,
    tokens: &'a [Token<'a>],
    pos: usize,
    depth: usize,
    writer: FormatWriter,
    cancel: &'a CancellationToken,
}

impl<'a> Parser<'a> {
    fn invalid_at(&self, byte_offset: usize) -> FormatError {
        FormatError::InvalidJson {
            offset: char_offset(self.input, byte_offset),
        }
    }

    fn peek(&self) -> Option<&'a Token<'a>> {
        self.tokens.get(self.pos)
    }

    fn next_non_comment_kind(&self) -> Option<&'a TokenKind<'a>> {
        let mut idx = self.pos;
        while let Some(tok) = self.tokens.get(idx) {
            if !tok.is_comment() {
                return Some(&tok.kind);
            }
            idx += 1;
        }
        None
    }

    fn emit_comment(&mut self, token: &Token<'a>, inline: bool) {
        if inline {
            self.writer.space();
        } else if !self.writer.is_empty() {
            if token.newlines_before >= 2 {
                self.writer.blank_line();
            } else {
                self.writer.newline();
            }
        }
        match token.kind {
            TokenKind::LineComment(text) => {
                self.writer.push_str(text);
                self.writer.newline();
            }
            TokenKind::BlockComment(text) => {
                self.writer.push_block_comment(text);
                if !inline {
                    self.writer.newline();
                }
            }
            _ => {}
        }
    }

    fn emit_leading_comments(&mut self, preserve_blank_before_first: bool) {
        let mut first = true;
        while let Some(tok) = self.peek() {
            if !tok.is_comment() {
                break;
            }
            let mut adjusted = tok.clone();
            if first && !preserve_blank_before_first && adjusted.newlines_before > 1 {
                adjusted.newlines_before = 1;
            }
            self.emit_comment(&adjusted, false);
            self.pos += 1;
            first = false;
        }
    }

    fn emit_trailing_comments_after_value(&mut self) {
        while let Some(tok) = self.peek() {
            if !tok.is_comment() || tok.newlines_before > 0 {
                break;
            }
            let tok = tok.clone();
            self.pos += 1;
            self.emit_comment(&tok, true);
            if matches!(tok.kind, TokenKind::LineComment(_)) {
                break;
            }
        }
    }

    fn parse_value(&mut self) -> Result<(), FormatError> {
        self.cancel.check()?;
        let Some(tok) = self.peek() else {
            return Err(FormatError::IncompleteJson);
        };
        match tok.kind {
            TokenKind::LBrace => self.parse_object(),
            TokenKind::LBracket => self.parse_array(),
            TokenKind::String(s) | TokenKind::Number(s) | TokenKind::Literal(s) => {
                self.writer.push_str(s);
                self.pos += 1;
                Ok(())
            }
            _ => Err(self.invalid_at(tok.offset)),
        }
    }

    fn parse_object(&mut self) -> Result<(), FormatError> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(FormatError::JsonTooDeep);
        }
        self.pos += 1; // consume '{'
        self.writer.push_char('{');

        if matches!(self.peek().map(|t| &t.kind), Some(TokenKind::RBrace)) {
            self.pos += 1;
            self.writer.push_char('}');
            self.depth -= 1;
            return Ok(());
        }

        self.writer.indent();
        self.emit_trailing_comments_after_value();
        self.writer.newline();

        let mut first = true;
        loop {
            self.cancel.check()?;
            self.emit_leading_comments(!first);
            let Some(tok) = self.peek() else {
                return Err(FormatError::IncompleteJson);
            };
            if matches!(tok.kind, TokenKind::RBrace) {
                self.pos += 1;
                self.writer.dedent();
                self.writer.newline();
                self.writer.push_char('}');
                self.depth -= 1;
                return Ok(());
            }
            if !first && tok.newlines_before >= 2 {
                self.writer.blank_line();
            }

            let TokenKind::String(key) = tok.kind else {
                return Err(self.invalid_at(tok.offset));
            };
            self.writer.push_str(key);
            self.pos += 1;

            self.emit_leading_comments(false);
            let Some(colon) = self.peek() else {
                return Err(FormatError::IncompleteJson);
            };
            if !matches!(colon.kind, TokenKind::Colon) {
                return Err(self.invalid_at(colon.offset));
            }
            self.pos += 1;
            self.writer.push_str(": ");

            self.emit_leading_comments(false);
            self.parse_value()?;
            first = false;

            self.consume_separator(TokenKind::RBrace)?;
        }
    }

    fn parse_array(&mut self) -> Result<(), FormatError> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(FormatError::JsonTooDeep);
        }
        self.pos += 1; // consume '['
        self.writer.push_char('[');

        if matches!(self.peek().map(|t| &t.kind), Some(TokenKind::RBracket)) {
            self.pos += 1;
            self.writer.push_char(']');
            self.depth -= 1;
            return Ok(());
        }

        self.writer.indent();
        self.emit_trailing_comments_after_value();
        self.writer.newline();

        let mut first = true;
        loop {
            self.cancel.check()?;
            self.emit_leading_comments(!first);
            let Some(tok) = self.peek() else {
                return Err(FormatError::IncompleteJson);
            };
            if matches!(tok.kind, TokenKind::RBracket) {
                self.pos += 1;
                self.writer.dedent();
                self.writer.newline();
                self.writer.push_char(']');
                self.depth -= 1;
                return Ok(());
            }
            if !first && tok.newlines_before >= 2 {
                self.writer.blank_line();
            }

            self.parse_value()?;
            first = false;

            self.consume_separator(TokenKind::RBracket)?;
        }
    }

    /// Consume optional comma (allowing comments before or after it, and
    /// stripping redundant trailing commas before `closing`).
    fn consume_separator(&mut self, closing: TokenKind<'static>) -> Result<(), FormatError> {
        let mut comments_before_comma = Vec::new();
        if matches!(self.next_non_comment_kind(), Some(TokenKind::Comma)) {
            while let Some(tok) = self.peek() {
                if !tok.is_comment() {
                    break;
                }
                comments_before_comma.push(tok.clone());
                self.pos += 1;
            }
        }

        let mut had_comma = false;
        if matches!(self.peek().map(|t| &t.kind), Some(TokenKind::Comma)) {
            self.pos += 1;
            had_comma = true;
        }

        let Some(next_kind) = self.next_non_comment_kind() else {
            return Err(FormatError::IncompleteJson);
        };
        let more_items = *next_kind != closing;
        if more_items {
            if !had_comma {
                let offset = self.peek().map_or(0, |t| t.offset);
                return Err(self.invalid_at(offset));
            }
            self.writer.push_char(',');
        }

        for (i, comment) in comments_before_comma.iter().enumerate() {
            self.emit_comment(comment, i == 0 && comment.newlines_before == 0);
        }
        self.emit_trailing_comments_after_value();
        self.writer.newline();
        Ok(())
    }
}

fn char_offset(input: &str, byte_offset: usize) -> usize {
    let mut end = byte_offset.min(input.len());
    while end > 0 && !input.is_char_boundary(end) {
        end -= 1;
    }
    input[..end].chars().count()
}
