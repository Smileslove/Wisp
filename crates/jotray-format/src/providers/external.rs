// SPDX-License-Identifier: MIT OR Apache-2.0

//! Shared, bounded adapter for optional command-line formatters.

use crate::process::{
    resolve_executable, ProcessError, ProcessInvocation, ProcessOutput, ProcessRunner,
    SystemProcessRunner, WorkingFile,
};
use crate::{
    map_selection, CancellationToken, FormatEdit, FormatError, FormatOutcome, FormatRequest,
    FormatScope, FormatterId, LineEnding,
};
use ropey::Rope;
use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

pub(super) const FORMAT_TIMEOUT: Duration = Duration::from_secs(3);
const DIAGNOSTIC_CHAR_LIMIT: usize = 512;

pub(super) struct ExternalTool {
    name: &'static str,
    runner: Arc<dyn ProcessRunner>,
    fixed_program: Option<PathBuf>,
}

impl ExternalTool {
    pub(super) fn system(name: &'static str) -> Self {
        Self {
            name,
            runner: Arc::new(SystemProcessRunner),
            fixed_program: None,
        }
    }

    #[cfg(test)]
    pub(super) fn fixed(
        name: &'static str,
        program: PathBuf,
        runner: Arc<dyn ProcessRunner>,
    ) -> Self {
        Self {
            name,
            runner,
            fixed_program: Some(program),
        }
    }

    pub(super) fn execute(
        &self,
        args: Vec<OsString>,
        input: &str,
        working_files: Vec<WorkingFile>,
        env: Vec<(OsString, OsString)>,
        cancel: &CancellationToken,
    ) -> Result<String, FormatError> {
        cancel.check()?;
        let program = self.program()?;
        let mut invocation = ProcessInvocation::new(
            program,
            args,
            Arc::<[u8]>::from(input.as_bytes()),
            FORMAT_TIMEOUT,
        );
        for file in working_files {
            invocation = invocation.with_working_file(file);
        }
        for (key, value) in env {
            invocation = invocation.with_env(key, value);
        }

        let output = self
            .runner
            .run(&invocation, cancel)
            .map_err(|error| self.map_process_error(error))?;
        cancel.check()?;
        self.decode_output(output)
    }

    fn program(&self) -> Result<PathBuf, FormatError> {
        if let Some(program) = &self.fixed_program {
            return Ok(program.clone());
        }
        resolve_executable(self.name)
            .map(|resolved| resolved.invoked_path)
            .ok_or(FormatError::ExternalToolUnavailable { tool: self.name })
    }

    fn decode_output(&self, output: ProcessOutput) -> Result<String, FormatError> {
        if !output.status.success() {
            let (diagnostic, diagnostic_truncated) = sanitize_diagnostic(&output.stderr);
            return Err(FormatError::ExternalToolFailed {
                tool: self.name,
                exit_code: output.status.code(),
                diagnostic,
                truncated: output.stderr_truncated || diagnostic_truncated,
            });
        }
        String::from_utf8(output.stdout)
            .map_err(|_| FormatError::ExternalToolInvalidUtf8 { tool: self.name })
    }

    fn map_process_error(&self, error: ProcessError) -> FormatError {
        match error {
            ProcessError::UnsupportedPlatform => {
                FormatError::ExternalToolUnsupportedPlatform { tool: self.name }
            }
            ProcessError::Cancelled => FormatError::Cancelled,
            ProcessError::TimedOut { timeout } => FormatError::ExternalToolTimedOut {
                tool: self.name,
                timeout_ms: u64::try_from(timeout.as_millis()).unwrap_or(u64::MAX),
            },
            ProcessError::StdoutLimitExceeded { limit } => FormatError::OutputTooLarge {
                actual_bytes: limit.saturating_add(1),
                limit_bytes: limit,
            },
            ProcessError::Spawn {
                kind: std::io::ErrorKind::NotFound,
                ..
            } => FormatError::ExternalToolUnavailable { tool: self.name },
            ProcessError::InvalidInvocation(_)
            | ProcessError::WorkingDirectory { .. }
            | ProcessError::Spawn { .. }
            | ProcessError::Io { .. }
            | ProcessError::IoThreadsStalled => {
                FormatError::ExternalToolSpawnFailed { tool: self.name }
            }
        }
    }
}

