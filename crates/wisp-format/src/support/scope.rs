// SPDX-License-Identifier: MIT OR Apache-2.0

//! Scope extraction, selection base-indent preservation, and unified provider runner.

use crate::support::outcome_from_output;
use crate::{
    CancellationToken, FormatError, FormatOutcome, FormatRequest, FormatScope, FormatStyle,
    FormatterId,
};
use ropey::Rope;

/// Run a pure-text formatter over the requested `WholeBlock` or `Selection` scope.
///
/// Handles cancellation, bounds validation, empty fast-path, input newline
/// normalization (`\r\n` / `\r` -> `\n`), optional selection base-indent
/// preservation, and output normalization with selection mapping.
pub(crate) fn run_text_formatter<F>(
    formatter: FormatterId,
    request: &FormatRequest,
    cancel: &CancellationToken,
    preserve_base_indent: bool,
    format_fn: F,
) -> Result<FormatOutcome, FormatError>
where
    F: FnOnce(&str, &FormatStyle, &CancellationToken) -> Result<String, FormatError>,
{
    cancel.check()?;
    let rope = Rope::from(request.text.as_ref());
    let range = match &request.scope {
        FormatScope::WholeBlock => 0..rope.len_chars(),
        FormatScope::Selection(selection) => selection.clone(),
    };
    if range.start > range.end || range.end > rope.len_chars() {
        return Err(FormatError::InvalidRange);
    }

    let original = rope.slice(range.clone()).to_string();
    if original.trim().is_empty() {
        return Ok(FormatOutcome::Unchanged { formatter });
    }

    let normalized_input = if original.contains('\r') {
        original.replace("\r\n", "\n").replace('\r', "\n")
    } else {
        original.clone()
    };

    let leading_newlines = normalized_input.bytes().take_while(|&b| b == b'\n').count();
    let base_indent = if preserve_base_indent && matches!(request.scope, FormatScope::Selection(_))
    {
        detect_selection_base_indent(&rope, range.start, &normalized_input, leading_newlines)
    } else {
        BaseIndent::None
    };

    let formatted = format_fn(&normalized_input, &request.style, cancel)?;
    cancel.check()?;

    let mut final_output = apply_base_indent(formatted, &base_indent);
    if leading_newlines > 0 && matches!(request.scope, FormatScope::Selection(_)) {
        final_output = format!("{}{final_output}", "\n".repeat(leading_newlines));
    }
    outcome_from_output(formatter, request, range, original, final_output)
}

#[derive(Debug, PartialEq, Eq)]
enum BaseIndent {
    None,
    /// Selection starts at column 0 (or after a leading newline): indent every non-empty line.
    AllLines(String),
    /// Selection starts after leading horizontal whitespace on its line:
    /// line 0 gets `first_line`, lines 1..N get `continuation`.
    Split {
        first_line: String,
        continuation: String,
    },
}

fn detect_selection_base_indent(
    rope: &Rope,
    range_start: usize,
    input: &str,
    leading_newlines: usize,
) -> BaseIndent {
    let inner_indent = leading_indent_of_first_non_empty_line(input);
    if leading_newlines > 0 {
        return if inner_indent.is_empty() {
            BaseIndent::None
        } else {
            BaseIndent::AllLines(inner_indent.to_owned())
        };
    }

    let line_idx = rope.char_to_line(range_start);
    let line_start = rope.line_to_char(line_idx);
    if range_start == line_start {
        if inner_indent.is_empty() {
            BaseIndent::None
        } else {
            BaseIndent::AllLines(inner_indent.to_owned())
        }
    } else {
        let before = rope.slice(line_start..range_start).to_string();
        if !before.is_empty() && before.chars().all(|ch| ch == ' ' || ch == '\t') {
            let continuation = format!("{before}{inner_indent}");
            BaseIndent::Split {
                first_line: inner_indent.to_owned(),
                continuation,
            }
        } else {
            BaseIndent::None
        }
    }
}

fn leading_indent_of_first_non_empty_line(input: &str) -> &str {
    for line in input.lines() {
        if !line.trim().is_empty() {
            let len = line
                .bytes()
                .take_while(|byte| matches!(byte, b' ' | b'\t'))
                .count();
            return &line[..len];
        }
    }
    ""
}

fn apply_base_indent(formatted: String, base_indent: &BaseIndent) -> String {
    let (first_prefix, cont_prefix) = match base_indent {
        BaseIndent::None => return formatted,
        BaseIndent::AllLines(prefix) => (prefix.as_str(), prefix.as_str()),
        BaseIndent::Split {
            first_line,
            continuation,
        } => (first_line.as_str(), continuation.as_str()),
    };
    if first_prefix.is_empty() && cont_prefix.is_empty() {
        return formatted;
    }

    let mut out = String::with_capacity(formatted.len() + cont_prefix.len() * 4);
    for (idx, segment) in formatted.split('\n').enumerate() {
        if idx > 0 {
            out.push('\n');
        }
        if !segment.is_empty() {
            out.push_str(if idx == 0 { first_prefix } else { cont_prefix });
        }
        out.push_str(segment);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_full_line_partial_and_inline_selection_base_indent() {
        let full = "fn main() {\n    if a {b();}\n}";
        let rope = Rope::from(full);
        let line_start = rope.line_to_char(1);
        let line_end = line_start + "    if a {b();}".len();
        let slice = rope.slice(line_start..line_end).to_string();
        assert_eq!(
            detect_selection_base_indent(&rope, line_start, &slice, 0),
            BaseIndent::AllLines("    ".into())
        );
        assert_eq!(
            apply_base_indent(
                "if a {\n    b();\n}".into(),
                &BaseIndent::AllLines("    ".into())
            ),
            "    if a {\n        b();\n    }"
        );

        let after_indent = line_start + 4;
        let inline_slice = rope.slice(after_indent..line_end).to_string();
        assert_eq!(
            detect_selection_base_indent(&rope, after_indent, &inline_slice, 0),
            BaseIndent::Split {
                first_line: String::new(),
                continuation: "    ".into(),
            }
        );

        let mid_indent = line_start + 2;
        let partial_slice = rope.slice(mid_indent..line_end).to_string();
        assert_eq!(
            detect_selection_base_indent(&rope, mid_indent, &partial_slice, 0),
            BaseIndent::Split {
                first_line: "  ".into(),
                continuation: "    ".into(),
            }
        );
        assert_eq!(
            apply_base_indent(
                "if a {\n    b();\n}".into(),
                &BaseIndent::Split {
                    first_line: "  ".into(),
                    continuation: "    ".into(),
                }
            ),
            "  if a {\n        b();\n    }"
        );
    }
}
