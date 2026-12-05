// SPDX-License-Identifier: MIT OR Apache-2.0

//! Structural pretty-printer for XML, HTML, and SVG.

use super::lexer::{tokenize, MarkupToken};
use crate::support::FormatWriter;
use crate::{CancellationToken, FormatError, IndentStyle};

const MAX_INLINE_TEXT_LEN: usize = 80;

pub(super) fn format_markup(
    input: &str,
    is_html: bool,
    indent: IndentStyle,
    cancel: &CancellationToken,
) -> Result<String, FormatError> {
    let tokens = tokenize(input, is_html, cancel)?;
    if tokens.is_empty() {
        return Ok(String::new());
    }

    let mut writer = FormatWriter::new(indent, input.len() + input.len() / 4);
    let mut idx = 0usize;

    while idx < tokens.len() {
        if idx.is_multiple_of(128) {
            cancel.check()?;
            writer.check_budget()?;
        }

        match &tokens[idx] {
            MarkupToken::ProcessingInstruction(pi) => {
                writer.newline();
                writer.push_str(pi);
                writer.newline();
                idx += 1;
            }
            MarkupToken::Doctype(dt) => {
                writer.newline();
                writer.push_str(dt);
                writer.newline();
                idx += 1;
            }
            MarkupToken::Comment(comment) => {
                writer.newline();
                writer.push_multiline_literal(comment);
                writer.newline();
                idx += 1;
            }
            MarkupToken::Cdata(cdata) => {
                writer.newline();
                writer.push_multiline_literal(cdata);
                writer.newline();
                idx += 1;
            }
            MarkupToken::RawElement {
                open_name,
                attrs,
                body,
                close_name,
            } => {
                writer.newline();
                emit_open_tag(&mut writer, open_name, attrs, false);
                if !body.is_empty() {
                    writer.push_multiline_literal(body);
                }
                if let Some(close) = close_name {
                    writer.push_str("</");
                    writer.push_str(close);
                    writer.push_char('>');
                }
                writer.newline();
                idx += 1;
            }
            MarkupToken::OpenTag {
                name,
                attrs,
                self_closing,
            } => {
                writer.newline();
                let is_void = *self_closing || (is_html && is_html_void_tag(name));

                if is_void {
                    emit_open_tag(&mut writer, name, attrs, *self_closing);
                    writer.newline();
                    idx += 1;
                    continue;
                }

                // Compact empty element: `<tag></tag>`
                if let Some(MarkupToken::CloseTag { name: close_name }) = tokens.get(idx + 1) {
                    if tag_names_match(name, close_name, is_html) {
                        emit_open_tag(&mut writer, name, attrs, false);
                        writer.push_str("</");
                        writer.push_str(close_name);
                        writer.push_char('>');
                        writer.newline();
                        idx += 2;
                        continue;
                    }
                }

                // Compact short single-line text element: `<title>Wisp</title>`
                if let (
                    Some(MarkupToken::Text(text)),
                    Some(MarkupToken::CloseTag { name: close_name }),
                ) = (tokens.get(idx + 1), tokens.get(idx + 2))
                {
                    if tag_names_match(name, close_name, is_html) {
                        let trimmed = text.trim();
                        if !trimmed.contains('\n') && trimmed.len() <= MAX_INLINE_TEXT_LEN {
                            emit_open_tag(&mut writer, name, attrs, false);
                            writer.push_str(trimmed);
                            writer.push_str("</");
                            writer.push_str(close_name);
                            writer.push_char('>');
                            writer.newline();
                            idx += 3;
                            continue;
                        }
                    }
                }

                emit_open_tag(&mut writer, name, attrs, false);
                writer.indent();
                writer.newline();
                idx += 1;
            }
            MarkupToken::CloseTag { name } => {
                writer.dedent();
                writer.newline();
                writer.push_str("</");
                writer.push_str(name);
                writer.push_char('>');
                writer.newline();
                idx += 1;
            }
            MarkupToken::Text(raw) => {
                let trimmed = raw.trim();
                if !trimmed.is_empty() {
                    writer.newline();
                    for (line_idx, line) in trimmed.lines().enumerate() {
                        let clean = line.trim();
                        if clean.is_empty() {
                            continue;
                        }
                        if line_idx > 0 {
                            writer.newline();
                        }
                        writer.push_str(clean);
                    }
                    writer.newline();
                }
                idx += 1;
            }
        }
    }

    writer.check_budget()?;
    Ok(writer.finish())
}

fn emit_open_tag(writer: &mut FormatWriter, name: &str, attrs: &str, self_closing: bool) {
    writer.push_char('<');
    writer.push_str(name);
    let normalized = normalize_attrs(attrs);
    if !normalized.is_empty() {
        writer.push_char(' ');
        writer.push_str(&normalized);
    }
    if self_closing {
        writer.push_str(" />");
    } else {
        writer.push_char('>');
    }
}

/// Collapse runs of whitespace outside quoted attribute values to single spaces.
fn normalize_attrs(attrs: &str) -> String {
    let mut out = String::with_capacity(attrs.len());
    let mut quote: Option<char> = None;
    let mut in_ws = false;

    for ch in attrs.trim().chars() {
        if let Some(q) = quote {
            out.push(ch);
            if ch == q {
                quote = None;
            }
        } else if ch == '"' || ch == '\'' {
            if in_ws && !out.is_empty() && !out.ends_with('=') {
                out.push(' ');
            }
            in_ws = false;
            quote = Some(ch);
            out.push(ch);
        } else if ch.is_whitespace() {
            in_ws = true;
        } else {
            if in_ws && !out.is_empty() && ch != '=' && !out.ends_with('=') {
                out.push(' ');
            }
            in_ws = false;
            out.push(ch);
        }
    }
    out
}

fn tag_names_match(open: &str, close: &str, is_html: bool) -> bool {
    if is_html {
        open.eq_ignore_ascii_case(close)
    } else {
        open == close
    }
}

fn is_html_void_tag(name: &str) -> bool {
    const VOID_TAGS: &[&str] = &[
        "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param",
        "source", "track", "wbr",
    ];
    VOID_TAGS.iter().any(|tag| tag.eq_ignore_ascii_case(name))
}
