// SPDX-License-Identifier: MIT OR Apache-2.0

use super::common::{finish, indentation, new_line_kind, rejected, whole_source};
use super::virtual_file;
use crate::{
    CancellationToken, FormatError, FormatOutcome, FormatRequest, FormatterDescriptor, FormatterId,
    FormatterProvider,
};
use dprint_plugin_toml::configuration::ConfigurationBuilder;
use jotray_syntax::Language;

const ID: FormatterId = FormatterId("dprint-toml");
const DESCRIPTOR: FormatterDescriptor = FormatterDescriptor {
    id: ID,
    name: "dprint TOML（内置）",
    languages: &[Language::Toml],
    selection: false,
    auto_safe: true,
    built_in: true,
};

pub(crate) struct TomlFormatter;

impl FormatterProvider for TomlFormatter {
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
            .new_line_kind(new_line_kind(request.style.line_ending))
            .cargo_apply_conventions(false);
        let config = builder.build();
        let output = dprint_plugin_toml::format_text(virtual_file::toml(), &original, &config)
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
            language: Language::Toml,
            language_origin: LanguageOrigin::Manual,
            raw_language_hint: Some(Arc::from("toml")),
            text: Arc::from(text),
            selection: CharSelection::caret(0),
            scope: FormatScope::WholeBlock,
            style: FormatStyle::default(),
        }
    }

    #[test]
    fn formats_generic_toml_without_cargo_conventions() {
        let input = "[tool]\nitems=[\"b\",\"a\"]";
        let FormatOutcome::Changed { edits, .. } = TomlFormatter
            .format(&request(input), &CancellationToken::default())
            .expect("TOML should format")
        else {
            panic!("compact TOML should change");
        };
        assert_eq!(edits[0].replacement, "[tool]\nitems = [\"b\", \"a\"]");
    }
}
