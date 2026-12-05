// SPDX-License-Identifier: MIT OR Apache-2.0

//! Built-in JSON and JSONC formatter provider.
//!
//! Strict RFC 8259 JSON uses the fast vendored WinC formatter. When strict JSON
//! fails on comments (`//`, `/* */`) or trailing commas, formatting falls back
//! to the pure-Rust JSONC formatter.

mod jsonc;
mod winc;

use crate::support::run_text_formatter;
use crate::{
    CancellationToken, FormatError, FormatOutcome, FormatRequest, FormatScope, FormatterDescriptor,
    FormatterId, FormatterProvider,
};
use ropey::Rope;
use wisp_syntax::Language;

const ID: FormatterId = FormatterId("wisp-json");
const DESCRIPTOR: FormatterDescriptor = FormatterDescriptor {
    id: ID,
    name: "JSON / JSONC（内置）",
    languages: &[Language::Json],
    selection: true,
    auto_safe: true,
    built_in: true,
};

pub(crate) struct JsonFormatter;

impl FormatterProvider for JsonFormatter {
    fn descriptor(&self) -> &'static FormatterDescriptor {
        &DESCRIPTOR
    }

    fn format(
        &self,
        request: &FormatRequest,
        cancel: &CancellationToken,
    ) -> Result<FormatOutcome, FormatError> {
        match winc::format_strict_json(ID, request, cancel) {
            Ok(outcome) => Ok(outcome),
            Err(strict_err @ FormatError::InvalidJson { .. }) => {
                if should_try_jsonc(request) {
                    run_text_formatter(ID, request, cancel, true, |input, style, cancel| {
                        jsonc::format_jsonc(input, style.indent, cancel)
                    })
                } else {
                    Err(strict_err)
                }
            }
            Err(other) => Err(other),
        }
    }
}

fn should_try_jsonc(request: &FormatRequest) -> bool {
    let rope = Rope::from(request.text.as_ref());
    let range = match &request.scope {
        FormatScope::WholeBlock => 0..rope.len_chars(),
        FormatScope::Selection(selection) => {
            if selection.start > selection.end || selection.end > rope.len_chars() {
                return false;
            }
            selection.clone()
        }
    };
    let slice = rope.slice(range).to_string();
    jsonc::looks_like_jsonc(&slice)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CharSelection, FormatEdit, FormatStyle, IndentStyle, LanguageOrigin, LineEnding};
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
        let outcome = JsonFormatter
            .format(&input, &CancellationToken::default())
            .expect("valid JSON should format");
        let FormatOutcome::Changed { edits, .. } = outcome else {
            panic!("compact JSON should change");
        };
        let output = apply(&input.text, &edits);
        assert!(output.contains("\"escaped\": \"\\u00e9\""));
        assert!(output.contains("\"n\": 1.00"));
        assert!(output.contains("\n   \"a\""));
    }

    #[test]
    fn crlf_and_tabs_are_preserved_as_style() {
        let mut input = request("{\"a\":{\"b\":1}}");
        input.style = FormatStyle {
            indent: IndentStyle::Tabs,
            line_ending: LineEnding::CrLf,
        };
        let FormatOutcome::Changed { edits, .. } = JsonFormatter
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
        } = JsonFormatter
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
            JsonFormatter.format(&input, &CancellationToken::default()),
            Ok(FormatOutcome::Unchanged { formatter: ID })
        );
    }

    #[test]
    fn formats_jsonc_with_line_and_block_comments_and_trailing_commas() {
        let src = "{\n// 顶层说明\n\"compilerOptions\":{/* 内联 */\"strict\":true,\"lib\":[\"ES2022\",],}, // 尾注释\n}";
        let mut input = request(src);
        input.style.indent = IndentStyle::Spaces(2);
        let FormatOutcome::Changed { edits, .. } = JsonFormatter
            .format(&input, &CancellationToken::default())
            .expect("JSONC should format")
        else {
            panic!("compact JSONC should change");
        };
        let output = apply(src, &edits);
        assert_eq!(
            output,
            "{\n  // 顶层说明\n  \"compilerOptions\": { /* 内联 */\n    \"strict\": true,\n    \"lib\": [\n      \"ES2022\"\n    ]\n  } // 尾注释\n}"
        );

        // Idempotency check.
        let mut second = request(&output);
        second.style.indent = IndentStyle::Spaces(2);
        assert_eq!(
            JsonFormatter.format(&second, &CancellationToken::default()),
            Ok(FormatOutcome::Unchanged { formatter: ID })
        );
    }

    #[test]
    fn jsonc_handles_comment_before_comma_char_offsets_and_unclosed_eof() {
        let src = "{\"a\": 1 /* note */, \"b\": [2 /* item */, 3]}";
        let mut input = request(src);
        input.style.indent = IndentStyle::Spaces(2);
        let FormatOutcome::Changed { edits, .. } = JsonFormatter
            .format(&input, &CancellationToken::default())
            .expect("comment before comma should format")
        else {
            panic!("should format");
        };
        let out = apply(src, &edits);
        assert!(out.contains("\"a\": 1, /* note */"));
        assert!(out.contains("2, /* item */"));

        // Parser errors must report Unicode char offsets, not raw UTF-8 byte offsets.
        let bad = "{\"中文\": 1 2} // c";
        assert_eq!(
            JsonFormatter.format(&request(bad), &CancellationToken::default()),
            Err(FormatError::InvalidJson { offset: 9 })
        );

        // Unclosed object/array at EOF must report IncompleteJson.
        assert_eq!(
            JsonFormatter.format(&request("{ // c\n \"a\": 1"), &CancellationToken::default()),
            Err(FormatError::IncompleteJson)
        );
        assert_eq!(
            JsonFormatter.format(&request("[ // c\n 1"), &CancellationToken::default()),
            Err(FormatError::IncompleteJson)
        );
    }

    #[test]
    fn invalid_incomplete_and_missing_json_are_distinct() {
        for (text, expected) in [
            ("{\"a\": nope}", FormatError::InvalidJson { offset: 7 }),
            ("{\"a\":", FormatError::IncompleteJson),
            ("   ", FormatError::JsonNotFound),
        ] {
            let error = JsonFormatter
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
            JsonFormatter
                .format(&request(&text), &CancellationToken::default())
                .expect_err("deep JSON must fail"),
            FormatError::JsonTooDeep
        );
    }

    #[test]
    fn invalid_ranges_are_rejected() {
        let mut input = request("{\"a\":1}");
        input.scope = FormatScope::Selection(0..100);
        assert_eq!(
            JsonFormatter
                .format(&input, &CancellationToken::default())
                .expect_err("range outside the block must fail"),
            FormatError::InvalidRange
        );
    }
}
