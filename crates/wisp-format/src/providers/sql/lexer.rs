// SPDX-License-Identifier: MIT OR Apache-2.0

//! Lightweight, zero-dependency SQL lexer tolerant of multi-dialect snippets.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TokenKind {
    Word,
    Number,
    QuotedString,
    QuotedIdent,
    LineComment,
    BlockComment,
    OpenParen,
    CloseParen,
    Comma,
    Semicolon,
    Dot,
    DoubleColon,
    Arrow,
    Operator,
    Placeholder,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct SqlToken {
    pub(super) kind: TokenKind,
    pub(super) text: String,
    pub(super) upper: String,
    /// Number of line breaks immediately preceding this token (capped at 2).
    pub(super) newlines_before: u8,
}

impl SqlToken {
    fn new(kind: TokenKind, text: String, newlines_before: u8) -> Self {
        let upper = if kind == TokenKind::Word {
            text.to_ascii_uppercase()
        } else {
            String::new()
        };
        Self {
            kind,
            text,
            upper,
            newlines_before,
        }
    }

    pub(super) fn is_word(&self, kw: &str) -> bool {
        self.kind == TokenKind::Word && self.upper == kw
    }
}

fn make_tok(pending_newlines: &mut u8, kind: TokenKind, text: String) -> SqlToken {
    let tok = SqlToken::new(kind, text, *pending_newlines);
    *pending_newlines = 0;
    tok
}

