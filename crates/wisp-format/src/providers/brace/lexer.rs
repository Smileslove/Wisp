// SPDX-License-Identifier: GPL-3.0-or-later

//! Dialect-aware lexer for brace-delimited languages.

use super::dialect::BraceDialect;
use crate::support::Scanner;
use crate::{CancellationToken, FormatError};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum TokenKind<'a> {
    Ident(&'a str),
    Number(&'a str),
    String(&'a str),
    Lifetime(&'a str),
    Regex(&'a str),
    Preprocessor(&'a str),
    LineComment(&'a str),
    BlockComment(&'a str),
    Op(&'a str),
    Punct(char),
}

#[derive(Debug, Clone)]
pub(super) struct Token<'a> {
    pub(super) kind: TokenKind<'a>,
    pub(super) newlines_before: usize,
    pub(super) had_space_before: bool,
}

impl Token<'_> {
    pub(super) fn is_comment(&self) -> bool {
        matches!(
            self.kind,
            TokenKind::LineComment(_) | TokenKind::BlockComment(_)
        )
    }
}

const MULTI_CHAR_OPS: &[&str] = &[
    ">>>=", "<<=", ">>=", "===", "!==", "...", "..=", "->*", "**=", "??=", "&&=", "||=", "::",
    "->", "=>", "<=", ">=", "==", "!=", "&&", "||", "<<", ">>", "+=", "-=", "*=", "/=", "%=", "&=",
    "|=", "^=", ":=", "<-", "..", "?.", "??", "++", "--", "**", ".*",
];

pub(super) fn tokenize<'a>(
    input: &'a str,
    dialect: &BraceDialect,
    cancel: &CancellationToken,
) -> Result<Vec<Token<'a>>, FormatError> {
    let mut scanner = Scanner::new(input);
    let mut tokens: Vec<Token<'a>> = Vec::new();
    let mut newlines = 0usize;
    let mut had_space = false;

    while !scanner.is_eof() {
        scanner.tick(cancel)?;
        let Some(ch) = scanner.peek() else {
            break;
        };

        if ch == '\n' {
            scanner.bump();
            newlines += 1;
            had_space = true;
            continue;
        }
        if ch.is_whitespace() {
            scanner.bump();
            had_space = true;
            continue;
        }

        let at_line_start = tokens.is_empty() || newlines > 0;

        // C / C++ preprocessor directives at start of line.
        if dialect.has_preprocessor && at_line_start && ch == '#' {
            let text = scan_preprocessor(&mut scanner);
            tokens.push(Token {
                kind: TokenKind::Preprocessor(text),
                newlines_before: newlines,
                had_space_before: had_space,
            });
            newlines = 0;
            had_space = false;
            continue;
        }

        // Line comments `//...`
        if ch == '/' && scanner.starts_with("//") {
            let start = scanner.pos();
            scanner.eat_while(|c| c != '\n');
            let text = scanner.slice_from(start).trim_end_matches([' ', '\t']);
            tokens.push(Token {
                kind: TokenKind::LineComment(text),
                newlines_before: newlines,
                had_space_before: had_space,
            });
            newlines = 0;
            had_space = false;
            continue;
        }

        // Block comments `/* ... */` (nested for Rust)
        if ch == '/' && scanner.starts_with("/*") {
            let text = scan_block_comment(&mut scanner, dialect.nested_block_comments);
            tokens.push(Token {
                kind: TokenKind::BlockComment(text),
                newlines_before: newlines,
                had_space_before: had_space,
            });
            newlines = 0;
            had_space = false;
            continue;
        }

        // JS / TS regex literals `/pattern/flags`
        if dialect.has_regex_literals && ch == '/' && can_start_regex(&tokens) {
            if let Some(regex) = try_scan_regex(&mut scanner) {
                tokens.push(Token {
                    kind: TokenKind::Regex(regex),
                    newlines_before: newlines,
                    had_space_before: had_space,
                });
                newlines = 0;
                had_space = false;
                continue;
            }
        }

        // Java triple-quoted text blocks `"""..."""`
        if dialect.has_triple_quotes && scanner.starts_with("\"\"\"") {
            let text = scan_triple_quoted(&mut scanner);
            tokens.push(Token {
                kind: TokenKind::String(text),
                newlines_before: newlines,
                had_space_before: had_space,
            });
            newlines = 0;
            had_space = false;
            continue;
        }

        // Double-quoted strings (with optional C++ user-defined literal suffix)
        if ch == '"' {
            let text = scan_quoted_with_udl(&mut scanner, '"', true, dialect.has_cpp_raw_strings);
            tokens.push(Token {
                kind: TokenKind::String(text),
                newlines_before: newlines,
                had_space_before: had_space,
            });
            newlines = 0;
            had_space = false;
            continue;
        }

        // Backtick raw / template strings
        if dialect.has_backtick_strings && ch == '`' {
            let text = if dialect.backtick_has_escapes {
                scan_js_template(&mut scanner)
            } else {
                scan_quoted(&mut scanner, '`', false)
            };
            tokens.push(Token {
                kind: TokenKind::String(text),
                newlines_before: newlines,
                had_space_before: had_space,
            });
            newlines = 0;
            had_space = false;
            continue;
        }

        // Rust prefixed literals (`b"..."`, `b'a'`, `c"..."`, `r#"..."#`, `br#"..."#`, `cr#"..."#`)
        // and raw identifiers (`r#type`).
        if dialect.has_rust_raw_strings && matches!(ch, 'r' | 'b' | 'c') {
            if let Some(kind) = try_scan_rust_prefixed(&mut scanner) {
                tokens.push(Token {
                    kind,
                    newlines_before: newlines,
                    had_space_before: had_space,
                });
                newlines = 0;
                had_space = false;
                continue;
            }
        }

        // C / C++ prefixed strings (`L"..."`, `u8"..."`, `u"..."`, `U"..."`, `u8R"(...)"`, `R"(...)"`)
        if (dialect.has_cpp_prefixed_strings || dialect.has_cpp_raw_strings)
            && matches!(ch, 'L' | 'u' | 'U' | 'R')
        {
            if let Some(raw) =
                try_scan_cpp_prefixed_string(&mut scanner, dialect.has_cpp_raw_strings)
            {
                tokens.push(Token {
                    kind: TokenKind::String(raw),
                    newlines_before: newlines,
                    had_space_before: had_space,
                });
                newlines = 0;
                had_space = false;
                continue;
            }
        }

        // Single-quoted literals or Rust lifetimes
        if ch == '\'' {
            let kind = if dialect.has_rust_lifetimes {
                scan_rust_apostrophe(&mut scanner)
            } else {
                TokenKind::String(scan_quoted_with_udl(
                    &mut scanner,
                    '\'',
                    true,
                    dialect.has_cpp_raw_strings,
                ))
            };
            tokens.push(Token {
                kind,
                newlines_before: newlines,
                had_space_before: had_space,
            });
            newlines = 0;
            had_space = false;
            continue;
        }

        // Numbers
        if ch.is_ascii_digit() {
            let text = scan_number(&mut scanner, dialect.has_digit_separators);
            tokens.push(Token {
                kind: TokenKind::Number(text),
                newlines_before: newlines,
                had_space_before: had_space,
            });
            newlines = 0;
            had_space = false;
            continue;
        }

        // Identifiers & keywords
        if is_ident_start(ch, dialect.dollar_in_ident) {
            let start = scanner.pos();
            scanner.bump();
            scanner.eat_while(|c| is_ident_continue(c, dialect.dollar_in_ident));
            let ident = scanner.slice_from(start);
            tokens.push(Token {
                kind: TokenKind::Ident(ident),
                newlines_before: newlines,
                had_space_before: had_space,
            });
            newlines = 0;
            had_space = false;
            continue;
        }

        // Multi-character operators
        if let Some(op) = MULTI_CHAR_OPS
            .iter()
            .copied()
            .find(|op| scanner.starts_with(op))
        {
            scanner.advance_bytes(op.len());
            tokens.push(Token {
                kind: TokenKind::Op(op),
                newlines_before: newlines,
                had_space_before: had_space,
            });
            newlines = 0;
            had_space = false;
            continue;
        }

        // Single-character punctuation / operator
        scanner.bump();
        tokens.push(Token {
            kind: TokenKind::Punct(ch),
            newlines_before: newlines,
            had_space_before: had_space,
        });
        newlines = 0;
        had_space = false;
    }

    Ok(tokens)
}

fn scan_preprocessor<'a>(scanner: &mut Scanner<'a>) -> &'a str {
    let start = scanner.pos();
    while let Some(ch) = scanner.peek() {
        if ch == '\n' {
            break;
        }
        if ch == '\\' && scanner.peek_second() == Some('\n') {
            scanner.bump();
            scanner.bump();
            continue;
        }
        scanner.bump();
    }
    scanner.slice_from(start).trim_end_matches([' ', '\t'])
}

fn scan_block_comment<'a>(scanner: &mut Scanner<'a>, nested: bool) -> &'a str {
    let start = scanner.pos();
    scanner.advance_bytes(2);
    let mut depth = 1usize;
    while !scanner.is_eof() && depth > 0 {
        if nested && scanner.starts_with("/*") {
            scanner.advance_bytes(2);
            depth += 1;
        } else if scanner.starts_with("*/") {
            scanner.advance_bytes(2);
            depth -= 1;
        } else {
            scanner.bump();
        }
    }
    scanner.slice_from(start)
}

