//! Single-instance process guard and wake-up IPC scoped by Jotray data directory.
//!
//! Uses an OS-managed exclusive file lock (`File::try_lock`) so crashes or `SIGKILL`
//! never leave stale locks behind, paired with a local IPC endpoint (Unix domain socket
//! on macOS/Linux, localhost TCP port on Windows) so a second launch wakes the existing
//! window immediately and exits cleanly.

use anyhow::{Context, Result};
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const WAKE_COMMAND: &[u8] = b"SHOW\n";
const WAKE_ACK: &[u8] = b"OK\n";
const IPC_CONNECT_TIMEOUT: Duration = Duration::from_millis(400);
const IPC_IO_TIMEOUT: Duration = Duration::from_millis(500);

/// Result of attempting to acquire the single-instance lock for a data directory.
pub(crate) enum InstanceAcquire {
    /// This process owns the single-instance lock and may start the IPC listener.
    Primary(PendingSingleInstance),
    /// Another Jotray process already owns this data directory.
    AlreadyRunning {
        /// Whether the existing instance acknowledged the wake-up signal.
        notified: bool,
    },
}

/// Holds the exclusive lock before the event loop proxy is ready to receive wake events.
pub(crate) struct PendingSingleInstance {
    lock_file: File,
    #[cfg(unix)]
    socket_path: PathBuf,
    #[cfg(not(unix))]
    port_file: PathBuf,
}

/// Active single-instance guard owning both the OS lock and the wake-up listener thread.
pub(crate) struct SingleInstanceGuard {
    _lock_file: File,
    shutdown: Arc<AtomicBool>,
    listener_thread: Option<JoinHandle<()>>,
    #[cfg(unix)]
    socket_path: PathBuf,
    #[cfg(not(unix))]
    port_file: PathBuf,
    #[cfg(not(unix))]
    listen_port: u16,
}

impl PendingSingleInstance {
    /// Attempt to become the primary instance for `data_dir`.
    ///
    /// If another process already holds the lock, sends a wake-up signal and returns
    /// [`InstanceAcquire::AlreadyRunning`].
    pub(crate) fn acquire(data_dir: &Path) -> Result<InstanceAcquire> {
        let runtime_dir = ipc_runtime_dir()?;
        fs::create_dir_all(&runtime_dir).with_context(|| {
            format!(
                "failed to create single-instance runtime directory {}",
                runtime_dir.display()
            )
        })?;

        let key = instance_key(data_dir);
        let lock_path = runtime_dir.join(format!("jotray-{key}.lock"));
        let lock_file = OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(&lock_path)
            .with_context(|| {
                format!("failed to open instance lock file {}", lock_path.display())
            })?;

        match lock_file.try_lock() {
            Ok(()) => {
                #[cfg(unix)]
                {
                    let socket_path = runtime_dir.join(format!("jotray-{key}.sock"));
                    Ok(InstanceAcquire::Primary(Self {
                        lock_file,
                        socket_path,
                    }))
                }
                #[cfg(not(unix))]
                {
                    let port_file = runtime_dir.join(format!("jotray-{key}.port"));
                    Ok(InstanceAcquire::Primary(Self {
                        lock_file,
                        port_file,
                    }))
                }
            }
            Err(TryLockError::WouldBlock) => {
                #[cfg(unix)]
                let notified =
                    notify_existing_unix(&runtime_dir.join(format!("jotray-{key}.sock")));
                #[cfg(not(unix))]
                let notified = notify_existing_tcp(&runtime_dir.join(format!("jotray-{key}.port")));
                Ok(InstanceAcquire::AlreadyRunning { notified })
            }
            Err(TryLockError::Error(error)) => {
                Err(error).with_context(|| format!("failed to lock {}", lock_path.display()))
            }
        }
    }

    /// Start the background IPC listener that invokes `on_activate` whenever a secondary
    /// process requests this instance to come to the front.
    pub(crate) fn start_listener<F>(self, on_activate: F) -> Result<SingleInstanceGuard>
    where
        F: Fn() + Send + 'static,
    {
        #[cfg(unix)]
        {
            start_unix_listener(self, on_activate)
        }
        #[cfg(not(unix))]
        {
            start_tcp_listener(self, on_activate)
        }
    }
}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::SeqCst);

        #[cfg(unix)]
        {
            let _ = std::os::unix::net::UnixStream::connect(&self.socket_path);
        }
        #[cfg(not(unix))]
        {
            let _ = std::net::TcpStream::connect(("127.0.0.1", self.listen_port));
        }

        if let Some(handle) = self.listener_thread.take() {
            let _ = handle.join();
        }

        #[cfg(unix)]
        {
            let _ = fs::remove_file(&self.socket_path);
        }
        #[cfg(not(unix))]
        {
            let _ = fs::remove_file(&self.port_file);
        }
    }
}

