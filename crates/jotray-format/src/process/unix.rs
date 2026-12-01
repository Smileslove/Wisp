use super::{
    configure_command, prepare_working_directory, process_io_error, ProcessError,
    ProcessInvocation, ProcessOutput,
};
use crate::CancellationToken;
use std::io::{self, Read, Write};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::thread;
use std::time::{Duration, Instant};

use std::os::unix::process::CommandExt;

const POLL_INTERVAL: Duration = Duration::from_millis(10);
const REAP_GRACE: Duration = Duration::from_millis(500);
const IO_DRAIN_GRACE: Duration = Duration::from_millis(250);

enum IoMessage {
    Stdin(io::Result<()>),
    Stdout(Capture),
    Stderr(Capture),
}

struct Capture {
    bytes: Vec<u8>,
    truncated: bool,
    error: Option<io::Error>,
}

#[derive(Default)]
struct IoState {
    stdin: Option<io::Result<()>>,
    stdout: Option<Capture>,
    stderr: Option<Capture>,
}

impl IoState {
    fn receive(&mut self, message: IoMessage) {
        match message {
            IoMessage::Stdin(result) => self.stdin = Some(result),
            IoMessage::Stdout(result) => self.stdout = Some(result),
            IoMessage::Stderr(result) => self.stderr = Some(result),
        }
    }

    fn drain(&mut self, receiver: &mpsc::Receiver<IoMessage>) {
        while let Ok(message) = receiver.try_recv() {
            self.receive(message);
        }
    }

    fn complete(&self) -> bool {
        self.stdin.is_some() && self.stdout.is_some() && self.stderr.is_some()
    }
}

enum StopReason {
    Cancelled,
    TimedOut(Duration),
    StdoutLimit(usize),
}

pub(super) fn run(
    invocation: &ProcessInvocation,
    cancel: &CancellationToken,
) -> Result<ProcessOutput, ProcessError> {
    if cancel.is_cancelled() {
        return Err(ProcessError::Cancelled);
    }
    let started = Instant::now();
    let deadline =
        started
            .checked_add(invocation.timeout)
            .ok_or(ProcessError::InvalidInvocation(
                "timeout deadline overflowed",
            ))?;
    let working_directory = prepare_working_directory(invocation)?;
    if cancel.is_cancelled() {
        return Err(ProcessError::Cancelled);
    }
    if Instant::now() >= deadline {
        return Err(ProcessError::TimedOut {
            timeout: invocation.timeout,
        });
    }

    let mut command = Command::new(&invocation.program);
    configure_command(&mut command, invocation, working_directory.path());
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0);
    let mut child = command.spawn().map_err(|error| ProcessError::Spawn {
        kind: error.kind(),
        message: error.to_string(),
    })?;
    let process_group = child.id();
    let handles = (child.stdin.take(), child.stdout.take(), child.stderr.take());
    let (stdin, stdout, stderr) = match handles {
        (Some(stdin), Some(stdout), Some(stderr)) => (stdin, stdout, stderr),
        _ => {
            terminate_without_io(child, process_group);
            return Err(ProcessError::InvalidInvocation(
                "child standard streams were not piped",
            ));
        }
    };

    let (sender, receiver) = mpsc::channel();
    let stdout_overflow = Arc::new(AtomicBool::new(false));
    let spawn_result = spawn_writer(stdin, Arc::clone(&invocation.stdin), sender.clone())
        .and_then(|()| {
            spawn_reader(
                stdout,
                invocation.stdout_limit,
                Some(Arc::clone(&stdout_overflow)),
                sender.clone(),
                true,
            )
        })
        .and_then(|()| spawn_reader(stderr, invocation.stderr_limit, None, sender.clone(), false));
    drop(sender);
    if let Err(error) = spawn_result {
        let mut io_state = IoState::default();
        terminate_and_reap(child, process_group, &receiver, &mut io_state);
        return Err(error);
    }

    let mut io_state = IoState::default();
    loop {
        io_state.drain(&receiver);
        let stop = if cancel.is_cancelled() {
            Some(StopReason::Cancelled)
        } else if stdout_overflow.load(Ordering::Acquire) {
            Some(StopReason::StdoutLimit(invocation.stdout_limit))
        } else if Instant::now() >= deadline {
            Some(StopReason::TimedOut(invocation.timeout))
        } else {
            None
        };
        if let Some(reason) = stop {
            terminate_and_reap(child, process_group, &receiver, &mut io_state);
            return Err(match reason {
                StopReason::Cancelled => ProcessError::Cancelled,
                StopReason::TimedOut(timeout) => ProcessError::TimedOut { timeout },
                StopReason::StdoutLimit(limit) => ProcessError::StdoutLimitExceeded { limit },
            });
        }

        match child.try_wait() {
            Ok(Some(status)) => {
                if !drain_until(&receiver, &mut io_state, Instant::now() + IO_DRAIN_GRACE) {
                    // A descendant inherited a pipe after the direct child exited.
                    // Kill the original process group so I/O cannot hold shutdown open.
                    let _ = kill_process_group(process_group);
                    if !drain_until(&receiver, &mut io_state, Instant::now() + IO_DRAIN_GRACE) {
                        return Err(ProcessError::IoThreadsStalled);
                    }
                }
                return finish_output(
                    status,
                    io_state,
                    invocation.stdout_limit,
                    stdout_overflow.load(Ordering::Acquire),
                );
            }
            Ok(None) => {}
            Err(error) => {
                terminate_and_reap(child, process_group, &receiver, &mut io_state);
                return Err(process_io_error("status polling", error));
            }
        }
        thread::sleep(POLL_INTERVAL.min(deadline.saturating_duration_since(Instant::now())));
    }
}