pub(super) fn source_for_scope(
    request: &FormatRequest,
) -> Result<(std::ops::Range<usize>, String), FormatError> {
    let source = Rope::from(request.text.as_ref());
    let char_len = source.len_chars();
    let range = match &request.scope {
        FormatScope::WholeBlock => 0..char_len,
        FormatScope::Selection(range) => range.clone(),
    };
    if range.start > range.end || range.end > char_len {
        return Err(FormatError::InvalidRange);
    }
    Ok((range.clone(), source.slice(range).to_string()))
}

pub(super) fn outcome_from_output(
    formatter: FormatterId,
    request: &FormatRequest,
    range: std::ops::Range<usize>,
    original: String,
    output: String,
) -> Result<FormatOutcome, FormatError> {
    let replacement = normalize_output(output, &original, request.style.line_ending);
    if replacement == original {
        return Ok(FormatOutcome::Unchanged { formatter });
    }
    let edit = FormatEdit {
        range,
        removed: original,
        replacement,
    };
    let selection = map_selection(std::slice::from_ref(&edit), request.selection)?;
    Ok(FormatOutcome::Changed {
        formatter,
        edits: vec![edit],
        selection,
    })
}

fn normalize_output(mut output: String, original: &str, line_ending: LineEnding) -> String {
    if output.contains('\r') {
        output = output.replace("\r\n", "\n").replace('\r', "\n");
    }
    let original_has_final_newline = original.ends_with('\n') || original.ends_with('\r');
    if !original_has_final_newline && output.ends_with('\n') {
        output.pop();
    }
    match line_ending {
        LineEnding::Lf => output,
        LineEnding::CrLf => output.replace('\n', "\r\n"),
    }
}