#[cfg(unix)]
fn start_unix_listener<F>(
    pending: PendingSingleInstance,
    on_activate: F,
) -> Result<SingleInstanceGuard>
where
    F: Fn() + Send + 'static,
{
    use std::os::unix::net::UnixListener;

    // Safe to remove any stale socket file because we exclusively hold `pending.lock_file`.
    if pending.socket_path.exists() {
        let _ = fs::remove_file(&pending.socket_path);
    }

    let listener = UnixListener::bind(&pending.socket_path).with_context(|| {
        format!(
            "failed to bind single-instance socket {}",
            pending.socket_path.display()
        )
    })?;

    let shutdown = Arc::new(AtomicBool::new(false));
    let thread_shutdown = Arc::clone(&shutdown);
    let listener_thread = thread::Builder::new()
        .name("jotray-instance-ipc".to_string())
        .spawn(move || {
            for incoming in listener.incoming() {
                if thread_shutdown.load(Ordering::SeqCst) {
                    break;
                }
                let Ok(mut stream) = incoming else {
                    continue;
                };
                let _ = stream.set_read_timeout(Some(IPC_IO_TIMEOUT));
                let _ = stream.set_write_timeout(Some(IPC_IO_TIMEOUT));
                let mut buffer = [0_u8; 64];
                if let Ok(read) = stream.read(&mut buffer) {
                    if read > 0 && buffer[..read].starts_with(b"SHOW") {
                        on_activate();
                        let _ = stream.write_all(WAKE_ACK);
                    }
                }
            }
        })
        .context("failed to spawn single-instance IPC thread")?;

    Ok(SingleInstanceGuard {
        _lock_file: pending.lock_file,
        shutdown,
        listener_thread: Some(listener_thread),
        socket_path: pending.socket_path,
    })
}

#[cfg(unix)]
fn notify_existing_unix(socket_path: &Path) -> bool {
    use std::os::unix::net::UnixStream;

    let deadline = Instant::now() + IPC_CONNECT_TIMEOUT;
    loop {
        match UnixStream::connect(socket_path) {
            Ok(mut stream) => {
                let _ = stream.set_read_timeout(Some(IPC_IO_TIMEOUT));
                let _ = stream.set_write_timeout(Some(IPC_IO_TIMEOUT));
                if stream.write_all(WAKE_COMMAND).is_err() {
                    return false;
                }
                let mut ack = [0_u8; 16];
                return stream
                    .read(&mut ack)
                    .map(|n| n > 0 && ack[..n].starts_with(b"OK"))
                    .unwrap_or(false);
            }
            Err(_) if Instant::now() < deadline => {
                thread::sleep(Duration::from_millis(20));
            }
            Err(_) => return false,
        }
    }
}

#[cfg(not(unix))]
fn start_tcp_listener<F>(
    pending: PendingSingleInstance,
    on_activate: F,
) -> Result<SingleInstanceGuard>
where
    F: Fn() + Send + 'static,
{
    use std::net::TcpListener;

    let listener = TcpListener::bind(("127.0.0.1", 0))
        .context("failed to bind single-instance loopback listener")?;
    let listen_port = listener
        .local_addr()
        .context("failed to read single-instance loopback port")?
        .port();
    fs::write(&pending.port_file, listen_port.to_string()).with_context(|| {
        format!(
            "failed to write single-instance port file {}",
            pending.port_file.display()
        )
    })?;

    let shutdown = Arc::new(AtomicBool::new(false));
    let thread_shutdown = Arc::clone(&shutdown);
    let listener_thread = thread::Builder::new()
        .name("jotray-instance-ipc".to_string())
        .spawn(move || {
            for incoming in listener.incoming() {
                if thread_shutdown.load(Ordering::SeqCst) {
                    break;
                }
                let Ok(mut stream) = incoming else {
                    continue;
                };
                let _ = stream.set_read_timeout(Some(IPC_IO_TIMEOUT));
                let _ = stream.set_write_timeout(Some(IPC_IO_TIMEOUT));
                let mut buffer = [0_u8; 64];
                if let Ok(read) = stream.read(&mut buffer) {
                    if read > 0 && buffer[..read].starts_with(b"SHOW") {
                        on_activate();
                        let _ = stream.write_all(WAKE_ACK);
                    }
                }
            }
        })
        .context("failed to spawn single-instance IPC thread")?;

    Ok(SingleInstanceGuard {
        _lock_file: pending.lock_file,
        shutdown,
        listener_thread: Some(listener_thread),
        port_file: pending.port_file,
        listen_port,
    })
}

