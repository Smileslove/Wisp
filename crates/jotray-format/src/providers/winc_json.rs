// SPDX-License-Identifier: MIT OR Apache-2.0

//! Narrow adapter over WinC's strict RFC 8259 JSON formatter.
//!
//! Upstream implementation: `winc-core/src/editing/transform/json.rs` at the
//! revision pinned by `vendor/winc/UPSTREAM.json`. No upstream type crosses the
//! public `jotray-format` boundary.

use crate::{
    CancellationToken, CharSelection, FormatEdit, FormatError, FormatOutcome, FormatRequest,
    FormatScope, FormatterDescriptor, FormatterId, FormatterProvider,
};
use jotray_syntax::Language;
use ropey::Rope;
use winc_core::transform::{reformat_json, JsonError, JsonLayout};
use winc_core::{diff, Selection};

const ID: FormatterId = FormatterId("winc-json");
const DESCRIPTOR: FormatterDescriptor = FormatterDescriptor {
    id: ID,
    name: "JSON（内置）",
    languages: &[Language::Json],
    selection: true,
    auto_safe: true,
    built_in: true,
};

pub(crate) struct WincJsonFormatter;

impl FormatterProvider for WincJsonFormatter {
    fn descriptor(&self) -> &'static FormatterDescriptor {
        &DESCRIPTOR
    }

    fn format(
        &self,
        request: &FormatRequest,
        cancel: &CancellationToken,
    ) -> Result<FormatOutcome, FormatError> {
        cancel.check()?;
        let text_len = request.text.chars().count();
        if request.selection.anchor > text_len || request.selection.head > text_len {
            return Err(FormatError::InvalidRange);
        }

        let selection = match &request.scope {
            FormatScope::WholeBlock => Selection::new(0, text_len),
            FormatScope::Selection(range) => {
                if range.start > range.end || range.end > text_len {
                    return Err(FormatError::InvalidRange);
                }
                Selection::new(range.start, range.end)
            }
        };
        let indent = request.style.indent.unit();
        let formatted = Rope::from(request.text.as_ref());
        let transaction = reformat_json(
            &formatted,
            selection,
            JsonLayout::Pretty,
            &indent,
            request.style.line_ending.as_str(),
            matches!(request.scope, FormatScope::WholeBlock),
        )
        .map_err(map_json_error)?;

        let Some(transaction) = transaction else {
            return Ok(FormatOutcome::Unchanged { formatter: ID });
        };
        cancel.check()?;
        if transaction.changes.is_empty() {
            return Ok(FormatOutcome::Unchanged { formatter: ID });
        }
        let mapped = diff::map_positions(
            &transaction.changes,
            &[request.selection.anchor, request.selection.head],
        );
        if mapped.len() != 2 {
            return Err(FormatError::Invariant("selection mapping length changed"));
        }
        let edits = transaction
            .changes
            .into_iter()
            .map(|change| {
                let removed_chars = change.removed.chars().count();
                FormatEdit {
                    range: change.start..change.start + removed_chars,
                    removed: change.removed,
                    replacement: change.inserted,
                }
            })
            .collect();
        Ok(FormatOutcome::Changed {
            formatter: ID,
            edits,
            selection: CharSelection::new(mapped[0], mapped[1]),
        })
    }
}

