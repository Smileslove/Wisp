// SPDX-License-Identifier: MIT OR Apache-2.0

//! Lexer for CSS, SCSS, and Less stylesheets and snippets.

use crate::support::Scanner;
use crate::{CancellationToken, FormatError};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum CssTokenKind<'a> {
    Word(&'a str),
    String(&'a str),
    Url(&'a str),
    LineComment(&'a str),
    BlockComment(&'a str),
    DoubleColon,
    Op(&'a str),
    Punct(char),
}

#[derive(Debug, Clone)]
pub(super) struct CssToken<'a> {
    pub(super) kind: CssTokenKind<'a>,
    pub(super) newlines_before: usize,
    pub(super) had_space_before: bool,
}

impl CssToken<'_> {
    pub(super) fn is_comment(&self) -> bool {
        matches!(
            self.kind,
            CssTokenKind::LineComment(_) | CssTokenKind::BlockComment(_)
        )
    }
}

pub(super) fn tokenize<'a>(
    input: &'a str,
    allow_line_comments: bool,
    cancel: &CancellationToken,
) -> Result<Vec<CssToken<'a>>, FormatError> {
    let mut scanner = Scanner::new(input);
    let mut tokens = Vec::new();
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

        if ch == '/' && scanner.starts_with("/*") {
            let start = scanner.pos();
            scanner.advance_bytes(2);
            while !scanner.is_eof() {
                if scanner.starts_with("*/") {
                    scanner.advance_bytes(2);
                    break;
                }
                scanner.bump();
            }
            tokens.push(CssToken {
                kind: CssTokenKind::BlockComment(scanner.slice_from(start)),
                newlines_before: newlines,
                had_space_before: had_space,
            });
            newlines = 0;
            had_space = false;
            continue;
        }

        if allow_line_comments && ch == '/' && scanner.starts_with("//") {
            let start = scanner.pos();
            scanner.eat_while(|c| c != '\n');
            let text = scanner.slice_from(start).trim_end_matches([' ', '\t']);
            tokens.push(CssToken {
                kind: CssTokenKind::LineComment(text),
                newlines_before: newlines,
                had_space_before: had_space,
            });
            newlines = 0;
            had_space = false;
            continue;
        }

        if ch == '"' || ch == '\'' {
            let start = scanner.pos();
            let quote = ch;
            scanner.bump();
            let mut escaped = false;
            while let Some(c) = scanner.bump() {
                if escaped {
                    escaped = false;
                } else if c == '\\' {
                    escaped = true;
                } else if c == quote {
                    break;
                }
            }
            tokens.push(CssToken {
                kind: CssTokenKind::String(scanner.slice_from(start)),
                newlines_before: newlines,
                had_space_before: had_space,
            });
            newlines = 0;
            had_space = false;
            continue;
        }

        // Preserve `url(...)` verbatim so `https://...` is never treated as a `//` comment.
        if (ch == 'u' || ch == 'U') && starts_with_url_call(scanner.remaining()) {
            let start = scanner.pos();
            scanner.advance_bytes(4); // `url(`
            let mut quote: Option<char> = None;
            let mut escaped = false;
            while let Some(c) = scanner.bump() {
                if let Some(q) = quote {
                    if escaped {
                        escaped = false;
                    } else if c == '\\' {
                        escaped = true;
                    } else if c == q {
                        quote = None;
                    }
                } else if c == '"' || c == '\'' {
                    quote = Some(c);
                } else if c == ')' {
                    break;
                }
            }
            tokens.push(CssToken {
                kind: CssTokenKind::Url(scanner.slice_from(start)),
                newlines_before: newlines,
                had_space_before: had_space,
            });
            newlines = 0;
            had_space = false;
            continue;
        }

        if ch == ':' && scanner.starts_with("::") {
            scanner.advance_bytes(2);
            tokens.push(CssToken {
                kind: CssTokenKind::DoubleColon,
                newlines_before: newlines,
                had_space_before: had_space,
            });
            newlines = 0;
            had_space = false;
            continue;
        }

        // Multi-character operators (attribute matchers & media/SCSS comparisons).
        if let Some(op) = ["~=", "|=", "^=", "$=", "*=", ">=", "<=", "==", "!="]
            .iter()
            .copied()
            .find(|op| scanner.starts_with(op))
        {
            scanner.advance_bytes(op.len());
            tokens.push(CssToken {
                kind: CssTokenKind::Op(op),
                newlines_before: newlines,
                had_space_before: had_space,
            });
            newlines = 0;
            had_space = false;
            continue;
        }

        // Signed positive numbers (`+10px`, `(+3)`) stay attached as Word tokens.
        if ch == '+'
            && scanner
                .peek_second()
                .is_some_and(|c| c.is_ascii_digit() || c == '.')
            && is_signed_number_context(&tokens, had_space)
        {
            let word = scan_css_word(&mut scanner, allow_line_comments);
            tokens.push(CssToken {
                kind: CssTokenKind::Word(word),
                newlines_before: newlines,
                had_space_before: had_space,
            });
            newlines = 0;
            had_space = false;
            continue;
        }

        // Standalone punctuation / combinators.
        if matches!(
            ch,
            '{' | '}' | ';' | ':' | ',' | '(' | ')' | '[' | ']' | '>' | '+' | '~' | '!' | '=' | '*'
        ) {
            scanner.bump();
            tokens.push(CssToken {
                kind: CssTokenKind::Punct(ch),
                newlines_before: newlines,
                had_space_before: had_space,
            });
            newlines = 0;
            had_space = false;
            continue;
        }

        // Standalone `/` (e.g. `font: 14px/1.5`, `grid-column: 1 / 3`, `calc(10px / 2)`).
        if ch == '/' {
            scanner.bump();
            tokens.push(CssToken {
                kind: CssTokenKind::Punct('/'),
                newlines_before: newlines,
                had_space_before: had_space,
            });
            newlines = 0;
            had_space = false;
            continue;
        }

        // A standalone `-` surrounded by spaces is a binary minus (e.g. `calc(100% - 20px)`).
        if ch == '-'
            && had_space
            && scanner
                .peek_second()
                .is_none_or(|next| next.is_whitespace())
        {
            scanner.bump();
            tokens.push(CssToken {
                kind: CssTokenKind::Punct('-'),
                newlines_before: newlines,
                had_space_before: had_space,
            });
            newlines = 0;
            had_space = false;
            continue;
        }

        let word = scan_css_word(&mut scanner, allow_line_comments);
        tokens.push(CssToken {
            kind: CssTokenKind::Word(word),
            newlines_before: newlines,
            had_space_before: had_space,
        });
        newlines = 0;
        had_space = false;
    }

    Ok(tokens)
}