fn sanitize_diagnostic(bytes: &[u8]) -> (String, bool) {
    let decoded = String::from_utf8_lossy(bytes);
    let mut text = String::new();
    let mut pending_space = false;
    let mut truncated = false;
    for character in decoded.chars() {
        if character.is_whitespace() || character.is_control() {
            pending_space |= !text.is_empty();
            continue;
        }
        if pending_space {
            if text.chars().count() >= DIAGNOSTIC_CHAR_LIMIT {
                truncated = true;
                break;
            }
            text.push(' ');
            pending_space = false;
        }
        if text.chars().count() >= DIAGNOSTIC_CHAR_LIMIT {
            truncated = true;
            break;
        }
        text.push(character);
    }
    if text.contains("jotray-format-") {
        text = text
            .split_whitespace()
            .map(|word| {
                if word.contains("jotray-format-") {
                    "<临时目录>"
                } else {
                    word
                }
            })
            .collect::<Vec<_>>()
            .join(" ");
    }
    (text, truncated)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::process::{ProcessInvocation, ProcessOutput, DEFAULT_STDOUT_LIMIT};
    use std::collections::VecDeque;
    use std::process::ExitStatus;
    use std::sync::Mutex;

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub(crate) struct InvocationSnapshot {
        pub(crate) program: PathBuf,
        pub(crate) args: Vec<OsString>,
        pub(crate) stdin: Vec<u8>,
        pub(crate) working_files: Vec<WorkingFile>,
        pub(crate) env: Vec<(OsString, OsString)>,
    }

    pub(crate) struct FakeRunner {
        results: Mutex<VecDeque<Result<ProcessOutput, ProcessError>>>,
        calls: Mutex<Vec<InvocationSnapshot>>,
    }

    impl FakeRunner {
        pub(crate) fn new(results: Vec<Result<ProcessOutput, ProcessError>>) -> Arc<Self> {
            Arc::new(Self {
                results: Mutex::new(results.into()),
                calls: Mutex::new(Vec::new()),
            })
        }

        pub(crate) fn calls(&self) -> Vec<InvocationSnapshot> {
            self.calls.lock().expect("calls lock poisoned").clone()
        }
    }

    impl ProcessRunner for FakeRunner {
        fn run(
            &self,
            invocation: &ProcessInvocation,
            _cancel: &CancellationToken,
        ) -> Result<ProcessOutput, ProcessError> {
            self.calls
                .lock()
                .expect("calls lock poisoned")
                .push(InvocationSnapshot {
                    program: invocation.program.clone(),
                    args: invocation.args.clone(),
                    stdin: invocation.stdin.to_vec(),
                    working_files: invocation.working_files.clone(),
                    env: invocation.env_overrides.clone(),
                });
            self.results
                .lock()
                .expect("results lock poisoned")
                .pop_front()
                .expect("fake result missing")
        }
    }

    pub(crate) fn success(stdout: impl Into<Vec<u8>>) -> Result<ProcessOutput, ProcessError> {
        Ok(ProcessOutput {
            status: exit_status(0),
            stdout: stdout.into(),
            stderr: Vec::new(),
            stderr_truncated: false,
        })
    }

    pub(crate) fn failure(
        code: i32,
        stderr: impl Into<Vec<u8>>,
        truncated: bool,
    ) -> Result<ProcessOutput, ProcessError> {
        Ok(ProcessOutput {
            status: exit_status(code),
            stdout: Vec::new(),
            stderr: stderr.into(),
            stderr_truncated: truncated,
        })
    }

    fn exit_status(code: i32) -> ExitStatus {
        use std::os::unix::process::ExitStatusExt;
        ExitStatus::from_raw(code << 8)
    }

    #[test]
    fn diagnostics_are_bounded_collapsed_and_hide_private_workdirs() {
        let input = format!(
            "bad\n\t/path/jotray-format-secret/config {}",
            "界".repeat(DIAGNOSTIC_CHAR_LIMIT)
        );
        let (diagnostic, truncated) = sanitize_diagnostic(input.as_bytes());
        assert!(truncated);
        assert!(!diagnostic.contains('\n'));
        assert!(!diagnostic.contains("jotray-format-secret"));
        assert!(diagnostic.contains("<临时目录>"));
        assert!(diagnostic.chars().count() <= DIAGNOSTIC_CHAR_LIMIT);
    }

    #[test]
    fn output_normalization_preserves_final_newline_intent_and_style() {
        assert_eq!(normalize_output("a\n".into(), "a", LineEnding::Lf), "a");
        assert_eq!(
            normalize_output("a\nb\n".into(), "a\r\nb\r\n", LineEnding::CrLf),
            "a\r\nb\r\n"
        );
    }

    #[test]
    fn process_failures_map_to_stable_public_errors() {
        let runner = FakeRunner::new(vec![Err(ProcessError::TimedOut {
            timeout: FORMAT_TIMEOUT,
        })]);
        let tool = ExternalTool::fixed("demo", PathBuf::from("/demo"), runner);
        assert_eq!(
            tool.execute(
                Vec::new(),
                "x",
                Vec::new(),
                Vec::new(),
                &CancellationToken::default()
            ),
            Err(FormatError::ExternalToolTimedOut {
                tool: "demo",
                timeout_ms: 3_000,
            })
        );
    }

    #[test]
    fn nonzero_diagnostics_are_sanitized() {
        let runner = FakeRunner::new(vec![failure(2, b"bad\ninput\0", true)]);
        let tool = ExternalTool::fixed("demo", PathBuf::from("/demo"), runner);
        assert_eq!(
            tool.execute(
                Vec::new(),
                "x",
                Vec::new(),
                Vec::new(),
                &CancellationToken::default()
            ),
            Err(FormatError::ExternalToolFailed {
                tool: "demo",
                exit_code: Some(2),
                diagnostic: "bad input".into(),
                truncated: true,
            })
        );
    }

    #[test]
    fn invalid_utf8_and_stdout_overflow_are_distinct() {
        let invalid = FakeRunner::new(vec![success(vec![0xff])]);
        let tool = ExternalTool::fixed("demo", PathBuf::from("/demo"), invalid);
        assert_eq!(
            tool.execute(
                Vec::new(),
                "x",
                Vec::new(),
                Vec::new(),
                &CancellationToken::default()
            ),
            Err(FormatError::ExternalToolInvalidUtf8 { tool: "demo" })
        );

        let overflow = FakeRunner::new(vec![Err(ProcessError::StdoutLimitExceeded {
            limit: DEFAULT_STDOUT_LIMIT,
        })]);
        let tool = ExternalTool::fixed("demo", PathBuf::from("/demo"), overflow);
        assert_eq!(
            tool.execute(
                Vec::new(),
                "x",
                Vec::new(),
                Vec::new(),
                &CancellationToken::default()
            ),
            Err(FormatError::OutputTooLarge {
                actual_bytes: DEFAULT_STDOUT_LIMIT + 1,
                limit_bytes: DEFAULT_STDOUT_LIMIT,
            })
        );
    }
}
