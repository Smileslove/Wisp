// SPDX-License-Identifier: MIT OR Apache-2.0

//! Whole-block Rust formatting through an installed `rustfmt` executable.

use super::external::ExternalTool;
use super::output::{outcome_from_output, source_for_scope};
use crate::process::WorkingFile;
use crate::{
    CancellationToken, FormatError, FormatOutcome, FormatRequest, FormatterDescriptor, FormatterId,
    FormatterProvider, IndentStyle, LineEnding,
};
use jotray_syntax::Language;
use std::ffi::OsString;

const ID: FormatterId = FormatterId("rustfmt");
const DESCRIPTOR: FormatterDescriptor = FormatterDescriptor {
    id: ID,
    name: "Rustfmt（外部）",
    languages: &[Language::Rust],
    selection: false,
    auto_safe: true,
    built_in: false,
};

pub(crate) struct RustfmtFormatter {
    tool: ExternalTool,
}

impl RustfmtFormatter {
    pub(crate) fn system() -> Self {
        Self {
            tool: ExternalTool::system("rustfmt"),
        }
    }

    #[cfg(test)]
    fn fixed(tool: ExternalTool) -> Self {
        Self { tool }
    }
}

impl FormatterProvider for RustfmtFormatter {
    fn descriptor(&self) -> &'static FormatterDescriptor {
        &DESCRIPTOR
    }

    fn format(
        &self,
        request: &FormatRequest,
        cancel: &CancellationToken,
    ) -> Result<FormatOutcome, FormatError> {
        if !matches!(request.scope, crate::FormatScope::WholeBlock) {
            return Err(FormatError::UnsupportedScope);
        }
        let (range, original) = source_for_scope(request)?;
        let config = rustfmt_config(request);
        let args = [
            "--emit",
            "stdout",
            "--edition",
            "2021",
            "--style-edition",
            "2021",
            "--color",
            "never",
            "--config-path",
            "rustfmt.toml",
            "--config",
            &config,
        ]
        .into_iter()
        .map(OsString::from)
        .collect();
        let output = self.tool.execute(
            args,
            &original,
            vec![WorkingFile::new("rustfmt.toml", Vec::new())],
            Vec::new(),
            cancel,
        )?;
        outcome_from_output(ID, request, range, original, output)
    }
}

fn rustfmt_config(request: &FormatRequest) -> String {
    let (hard_tabs, tab_spaces) = match request.style.indent {
        IndentStyle::Tabs => (true, 4),
        IndentStyle::Spaces(width) => (false, width.clamp(1, 8)),
    };
    let newline_style = match request.style.line_ending {
        LineEnding::Lf => "Unix",
        LineEnding::CrLf => "Windows",
    };
    format!("hard_tabs={hard_tabs},tab_spaces={tab_spaces},newline_style={newline_style}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::external::tests::{success, FakeRunner};
    use crate::{CharSelection, FormatScope, FormatStyle, LanguageOrigin};
    use std::path::PathBuf;
    use std::sync::Arc;

    fn request(text: &str) -> FormatRequest {
        FormatRequest {
            language: Language::Rust,
            language_origin: LanguageOrigin::Manual,
            raw_language_hint: Some(Arc::from("rust")),
            text: Arc::from(text),
            selection: CharSelection::caret(0),
            scope: FormatScope::WholeBlock,
            style: FormatStyle::default(),
        }
    }

    #[test]
    fn invokes_rustfmt_with_isolated_fixed_configuration() {
        let runner = FakeRunner::new(vec![success(b"fn main() {\n  println!(\"hi\");\n}\n")]);
        let provider = RustfmtFormatter::fixed(ExternalTool::fixed(
            "rustfmt",
            PathBuf::from("/tools/rustfmt"),
            runner.clone(),
        ));
        let mut input = request("fn main(){println!(\"hi\");}");
        input.style.indent = IndentStyle::Spaces(2);
        let outcome = provider
            .format(&input, &CancellationToken::default())
            .expect("fake rustfmt should format");
        assert!(matches!(outcome, FormatOutcome::Changed { .. }));

        let calls = runner.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].program, PathBuf::from("/tools/rustfmt"));
        assert_eq!(calls[0].stdin, input.text.as_bytes());
        assert_eq!(
            calls[0]
                .args
                .iter()
                .map(|argument| argument.to_string_lossy().into_owned())
                .collect::<Vec<_>>(),
            vec![
                "--emit",
                "stdout",
                "--edition",
                "2021",
                "--style-edition",
                "2021",
                "--color",
                "never",
                "--config-path",
                "rustfmt.toml",
                "--config",
                "hard_tabs=false,tab_spaces=2,newline_style=Unix",
            ]
        );
        assert_eq!(
            calls[0].working_files,
            vec![WorkingFile::new("rustfmt.toml", Vec::new())]
        );
    }

    #[test]
    fn rejects_selection_without_spawning() {
        let runner = FakeRunner::new(Vec::new());
        let provider = RustfmtFormatter::fixed(ExternalTool::fixed(
            "rustfmt",
            PathBuf::from("/tools/rustfmt"),
            runner.clone(),
        ));
        let mut input = request("let x=1;");
        input.scope = FormatScope::Selection(0..8);
        assert_eq!(
            provider.format(&input, &CancellationToken::default()),
            Err(FormatError::UnsupportedScope)
        );
        assert!(runner.calls().is_empty());
    }

    #[test]
    fn crlf_and_tab_preferences_reach_rustfmt_and_the_result() {
        let runner = FakeRunner::new(vec![success(b"fn main() {\n\twork();\n}\n")]);
        let provider = RustfmtFormatter::fixed(ExternalTool::fixed(
            "rustfmt",
            PathBuf::from("/tools/rustfmt"),
            runner.clone(),
        ));
        let mut input = request("fn main(){work();}\r\n");
        input.style = FormatStyle {
            indent: IndentStyle::Tabs,
            line_ending: LineEnding::CrLf,
        };
        let FormatOutcome::Changed { edits, .. } = provider
            .format(&input, &CancellationToken::default())
            .expect("fake rustfmt should format")
        else {
            panic!("input should change");
        };
        assert_eq!(edits[0].replacement, "fn main() {\r\n\twork();\r\n}\r\n");
        assert!(runner.calls()[0]
            .args
            .iter()
            .any(|arg| arg == "hard_tabs=true,tab_spaces=4,newline_style=Windows"));
    }
}
