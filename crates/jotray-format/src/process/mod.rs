//! Bounded execution support for optional external formatters.
//!
//! Providers supply an already resolved executable and fixed arguments. This
//! module never invokes a shell, never searches `PATH` during spawn, and always
//! gives the child a private working directory and a cleared environment.

use crate::CancellationToken;
use std::env;
use std::ffi::{OsStr, OsString};
use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, ExitStatus};
use std::sync::Arc;
use std::time::Duration;

#[cfg(unix)]
mod unix;

/// Default maximum amount of formatter stdout retained in memory.
pub(crate) const DEFAULT_STDOUT_LIMIT: usize = 16 * 1024 * 1024;

/// Default maximum amount of formatter stderr retained for diagnostics.
pub(crate) const DEFAULT_STDERR_LIMIT: usize = 64 * 1024;

const DEFAULT_ENV_ALLOWLIST: &[&str] = &[
    "HOME",
    "RUSTUP_HOME",
    "CARGO_HOME",
    "GOROOT",
    "TMPDIR",
    "TMP",
    "TEMP",
    "SystemRoot",
    "WINDIR",
    "USERPROFILE",
];

/// An executable found in an absolute `PATH` directory.
///
/// `invoked_path` deliberately preserves a symlink or rustup proxy name. The
/// canonical target is diagnostic metadata only and must not be executed in
/// place of the invoked path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ResolvedTool {
    pub(crate) invoked_path: PathBuf,
    pub(crate) canonical_target: Option<PathBuf>,
}

/// Resolve a fixed executable name without invoking a shell.
///
/// Only absolute `PATH` entries participate. Unix additionally requires a
/// regular executable target. Other platforms return `None` until their safe
/// process backend is implemented.
pub(crate) fn resolve_executable(name: &str) -> Option<ResolvedTool> {
    let path = env::var_os("PATH")?;
    resolve_executable_in_path(name, &path)
}

#[cfg(unix)]
fn resolve_executable_in_path(name: &str, path: &OsStr) -> Option<ResolvedTool> {
    use std::os::unix::fs::PermissionsExt;

    if !is_plain_executable_name(name) {
        return None;
    }
    env::split_paths(path).find_map(|directory| {
        if !directory.is_absolute() {
            return None;
        }
        let candidate = directory.join(name);
        let metadata = fs::metadata(&candidate).ok()?;
        if !metadata.is_file() || metadata.permissions().mode() & 0o111 == 0 {
            return None;
        }
        Some(ResolvedTool {
            invoked_path: candidate.clone(),
            canonical_target: fs::canonicalize(candidate).ok(),
        })
    })
}

#[cfg(not(unix))]
fn resolve_executable_in_path(_name: &str, _path: &OsStr) -> Option<ResolvedTool> {
    None
}

fn is_plain_executable_name(name: &str) -> bool {
    let path = Path::new(name);
    !name.is_empty()
        && path.file_name() == Some(OsStr::new(name))
        && matches!(path.components().next(), Some(Component::Normal(_)))
        && path.components().count() == 1
}

/// One private file materialized below the formatter's temporary cwd.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct WorkingFile {
    pub(crate) relative_path: PathBuf,
    pub(crate) contents: Vec<u8>,
}

impl WorkingFile {
    pub(crate) fn new(relative_path: impl Into<PathBuf>, contents: impl Into<Vec<u8>>) -> Self {
        Self {
            relative_path: relative_path.into(),
            contents: contents.into(),
        }
    }
}

