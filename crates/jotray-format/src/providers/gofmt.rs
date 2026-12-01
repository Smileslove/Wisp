// SPDX-License-Identifier: MIT OR Apache-2.0

//! Whole-block and fragment formatting through an installed `gofmt` executable.

use super::external::ExternalTool;
use super::output::{outcome_from_output, source_for_scope};
use crate::{
    CancellationToken, FormatError, FormatOutcome, FormatRequest, FormatterDescriptor, FormatterId,
    FormatterProvider,
};
use jotray_syntax::Language;
use std::ffi::OsString;

const ID: FormatterId = FormatterId("gofmt");
const DESCRIPTOR: FormatterDescriptor = FormatterDescriptor {
    id: ID,
    name: "Gofmt（外部）",
    languages: &[Language::Go],
    selection: true,
    auto_safe: true,
    built_in: false,
};

pub(crate) struct GofmtFormatter {
    tool: ExternalTool,
}

impl GofmtFormatter {
    pub(crate) fn system() -> Self {
        Self {
            tool: ExternalTool::system("gofmt"),
        }
    }

    #[cfg(test)]
    fn fixed(tool: ExternalTool) -> Self {
        Self { tool }
    }
}

impl FormatterProvider for GofmtFormatter {
    fn descriptor(&self) -> &'static FormatterDescriptor {
        &DESCRIPTOR
    }

    fn format(
        &self,
        request: &FormatRequest,
        cancel: &CancellationToken,
    ) -> Result<FormatOutcome, FormatError> {
        let (range, original) = source_for_scope(request)?;
        let output = self.tool.execute(
            Vec::new(),
            &original,
            Vec::new(),
            vec![
                (OsString::from("GOTELEMETRY"), OsString::from("off")),
                (OsString::from("NO_COLOR"), OsString::from("1")),
            ],
            cancel,
        )?;
        outcome_from_output(ID, request, range, original, output)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::external::tests::{success, FakeRunner};
    use crate::{CharSelection, FormatScope, FormatStyle, LanguageOrigin, LineEnding};
    use ropey::Rope;
    use std::path::PathBuf;
    use std::sync::Arc;

    fn request(text: &str) -> FormatRequest {
        FormatRequest {
            language: Language::Go,
            language_origin: LanguageOrigin::Manual,
            raw_language_hint: Some(Arc::from("go")),
            text: Arc::from(text),
            selection: CharSelection::caret(0),
            scope: FormatScope::WholeBlock,
            style: FormatStyle::default(),
        }
    }

    fn apply(text: &str, outcome: FormatOutcome) -> String {
        let FormatOutcome::Changed { edits, .. } = outcome else {
            return text.to_owned();
        };
        let mut rope = Rope::from(text);
        for edit in edits {
            rope.remove(edit.range.clone());
            rope.insert(edit.range.start, &edit.replacement);
        }
        rope.to_string()
    }

    #[test]
    fn selected_fragment_is_the_only_input_and_replacement() {
        let text = "前🙂\nif true {println(\"x\")}\n后";
        let start = "前🙂\n".chars().count();
        let end = start + "if true {println(\"x\")}".chars().count();
        let runner = FakeRunner::new(vec![success(b"if true {\n\tprintln(\"x\")\n}\n")]);
        let provider = GofmtFormatter::fixed(ExternalTool::fixed(
            "gofmt",
            PathBuf::from("/tools/gofmt"),
            runner.clone(),
        ));
        let mut input = request(text);
        input.scope = FormatScope::Selection(start..end);
        input.selection = CharSelection::new(end, start);
        let outcome = provider
            .format(&input, &CancellationToken::default())
            .expect("fake gofmt should format the fragment");
        let FormatOutcome::Changed { selection, .. } = &outcome else {
            panic!("fragment should change");
        };
        assert!(selection.anchor > selection.head);
        assert_eq!(
            apply(text, outcome),
            "前🙂\nif true {\n\tprintln(\"x\")\n}\n后"
        );
        assert_eq!(runner.calls()[0].stdin, b"if true {println(\"x\")}");
        assert!(runner.calls()[0].args.is_empty());
        assert!(runner.calls()[0]
            .env
            .contains(&(OsString::from("GOTELEMETRY"), OsString::from("off"))));
    }

    #[test]
    fn crlf_output_and_no_final_newline_follow_the_block() {
        let runner = FakeRunner::new(vec![success(b"package main\n\nfunc main() {}\n")]);
        let provider = GofmtFormatter::fixed(ExternalTool::fixed(
            "gofmt",
            PathBuf::from("/tools/gofmt"),
            runner,
        ));
        let mut input = request("package main\r\nfunc main(){}");
        input.style.line_ending = LineEnding::CrLf;
        let output = apply(
            &input.text,
            provider
                .format(&input, &CancellationToken::default())
                .expect("fake gofmt should format"),
        );
        assert_eq!(output, "package main\r\n\r\nfunc main() {}");
    }

    #[test]
    fn identical_output_is_a_noop() {
        let runner = FakeRunner::new(vec![success(b"package main\n")]);
        let provider = GofmtFormatter::fixed(ExternalTool::fixed(
            "gofmt",
            PathBuf::from("/tools/gofmt"),
            runner,
        ));
        let input = request("package main\n");
        assert_eq!(
            provider.format(&input, &CancellationToken::default()),
            Ok(FormatOutcome::Unchanged { formatter: ID })
        );
    }
}