#[cfg(not(unix))]
fn notify_existing_tcp(port_file: &Path) -> bool {
    use std::net::TcpStream;

    let deadline = Instant::now() + IPC_CONNECT_TIMEOUT;
    loop {
        if let Ok(contents) = fs::read_to_string(port_file) {
            if let Ok(port) = contents.trim().parse::<u16>() {
                if let Ok(mut stream) = TcpStream::connect(("127.0.0.1", port)) {
                    let _ = stream.set_read_timeout(Some(IPC_IO_TIMEOUT));
                    let _ = stream.set_write_timeout(Some(IPC_IO_TIMEOUT));
                    if stream.write_all(WAKE_COMMAND).is_ok() {
                        let mut ack = [0_u8; 16];
                        return stream
                            .read(&mut ack)
                            .map(|n| n > 0 && ack[..n].starts_with(b"OK"))
                            .unwrap_or(false);
                    }
                }
            }
        }
        if Instant::now() >= deadline {
            return false;
        }
        thread::sleep(Duration::from_millis(20));
    }
}

fn ipc_runtime_dir() -> Result<PathBuf> {
    #[cfg(target_os = "linux")]
    if let Some(dir) = std::env::var_os("XDG_RUNTIME_DIR") {
        if !dir.is_empty() {
            return Ok(PathBuf::from(dir));
        }
    }
    Ok(std::env::temp_dir())
}

/// Produce a stable 16-hex-character key for `data_dir` so lock and socket paths stay
/// well within macOS's 104-byte `sockaddr_un.sun_path` limit.
fn instance_key(data_dir: &Path) -> String {
    let normalized = normalize_path(data_dir);
    let bytes = normalized.to_string_lossy();
    let hash = fnv1a_64(bytes.as_bytes());
    format!("{hash:016x}")
}

fn normalize_path(path: &Path) -> PathBuf {
    if let Ok(canonical) = fs::canonicalize(path) {
        return canonical;
    }
    // Canonicalize the deepest existing ancestor so symlinks like `/var` -> `/private/var`
    // hash identically even before `data_dir` is created.
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(path)
    };
    let mut tail = Vec::new();
    let mut cursor = absolute.as_path();
    while !cursor.exists() {
        if let Some(name) = cursor.file_name() {
            tail.push(name.to_os_string());
        } else {
            break;
        }
        match cursor.parent() {
            Some(parent) => cursor = parent,
            None => break,
        }
    }
    let mut resolved = fs::canonicalize(cursor).unwrap_or_else(|_| lexical_normalize(cursor));
    for segment in tail.into_iter().rev() {
        resolved.push(segment);
    }
    resolved
}

fn lexical_normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

fn fnv1a_64(bytes: &[u8]) -> u64 {
    const OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x0100_0000_01b3;
    let mut hash = OFFSET_BASIS;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(PRIME);
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use tempfile::TempDir;

    #[test]
    fn second_instance_notifies_primary_and_exits() {
        let dir = TempDir::new().expect("temp dir");
        let (tx, rx) = mpsc::channel();

        let primary = match PendingSingleInstance::acquire(dir.path()).expect("acquire primary") {
            InstanceAcquire::Primary(pending) => pending
                .start_listener(move || {
                    let _ = tx.send(());
                })
                .expect("start listener"),
            InstanceAcquire::AlreadyRunning { .. } => {
                panic!("first instance must become primary")
            }
        };

        match PendingSingleInstance::acquire(dir.path()).expect("acquire secondary") {
            InstanceAcquire::Primary(_) => panic!("second instance must not acquire lock"),
            InstanceAcquire::AlreadyRunning { notified } => {
                assert!(notified, "secondary instance should receive wake ACK");
            }
        }

        rx.recv_timeout(Duration::from_secs(2))
            .expect("primary instance should receive activation callback");

        drop(primary);

        // Once the primary guard drops, a new instance can cleanly take ownership.
        let next = PendingSingleInstance::acquire(dir.path()).expect("re-acquire after drop");
        assert!(matches!(next, InstanceAcquire::Primary(_)));
    }

    #[test]
    fn distinct_data_dirs_do_not_block_each_other() {
        let dir_a = TempDir::new().expect("temp dir A");
        let dir_b = TempDir::new().expect("temp dir B");

        let guard_a = match PendingSingleInstance::acquire(dir_a.path()).expect("acquire A") {
            InstanceAcquire::Primary(pending) => pending.start_listener(|| {}).expect("listen A"),
            InstanceAcquire::AlreadyRunning { .. } => panic!("dir A must be primary"),
        };

        let guard_b = match PendingSingleInstance::acquire(dir_b.path()).expect("acquire B") {
            InstanceAcquire::Primary(pending) => pending.start_listener(|| {}).expect("listen B"),
            InstanceAcquire::AlreadyRunning { .. } => panic!("dir B must be primary"),
        };

        drop(guard_b);
        drop(guard_a);
    }

    #[test]
    fn instance_key_matches_before_and_after_directory_creation() {
        let parent = TempDir::new().expect("temp parent");
        let target = parent.path().join("jotray-data");
        let before = instance_key(&target);
        fs::create_dir_all(&target).expect("create target");
        let after = instance_key(&target);
        assert_eq!(before, after);
    }
}
