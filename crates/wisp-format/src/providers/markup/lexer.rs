// SPDX-License-Identifier: MIT OR Apache-2.0

//! Lexer for XML, HTML, and SVG documents and fragments.

use crate::support::Scanner;
use crate::{CancellationToken, FormatError};

#[derive(Debug, Clone)]
pub(super) enum MarkupToken<'a> {
    ProcessingInstruction(&'a str),
    Doctype(&'a str),
    Comment(&'a str),
    Cdata(&'a str),
    OpenTag {
        name: &'a str,
        attrs: &'a str,
        self_closing: bool,
    },
    CloseTag {
        name: &'a str,
    },
    /// Raw-content HTML element (`<pre>`, `<textarea>`, `<script>`, `<style>`)
    /// whose inner body must be preserved verbatim.
    RawElement {
        open_name: &'a str,
        attrs: &'a str,
        body: &'a str,
        close_name: Option<&'a str>,
    },
    Text(&'a str),
}

pub(super) fn tokenize<'a>(
    input: &'a str,
    is_html: bool,
    cancel: &CancellationToken,
) -> Result<Vec<MarkupToken<'a>>, FormatError> {
    let mut scanner = Scanner::new(input);
    let mut tokens = Vec::new();

    while !scanner.is_eof() {
        scanner.tick(cancel)?;
        if scanner.peek() == Some('<') {
            if scanner.starts_with("<!--") {
                let start = scanner.pos();
                scanner.advance_bytes(4);
                while !scanner.is_eof() {
                    if scanner.starts_with("-->") {
                        scanner.advance_bytes(3);
                        break;
                    }
                    scanner.bump();
                }
                tokens.push(MarkupToken::Comment(scanner.slice_from(start)));
            } else if scanner.starts_with("<![CDATA[") {
                let start = scanner.pos();
                scanner.advance_bytes(9);
                while !scanner.is_eof() {
                    if scanner.starts_with("]]>") {
                        scanner.advance_bytes(3);
                        break;
                    }
                    scanner.bump();
                }
                tokens.push(MarkupToken::Cdata(scanner.slice_from(start)));
            } else if scanner.starts_with("<?") {
                let start = scanner.pos();
                scanner.advance_bytes(2);
                while !scanner.is_eof() {
                    if scanner.starts_with("?>") {
                        scanner.advance_bytes(2);
                        break;
                    }
                    scanner.bump();
                }
                tokens.push(MarkupToken::ProcessingInstruction(
                    scanner.slice_from(start),
                ));
            } else if scanner.starts_with("<!") {
                let start = scanner.pos();
                scan_doctype_to_gt(&mut scanner);
                tokens.push(MarkupToken::Doctype(scanner.slice_from(start)));
            } else if scanner.starts_with("</") {
                scanner.advance_bytes(2);
                scanner.eat_while(char::is_whitespace);
                let name = scan_tag_name(&mut scanner);
                scan_until_gt(&mut scanner);
                tokens.push(MarkupToken::CloseTag { name });
            } else if is_tag_start(scanner.remaining()) {
                let tok = scan_open_tag(&mut scanner, is_html);
                tokens.push(tok);
            } else {
                // Lone `<` in text content (e.g. `a < b`).
                let start = scanner.pos();
                scanner.bump();
                while !scanner.is_eof() && scanner.peek() != Some('<') {
                    scanner.bump();
                }
                tokens.push(MarkupToken::Text(scanner.slice_from(start)));
            }
        } else {
            let start = scanner.pos();
            while !scanner.is_eof() && scanner.peek() != Some('<') {
                scanner.bump();
            }
            tokens.push(MarkupToken::Text(scanner.slice_from(start)));
        }
    }

    Ok(tokens)
}

fn is_tag_start(rem: &str) -> bool {
    let mut chars = rem.chars();
    if chars.next() != Some('<') {
        return false;
    }
    chars
        .next()
        .is_some_and(|c| c.is_alphabetic() || c == '_' || c == ':')
}

fn scan_tag_name<'a>(scanner: &mut Scanner<'a>) -> &'a str {
    scanner.eat_while(|c| !c.is_whitespace() && !matches!(c, '>' | '/'))
}

fn scan_doctype_to_gt(scanner: &mut Scanner<'_>) {
    scanner.bump(); // '<'
    let mut quote: Option<char> = None;
    let mut bracket_depth = 0usize;
    while let Some(ch) = scanner.bump() {
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            }
        } else if ch == '"' || ch == '\'' {
            quote = Some(ch);
        } else if ch == '[' {
            bracket_depth += 1;
        } else if ch == ']' {
            bracket_depth = bracket_depth.saturating_sub(1);
        } else if ch == '>' && bracket_depth == 0 {
            break;
        }
    }
}

fn scan_until_gt(scanner: &mut Scanner<'_>) {
    let mut quote: Option<char> = None;
    while let Some(ch) = scanner.bump() {
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            }
        } else if ch == '"' || ch == '\'' {
            quote = Some(ch);
        } else if ch == '>' {
            break;
        }
    }
}

fn scan_open_tag<'a>(scanner: &mut Scanner<'a>, is_html: bool) -> MarkupToken<'a> {
    scanner.bump(); // '<'
    let name = scan_tag_name(scanner);
    let attrs_start = scanner.pos();

    let mut quote: Option<char> = None;
    let mut closed = false;
    while let Some(ch) = scanner.peek() {
        if let Some(q) = quote {
            scanner.bump();
            if ch == q {
                quote = None;
            }
        } else if ch == '"' || ch == '\'' {
            quote = Some(ch);
            scanner.bump();
        } else if ch == '>' {
            closed = true;
            break;
        } else {
            scanner.bump();
        }
    }

    let raw_attrs = scanner.slice_from(attrs_start);
    if closed {
        scanner.bump(); // '>'
    }

    let trimmed = raw_attrs.trim();
    let (attrs, self_closing) = if let Some(stripped) = trimmed.strip_suffix('/') {
        let is_genuine_self_close = stripped.is_empty()
            || stripped.ends_with(|c: char| c.is_whitespace() || c == '"' || c == '\'');
        if is_genuine_self_close {
            (stripped.trim_end(), true)
        } else {
            (trimmed, false)
        }
    } else {
        (trimmed, false)
    };

    if is_html && !self_closing && is_raw_html_tag(name) {
        let body_start = scanner.pos();
        let mut close_name = None;
        while !scanner.is_eof() {
            if scanner.starts_with("</") {
                let after = &scanner.remaining()[2..];
                let candidate_len = after
                    .bytes()
                    .take_while(|&b| !b.is_ascii_whitespace() && b != b'>' && b != b'/')
                    .count();
                let candidate = &after[..candidate_len];
                if candidate.eq_ignore_ascii_case(name) {
                    let body = scanner.slice_from(body_start);
                    scanner.advance_bytes(2);
                    let actual_close = scan_tag_name(scanner);
                    scan_until_gt(scanner);
                    close_name = Some(actual_close);
                    return MarkupToken::RawElement {
                        open_name: name,
                        attrs,
                        body,
                        close_name,
                    };
                }
            }
            scanner.bump();
        }
        let body = scanner.slice_from(body_start);
        return MarkupToken::RawElement {
            open_name: name,
            attrs,
            body,
            close_name,
        };
    }

    MarkupToken::OpenTag {
        name,
        attrs,
        self_closing,
    }
}

fn is_raw_html_tag(name: &str) -> bool {
    name.eq_ignore_ascii_case("pre")
        || name.eq_ignore_ascii_case("textarea")
        || name.eq_ignore_ascii_case("script")
        || name.eq_ignore_ascii_case("style")
}