/// Tokenize SQL text while preserving comments, string escapes, and multi-dialect identifiers.
pub(super) fn tokenize(input: &str) -> Vec<SqlToken> {
    let bytes = input.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;
    let mut tokens = Vec::new();
    let mut pending_newlines: u8 = 0;

    while i < len {
        let b = bytes[i];

        // Skip whitespace while tracking line breaks.
        if b.is_ascii_whitespace() {
            if b == b'\n' {
                pending_newlines = pending_newlines.saturating_add(1).min(2);
            }
            i += 1;
            continue;
        }

        // Line comment: `-- ...` or `# ...` (MySQL).
        if (b == b'-' && i + 1 < len && bytes[i + 1] == b'-') || b == b'#' {
            let start = i;
            while i < len && bytes[i] != b'\n' && bytes[i] != b'\r' {
                i += 1;
            }
            tokens.push(make_tok(
                &mut pending_newlines,
                TokenKind::LineComment,
                input[start..i].trim_end().to_owned(),
            ));
            continue;
        }

        // Block comment: `/* ... */`.
        if b == b'/' && i + 1 < len && bytes[i + 1] == b'*' {
            let start = i;
            i += 2;
            while i + 1 < len && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(len);
            tokens.push(make_tok(
                &mut pending_newlines,
                TokenKind::BlockComment,
                input[start..i].to_owned(),
            ));
            continue;
        }

        // Single-quoted string literal (supports `''` and `\'` escapes).
        if b == b'\'' {
            let start = i;
            i += 1;
            while i < len {
                if bytes[i] == b'\\' && i + 1 < len {
                    i += 2;
                } else if bytes[i] == b'\'' {
                    i += 1;
                    if i < len && bytes[i] == b'\'' {
                        i += 1;
                    } else {
                        break;
                    }
                } else {
                    i += 1;
                }
            }
            tokens.push(make_tok(
                &mut pending_newlines,
                TokenKind::QuotedString,
                input[start..i].to_owned(),
            ));
            continue;
        }

        // PostgreSQL dollar-quoted string (`$$...$$` or `$tag$...$tag$`) or `$1` placeholder.
        if b == b'$' {
            if let Some(end) = scan_dollar_quoted(input, i) {
                tokens.push(make_tok(
                    &mut pending_newlines,
                    TokenKind::QuotedString,
                    input[i..end].to_owned(),
                ));
                i = end;
                continue;
            }
            if i + 1 < len && bytes[i + 1].is_ascii_digit() {
                let start = i;
                i += 1;
                while i < len && bytes[i].is_ascii_digit() {
                    i += 1;
                }
                tokens.push(make_tok(
                    &mut pending_newlines,
                    TokenKind::Placeholder,
                    input[start..i].to_owned(),
                ));
                continue;
            }
        }

        // Double-quoted or backtick-quoted identifier.
        if b == b'"' || b == b'`' {
            let quote = b;
            let start = i;
            i += 1;
            while i < len {
                if bytes[i] == quote {
                    i += 1;
                    if i < len && bytes[i] == quote {
                        i += 1;
                    } else {
                        break;
                    }
                } else {
                    i += 1;
                }
            }
            tokens.push(make_tok(
                &mut pending_newlines,
                TokenKind::QuotedIdent,
                input[start..i].to_owned(),
            ));
            continue;
        }

        // Bracket-quoted identifier (T-SQL `[col name]`).
        if b == b'[' {
            let start = i;
            i += 1;
            while i < len && bytes[i] != b']' {
                i += 1;
            }
            if i < len {
                i += 1;
            }
            tokens.push(make_tok(
                &mut pending_newlines,
                TokenKind::QuotedIdent,
                input[start..i].to_owned(),
            ));
            continue;
        }

        // Punctuation & special multi-character operators.
        match b {
            b'(' => {
                tokens.push(make_tok(
                    &mut pending_newlines,
                    TokenKind::OpenParen,
                    "(".to_owned(),
                ));
                i += 1;
                continue;
            }
            b')' => {
                tokens.push(make_tok(
                    &mut pending_newlines,
                    TokenKind::CloseParen,
                    ")".to_owned(),
                ));
                i += 1;
                continue;
            }
            b',' => {
                tokens.push(make_tok(
                    &mut pending_newlines,
                    TokenKind::Comma,
                    ",".to_owned(),
                ));
                i += 1;
                continue;
            }
            b';' => {
                tokens.push(make_tok(
                    &mut pending_newlines,
                    TokenKind::Semicolon,
                    ";".to_owned(),
                ));
                i += 1;
                continue;
            }
            b'.' => {
                tokens.push(make_tok(
                    &mut pending_newlines,
                    TokenKind::Dot,
                    ".".to_owned(),
                ));
                i += 1;
                continue;
            }
            b'?' => {
                tokens.push(make_tok(
                    &mut pending_newlines,
                    TokenKind::Placeholder,
                    "?".to_owned(),
                ));
                i += 1;
                continue;
            }
            b':' => {
                if i + 1 < len && bytes[i + 1] == b':' {
                    tokens.push(make_tok(
                        &mut pending_newlines,
                        TokenKind::DoubleColon,
                        "::".to_owned(),
                    ));
                    i += 2;
                    continue;
                }
                if i + 1 < len && (bytes[i + 1].is_ascii_alphabetic() || bytes[i + 1] == b'_') {
                    let start = i;
                    i += 1;
                    while i < len && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                        i += 1;
                    }
                    tokens.push(make_tok(
                        &mut pending_newlines,
                        TokenKind::Placeholder,
                        input[start..i].to_owned(),
                    ));
                    continue;
                }
            }
            b'-' => {
                if i + 2 < len && bytes[i + 1] == b'>' && bytes[i + 2] == b'>' {
                    tokens.push(make_tok(
                        &mut pending_newlines,
                        TokenKind::Arrow,
                        "->>".to_owned(),
                    ));
                    i += 3;
                    continue;
                }
                if i + 1 < len && bytes[i + 1] == b'>' {
                    tokens.push(make_tok(
                        &mut pending_newlines,
                        TokenKind::Arrow,
                        "->".to_owned(),
                    ));
                    i += 2;
                    continue;
                }
            }
            _ => {}
        }

        // Two-character comparison/concat operators.
        if i + 1 < len {
            let pair = &bytes[i..i + 2];
            if matches!(pair, b"<=" | b">=" | b"<>" | b"!=" | b"||" | b"~*" | b"!~") {
                tokens.push(make_tok(
                    &mut pending_newlines,
                    TokenKind::Operator,
                    input[i..i + 2].to_owned(),
                ));
                i += 2;
                continue;
            }
        }

        // Single-character operators.
        if matches!(
            b,
            b'=' | b'<'
                | b'>'
                | b'+'
                | b'-'
                | b'*'
                | b'/'
                | b'%'
                | b'|'
                | b'&'
                | b'^'
                | b'~'
                | b'!'
        ) {
            tokens.push(make_tok(
                &mut pending_newlines,
                TokenKind::Operator,
                input[i..i + 1].to_owned(),
            ));
            i += 1;
            continue;
        }

        // Numeric literal.
        if b.is_ascii_digit() {
            let start = i;
            i += 1;
            while i < len
                && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'.' || bytes[i] == b'_')
            {
                i += 1;
            }
            tokens.push(make_tok(
                &mut pending_newlines,
                TokenKind::Number,
                input[start..i].to_owned(),
            ));
            continue;
        }

        // Identifier or keyword (ASCII or UTF-8 word characters, e.g. CJK table/column names).
        let ch = input[i..].chars().next().unwrap();
        if ch.is_alphabetic() || ch == '_' || ch == '@' {
            let start = i;
            i += ch.len_utf8();
            while i < len {
                let next = input[i..].chars().next().unwrap();
                if next.is_alphanumeric() || next == '_' || next == '$' {
                    i += next.len_utf8();
                } else {
                    break;
                }
            }
            let kind = if ch == '@' {
                TokenKind::Placeholder
            } else {
                TokenKind::Word
            };
            tokens.push(make_tok(
                &mut pending_newlines,
                kind,
                input[start..i].to_owned(),
            ));
            continue;
        }

        // Any other single UTF-8 character preserved verbatim as operator.
        let end = i + ch.len_utf8();
        tokens.push(make_tok(
            &mut pending_newlines,
            TokenKind::Operator,
            input[i..end].to_owned(),
        ));
        i = end;
    }

    tokens
}

fn scan_dollar_quoted(input: &str, start: usize) -> Option<usize> {
    let bytes = input.as_bytes();
    let len = bytes.len();
    let mut j = start + 1;
    while j < len && (bytes[j].is_ascii_alphanumeric() || bytes[j] == b'_') {
        j += 1;
    }
    if j >= len || bytes[j] != b'$' {
        return None;
    }
    let tag = &input[start..=j];
    let body_start = j + 1;
    let rest = &input[body_start..];
    if let Some(rel) = rest.find(tag) {
        Some(body_start + rel + tag.len())
    } else {
        Some(len)
    }
}
