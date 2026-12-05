// SPDX-License-Identifier: MIT OR Apache-2.0

//! Built-in, zero-dependency XML, HTML, and SVG formatter provider.

mod formatter;
mod lexer;

use crate::support::run_text_formatter;
use crate::{
    CancellationToken, FormatError, FormatOutcome, FormatRequest, FormatterDescriptor, FormatterId,
    FormatterProvider,
};
use wisp_syntax::Language;

const ID: FormatterId = FormatterId("wisp-markup");
const DESCRIPTOR: FormatterDescriptor = FormatterDescriptor {
    id: ID,
    name: "XML / HTML / SVG（内置）",
    languages: &[Language::Xml, Language::Html, Language::Svg],
    selection: true,
    auto_safe: true,
    built_in: true,
};

pub(crate) struct MarkupFormatter;

impl FormatterProvider for MarkupFormatter {
    fn descriptor(&self) -> &'static FormatterDescriptor {
        &DESCRIPTOR
    }

    fn format(
        &self,
        request: &FormatRequest,
        cancel: &CancellationToken,
    ) -> Result<FormatOutcome, FormatError> {
        let is_html = request.language == Language::Html;
        run_text_formatter(ID, request, cancel, true, |input, style, cancel| {
            formatter::format_markup(input, is_html, style.indent, cancel)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CharSelection, FormatScope, FormatStyle, IndentStyle, LanguageOrigin, LineEnding};
    use std::sync::Arc;

    fn run(language: Language, text: &str, indent: IndentStyle) -> String {
        let request = FormatRequest {
            text: Arc::from(text),
            language,
            raw_language_hint: None,
            language_origin: LanguageOrigin::Manual,
            scope: FormatScope::WholeBlock,
            selection: CharSelection::caret(0),
            style: FormatStyle {
                indent,
                line_ending: LineEnding::Lf,
            },
        };
        let outcome = MarkupFormatter
            .format(&request, &CancellationToken::default())
            .expect("markup format should succeed");
        match outcome {
            FormatOutcome::Unchanged { .. } => text.to_owned(),
            FormatOutcome::Changed { edits, .. } => {
                assert_eq!(edits.len(), 1);
                edits[0].replacement.clone()
            }
        }
    }

    #[test]
    fn formats_xml_with_pi_comments_cdata_and_short_leaf_elements() {
        let src = "<?xml version=\"1.0\"?><!-- 注释 --><root><item id=\"1\"   active=\"true\"><name>Wisp</name><raw><![CDATA[a < b & c]]></raw><empty/></item></root>";
        let out = run(Language::Xml, src, IndentStyle::Spaces(2));
        assert_eq!(
            out,
            "<?xml version=\"1.0\"?>\n<!-- 注释 -->\n<root>\n  <item id=\"1\" active=\"true\">\n    <name>Wisp</name>\n    <raw>\n      <![CDATA[a < b & c]]>\n    </raw>\n    <empty />\n  </item>\n</root>"
        );
        assert_eq!(run(Language::Xml, &out, IndentStyle::Spaces(2)), out);
    }

    #[test]
    fn formats_html_void_tags_and_preserves_pre_verbatim() {
        let src = "<!DOCTYPE html><html><head><meta charset=\"utf-8\"><title>Demo</title></head><body><br><pre>  keep\n    indent</pre></body></html>";
        let out = run(Language::Html, src, IndentStyle::Spaces(2));
        assert_eq!(
            out,
            "<!DOCTYPE html>\n<html>\n  <head>\n    <meta charset=\"utf-8\">\n    <title>Demo</title>\n  </head>\n  <body>\n    <br>\n    <pre>  keep\n    indent</pre>\n  </body>\n</html>"
        );
        assert_eq!(run(Language::Html, &out, IndentStyle::Spaces(2)), out);
    }

    #[test]
    fn formats_svg_paths_and_groups() {
        let src = "<svg viewBox=\"0 0 24 24\"><g fill=\"none\"><path d=\"M0 0 L24 24\"/><circle cx=\"12\" cy=\"12\" r=\"6\"/></g></svg>";
        let out = run(Language::Svg, src, IndentStyle::Spaces(2));
        assert_eq!(
            out,
            "<svg viewBox=\"0 0 24 24\">\n  <g fill=\"none\">\n    <path d=\"M0 0 L24 24\" />\n    <circle cx=\"12\" cy=\"12\" r=\"6\" />\n  </g>\n</svg>"
        );
        assert_eq!(run(Language::Svg, &out, IndentStyle::Spaces(2)), out);
    }

    #[test]
    fn handles_dtd_subset_unquoted_slash_utf8_tags_and_attr_equals() {
        let xml = "<!DOCTYPE note [ <!ELEMENT note (#PCDATA)> ]><根 id = \"1\"><项>中文</项></根>";
        let out = run(Language::Xml, xml, IndentStyle::Spaces(2));
        assert_eq!(
            out,
            "<!DOCTYPE note [ <!ELEMENT note (#PCDATA)> ]>\n<根 id=\"1\">\n  <项>中文</项>\n</根>"
        );
        assert_eq!(run(Language::Xml, &out, IndentStyle::Spaces(2)), out);

        let html = "<a href=https://example.com/>Home</a>";
        assert_eq!(
            run(Language::Html, html, IndentStyle::Spaces(2)),
            "<a href=https://example.com/>Home</a>"
        );
    }
}