/// Complete bounded invocation prepared by a formatter provider.
#[derive(Debug, Clone)]
pub(crate) struct ProcessInvocation {
    /// Absolute executable path returned by [`resolve_executable`].
    pub(crate) program: PathBuf,
    /// Fixed provider-owned arguments. No shell parsing is performed.
    pub(crate) args: Vec<OsString>,
    /// Bytes written to the child's stdin.
    pub(crate) stdin: Arc<[u8]>,
    /// Wall-clock limit including cwd preparation and process execution.
    pub(crate) timeout: Duration,
    /// Files created in the private cwd before spawn.
    pub(crate) working_files: Vec<WorkingFile>,
    /// Parent environment keys allowed through after `env_clear`.
    pub(crate) env_allowlist: Vec<OsString>,
    /// Explicit environment values applied after the allowlist.
    pub(crate) env_overrides: Vec<(OsString, OsString)>,
    /// Maximum retained stdout bytes.
    pub(crate) stdout_limit: usize,
    /// Maximum retained stderr bytes. Excess stderr is drained and discarded.
    pub(crate) stderr_limit: usize,
}

impl ProcessInvocation {
    pub(crate) fn new(
        program: impl Into<PathBuf>,
        args: Vec<OsString>,
        stdin: impl Into<Arc<[u8]>>,
        timeout: Duration,
    ) -> Self {
        Self {
            program: program.into(),
            args,
            stdin: stdin.into(),
            timeout,
            working_files: Vec::new(),
            env_allowlist: DEFAULT_ENV_ALLOWLIST.iter().map(OsString::from).collect(),
            env_overrides: Vec::new(),
            stdout_limit: DEFAULT_STDOUT_LIMIT,
            stderr_limit: DEFAULT_STDERR_LIMIT,
        }
    }

    pub(crate) fn with_working_file(mut self, file: WorkingFile) -> Self {
        self.working_files.push(file);
        self
    }

    pub(crate) fn with_env(mut self, key: impl Into<OsString>, value: impl Into<OsString>) -> Self {
        self.env_overrides.push((key.into(), value.into()));
        self
    }

    #[cfg(test)]
    pub(crate) fn with_output_limits(mut self, stdout: usize, stderr: usize) -> Self {
        self.stdout_limit = stdout;
        self.stderr_limit = stderr;
        self
    }
}

/// Completed child process and bounded captured streams.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct ProcessOutput {
    /// Exit status, including non-zero formatter rejections.
    pub(crate) status: ExitStatus,
    pub(crate) stdout: Vec<u8>,
    pub(crate) stderr: Vec<u8>,
    pub(crate) stderr_truncated: bool,
}

/// Process supervision failures. A normal non-zero exit is a [`ProcessOutput`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ProcessError {
    #[cfg_attr(unix, allow(dead_code))]
    UnsupportedPlatform,
    InvalidInvocation(&'static str),
    WorkingDirectory {
        kind: io::ErrorKind,
        message: String,
    },
    Spawn {
        kind: io::ErrorKind,
        message: String,
    },
    Io {
        operation: &'static str,
        kind: io::ErrorKind,
        message: String,
    },
    TimedOut {
        timeout: Duration,
    },
    Cancelled,
    StdoutLimitExceeded {
        limit: usize,
    },
    IoThreadsStalled,
}

impl fmt::Display for ProcessError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedPlatform => {
                f.write_str("external formatters are unsupported on this platform")
            }
            Self::InvalidInvocation(message) => {
                write!(f, "invalid formatter invocation: {message}")
            }
            Self::WorkingDirectory { kind, message } => {
                write!(f, "failed to prepare formatter cwd ({kind:?}): {message}")
            }
            Self::Spawn { kind, message } => {
                write!(f, "failed to spawn formatter ({kind:?}): {message}")
            }
            Self::Io {
                operation,
                kind,
                message,
            } => write!(f, "formatter {operation} failed ({kind:?}): {message}"),
            Self::TimedOut { timeout } => {
                write!(f, "formatter timed out after {} ms", timeout.as_millis())
            }
            Self::Cancelled => f.write_str("formatter was cancelled"),
            Self::StdoutLimitExceeded { limit } => {
                write!(f, "formatter stdout exceeded {limit} bytes")
            }
            Self::IoThreadsStalled => f.write_str("formatter I/O did not close after process exit"),
        }
    }
}

impl std::error::Error for ProcessError {}

/// Narrow execution interface used by providers and fake test runners.
pub(crate) trait ProcessRunner: Send + Sync {
    fn run(
        &self,
        invocation: &ProcessInvocation,
        cancel: &CancellationToken,
    ) -> Result<ProcessOutput, ProcessError>;
}

