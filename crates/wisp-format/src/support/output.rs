// SPDX-License-Identifier: MIT OR Apache-2.0

//! Provider-independent output normalization and edit construction.
//!
//! Bundled formatters use this boundary to produce the same edit, newline, and
//! cursor semantics without exposing their implementation details.

use crate::{
    map_selection, FormatEdit, FormatError, FormatOutcome, FormatRequest, FormatterId, LineEnding,
};

pub(crate) fn outcome_from_output(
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

pub(crate) fn normalize_output(
    mut output: String,
    original: &str,
    line_ending: LineEnding,
) -> String {
    if output.contains('\r') {
        output = output.replace("\r\n", "\n").replace('\r', "\n");
    }
    let original_has_final_newline = original.ends_with('\n') || original.ends_with('\r');
    if !original_has_final_newline {
        while output.ends_with('\n') {
            output.pop();
        }
    } else if !output.is_empty() && !output.ends_with('\n') {
        output.push('\n');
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
    fn output_normalization_preserves_final_newline_intent_and_style() {
        assert_eq!(normalize_output("a\n".into(), "a", LineEnding::Lf), "a");
        assert_eq!(
            normalize_output("a\nb".into(), "a\nb\n", LineEnding::Lf),
            "a\nb\n"
        );
        assert_eq!(
            normalize_output("a\nb\n".into(), "a\r\nb\r\n", LineEnding::CrLf),
            "a\r\nb\r\n"
        );
    }
}