fn scan_quoted<'a>(scanner: &mut Scanner<'a>, quote: char, allow_escapes: bool) -> &'a str {
    let start = scanner.pos();
    scanner.bump(); // opening quote
    let mut escaped = false;
    while let Some(ch) = scanner.bump() {
        if allow_escapes && escaped {
            escaped = false;
        } else if allow_escapes && ch == '\\' {
            escaped = true;
        } else if ch == quote {
            break;
        }
    }
    scanner.slice_from(start)
}

fn scan_quoted_with_udl<'a>(
    scanner: &mut Scanner<'a>,
    quote: char,
    allow_escapes: bool,
    allow_udl: bool,
) -> &'a str {
    let start = scanner.pos();
    let _ = scan_quoted(scanner, quote, allow_escapes);
    if allow_udl
        && scanner
            .peek()
            .is_some_and(|c| c == '_' || c.is_alphabetic())
    {
        scanner.eat_while(|c| c == '_' || c.is_alphanumeric());
    }
    scanner.slice_from(start)
}

const MAX_JS_TEMPLATE_DEPTH: usize = 64;

/// Scan JS/TS template literal `` `...${...}...` `` while respecting nested
/// `${...}` expressions, strings, comments, and nested template literals.
fn scan_js_template<'a>(scanner: &mut Scanner<'a>) -> &'a str {
    scan_js_template_nested(scanner, 0)
}