/// Native bounded process runner.
#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct SystemProcessRunner;

impl ProcessRunner for SystemProcessRunner {
    fn run(
        &self,
        invocation: &ProcessInvocation,
        cancel: &CancellationToken,
    ) -> Result<ProcessOutput, ProcessError> {
        #[cfg(unix)]
        {
            unix::run(invocation, cancel)
        }
        #[cfg(not(unix))]
        {
            let _ = (invocation, cancel);
            Err(ProcessError::UnsupportedPlatform)
        }
    }
}

fn validate_invocation(invocation: &ProcessInvocation) -> Result<(), ProcessError> {
    if !invocation.program.is_absolute() {
        return Err(ProcessError::InvalidInvocation(
            "program path must be absolute",
        ));
    }
    if invocation.timeout.is_zero() {
        return Err(ProcessError::InvalidInvocation("timeout must be non-zero"));
    }
    for file in &invocation.working_files {
        if !is_safe_relative_path(&file.relative_path) {
            return Err(ProcessError::InvalidInvocation(
                "working file path must be a non-empty relative path without traversal",
            ));
        }
    }
    Ok(())
}

fn is_safe_relative_path(path: &Path) -> bool {
    !path.as_os_str().is_empty()
        && !path.is_absolute()
        && path
            .components()
            .all(|component| matches!(component, Component::Normal(_)))
}

fn prepare_working_directory(
    invocation: &ProcessInvocation,
) -> Result<tempfile::TempDir, ProcessError> {
    validate_invocation(invocation)?;
    let directory = tempfile::Builder::new()
        .prefix("jotray-format-")
        .tempdir()
        .map_err(working_directory_error)?;
    for file in &invocation.working_files {
        let target = directory.path().join(&file.relative_path);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(working_directory_error)?;
        }
        let mut output = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(target)
            .map_err(working_directory_error)?;
        output
            .write_all(&file.contents)
            .map_err(working_directory_error)?;
    }
    Ok(directory)
}

fn configure_command(command: &mut Command, invocation: &ProcessInvocation, cwd: &Path) {
    command.args(&invocation.args).current_dir(cwd).env_clear();
    for key in &invocation.env_allowlist {
        if let Some(value) = env::var_os(key) {
            command.env(key, value);
        }
    }
    command.envs(invocation.env_overrides.iter().cloned());
    command
        .env("TMPDIR", cwd)
        .env("TMP", cwd)
        .env("TEMP", cwd)
        .env("NO_COLOR", "1")
        .env("RUST_BACKTRACE", "0")
        .env("LC_ALL", "C")
        .env("LANG", "C");
}

fn working_directory_error(error: io::Error) -> ProcessError {
    ProcessError::WorkingDirectory {
        kind: error.kind(),
        message: error.to_string(),
    }
}