fn is_signed_number_context(tokens: &[CssToken<'_>], had_space: bool) -> bool {
    let Some(prev) = tokens.iter().rev().find(|t| !t.is_comment()) else {
        return true;
    };
    match prev.kind {
        CssTokenKind::Punct('(' | ',' | ':' | ';' | '{') | CssTokenKind::Op(_) => true,
        CssTokenKind::Word(_) if had_space => true,
        _ => false,
    }
}

fn scan_css_word<'a>(scanner: &mut Scanner<'a>, allow_interpolation: bool) -> &'a str {
    let start = scanner.pos();
    let mut prev_char: Option<char> = None;

    while let Some(ch) = scanner.peek() {
        // Backslash escape inside identifiers (e.g. Tailwind `.w-1\/2`).
        if ch == '\\' {
            scanner.bump();
            prev_char = scanner.bump();
            continue;
        }

        // SCSS `#{...}` or Less `@{...}` interpolation stays glued to the surrounding word.
        if allow_interpolation && (scanner.starts_with("#{") || scanner.starts_with("@{")) {
            scanner.advance_bytes(2);
            let mut depth = 1usize;
            while let Some(c) = scanner.bump() {
                match c {
                    '{' => depth += 1,
                    '}' => {
                        depth -= 1;
                        if depth == 0 {
                            break;
                        }
                    }
                    _ => {}
                }
            }
            prev_char = Some('}');
            continue;
        }

        // Scientific notation exponent sign (`1e+5`, `2.5E-3`).
        if matches!(ch, '+' | '-')
            && matches!(prev_char, Some('e' | 'E'))
            && scanner.peek_second().is_some_and(|c| c.is_ascii_digit())
            && scanner
                .slice_from(start)
                .as_bytes()
                .first()
                .is_some_and(|b| b.is_ascii_digit() || *b == b'.' || *b == b'-' || *b == b'+')
        {
            scanner.bump();
            prev_char = Some(ch);
            continue;
        }

        // Leading `+` for a signed number token.
        if ch == '+' && scanner.pos() == start {
            scanner.bump();
            prev_char = Some(ch);
            continue;
        }

        if ch.is_whitespace()
            || matches!(
                ch,
                '{' | '}'
                    | ';'
                    | ':'
                    | ','
                    | '('
                    | ')'
                    | '['
                    | ']'
                    | '>'
                    | '+'
                    | '~'
                    | '!'
                    | '='
                    | '*'
                    | '/'
                    | '"'
                    | '\''
            )
            || matches!(
                scanner.remaining().get(..2),
                Some("~=" | "|=" | "^=" | "$=" | "*=" | ">=" | "<=" | "==" | "!=")
            )
        {
            break;
        }

        scanner.bump();
        prev_char = Some(ch);
    }

    if scanner.pos() == start {
        scanner.bump();
    }
    scanner.slice_from(start)
}

fn starts_with_url_call(rem: &str) -> bool {
    let bytes = rem.as_bytes();
    bytes.len() >= 4
        && bytes[0].eq_ignore_ascii_case(&b'u')
        && bytes[1].eq_ignore_ascii_case(&b'r')
        && bytes[2].eq_ignore_ascii_case(&b'l')
        && bytes[3] == b'('
}