fn scan_js_template_nested<'a>(scanner: &mut Scanner<'a>, nesting: usize) -> &'a str {
    let start = scanner.pos();
    scanner.bump(); // opening '`'
    let mut escaped = false;
    while let Some(ch) = scanner.peek() {
        if escaped {
            scanner.bump();
            escaped = false;
            continue;
        }
        if ch == '\\' {
            scanner.bump();
            escaped = true;
            continue;
        }
        if ch == '`' {
            scanner.bump();
            break;
        }
        if scanner.starts_with("${") && nesting < MAX_JS_TEMPLATE_DEPTH {
            scanner.advance_bytes(2);
            skip_js_template_interpolation(scanner, nesting + 1);
            continue;
        }
        scanner.bump();
    }
    scanner.slice_from(start)
}

fn skip_js_template_interpolation(scanner: &mut Scanner<'_>, nesting: usize) {
    let mut depth = 1usize;
    while !scanner.is_eof() && depth > 0 {
        let Some(ch) = scanner.peek() else {
            break;
        };
        match ch {
            '{' => {
                scanner.bump();
                depth += 1;
            }
            '}' => {
                scanner.bump();
                depth -= 1;
            }
            '"' | '\'' => {
                let _ = scan_quoted(scanner, ch, true);
            }
            '`' if nesting < MAX_JS_TEMPLATE_DEPTH => {
                let _ = scan_js_template_nested(scanner, nesting + 1);
            }
            '/' if scanner.starts_with("//") => {
                scanner.eat_while(|c| c != '\n');
            }
            '/' if scanner.starts_with("/*") => {
                let _ = scan_block_comment(scanner, false);
            }
            _ => {
                scanner.bump();
            }
        }
    }
}

