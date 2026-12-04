// SPDX-License-Identifier: MIT OR Apache-2.0

//! Provider-independent output normalization and edit construction.
//!
//! Bundled formatters use this boundary to produce the same edit, newline, and
//! cursor semantics without exposing their implementation details.

use crate::{
    map_selection, FormatEdit, FormatError, FormatOutcome, FormatRequest, FormatterId, LineEnding,
};

const DIAGNOSTIC_CHAR_LIMIT: usize = 512;

pub(super) fn outcome_from_output(
    formatter: FormatterId,
    request: &FormatRequest,
    range: std::ops::Range<usize>,
    original: String,
    output: String,
) -> Result<FormatOutcome, FormatError> {
    let replacement = normalize_output(output, &original, request.style.line_ending);
    if replacement == original {
        return Ok(FormatOutcome::Unchanged { formatter });
    }
    let edit = FormatEdit {
        range,
        removed: original,
        replacement,
    };
    let selection = map_selection(std::slice::from_ref(&edit), request.selection)?;
    Ok(FormatOutcome::Changed {
        formatter,
        edits: vec![edit],
        selection,
    })
}

pub(super) fn sanitize_diagnostic(bytes: &[u8]) -> (String, bool) {
    let decoded = String::from_utf8_lossy(bytes);
    let mut text = String::new();
    let mut retained = 0;
    let mut pending_space = false;
    let mut truncated = false;
    for character in decoded.chars() {
        if character.is_whitespace() || character.is_control() {
            pending_space |= !text.is_empty();
            continue;
        }
        if pending_space {
            if retained >= DIAGNOSTIC_CHAR_LIMIT {
                truncated = true;
                break;
            }
            text.push(' ');
            retained += 1;
            pending_space = false;
        }
        if retained >= DIAGNOSTIC_CHAR_LIMIT {
            truncated = true;
            break;
        }
        text.push(character);
        retained += 1;
    }
    (text, truncated)
}

fn normalize_output(mut output: String, original: &str, line_ending: LineEnding) -> String {
    if output.contains('\r') {
        output = output.replace("\r\n", "\n").replace('\r', "\n");
    }
    let original_has_final_newline = original.ends_with('\n') || original.ends_with('\r');
    if !original_has_final_newline && output.ends_with('\n') {
        output.pop();
    }
    match line_ending {
        LineEnding::Lf => output,
        LineEnding::CrLf => output.replace('\n', "\r\n"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diagnostics_are_bounded_and_whitespace_is_collapsed() {
        let input = format!("bad\n\tinput {}", "界".repeat(DIAGNOSTIC_CHAR_LIMIT));
        let (diagnostic, truncated) = sanitize_diagnostic(input.as_bytes());
        assert!(truncated);
        assert!(!diagnostic.contains('\n'));
        assert!(diagnostic.starts_with("bad input "));
        assert!(diagnostic.chars().count() <= DIAGNOSTIC_CHAR_LIMIT);
    }

    #[test]
    fn output_normalization_preserves_final_newline_intent_and_style() {
        assert_eq!(normalize_output("a\n".into(), "a", LineEnding::Lf), "a");
        assert_eq!(
            normalize_output("a\nb\n".into(), "a\r\nb\r\n", LineEnding::CrLf),
            "a\r\nb\r\n"
        );
    }
}
