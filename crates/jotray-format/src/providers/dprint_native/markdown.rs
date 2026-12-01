// SPDX-License-Identifier: MIT OR Apache-2.0

use super::common::{finish, new_line_kind, rejected, whole_source};
use crate::{
    CancellationToken, FormatError, FormatOutcome, FormatRequest, FormatterDescriptor, FormatterId,
    FormatterProvider,
};
use dprint_plugin_markdown::configuration::ConfigurationBuilder;
use jotray_syntax::Language;

const ID: FormatterId = FormatterId("dprint-markdown");
const DESCRIPTOR: FormatterDescriptor = FormatterDescriptor {
    id: ID,
    name: "dprint Markdown（内置）",
    languages: &[Language::Markdown],
    selection: false,
    auto_safe: true,
    built_in: true,
};

pub(crate) struct MarkdownFormatter;

impl FormatterProvider for MarkdownFormatter {
    fn descriptor(&self) -> &'static FormatterDescriptor {
        &DESCRIPTOR
    }

    fn format(
        &self,
        request: &FormatRequest,
        cancel: &CancellationToken,
    ) -> Result<FormatOutcome, FormatError> {
        let (range, original) = whole_source(request, cancel)?;
        let mut builder = ConfigurationBuilder::new();
        builder.new_line_kind(new_line_kind(request.style.line_ending));
        let config = builder.build();
        // A note block is one formatting boundary. Embedded code is preserved
        // verbatim rather than recursively routed through another provider.
        let output = dprint_plugin_markdown::format_text(&original, &config, |_, _, _| Ok(None))
            .map_err(|error| rejected(ID, error))?;
        finish(ID, request, range, original, output, cancel)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CharSelection, FormatScope, FormatStyle, LanguageOrigin};
    use std::sync::Arc;

    fn request(text: &str) -> FormatRequest {
        FormatRequest {
            language: Language::Markdown,
            language_origin: LanguageOrigin::Manual,
            raw_language_hint: Some(Arc::from("markdown")),
            text: Arc::from(text),
            selection: CharSelection::caret(0),
            scope: FormatScope::WholeBlock,
            style: FormatStyle::default(),
        }
    }

    #[test]
    fn formats_markdown_but_preserves_fenced_code_contents() {
        let input = "#  Title\n\n-   item\n\n```js\nconst value={ok:true};\n```";
        let FormatOutcome::Changed { edits, .. } = MarkdownFormatter
            .format(&request(input), &CancellationToken::default())
            .expect("Markdown should format")
        else {
            panic!("compact Markdown should change");
        };
        let output = &edits[0].replacement;
        assert!(output.starts_with("# Title"));
        assert!(output.contains("const value={ok:true};"));
    }
}