fn scan_triple_quoted<'a>(scanner: &mut Scanner<'a>) -> &'a str {
    let start = scanner.pos();
    scanner.advance_bytes(3);
    while !scanner.is_eof() {
        if scanner.starts_with("\\\\") || scanner.starts_with("\\\"") {
            scanner.advance_bytes(2);
        } else if scanner.starts_with("\"\"\"") {
            scanner.advance_bytes(3);
            break;
        } else {
            scanner.bump();
        }
    }
    scanner.slice_from(start)
}

fn try_scan_rust_prefixed<'a>(scanner: &mut Scanner<'a>) -> Option<TokenKind<'a>> {
    let rem = scanner.remaining();
    // Raw identifier `r#ident`
    if let Some(after) = rem.strip_prefix("r#") {
        if after
            .chars()
            .next()
            .is_some_and(|c| c == '_' || c.is_alphabetic())
        {
            let start = scanner.pos();
            scanner.advance_bytes(2);
            scanner.eat_while(|c| c == '_' || c.is_alphanumeric());
            return Some(TokenKind::Ident(scanner.slice_from(start)));
        }
    }
    // Byte char literal `b'x'`
    if rem.starts_with("b'") {
        let start = scanner.pos();
        scanner.bump(); // 'b'
        let _ = scan_quoted(scanner, '\'', true);
        return Some(TokenKind::String(scanner.slice_from(start)));
    }
    // Byte / C string literals `b"..."`, `c"..."`
    if rem.starts_with("b\"") || rem.starts_with("c\"") {
        let start = scanner.pos();
        scanner.bump();
        let _ = scan_quoted(scanner, '"', true);
        return Some(TokenKind::String(scanner.slice_from(start)));
    }
    // Raw strings `r"..."`, `r#"..."#`, `br#"..."#`, `cr#"..."#`
    let prefix_len = if rem.starts_with("br") || rem.starts_with("cr") {
        2
    } else if rem.starts_with('r') {
        1
    } else {
        return None;
    };
    let after_prefix = &rem[prefix_len..];
    let hashes = after_prefix.bytes().take_while(|&b| b == b'#').count();
    if !after_prefix[hashes..].starts_with('"') {
        return None;
    }

    let start = scanner.pos();
    scanner.advance_bytes(prefix_len + hashes + 1);
    while !scanner.is_eof() {
        if scanner.peek() == Some('"') {
            scanner.bump();
            let mut matched = 0;
            while matched < hashes && scanner.peek() == Some('#') {
                scanner.bump();
                matched += 1;
            }
            if matched == hashes {
                break;
            }
        } else {
            scanner.bump();
        }
    }
    Some(TokenKind::String(scanner.slice_from(start)))
}

fn try_scan_cpp_prefixed_string<'a>(
    scanner: &mut Scanner<'a>,
    allow_raw_and_udl: bool,
) -> Option<&'a str> {
    let rem = scanner.remaining();
    let enc_len = if rem.starts_with("u8") {
        2
    } else if rem.starts_with(['L', 'u', 'U']) {
        1
    } else {
        0
    };
    let after_enc = &rem[enc_len..];

    if allow_raw_and_udl && after_enc.starts_with("R\"") {
        let after_quote = after_enc.strip_prefix("R\"")?;
        let open_paren = after_quote.find('(')?;
        let delim = &after_quote[..open_paren];
        if delim.len() > 16 || delim.bytes().any(|b| b.is_ascii_whitespace() || b == b'\\') {
            return None;
        }
        let start = scanner.pos();
        scanner.advance_bytes(enc_len + 2 + open_paren + 1);
        let close_seq = format!("){delim}\"");
        while !scanner.is_eof() {
            if scanner.starts_with(&close_seq) {
                scanner.advance_bytes(close_seq.len());
                break;
            }
            scanner.bump();
        }
        if scanner
            .peek()
            .is_some_and(|c| c == '_' || c.is_alphabetic())
        {
            scanner.eat_while(|c| c == '_' || c.is_alphanumeric());
        }
        return Some(scanner.slice_from(start));
    }

    if enc_len > 0 && (after_enc.starts_with('"') || after_enc.starts_with('\'')) {
        let quote = after_enc.chars().next()?;
        let start = scanner.pos();
        scanner.advance_bytes(enc_len);
        let _ = scan_quoted_with_udl(scanner, quote, true, allow_raw_and_udl);
        return Some(scanner.slice_from(start));
    }

    None
}

