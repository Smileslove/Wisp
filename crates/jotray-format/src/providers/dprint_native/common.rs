// SPDX-License-Identifier: MIT OR Apache-2.0

use super::super::output::{outcome_from_output, sanitize_diagnostic};
use crate::{
    CancellationToken, FormatError, FormatOutcome, FormatRequest, FormatScope, FormatterId,
    IndentStyle, LineEnding,
};
use dprint_core::configuration::NewLineKind;
use std::fmt::Display;
use std::ops::Range;

/// Direct parsers are deliberately kept below the registry's generic ceiling
/// to protect the interactive worker from expensive adversarial snippets.
pub(super) const MAX_BUNDLED_FORMAT_INPUT_BYTES: usize = 1024 * 1024;

pub(super) fn whole_source(
    request: &FormatRequest,
    cancel: &CancellationToken,
) -> Result<(Range<usize>, String), FormatError> {
    cancel.check()?;
    if !matches!(request.scope, FormatScope::WholeBlock) {
        return Err(FormatError::UnsupportedScope);
    }
    if request.text.len() > MAX_BUNDLED_FORMAT_INPUT_BYTES {
        return Err(FormatError::InputTooLarge {
            actual_bytes: request.text.len(),
            limit_bytes: MAX_BUNDLED_FORMAT_INPUT_BYTES,
        });
    }
    Ok((0..request.text.chars().count(), request.text.to_string()))
}

pub(super) fn finish(
    formatter: FormatterId,
    request: &FormatRequest,
    range: Range<usize>,
    original: String,
    output: Option<String>,
    cancel: &CancellationToken,
) -> Result<FormatOutcome, FormatError> {
    cancel.check()?;
    match output {
        Some(output) => outcome_from_output(formatter, request, range, original, output),
        None => Ok(FormatOutcome::Unchanged { formatter }),
    }
}

pub(super) fn rejected(formatter: FormatterId, error: impl Display) -> FormatError {
    let message = error.to_string();
    let (diagnostic, truncated) = sanitize_diagnostic(message.as_bytes());
    FormatError::FormatterRejected {
        formatter,
        diagnostic,
        truncated,
    }
}

pub(super) fn new_line_kind(line_ending: LineEnding) -> NewLineKind {
    match line_ending {
        LineEnding::Lf => NewLineKind::LineFeed,
        LineEnding::CrLf => NewLineKind::CarriageReturnLineFeed,
    }
}

pub(super) fn indentation(indent: IndentStyle) -> (bool, u8) {
    match indent {
        IndentStyle::Tabs => (true, 4),
        IndentStyle::Spaces(width) => (false, width.clamp(1, 8)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CharSelection, FormatStyle, LanguageOrigin};
    use jotray_syntax::Language;
    use std::sync::Arc;

    #[test]
    fn bundled_input_budget_and_selection_are_explicit() {
        let mut request = FormatRequest {
            language: Language::JavaScript,
            language_origin: LanguageOrigin::Manual,
            raw_language_hint: Some(Arc::from("javascript")),
            text: Arc::from("x"),
            selection: CharSelection::caret(0),
            scope: FormatScope::Selection(0..1),
            style: FormatStyle::default(),
        };
        assert_eq!(
            whole_source(&request, &CancellationToken::default()),
            Err(FormatError::UnsupportedScope)
        );

        request.scope = FormatScope::WholeBlock;
        request.text = Arc::from("x".repeat(MAX_BUNDLED_FORMAT_INPUT_BYTES + 1));
        assert_eq!(
            whole_source(&request, &CancellationToken::default()),
            Err(FormatError::InputTooLarge {
                actual_bytes: MAX_BUNDLED_FORMAT_INPUT_BYTES + 1,
                limit_bytes: MAX_BUNDLED_FORMAT_INPUT_BYTES,
            })
        );
    }
}