fn spawn_writer(
    mut stdin: std::process::ChildStdin,
    input: Arc<[u8]>,
    sender: mpsc::Sender<IoMessage>,
) -> Result<(), ProcessError> {
    thread::Builder::new()
        .name("jotray-format-stdin".into())
        .spawn(move || {
            let result = stdin.write_all(&input).and_then(|()| stdin.flush());
            drop(stdin);
            let _ = sender.send(IoMessage::Stdin(result));
        })
        .map(|_| ())
        .map_err(|error| process_io_error("stdin thread spawn", error))
}

fn spawn_reader<R: Read + Send + 'static>(
    reader: R,
    limit: usize,
    overflow: Option<Arc<AtomicBool>>,
    sender: mpsc::Sender<IoMessage>,
    stdout: bool,
) -> Result<(), ProcessError> {
    let name = if stdout {
        "jotray-format-stdout"
    } else {
        "jotray-format-stderr"
    };
    thread::Builder::new()
        .name(name.into())
        .spawn(move || {
            let capture = read_bounded(reader, limit, overflow.as_deref());
            let message = if stdout {
                IoMessage::Stdout(capture)
            } else {
                IoMessage::Stderr(capture)
            };
            let _ = sender.send(message);
        })
        .map(|_| ())
        .map_err(|error| process_io_error("output thread spawn", error))
}

fn read_bounded<R: Read>(mut reader: R, limit: usize, overflow: Option<&AtomicBool>) -> Capture {
    let mut bytes = Vec::with_capacity(limit.min(8192));
    let mut truncated = false;
    let mut buffer = [0_u8; 8192];
    loop {
        match reader.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => {
                let retained = (limit - bytes.len()).min(read);
                bytes.extend_from_slice(&buffer[..retained]);
                if retained < read {
                    truncated = true;
                    if let Some(overflow) = overflow {
                        overflow.store(true, Ordering::Release);
                    }
                }
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => {
                return Capture {
                    bytes,
                    truncated,
                    error: Some(error),
                };
            }
        }
    }
    Capture {
        bytes,
        truncated,
        error: None,
    }
}

fn drain_until(
    receiver: &mpsc::Receiver<IoMessage>,
    state: &mut IoState,
    deadline: Instant,
) -> bool {
    state.drain(receiver);
    while !state.complete() {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            break;
        }
        match receiver.recv_timeout(POLL_INTERVAL.min(remaining)) {
            Ok(message) => state.receive(message),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    state.complete()
}

fn finish_output(
    status: std::process::ExitStatus,
    mut state: IoState,
    stdout_limit: usize,
    stdout_overflowed: bool,
) -> Result<ProcessOutput, ProcessError> {
    let stdin = state.stdin.take().ok_or(ProcessError::IoThreadsStalled)?;
    if let Err(error) = stdin {
        // A formatter may reject its arguments or input before consuming all
        // of stdin. Preserve its exit status and diagnostics instead of
        // letting the expected closed pipe mask the provider-level error.
        if error.kind() != io::ErrorKind::BrokenPipe {
            return Err(process_io_error("stdin write", error));
        }
    }
    let stdout = state.stdout.take().ok_or(ProcessError::IoThreadsStalled)?;
    if let Some(error) = stdout.error {
        return Err(process_io_error("stdout read", error));
    }
    if stdout_overflowed || stdout.truncated {
        return Err(ProcessError::StdoutLimitExceeded {
            limit: stdout_limit,
        });
    }
    let stderr = state.stderr.take().ok_or(ProcessError::IoThreadsStalled)?;
    if let Some(error) = stderr.error {
        return Err(process_io_error("stderr read", error));
    }
    Ok(ProcessOutput {
        status,
        stdout: stdout.bytes,
        stderr: stderr.bytes,
        stderr_truncated: stderr.truncated,
    })
}

fn terminate_and_reap(
    mut child: Child,
    process_group: u32,
    receiver: &mpsc::Receiver<IoMessage>,
    state: &mut IoState,
) {
    let _ = kill_process_group(process_group);
    let _ = child.kill();
    let deadline = Instant::now() + REAP_GRACE;
    loop {
        state.drain(receiver);
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < deadline => thread::sleep(POLL_INTERVAL),
            Ok(None) | Err(_) => {
                // Keep shutdown bounded while still arranging eventual reaping.
                let _ = thread::Builder::new()
                    .name("jotray-format-reaper".into())
                    .spawn(move || {
                        let _ = child.kill();
                        let _ = child.wait();
                    });
                break;
            }
        }
    }
    let _ = drain_until(receiver, state, Instant::now() + IO_DRAIN_GRACE);
}

fn terminate_without_io(mut child: Child, process_group: u32) {
    let _ = kill_process_group(process_group);
    let _ = child.kill();
    let deadline = Instant::now() + REAP_GRACE;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => return,
            Ok(None) if Instant::now() < deadline => thread::sleep(POLL_INTERVAL),
            Ok(None) | Err(_) => {
                let _ = thread::Builder::new()
                    .name("jotray-format-reaper".into())
                    .spawn(move || {
                        let _ = child.kill();
                        let _ = child.wait();
                    });
                return;
            }
        }
    }
}

fn kill_process_group(process_group: u32) -> io::Result<()> {
    let process_group = libc::pid_t::try_from(process_group)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "child pid exceeds pid_t"))?;
    let result = unsafe { libc::kill(-process_group, libc::SIGKILL) };
    if result == 0 {
        return Ok(());
    }
    let error = io::Error::last_os_error();
    if error.raw_os_error() == Some(libc::ESRCH) {
        Ok(())
    } else {
        Err(error)
    }
}