fn scan_rust_apostrophe<'a>(scanner: &mut Scanner<'a>) -> TokenKind<'a> {
    let start = scanner.pos();
    let rem = scanner.remaining();
    let mut chars = rem.chars();
    let _ = chars.next(); // '\''
    match chars.next() {
        Some('\\') => {
            // Escaped char literal like `'\n'`, `'\''`, `'\u{1F600}'`.
            TokenKind::String(scan_quoted(scanner, '\'', true))
        }
        Some(first) => {
            if chars.next() == Some('\'') {
                // Single-char literal like `'a'`, `'界'`.
                scanner.bump();
                scanner.bump();
                scanner.bump();
                TokenKind::String(scanner.slice_from(start))
            } else if first == '_' || first.is_alphabetic() {
                // Lifetime like `'a`, `'static`, `'_`.
                scanner.bump();
                scanner.eat_while(|c| c == '_' || c.is_alphanumeric());
                TokenKind::Lifetime(scanner.slice_from(start))
            } else {
                scanner.bump();
                TokenKind::Punct('\'')
            }
        }
        None => {
            scanner.bump();
            TokenKind::Punct('\'')
        }
    }
}

fn can_start_regex(tokens: &[Token<'_>]) -> bool {
    let Some(prev) = tokens.iter().rev().find(|t| !t.is_comment()) else {
        return true;
    };
    match &prev.kind {
        TokenKind::Ident(word) => matches!(
            *word,
            "return"
                | "case"
                | "throw"
                | "in"
                | "of"
                | "typeof"
                | "void"
                | "delete"
                | "new"
                | "yield"
                | "await"
                | "else"
                | "do"
        ),
        TokenKind::Op(op) => !matches!(*op, "++" | "--"),
        TokenKind::Punct(ch) => !matches!(*ch, ')' | ']'),
        TokenKind::Number(_)
        | TokenKind::String(_)
        | TokenKind::Lifetime(_)
        | TokenKind::Regex(_) => false,
        TokenKind::Preprocessor(_) | TokenKind::LineComment(_) | TokenKind::BlockComment(_) => true,
    }
}

fn try_scan_regex<'a>(scanner: &mut Scanner<'a>) -> Option<&'a str> {
    let rem = scanner.remaining();
    let bytes = rem.as_bytes();
    if bytes.first() != Some(&b'/') || matches!(bytes.get(1), Some(b'/' | b'*') | None) {
        return None;
    }
    let mut i = 1usize;
    let mut in_class = false;
    let mut escaped = false;
    let mut closed_at = None;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'\n' {
            return None;
        }
        if escaped {
            escaped = false;
        } else if b == b'\\' {
            escaped = true;
        } else if b == b'[' {
            in_class = true;
        } else if b == b']' {
            in_class = false;
        } else if b == b'/' && !in_class {
            closed_at = Some(i + 1);
            break;
        }
        i += 1;
    }
    let mut end = closed_at?;
    while end < bytes.len() && bytes[end].is_ascii_alphabetic() {
        end += 1;
    }
    let start = scanner.pos();
    scanner.advance_bytes(end);
    Some(scanner.slice_from(start))
}

fn scan_number<'a>(scanner: &mut Scanner<'a>, has_digit_separators: bool) -> &'a str {
    let start = scanner.pos();
    let is_hex = scanner.starts_with("0x") || scanner.starts_with("0X");
    while let Some(ch) = scanner.peek() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            scanner.bump();
            let is_exp = if is_hex {
                matches!(ch, 'p' | 'P')
            } else {
                matches!(ch, 'e' | 'E')
            };
            if is_exp && matches!(scanner.peek(), Some('+' | '-')) {
                scanner.bump();
            }
        } else if (has_digit_separators
            && ch == '\''
            && scanner.peek_second().is_some_and(|c| c.is_ascii_hexdigit()))
            || (ch == '.' && scanner.peek_second().is_some_and(|c| c.is_ascii_digit()))
        {
            scanner.bump();
        } else {
            break;
        }
    }
    scanner.slice_from(start)
}

fn is_ident_start(ch: char, allow_dollar: bool) -> bool {
    ch == '_' || ch.is_alphabetic() || (allow_dollar && ch == '$')
}

fn is_ident_continue(ch: char, allow_dollar: bool) -> bool {
    ch == '_' || ch.is_alphanumeric() || (allow_dollar && ch == '$')
}
