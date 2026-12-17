//! Launch-at-login integration without external dependencies.
//!
//! - macOS: writes/removes `~/Library/LaunchAgents/io.github.smileslove.wisp.plist`
//! - Linux: writes/removes `~/.config/autostart/wisp.desktop`
//! - Other platforms: returns a descriptive unsupported error.

use anyhow::{Context, Result};
#[cfg(any(test, not(target_os = "windows")))]
use std::fs;
#[cfg(any(test, not(target_os = "windows")))]
use std::path::Path;
use std::path::PathBuf;

#[cfg(target_os = "macos")]
const MACOS_AGENT_LABEL: &str = "io.github.smileslove.wisp";
#[cfg(target_os = "macos")]
const MACOS_APPLICATIONS_BIN: &str = "/Applications/Wisp.app/Contents/MacOS/wisp";

/// Check whether Launch at Login is currently registered in the OS user profile.
pub(crate) fn is_enabled() -> bool {
    #[cfg(target_os = "windows")]
    {
        return is_windows_autostart_enabled();
    }
    #[cfg(not(target_os = "windows"))]
    {
        entry_path().map(|path| path.is_file()).unwrap_or(false)
    }
}

/// Enable or disable Launch at Login for the current user.
pub(crate) fn set_enabled(enabled: bool) -> Result<()> {
    #[cfg(target_os = "windows")]
    {
        return set_windows_autostart(enabled);
    }
    #[cfg(not(target_os = "windows"))]
    {
        let path = entry_path()?;
        if enabled {
            let exe = resolve_launch_executable()?;
            write_entry_at(&path, &exe)
        } else {
            remove_entry_at(&path)
        }
    }
}

/// Refresh an existing Launch at Login entry so legacy entries without `--hidden`
/// automatically pick up silent background launch.
pub(crate) fn sync_if_enabled() {
    if is_enabled() {
        let _ = set_enabled(true);
    }
}

#[cfg(any(test, not(target_os = "windows")))]
fn entry_path() -> Result<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        let home = dirs::home_dir().context("无法确定当前用户主目录")?;
        Ok(home
            .join("Library")
            .join("LaunchAgents")
            .join(format!("{MACOS_AGENT_LABEL}.plist")))
    }
    #[cfg(target_os = "linux")]
    {
        let config_dir = dirs::config_dir().context("无法确定 XDG 配置目录")?;
        Ok(config_dir.join("autostart").join("wisp.desktop"))
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    {
        anyhow::bail!("当前系统暂不支持通过内置开关设置开机自启")
    }
}

fn resolve_launch_executable() -> Result<PathBuf> {
    let current = std::env::current_exe().context("无法获取 Wisp 可执行文件路径")?;
    #[cfg(target_os = "macos")]
    {
        // If running from an installed `.app` bundle, keep its exact executable;
        // otherwise prefer `/Applications/Wisp.app` if installed.
        let current_str = current.to_string_lossy();
        if current_str.contains(".app/Contents/MacOS/") {
            return Ok(current);
        }
        let installed = PathBuf::from(MACOS_APPLICATIONS_BIN);
        if installed.is_file() {
            return Ok(installed);
        }
    }
    Ok(current)
}

#[cfg(any(test, not(target_os = "windows")))]
fn write_entry_at(path: &Path, executable: &Path) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("无法创建自启目录 {}", parent.display()))?;
    }
    let contents = render_entry_contents(executable);
    fs::write(path, contents)
        .with_context(|| format!("无法写入开机自启配置 {}", path.display()))?;
    Ok(())
}

#[cfg(any(test, not(target_os = "windows")))]
fn remove_entry_at(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => {
            Err(error).with_context(|| format!("无法移除开机自启配置 {}", path.display()))
        }
    }
}

#[cfg(target_os = "macos")]
fn render_entry_contents(executable: &Path) -> String {
    let escaped = xml_escape(&executable.to_string_lossy());
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>{MACOS_AGENT_LABEL}</string>
    <key>ProgramArguments</key>
    <array>
        <string>{escaped}</string>
        <string>--hidden</string>
    </array>
    <key>RunAtLoad</key>
    <true/>
    <key>KeepAlive</key>
    <false/>
    <key>ProcessType</key>
    <string>Interactive</string>
</dict>
</plist>
"#
    )
}

#[cfg(target_os = "linux")]
fn render_entry_contents(executable: &Path) -> String {
    let exe = executable.to_string_lossy();
    format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=Wisp\n\
         Exec=\"{exe}\" --hidden\n\
         X-GNOME-Autostart-enabled=true\n"
    )
}

#[cfg(all(test, not(any(target_os = "macos", target_os = "linux"))))]
fn render_entry_contents(_executable: &Path) -> String {
    String::new()
}

#[cfg(target_os = "macos")]
fn xml_escape(raw: &str) -> String {
    raw.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

#[cfg(target_os = "windows")]
const WINDOWS_RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
#[cfg(target_os = "windows")]
const WINDOWS_VALUE_NAME: &str = "Wisp";
#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[cfg(target_os = "windows")]
fn is_windows_autostart_enabled() -> bool {
    use std::os::windows::process::CommandExt;
    std::process::Command::new("reg")
        .args(["query", WINDOWS_RUN_KEY, "/v", WINDOWS_VALUE_NAME])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .is_ok_and(|out| out.status.success())
}

#[cfg(target_os = "windows")]
fn set_windows_autostart(enabled: bool) -> Result<()> {
    use std::os::windows::process::CommandExt;
    if enabled {
        let exe = resolve_launch_executable()?;
        let cmd = format!("\"{}\" --hidden", exe.to_string_lossy());
        let status = std::process::Command::new("reg")
            .args([
                "add",
                WINDOWS_RUN_KEY,
                "/v",
                WINDOWS_VALUE_NAME,
                "/t",
                "REG_SZ",
                "/d",
                &cmd,
                "/f",
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .status()
            .context("无法调用 reg.exe 设置开机自启")?;
        if !status.success() {
            anyhow::bail!("写入 Windows 开机自启注册表项失败");
        }
    } else {
        let _ = std::process::Command::new("reg")
            .args(["delete", WINDOWS_RUN_KEY, "/v", WINDOWS_VALUE_NAME, "/f"])
            .creation_flags(CREATE_NO_WINDOW)
            .status();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn writes_and_removes_autostart_entry_cleanly() {
        let dir = TempDir::new().expect("temp dir");
        let entry = dir
            .path()
            .join("LaunchAgents")
            .join("io.github.smileslove.wisp.plist");
        let exe = Path::new("/Applications/Wisp.app/Contents/MacOS/wisp");

        write_entry_at(&entry, exe).expect("write autostart entry");
        assert!(entry.is_file());
        let body = fs::read_to_string(&entry).expect("read entry");
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        {
            assert!(body.contains("/Applications/Wisp.app/Contents/MacOS/wisp"));
            assert!(body.contains("--hidden"));
        }
        #[cfg(target_os = "macos")]
        {
            assert!(body.contains("<key>RunAtLoad</key>"));
            assert!(body.contains("<string>io.github.smileslove.wisp</string>"));
        }
        #[cfg(target_os = "linux")]
        {
            assert!(body.contains("Name=Wisp"));
        }
        #[cfg(not(any(target_os = "macos", target_os = "linux")))]
        {
            assert!(body.is_empty());
        }

        remove_entry_at(&entry).expect("remove autostart entry");
        assert!(!entry.exists());
        // Removing again is idempotent
        remove_entry_at(&entry).expect("idempotent remove");
    }
}
