// SPDX-License-Identifier: MIT OR Apache-2.0

//! Built-in, zero-dependency CSS, SCSS, and Less formatter provider.

mod formatter;
mod lexer;

use crate::support::run_text_formatter;
use crate::{
    CancellationToken, FormatError, FormatOutcome, FormatRequest, FormatterDescriptor, FormatterId,
    FormatterProvider,
};
use wisp_syntax::Language;

const ID: FormatterId = FormatterId("wisp-css");
const DESCRIPTOR: FormatterDescriptor = FormatterDescriptor {
    id: ID,
    name: "CSS / SCSS / Less（内置）",
    languages: &[Language::Css, Language::Scss, Language::Less],
    selection: true,
    auto_safe: true,
    built_in: true,
};

pub(crate) struct CssFormatter;

impl FormatterProvider for CssFormatter {
    fn descriptor(&self) -> &'static FormatterDescriptor {
        &DESCRIPTOR
    }

    fn format(
        &self,
        request: &FormatRequest,
        cancel: &CancellationToken,
    ) -> Result<FormatOutcome, FormatError> {
        let allow_line_comments = matches!(request.language, Language::Scss | Language::Less);
        run_text_formatter(ID, request, cancel, true, |input, style, cancel| {
            formatter::format_css(input, allow_line_comments, style.indent, cancel)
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
        let outcome = CssFormatter
            .format(&request, &CancellationToken::default())
            .expect("css format should succeed");
        match outcome {
            FormatOutcome::Unchanged { .. } => text.to_owned(),
            FormatOutcome::Changed { edits, .. } => {
                assert_eq!(edits.len(), 1);
                edits[0].replacement.clone()
            }
        }
    }

    #[test]
    fn formats_css_rules_pseudo_classes_urls_and_media_queries() {
        let src = ".card>a:hover,div::before{color:#fff!important;background:url(https://example.com/a.png);width:calc(100% - 20px);}@media (min-width:768px){.card{display:flex;}}";
        let out = run(Language::Css, src, IndentStyle::Spaces(2));
        assert_eq!(
            out,
            ".card > a:hover, div::before {\n  color: #fff !important;\n  background: url(https://example.com/a.png);\n  width: calc(100% - 20px);\n}\n\n@media (min-width: 768px) {\n  .card {\n    display: flex;\n  }\n}"
        );
        assert_eq!(run(Language::Css, &out, IndentStyle::Spaces(2)), out);
    }

    #[test]
    fn formats_scss_nesting_variables_and_line_comments() {
        let src = "$accent:#3b82f6;\n// 按钮样式\n.btn{color:$accent;&.active{font-weight:600;}&:hover{opacity:0.9;}}";
        let out = run(Language::Scss, src, IndentStyle::Spaces(2));
        assert_eq!(
            out,
            "$accent: #3b82f6;\n// 按钮样式\n.btn {\n  color: $accent;\n  &.active {\n    font-weight: 600;\n  }\n\n  &:hover {\n    opacity: 0.9;\n  }\n}"
        );
        assert_eq!(run(Language::Scss, &out, IndentStyle::Spaces(2)), out);
    }

    #[test]
    fn handles_inline_comments_pseudo_parens_attrs_ranges_interpolation_and_less() {
        let css = ".a{color:red;/* primary */\nbackground:blue;}a:not(:hover),:is(a:hover,b:focus),.parent :first-child,.card ::before,a[title~=\"foo\"],:has(> img),:is(.w-1\\/2){margin:+10px;z-index:1e+5;}@media (width>=768px){.a{display:block;}}";
        let out = run(Language::Css, css, IndentStyle::Spaces(2));
        assert_eq!(
            out,
            ".a {\n  color: red; /* primary */\n  background: blue;\n}\n\na:not(:hover), :is(a:hover, b:focus), .parent :first-child, .card ::before, a[title~=\"foo\"], :has(> img), :is(.w-1\\/2) {\n  margin: +10px;\n  z-index: 1e+5;\n}\n\n@media (width >= 768px) {\n  .a {\n    display: block;\n  }\n}"
        );
        assert_eq!(run(Language::Css, &out, IndentStyle::Spaces(2)), out);

        let scss = ".icon-#{$name}{color:red;}";
        let scss_out = run(Language::Scss, scss, IndentStyle::Spaces(2));
        assert_eq!(scss_out, ".icon-#{$name} {\n  color: red;\n}");
        assert_eq!(
            run(Language::Scss, &scss_out, IndentStyle::Spaces(2)),
            scss_out
        );

        let less = ".icon-@{name}{&:extend(.a);}";
        let less_out = run(Language::Less, less, IndentStyle::Spaces(2));
        assert_eq!(less_out, ".icon-@{name} {\n  &:extend(.a);\n}");
        assert_eq!(
            run(Language::Less, &less_out, IndentStyle::Spaces(2)),
            less_out
        );
    }
}
