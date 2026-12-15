// SPDX-License-Identifier: GPL-3.0-or-later
//! Bounded crash log writer for unexpected panics.
//!
//! Appends a timestamped panic report with version, target platform, location,
//! and backtrace to `<data_dir>/crash.log` while capping total log size so the
//! file never grows unbounded.

use std::backtrace::Backtrace;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::panic::PanicHookInfo;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Maximum crash log size before truncating older reports (512 KiB).
const MAX_CRASH_LOG_BYTES: u64 = 512 * 1024;

/// Default crash log location inside Wisp's platform data directory.
pub fn default_crash_log_path() -> Option<PathBuf> {
    let dir = dirs::data_dir()?.join("wisp");
    Some(dir.join("crash.log"))
}

/// Install a process-wide panic hook that writes diagnostics to `crash.log`
/// before delegating to the previously installed panic hook.
pub fn install_panic_hook() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if let Some(path) = default_crash_log_path() {
            let report = format_panic_report(info);
            let _ = append_crash_report(&path, &report);
        }
        previous(info);
    }));
}

fn format_panic_report(info: &PanicHookInfo<'_>) -> String {
    let epoch_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let location = info
        .location()
        .map(|loc| format!("{}:{}:{}", loc.file(), loc.line(), loc.column()))
        .unwrap_or_else(|| "<unknown>".to_owned());
    let message = if let Some(s) = info.payload().downcast_ref::<&str>() {
        (*s).to_owned()
    } else if let Some(s) = info.payload().downcast_ref::<String>() {
        s.clone()
    } else {
        "<non-string panic payload>".to_owned()
    };
    let backtrace = Backtrace::force_capture();
    format!(
        "=== Wisp Crash Report ===\n\
         timestamp_unix: {epoch_secs}\n\
         version: {}\n\
         os: {} ({})\n\
         location: {location}\n\
         message: {message}\n\
         backtrace:\n{backtrace}\n\n",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH,
    )
}

/// Append `report` to `path`, creating parent directories and rotating when
/// the existing file exceeds [`MAX_CRASH_LOG_BYTES`].
pub fn append_crash_report(path: &Path, report: &str) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let truncate = fs::metadata(path)
        .map(|m| m.len() >= MAX_CRASH_LOG_BYTES)
        .unwrap_or(false);
    let mut file = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(truncate)
        .append(!truncate)
        .open(path)?;
    file.write_all(report.as_bytes())?;
    file.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn appends_and_rotates_crash_log_when_exceeding_limit() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("nested").join("crash.log");

        append_crash_report(&path, "first report\n").expect("write first");
        append_crash_report(&path, "second report\n").expect("write second");
        let content = fs::read_to_string(&path).expect("read log");
        assert!(content.contains("first report"));
        assert!(content.contains("second report"));

        // Exceed limit and verify rotation truncates previous contents.
        let big = "x".repeat(MAX_CRASH_LOG_BYTES as usize + 16);
        append_crash_report(&path, &big).expect("write oversized");
        append_crash_report(&path, "fresh report\n").expect("rotate on next write");
        let rotated = fs::read_to_string(&path).expect("read rotated");
        assert_eq!(rotated, "fresh report\n");
    }
}