fn process_io_error(operation: &'static str, error: io::Error) -> ProcessError {
    ProcessError::Io {
        operation,
        kind: error.kind(),
        message: error.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::process::{self, Stdio};
    use std::time::Instant;

    const HELPER_MODE: &str = "JOTRAY_PROCESS_HELPER_MODE";
    const HELPER_PID_FILE: &str = "JOTRAY_PROCESS_HELPER_PID_FILE";
    const HELPER_MARKER: &[u8] = b"JOTRAY_HELPER_PAYLOAD:";

    #[cfg(unix)]
    fn make_executable(path: &Path) {
        use std::os::unix::fs::PermissionsExt;

        let mut permissions = fs::metadata(path)
            .expect("test executable metadata")
            .permissions();
        permissions.set_mode(0o700);
        fs::set_permissions(path, permissions).expect("mark test file executable");
    }

    #[cfg(unix)]
    #[test]
    fn resolver_rejects_relative_path_entries() {
        let path = env::join_paths([PathBuf::from("relative-bin")]).expect("join PATH");
        assert_eq!(resolve_executable_in_path("rustfmt", &path), None);
    }

    #[cfg(unix)]
    #[test]
    fn resolver_preserves_an_absolute_symlink_invocation() {
        use std::os::unix::fs::symlink;

        let directory = tempfile::tempdir().expect("temporary resolver directory");
        let target = directory.path().join("rustup");
        fs::write(&target, b"proxy").expect("write proxy target");
        make_executable(&target);
        let invoked = directory.path().join("rustfmt");
        symlink(&target, &invoked).expect("create rustfmt proxy link");
        let path = env::join_paths([directory.path()]).expect("join PATH");

        let resolved = resolve_executable_in_path("rustfmt", &path).expect("resolve proxy");
        assert_eq!(resolved.invoked_path, invoked);
        assert_eq!(
            resolved.canonical_target,
            Some(fs::canonicalize(target).expect("canonical proxy target"))
        );
    }

    #[cfg(unix)]
    fn helper_test_name() -> String {
        let module = module_path!()
            .split_once("::")
            .map_or(module_path!(), |(_, module)| module);
        format!("{module}::process_helper_entry")
    }

    #[cfg(unix)]
    fn helper_invocation(mode: &str, stdin: Vec<u8>) -> ProcessInvocation {
        ProcessInvocation::new(
            env::current_exe().expect("current test executable"),
            vec![
                OsString::from("--exact"),
                OsString::from(helper_test_name()),
                OsString::from("--nocapture"),
                OsString::from("--test-threads=1"),
            ],
            Arc::<[u8]>::from(stdin),
            Duration::from_secs(2),
        )
        .with_env(HELPER_MODE, mode)
    }

    #[cfg(unix)]
    fn helper_mode() -> Option<String> {
        env::var(HELPER_MODE).ok()
    }

    #[cfg(unix)]
    fn helper_write_pid() {
        if let Some(path) = env::var_os(HELPER_PID_FILE) {
            fs::write(path, process::id().to_string()).expect("write helper pid");
        }
    }

    #[cfg(unix)]
    #[allow(clippy::zombie_processes)]
    fn helper_spawn_grandchild() {
        let mut command = Command::new(env::current_exe().expect("current test executable"));
        command
            .args([
                OsString::from("--exact"),
                OsString::from(helper_test_name()),
                OsString::from("--nocapture"),
                OsString::from("--test-threads=1"),
            ])
            .env(HELPER_MODE, "grandchild-sleep")
            .stdin(Stdio::null())
            .stdout(Stdio::inherit())
            .stderr(Stdio::inherit());
        // The broker owns the whole process group and deliberately reaps only
        // the direct helper; this descendant is killed with that group.
        let child = command.spawn().expect("spawn process-group grandchild");
        if let Some(path) = env::var_os(HELPER_PID_FILE) {
            fs::write(path, child.id().to_string()).expect("write grandchild pid");
        }
    }

    /// Test-harness entry used as a deterministic subprocess by the broker tests.
    #[cfg(unix)]
    #[test]
    fn process_helper_entry() {
        let Some(mode) = helper_mode() else {
            return;
        };
        helper_write_pid();
        match mode.as_str() {
            "echo" => {
                let mut input = Vec::new();
                io::stdin()
                    .read_to_end(&mut input)
                    .expect("read helper stdin");
                let mut stdout = io::stdout().lock();
                stdout.write_all(HELPER_MARKER).expect("write marker");
                stdout.write_all(&input).expect("write echo");
                stdout.flush().expect("flush echo");
                process::exit(0);
            }
            "duplex" => {
                let mut stdout = io::stdout().lock();
                let output = vec![b'o'; 1024 * 1024];
                stdout.write_all(&output).expect("fill helper stdout");
                stdout.flush().expect("flush helper stdout");
                let mut input = Vec::new();
                io::stdin()
                    .read_to_end(&mut input)
                    .expect("drain helper stdin");
                stdout
                    .write_all(HELPER_MARKER)
                    .expect("write duplex marker");
                stdout
                    .write_all(input.len().to_string().as_bytes())
                    .expect("write input size");
                stdout.flush().expect("flush duplex output");
                process::exit(0);
            }
            "exit-seven" => {
                eprintln!("expected formatter rejection");
                process::exit(7);
            }
            "working-file" => {
                let contents = fs::read("rustfmt.toml").expect("read private working file");
                let mut stdout = io::stdout().lock();
                stdout.write_all(HELPER_MARKER).expect("write marker");
                stdout.write_all(&contents).expect("write working file");
                stdout.flush().expect("flush working file");
                process::exit(0);
            }
            "stderr-flood" => {
                let mut stderr = io::stderr().lock();
                stderr
                    .write_all(&vec![b'e'; 256 * 1024])
                    .expect("flood stderr");
                stderr.flush().expect("flush stderr");
                process::exit(0);
            }
            "stdout-flood" => {
                let mut stdout = io::stdout().lock();
                loop {
                    if stdout.write_all(&[b'x'; 8192]).is_err() {
                        process::exit(0);
                    }
                }
            }
            "hang" | "grandchild-sleep" => loop {
                std::thread::sleep(Duration::from_secs(1));
            },
            "spawn-grandchild" => {
                helper_spawn_grandchild();
                loop {
                    std::thread::sleep(Duration::from_secs(1));
                }
            }
            other => panic!("unknown helper mode {other}"),
        }
    }

    #[cfg(unix)]
    fn output_contains(output: &[u8], needle: &[u8]) -> bool {
        output
            .windows(needle.len())
            .any(|candidate| candidate == needle)
    }

    #[cfg(unix)]
    fn process_exists(pid: u32) -> bool {
        let Ok(pid) = libc::pid_t::try_from(pid) else {
            return false;
        };
        let result = unsafe { libc::kill(pid, 0) };
        result == 0 || io::Error::last_os_error().raw_os_error() != Some(libc::ESRCH)
    }

    #[cfg(unix)]
    fn read_pid(path: &Path) -> u32 {
        let deadline = Instant::now() + Duration::from_secs(1);
        loop {
            if let Ok(value) = fs::read_to_string(path) {
                return value.parse().expect("numeric helper pid");
            }
            assert!(Instant::now() < deadline, "helper did not publish its pid");
            std::thread::yield_now();
        }
    }

    #[cfg(unix)]
    fn assert_process_gone(pid: u32) {
        let deadline = Instant::now() + Duration::from_secs(1);
        while process_exists(pid) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(
            !process_exists(pid),
            "process {pid} survived broker cleanup"
        );
    }

    #[cfg(unix)]
    #[test]
    fn normal_io_and_direct_child_reaping() {
        let pid_dir = tempfile::tempdir().expect("pid directory");
        let pid_file = pid_dir.path().join("pid");
        let invocation = helper_invocation("echo", b"hello".to_vec())
            .with_env(HELPER_PID_FILE, pid_file.as_os_str());
        let output = SystemProcessRunner
            .run(&invocation, &CancellationToken::default())
            .expect("helper should succeed");
        assert!(output.status.success());
        assert!(output_contains(
            &output.stdout,
            b"JOTRAY_HELPER_PAYLOAD:hello"
        ));
        assert!(!output.stderr_truncated);
        assert_process_gone(read_pid(&pid_file));
    }

    #[cfg(unix)]
    #[test]
    fn concurrent_pipe_io_does_not_deadlock_above_pipe_capacity() {
        let input = vec![b'i'; 1024 * 1024];
        let invocation = helper_invocation("duplex", input);
        let output = SystemProcessRunner
            .run(&invocation, &CancellationToken::default())
            .expect("duplex helper should finish");
        assert!(output.status.success());
        assert!(output_contains(
            &output.stdout,
            b"JOTRAY_HELPER_PAYLOAD:1048576"
        ));
    }

    #[cfg(unix)]
    #[test]
    fn working_files_are_materialized_in_the_private_cwd() {
        let invocation = helper_invocation("working-file", Vec::new()).with_working_file(
            WorkingFile::new("rustfmt.toml", b"edition = \"2021\"\n".to_vec()),
        );
        let output = SystemProcessRunner
            .run(&invocation, &CancellationToken::default())
            .expect("helper should read its private config");
        assert!(output_contains(
            &output.stdout,
            b"JOTRAY_HELPER_PAYLOAD:edition = \"2021\"\n"
        ));
    }

    #[cfg(unix)]
    #[test]
    fn nonzero_exit_is_a_bounded_process_output() {
        // Exceed normal pipe capacity so the helper's intentional early exit
        // also exercises the BrokenPipe path in the stdin writer.
        let invocation = helper_invocation("exit-seven", vec![b'i'; 2 * 1024 * 1024]);
        let output = SystemProcessRunner
            .run(&invocation, &CancellationToken::default())
            .expect("nonzero exit belongs to provider mapping");
        assert_eq!(output.status.code(), Some(7));
        assert!(output_contains(
            &output.stderr,
            b"expected formatter rejection"
        ));
    }

    #[cfg(unix)]
    #[test]
    fn stderr_is_truncated_but_fully_drained() {
        let invocation = helper_invocation("stderr-flood", Vec::new())
            .with_output_limits(DEFAULT_STDOUT_LIMIT, 1024);
        let output = SystemProcessRunner
            .run(&invocation, &CancellationToken::default())
            .expect("stderr flooding must not block");
        assert!(output.status.success());
        assert_eq!(output.stderr.len(), 1024);
        assert!(output.stderr_truncated);
    }

    #[cfg(unix)]
    #[test]
    fn stdout_limit_terminates_the_process_group() {
        let invocation =
            helper_invocation("stdout-flood", Vec::new()).with_output_limits(4096, 1024);
        assert_eq!(
            SystemProcessRunner.run(&invocation, &CancellationToken::default()),
            Err(ProcessError::StdoutLimitExceeded { limit: 4096 })
        );
    }

    #[cfg(unix)]
    #[test]
    fn timeout_is_bounded_and_reaps_the_child() {
        let pid_dir = tempfile::tempdir().expect("pid directory");
        let pid_file = pid_dir.path().join("pid");
        let mut invocation =
            helper_invocation("hang", Vec::new()).with_env(HELPER_PID_FILE, pid_file.as_os_str());
        invocation.timeout = Duration::from_millis(100);
        let started = Instant::now();
        assert_eq!(
            SystemProcessRunner.run(&invocation, &CancellationToken::default()),
            Err(ProcessError::TimedOut {
                timeout: Duration::from_millis(100)
            })
        );
        assert!(started.elapsed() < Duration::from_secs(1));
        assert_process_gone(read_pid(&pid_file));
    }

    #[cfg(unix)]
    #[test]
    fn cancellation_is_bounded_and_reaps_the_child() {
        let invocation = helper_invocation("hang", Vec::new());
        let cancel = CancellationToken::default();
        let worker_cancel = cancel.clone();
        let started = Instant::now();
        let handle =
            std::thread::spawn(move || SystemProcessRunner.run(&invocation, &worker_cancel));
        std::thread::sleep(Duration::from_millis(50));
        cancel.cancel();
        assert_eq!(
            handle.join().expect("broker thread"),
            Err(ProcessError::Cancelled)
        );
        assert!(started.elapsed() < Duration::from_secs(1));
    }

    #[cfg(unix)]
    #[test]
    fn timeout_kills_a_grandchild_in_the_same_process_group() {
        let pid_dir = tempfile::tempdir().expect("pid directory");
        let pid_file = pid_dir.path().join("grandchild-pid");
        let mut invocation = helper_invocation("spawn-grandchild", Vec::new())
            .with_env(HELPER_PID_FILE, pid_file.as_os_str());
        invocation.timeout = Duration::from_millis(200);
        assert!(matches!(
            SystemProcessRunner.run(&invocation, &CancellationToken::default()),
            Err(ProcessError::TimedOut { .. })
        ));
        assert_process_gone(read_pid(&pid_file));
    }
}