fn map_json_error(error: JsonError) -> FormatError {
    match error {
        JsonError::NotFound => FormatError::JsonNotFound,
        JsonError::Invalid(offset) => FormatError::InvalidJson { offset },
        JsonError::Incomplete => FormatError::IncompleteJson,
        JsonError::TooDeep => FormatError::JsonTooDeep,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{FormatStyle, IndentStyle, LanguageOrigin, LineEnding};
    use std::sync::Arc;

    fn request(text: &str) -> FormatRequest {
        FormatRequest {
            language: Language::Json,
            language_origin: LanguageOrigin::Manual,
            raw_language_hint: Some(Arc::from("json")),
            text: Arc::from(text),
            selection: CharSelection::caret(0),
            scope: FormatScope::WholeBlock,
            style: FormatStyle::default(),
        }
    }

    fn apply(text: &str, edits: &[FormatEdit]) -> String {
        let mut rope = Rope::from(text);
        for edit in edits {
            assert_eq!(rope.slice(edit.range.clone()).to_string(), edit.removed);
            rope.remove(edit.range.clone());
            rope.insert(edit.range.start, &edit.replacement);
        }
        rope.to_string()
    }

    #[test]
    fn whole_json_uses_requested_indent_and_preserves_tokens() {
        let mut input = request(r#" {"escaped":"\u00e9","n":1.00,"a":[true,false]} "#);
        input.style.indent = IndentStyle::Spaces(2);
        let outcome = WincJsonFormatter
            .format(&input, &CancellationToken::default())
            .expect("valid JSON should format");
        let FormatOutcome::Changed { edits, .. } = outcome else {
            panic!("compact JSON should change");
        };
        let output = apply(&input.text, &edits);
        assert!(output.contains("\"escaped\": \"\\u00e9\""));
        assert!(output.contains("\"n\": 1.00"));
        // The original one-space base indentation is preserved, then the
        // requested two-space JSON level is added.
        assert!(output.contains("\n   \"a\""));
    }

    #[test]
    fn crlf_and_tabs_are_preserved_as_style() {
        let mut input = request("{\"a\":{\"b\":1}}");
        input.style = FormatStyle {
            indent: IndentStyle::Tabs,
            line_ending: LineEnding::CrLf,
        };
        let FormatOutcome::Changed { edits, .. } = WincJsonFormatter
            .format(&input, &CancellationToken::default())
            .expect("valid JSON should format")
        else {
            panic!("compact JSON should change");
        };
        let output = apply(&input.text, &edits);
        assert!(output.contains("\r\n\t\"a\""));
        assert!(!output.replace("\r\n", "").contains('\n'));
    }

    #[test]
    fn complete_selection_formats_without_touching_neighbors() {
        let text = "before {\"界\":1} after";
        let start = text.chars().position(|c| c == '{').expect("opening brace");
        let end = start + "{\"界\":1}".chars().count();
        let mut input = request(text);
        input.scope = FormatScope::Selection(start..end);
        input.selection = CharSelection::new(end, start);
        input.style.indent = IndentStyle::Spaces(2);
        let FormatOutcome::Changed {
            edits, selection, ..
        } = WincJsonFormatter
            .format(&input, &CancellationToken::default())
            .expect("selected JSON should format")
        else {
            panic!("selected compact JSON should change");
        };
        let output = apply(text, &edits);
        assert!(output.starts_with("before {"));
        assert!(output.ends_with("} after"));
        assert!(
            selection.anchor > selection.head,
            "direction must be retained"
        );
    }

    #[test]
    fn formatted_json_is_a_noop() {
        let input = request("{\n    \"a\": 1\n}");
        assert_eq!(
            WincJsonFormatter.format(&input, &CancellationToken::default()),
            Ok(FormatOutcome::Unchanged { formatter: ID })
        );
    }

    #[test]
    fn invalid_incomplete_and_missing_json_are_distinct() {
        for (text, expected) in [
            ("{\"a\": nope}", FormatError::InvalidJson { offset: 7 }),
            ("{\"a\":", FormatError::IncompleteJson),
            ("   ", FormatError::JsonNotFound),
        ] {
            let error = WincJsonFormatter
                .format(&request(text), &CancellationToken::default())
                .expect_err("bad JSON must fail");
            assert_eq!(error, expected);
        }
    }

    #[test]
    fn excessive_depth_is_bounded() {
        let depth = winc_core::transform::JSON_MAX_DEPTH + 1;
        let text = format!("{}0{}", "[".repeat(depth), "]".repeat(depth));
        assert_eq!(
            WincJsonFormatter
                .format(&request(&text), &CancellationToken::default())
                .expect_err("deep JSON must fail"),
            FormatError::JsonTooDeep
        );
    }

    #[test]
    fn registry_rejects_non_json_and_cancelled_requests() {
        let registry = crate::FormatterRegistry::built_in();
        let mut input = request("fn main() {}");
        input.language = Language::Rust;
        assert_eq!(
            registry
                .format(&input, &CancellationToken::default())
                .expect_err("Rust has no P0 provider"),
            FormatError::UnsupportedLanguage(Language::Rust)
        );

        let cancel = CancellationToken::default();
        cancel.cancel();
        input.language = Language::Json;
        assert_eq!(
            registry
                .format(&input, &cancel)
                .expect_err("cancelled request must stop"),
            FormatError::Cancelled
        );
    }

    #[test]
    fn invalid_ranges_are_rejected() {
        let mut input = request("{\"a\":1}");
        input.scope = FormatScope::Selection(0..100);
        assert_eq!(
            WincJsonFormatter
                .format(&input, &CancellationToken::default())
                .expect_err("range outside the block must fail"),
            FormatError::InvalidRange
        );
    }
}
