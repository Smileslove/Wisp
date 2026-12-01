// SPDX-License-Identifier: MIT OR Apache-2.0

use super::common::{finish, indentation, new_line_kind, rejected, whole_source};
use super::virtual_file;
use crate::{
    CancellationToken, FormatError, FormatOutcome, FormatRequest, FormatterDescriptor, FormatterId,
    FormatterProvider,
};
use dprint_plugin_typescript::configuration::ConfigurationBuilder;
use dprint_plugin_typescript::{format_text, FormatTextOptions};
use jotray_syntax::Language;

const ID: FormatterId = FormatterId("dprint-typescript");
const DESCRIPTOR: FormatterDescriptor = FormatterDescriptor {
    id: ID,
    name: "dprint JavaScript / TypeScript（内置）",
    languages: &[Language::JavaScript, Language::TypeScript],
    selection: false,
    auto_safe: true,
    built_in: true,
};

pub(crate) struct TypeScriptFormatter;

impl FormatterProvider for TypeScriptFormatter {
    fn descriptor(&self) -> &'static FormatterDescriptor {
        &DESCRIPTOR
    }

    fn format(
        &self,
        request: &FormatRequest,
        cancel: &CancellationToken,
    ) -> Result<FormatOutcome, FormatError> {
        let (range, original) = whole_source(request, cancel)?;
        let (use_tabs, indent_width) = indentation(request.style.indent);
        let mut builder = ConfigurationBuilder::new();
        builder
            .use_tabs(use_tabs)
            .indent_width(indent_width)
            .new_line_kind(new_line_kind(request.style.line_ending));
        let config = builder.build();
        let path = virtual_file::script(request);
        let primary = format_text(FormatTextOptions {
            path,
            extension: None,
            text: original.clone(),
            config: &config,
            external_formatter: None,
        });
        let output = match primary {
            Ok(output) => output,
            Err(primary_error) => {
                let Some(fallback) = virtual_file::script_fallback(request) else {
                    return Err(rejected(ID, primary_error));
                };
                cancel.check()?;
                match format_text(FormatTextOptions {
                    path: fallback,
                    extension: None,
                    text: original.clone(),
                    config: &config,
                    external_formatter: None,
                }) {
                    Ok(output) => output,
                    // Keep the primary-language diagnostic when neither dialect
                    // accepts the text; it best matches the user's chosen mode.
                    Err(_) => return Err(rejected(ID, primary_error)),
                }
            }
        };
        finish(ID, request, range, original, output, cancel)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CharSelection, FormatScope, FormatStyle, IndentStyle, LanguageOrigin, LineEnding};
    use std::sync::Arc;

    fn request(language: Language, hint: &str, text: &str) -> FormatRequest {
        FormatRequest {
            language,
            language_origin: LanguageOrigin::Manual,
            raw_language_hint: Some(Arc::from(hint)),
            text: Arc::from(text),
            selection: CharSelection::caret(text.chars().count()),
            scope: FormatScope::WholeBlock,
            style: FormatStyle::default(),
        }
    }

    fn replacement(outcome: FormatOutcome) -> Option<String> {
        match outcome {
            FormatOutcome::Changed { edits, .. } => Some(edits[0].replacement.clone()),
            FormatOutcome::Unchanged { .. } => None,
        }
    }

    #[test]
    fn formats_javascript_and_typescript_without_an_external_tool() {
        let js = TypeScriptFormatter
            .format(
                &request(Language::JavaScript, "javascript", "const value={ok:true};"),
                &CancellationToken::default(),
            )
            .expect("JavaScript should format");
        assert_eq!(
            replacement(js).as_deref(),
            Some("const value = { ok: true };")
        );

        let ts = TypeScriptFormatter
            .format(
                &request(Language::TypeScript, "typescript", "const value:number=1;"),
                &CancellationToken::default(),
            )
            .expect("TypeScript should format");
        assert_eq!(replacement(ts).as_deref(), Some("const value: number = 1;"));
    }

    #[test]
    fn tsx_dialect_and_style_are_selected_without_using_a_real_filename() {
        let mut input = request(
            Language::TypeScript,
            "tsx",
            "const view=<div><span>ok</span></div>;\r\n",
        );
        input.style = FormatStyle {
            indent: IndentStyle::Tabs,
            line_ending: LineEnding::CrLf,
        };
        let output = replacement(
            TypeScriptFormatter
                .format(&input, &CancellationToken::default())
                .expect("TSX should format"),
        )
        .expect("compact TSX should change");
        assert!(output.contains("const view ="));
        assert!(output.ends_with("\r\n"));
        assert!(!output.replace("\r\n", "").contains('\n'));
    }

    #[test]
    fn canonical_typescript_safely_falls_back_to_tsx_after_parse_failure() {
        let input = request(
            Language::TypeScript,
            "typescript",
            "const view=<main><span>note</span></main>;",
        );
        let output = replacement(
            TypeScriptFormatter
                .format(&input, &CancellationToken::default())
                .expect("canonical TypeScript should accept JSX through the fixed fallback"),
        )
        .expect("compact TSX should change");
        assert!(output.starts_with("const view ="));
        assert!(output.contains("<span>note</span>"));
    }

    #[test]
    fn canonical_javascript_safely_falls_back_to_jsx_after_parse_failure() {
        let input = request(
            Language::JavaScript,
            "javascript",
            "const view=<main><span>note</span></main>;",
        );
        let output = replacement(
            TypeScriptFormatter
                .format(&input, &CancellationToken::default())
                .expect("canonical JavaScript should accept JSX through the fixed fallback"),
        )
        .expect("compact JSX should change");
        assert!(output.starts_with("const view ="));
        assert!(output.contains("<span>note</span>"));
    }

    #[test]
    fn syntax_errors_are_bounded_provider_failures() {
        let error = TypeScriptFormatter
            .format(
                &request(Language::TypeScript, "typescript", "const = ;"),
                &CancellationToken::default(),
            )
            .expect_err("invalid TypeScript must fail");
        let FormatError::FormatterRejected {
            formatter,
            diagnostic,
            ..
        } = error
        else {
            panic!("expected a bundled formatter diagnostic");
        };
        assert_eq!(formatter, ID);
        assert!(!diagnostic.is_empty());
        assert!(diagnostic.chars().count() <= 512);
    }
}
