//! Customizable OS-wide global toggle hotkey backed by `global-hotkey`.

use anyhow::{anyhow, bail, Result};
use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::Arc;
use winit::keyboard::{Key, KeyCode, ModifiersState, PhysicalKey};

/// Default platform-aware global toggle hotkey specification.
pub(crate) const fn default_hotkey_spec() -> &'static str {
    if cfg!(target_os = "macos") {
        "Cmd+Shift+D"
    } else {
        "Ctrl+Shift+D"
    }
}

const MAX_ACTIVE_IDS: usize = 2;

/// Shared atomic filter bridging the `global-hotkey` callback thread with the UI loop.
pub(crate) struct HotkeyDispatchState {
    active_ids: [AtomicU32; MAX_ACTIVE_IDS],
    active_count: AtomicUsize,
    suspended: AtomicBool,
}

impl HotkeyDispatchState {
    pub(crate) fn new() -> Arc<Self> {
        Arc::new(Self {
            active_ids: [AtomicU32::new(0), AtomicU32::new(0)],
            active_count: AtomicUsize::new(0),
            suspended: AtomicBool::new(false),
        })
    }

    pub(crate) fn set_active_ids(&self, ids: &[u32]) {
        let count = ids.len().min(MAX_ACTIVE_IDS);
        for (slot, &id) in self.active_ids.iter().zip(ids.iter()).take(count) {
            slot.store(id, Ordering::Release);
        }
        self.active_count.store(count, Ordering::Release);
    }

    pub(crate) fn set_suspended(&self, suspended: bool) {
        self.suspended.store(suspended, Ordering::Release);
    }

    pub(crate) fn should_trigger(&self, event_id: u32) -> bool {
        if self.suspended.load(Ordering::Acquire) {
            return false;
        }
        let count = self
            .active_count
            .load(Ordering::Acquire)
            .min(MAX_ACTIVE_IDS);
        self.active_ids[..count]
            .iter()
            .any(|slot| slot.load(Ordering::Acquire) == event_id)
    }
}

/// Install the process-wide `global-hotkey` callback forwarding matching presses.
pub(crate) fn install_event_handler<F>(state: Arc<HotkeyDispatchState>, on_trigger: F)
where
    F: Fn() + Send + Sync + 'static,
{
    GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
        if event.state == HotKeyState::Pressed && state.should_trigger(event.id) {
            tracing::info!(id = event.id, "Global hotkey triggered");
            on_trigger();
        }
    }));
}

/// Runtime manager for registering, hot-swapping, and unregistering the global toggle hotkey.
pub(crate) struct GlobalHotkeyController {
    manager: GlobalHotKeyManager,
    registered: Vec<HotKey>,
    current_spec: String,
    dispatch: Arc<HotkeyDispatchState>,
}

impl GlobalHotkeyController {
    /// Initialize the OS hotkey manager.
    pub(crate) fn new(dispatch: Arc<HotkeyDispatchState>) -> Result<Self> {
        let manager = GlobalHotKeyManager::new()
            .map_err(|error| anyhow!("无法初始化全局热键管理器：{error}"))?;
        Ok(Self {
            manager,
            registered: Vec::new(),
            current_spec: String::new(),
            dispatch,
        })
    }

    /// Apply a new hotkey specification at runtime.
    ///
    /// An empty specification disables the global hotkey. If registering the new
    /// hotkey fails (for example, when another app already owns it), the previous
    /// hotkey is restored whenever possible.
    pub(crate) fn apply(&mut self, spec: &str) -> Result<String> {
        let trimmed = spec.trim();
        if trimmed.is_empty() {
            for old in self.registered.drain(..) {
                let _ = self.manager.unregister(old);
            }
            self.current_spec.clear();
            self.dispatch.set_active_ids(&[]);
            return Ok(String::new());
        }

        let (canonical, primary_hotkey) = parse_hotkey_spec(trimmed)?;
        let desired = expand_platform_hotkeys(primary_hotkey);
        if self.registered == desired {
            self.current_spec = canonical.clone();
            let ids: Vec<u32> = self.registered.iter().map(HotKey::id).collect();
            self.dispatch.set_active_ids(&ids);
            return Ok(canonical);
        }

        let previous = std::mem::take(&mut self.registered);
        for old in &previous {
            let _ = self.manager.unregister(*old);
        }
        self.dispatch.set_active_ids(&[]);

        let mut newly_registered = Vec::with_capacity(desired.len());
        let mut last_error = None;
        for hotkey in desired {
            match self.manager.register(hotkey) {
                Ok(()) => {
                    tracing::info!(
                        hotkey = %canonical,
                        id = hotkey.id(),
                        "Registered global toggle hotkey"
                    );
                    newly_registered.push(hotkey);
                }
                Err(error) => {
                    tracing::warn!(
                        hotkey = %canonical,
                        id = hotkey.id(),
                        %error,
                        "Global hotkey variant registration failed"
                    );
                    last_error = Some(error);
                }
            }
        }

        if !newly_registered.is_empty() {
            let ids: Vec<u32> = newly_registered.iter().map(HotKey::id).collect();
            self.registered = newly_registered;
            self.current_spec = canonical.clone();
            self.dispatch.set_active_ids(&ids);
            Ok(canonical)
        } else {
            let mut restored = Vec::new();
            for old in previous {
                if self.manager.register(old).is_ok() {
                    restored.push(old);
                }
            }
            let ids: Vec<u32> = restored.iter().map(HotKey::id).collect();
            self.registered = restored;
            self.dispatch.set_active_ids(&ids);
            let detail = last_error
                .map(|error| error.to_string())
                .unwrap_or_else(|| "未知错误".to_owned());
            bail!(
                "热键 {} 注册失败（可能已被其他应用占用）：{}",
                format_hotkey_display(&canonical),
                detail
            );
        }
    }

    /// Temporarily suppress hotkey callbacks while the user is recording a new binding.
    pub(crate) fn set_suspended(&self, suspended: bool) {
        self.dispatch.set_suspended(suspended);
    }
}

impl Drop for GlobalHotkeyController {
    fn drop(&mut self) {
        for hotkey in self.registered.drain(..) {
            let _ = self.manager.unregister(hotkey);
        }
        self.dispatch.set_active_ids(&[]);
    }
}

/// On macOS, winit maps both `kVK_ANSI_Grave` (0x32, `` ` ``) and `kVK_ISO_Section`
/// (0x0a, `§`) to `KeyCode::Backquote`. Registering both scancodes ensures the top-left
/// key under Esc works regardless of ANSI vs ISO hardware or active IME.
fn expand_platform_hotkeys(primary: HotKey) -> Vec<HotKey> {
    if cfg!(target_os = "macos") {
        match primary.key {
            Code::Backquote => vec![
                primary,
                HotKey::new(Some(primary.mods), Code::IntlBackslash),
            ],
            Code::IntlBackslash => vec![primary, HotKey::new(Some(primary.mods), Code::Backquote)],
            _ => vec![primary],
        }
    } else {
        vec![primary]
    }
}

/// Parse a user-configured hotkey specification such as `"Cmd+Shift+D"` or `"Ctrl+Alt+Space"`.
///
/// Returns both the canonicalized specification string and the `global-hotkey` `HotKey`.
pub(crate) fn parse_hotkey_spec(spec: &str) -> Result<(String, HotKey)> {
    let trimmed = spec.trim();
    if trimmed.is_empty() {
        bail!("快捷键不能为空");
    }

    let mut has_cmd = false;
    let mut has_ctrl = false;
    let mut has_alt = false;
    let mut has_shift = false;
    let mut key_code: Option<(Code, &'static str)> = None;

    for raw_part in trimmed.split('+') {
        let part = raw_part.trim();
        if part.is_empty() {
            bail!("快捷键格式无效：{trimmed}");
        }
        match part.to_ascii_lowercase().as_str() {
            "cmd" | "command" | "super" | "meta" | "win" | "⌘" => has_cmd = true,
            "ctrl" | "control" | "⌃" => has_ctrl = true,
            "alt" | "option" | "opt" | "⌥" => has_alt = true,
            "shift" | "⇧" => has_shift = true,
            other => {
                if key_code.is_some() {
                    bail!("快捷键只能包含一个主键：{trimmed}");
                }
                key_code = Some(
                    parse_key_token(other).ok_or_else(|| anyhow!("不支持的快捷键按键：{part}"))?,
                );
            }
        }
    }

    let (code, canonical_key) =
        key_code.ok_or_else(|| anyhow!("请包含一个主键（如 D、Space、F1）"))?;
    if !has_cmd && !has_ctrl && !has_alt {
        bail!("全局热键必须至少包含 Cmd / Ctrl / Alt 之一");
    }

    let mut mods = Modifiers::empty();
    let mut parts = Vec::with_capacity(5);
    if has_cmd {
        mods |= Modifiers::META;
        parts.push("Cmd");
    }
    if has_ctrl {
        mods |= Modifiers::CONTROL;
        parts.push("Ctrl");
    }
    if has_alt {
        mods |= Modifiers::ALT;
        parts.push("Alt");
    }
    if has_shift {
        mods |= Modifiers::SHIFT;
        parts.push("Shift");
    }
    parts.push(canonical_key);

    let canonical = parts.join("+");
    let hotkey = HotKey::new(Some(mods), code);
    Ok((canonical, hotkey))
}

/// Convert a Winit key event captured during settings hotkey recording into a canonical spec.
///
/// Returns `Ok(None)` for pure modifier key presses so recording continues waiting for a main key.
/// Returns `Err(message)` when the pressed key combination is invalid for a global hotkey.
pub(crate) fn record_hotkey_from_winit(
    logical_key: &Key,
    physical_key: PhysicalKey,
    modifiers: ModifiersState,
) -> Result<Option<String>> {
    let PhysicalKey::Code(code) = physical_key else {
        bail!("无法识别该按键，请尝试字母、数字、空格或功能键");
    };
    if is_modifier_keycode(code) {
        return Ok(None);
    }
    // On macOS ISO keyboards, winit maps both kVK_ANSI_Grave (0x32, `) and
    // kVK_ISO_Section (0x0a, §) to KeyCode::Backquote, whereas global-hotkey
    // maps 0x0a to Code::IntlBackslash and 0x32 to Code::Backquote.
    let key_token = if code == KeyCode::Backquote
        && matches!(logical_key, Key::Character(ch) if ch == "§" || ch == "±")
    {
        "Section"
    } else {
        let Some(token) = winit_keycode_to_token(code) else {
            bail!("暂不支持将该按键设为全局热键");
        };
        token
    };
    if !modifiers.super_key() && !modifiers.control_key() && !modifiers.alt_key() {
        bail!("全局热键必须至少包含 ⌘ / Ctrl / ⌥ 修饰键");
    }

    let mut parts = Vec::with_capacity(5);
    if modifiers.super_key() {
        parts.push("Cmd");
    }
    if modifiers.control_key() {
        parts.push("Ctrl");
    }
    if modifiers.alt_key() {
        parts.push("Alt");
    }
    if modifiers.shift_key() {
        parts.push("Shift");
    }
    parts.push(key_token);

    let spec = parts.join("+");
    let (canonical, _) = parse_hotkey_spec(&spec)?;
    Ok(Some(canonical))
}

/// Return an optional platform-specific advisory hint for hotkeys that the OS
/// may intercept without returning a registration error.
pub(crate) fn platform_hotkey_hint(canonical_spec: &str) -> Option<&'static str> {
    if cfg!(target_os = "macos") && canonical_spec == "Cmd+Backquote" {
        Some("macOS 默认将 ⌘` 用于切换窗口，若无响应请在系统键盘快捷键中关闭，或改用 ⌥` / ⌘⇧D")
    } else {
        None
    }
}

/// Format a stored hotkey specification for platform-appropriate display in UI and tray menus.
pub(crate) fn format_hotkey_display(spec: &str) -> String {
    let trimmed = spec.trim();
    if trimmed.is_empty() {
        return "未设置".to_owned();
    }
    let Ok((canonical, _)) = parse_hotkey_spec(trimmed) else {
        return trimmed.to_owned();
    };
    if cfg!(target_os = "macos") {
        let mut out = String::new();
        for part in canonical.split('+') {
            match part {
                "Ctrl" => out.push('⌃'),
                "Alt" => out.push('⌥'),
                "Shift" => out.push('⇧'),
                "Cmd" => out.push('⌘'),
                key => out.push_str(display_key_label(key)),
            }
        }
        out
    } else {
        canonical
            .split('+')
            .map(display_key_label)
            .collect::<Vec<_>>()
            .join("+")
    }
}

fn display_key_label(token: &str) -> &str {
    match token {
        "Space" => "Space",
        "Backquote" => "`",
        "Section" => "§",
        "Minus" => "-",
        "Equal" => "=",
        "BracketLeft" => "[",
        "BracketRight" => "]",
        "Backslash" => "\\",
        "Semicolon" => ";",
        "Quote" => "'",
        "Comma" => ",",
        "Period" => ".",
        "Slash" => "/",
        other => other,
    }
}

fn is_modifier_keycode(code: KeyCode) -> bool {
    matches!(
        code,
        KeyCode::ShiftLeft
            | KeyCode::ShiftRight
            | KeyCode::ControlLeft
            | KeyCode::ControlRight
            | KeyCode::AltLeft
            | KeyCode::AltRight
            | KeyCode::SuperLeft
            | KeyCode::SuperRight
    )
}

fn winit_keycode_to_token(code: KeyCode) -> Option<&'static str> {
    Some(match code {
        KeyCode::KeyA => "A",
        KeyCode::KeyB => "B",
        KeyCode::KeyC => "C",
        KeyCode::KeyD => "D",
        KeyCode::KeyE => "E",
        KeyCode::KeyF => "F",
        KeyCode::KeyG => "G",
        KeyCode::KeyH => "H",
        KeyCode::KeyI => "I",
        KeyCode::KeyJ => "J",
        KeyCode::KeyK => "K",
        KeyCode::KeyL => "L",
        KeyCode::KeyM => "M",
        KeyCode::KeyN => "N",
        KeyCode::KeyO => "O",
        KeyCode::KeyP => "P",
        KeyCode::KeyQ => "Q",
        KeyCode::KeyR => "R",
        KeyCode::KeyS => "S",
        KeyCode::KeyT => "T",
        KeyCode::KeyU => "U",
        KeyCode::KeyV => "V",
        KeyCode::KeyW => "W",
        KeyCode::KeyX => "X",
        KeyCode::KeyY => "Y",
        KeyCode::KeyZ => "Z",
        KeyCode::Digit0 => "0",
        KeyCode::Digit1 => "1",
        KeyCode::Digit2 => "2",
        KeyCode::Digit3 => "3",
        KeyCode::Digit4 => "4",
        KeyCode::Digit5 => "5",
        KeyCode::Digit6 => "6",
        KeyCode::Digit7 => "7",
        KeyCode::Digit8 => "8",
        KeyCode::Digit9 => "9",
        KeyCode::F1 => "F1",
        KeyCode::F2 => "F2",
        KeyCode::F3 => "F3",
        KeyCode::F4 => "F4",
        KeyCode::F5 => "F5",
        KeyCode::F6 => "F6",
        KeyCode::F7 => "F7",
        KeyCode::F8 => "F8",
        KeyCode::F9 => "F9",
        KeyCode::F10 => "F10",
        KeyCode::F11 => "F11",
        KeyCode::F12 => "F12",
        KeyCode::Space => "Space",
        KeyCode::Tab => "Tab",
        KeyCode::Enter => "Enter",
        KeyCode::Backquote => "Backquote",
        KeyCode::IntlBackslash => "Section",
        KeyCode::Minus => "Minus",
        KeyCode::Equal => "Equal",
        KeyCode::BracketLeft => "BracketLeft",
        KeyCode::BracketRight => "BracketRight",
        KeyCode::Backslash => "Backslash",
        KeyCode::Semicolon => "Semicolon",
        KeyCode::Quote => "Quote",
        KeyCode::Comma => "Comma",
        KeyCode::Period => "Period",
        KeyCode::Slash => "Slash",
        KeyCode::ArrowUp => "Up",
        KeyCode::ArrowDown => "Down",
        KeyCode::ArrowLeft => "Left",
        KeyCode::ArrowRight => "Right",
        _ => return None,
    })
}

fn parse_key_token(token: &str) -> Option<(Code, &'static str)> {
    Some(match token {
        "a" | "keya" => (Code::KeyA, "A"),
        "b" | "keyb" => (Code::KeyB, "B"),
        "c" | "keyc" => (Code::KeyC, "C"),
        "d" | "keyd" => (Code::KeyD, "D"),
        "e" | "keye" => (Code::KeyE, "E"),
        "f" | "keyf" => (Code::KeyF, "F"),
        "g" | "keyg" => (Code::KeyG, "G"),
        "h" | "keyh" => (Code::KeyH, "H"),
        "i" | "keyi" => (Code::KeyI, "I"),
        "j" | "keyj" => (Code::KeyJ, "J"),
        "k" | "keyk" => (Code::KeyK, "K"),
        "l" | "keyl" => (Code::KeyL, "L"),
        "m" | "keym" => (Code::KeyM, "M"),
        "n" | "keyn" => (Code::KeyN, "N"),
        "o" | "keyo" => (Code::KeyO, "O"),
        "p" | "keyp" => (Code::KeyP, "P"),
        "q" | "keyq" => (Code::KeyQ, "Q"),
        "r" | "keyr" => (Code::KeyR, "R"),
        "s" | "keys" => (Code::KeyS, "S"),
        "t" | "keyt" => (Code::KeyT, "T"),
        "u" | "keyu" => (Code::KeyU, "U"),
        "v" | "keyv" => (Code::KeyV, "V"),
        "w" | "keyw" => (Code::KeyW, "W"),
        "x" | "keyx" => (Code::KeyX, "X"),
        "y" | "keyy" => (Code::KeyY, "Y"),
        "z" | "keyz" => (Code::KeyZ, "Z"),
        "0" | "digit0" => (Code::Digit0, "0"),
        "1" | "digit1" => (Code::Digit1, "1"),
        "2" | "digit2" => (Code::Digit2, "2"),
        "3" | "digit3" => (Code::Digit3, "3"),
        "4" | "digit4" => (Code::Digit4, "4"),
        "5" | "digit5" => (Code::Digit5, "5"),
        "6" | "digit6" => (Code::Digit6, "6"),
        "7" | "digit7" => (Code::Digit7, "7"),
        "8" | "digit8" => (Code::Digit8, "8"),
        "9" | "digit9" => (Code::Digit9, "9"),
        "f1" => (Code::F1, "F1"),
        "f2" => (Code::F2, "F2"),
        "f3" => (Code::F3, "F3"),
        "f4" => (Code::F4, "F4"),
        "f5" => (Code::F5, "F5"),
        "f6" => (Code::F6, "F6"),
        "f7" => (Code::F7, "F7"),
        "f8" => (Code::F8, "F8"),
        "f9" => (Code::F9, "F9"),
        "f10" => (Code::F10, "F10"),
        "f11" => (Code::F11, "F11"),
        "f12" => (Code::F12, "F12"),
        "space" => (Code::Space, "Space"),
        "tab" => (Code::Tab, "Tab"),
        "enter" | "return" => (Code::Enter, "Enter"),
        "backquote" | "`" => (Code::Backquote, "Backquote"),
        "section" | "intlbackslash" | "§" => (Code::IntlBackslash, "Section"),
        "minus" | "-" => (Code::Minus, "Minus"),
        "equal" | "=" => (Code::Equal, "Equal"),
        "bracketleft" | "[" => (Code::BracketLeft, "BracketLeft"),
        "bracketright" | "]" => (Code::BracketRight, "BracketRight"),
        "backslash" | "\\" => (Code::Backslash, "Backslash"),
        "semicolon" | ";" => (Code::Semicolon, "Semicolon"),
        "quote" | "'" => (Code::Quote, "Quote"),
        "comma" | "," => (Code::Comma, "Comma"),
        "period" | "." => (Code::Period, "Period"),
        "slash" | "/" => (Code::Slash, "Slash"),
        "up" | "arrowup" => (Code::ArrowUp, "Up"),
        "down" | "arrowdown" => (Code::ArrowDown, "Down"),
        "left" | "arrowleft" => (Code::ArrowLeft, "Left"),
        "right" | "arrowright" => (Code::ArrowRight, "Right"),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_canonicalizes_custom_hotkey_specs() -> Result<()> {
        let (canonical, hotkey) = parse_hotkey_spec("cmd + shift + j")?;
        assert_eq!(canonical, "Cmd+Shift+J");
        assert_eq!(
            hotkey,
            HotKey::new(Some(Modifiers::META | Modifiers::SHIFT), Code::KeyJ)
        );

        let (canonical, hotkey) = parse_hotkey_spec("Option+Space")?;
        assert_eq!(canonical, "Alt+Space");
        assert_eq!(hotkey, HotKey::new(Some(Modifiers::ALT), Code::Space));
        Ok(())
    }

    #[test]
    fn rejects_hotkey_without_primary_modifier() {
        assert!(parse_hotkey_spec("D").is_err());
        assert!(parse_hotkey_spec("Shift+D").is_err());
        assert!(parse_hotkey_spec("Cmd+").is_err());
        assert!(parse_hotkey_spec("").is_err());
    }

    #[test]
    fn records_winit_key_events_and_ignores_modifier_only_presses() -> Result<()> {
        assert_eq!(
            record_hotkey_from_winit(
                &Key::Named(winit::keyboard::NamedKey::Shift),
                PhysicalKey::Code(KeyCode::ShiftLeft),
                ModifiersState::SHIFT
            )?,
            None
        );
        assert!(record_hotkey_from_winit(
            &Key::Character("K".into()),
            PhysicalKey::Code(KeyCode::KeyK),
            ModifiersState::SHIFT
        )
        .is_err());
        assert_eq!(
            record_hotkey_from_winit(
                &Key::Character("j".into()),
                PhysicalKey::Code(KeyCode::KeyJ),
                ModifiersState::SUPER | ModifiersState::ALT
            )?,
            Some("Cmd+Alt+J".to_owned())
        );
        // ISO keyboard § key reported as KeyCode::Backquote maps to Section (Code::IntlBackslash / 0x0a).
        assert_eq!(
            record_hotkey_from_winit(
                &Key::Character("§".into()),
                PhysicalKey::Code(KeyCode::Backquote),
                ModifiersState::SUPER
            )?,
            Some("Cmd+Section".to_owned())
        );
        let (canonical, hotkey) = parse_hotkey_spec("Cmd+Section")?;
        assert_eq!(canonical, "Cmd+Section");
        assert_eq!(
            hotkey,
            HotKey::new(Some(Modifiers::META), Code::IntlBackslash)
        );
        Ok(())
    }

    #[test]
    fn formats_display_string_for_current_platform() {
        assert_eq!(format_hotkey_display(""), "未设置");
        let formatted = format_hotkey_display("Cmd+Shift+D");
        if cfg!(target_os = "macos") {
            assert_eq!(formatted, "⌘⇧D");
        } else {
            assert_eq!(formatted, "Cmd+Shift+D");
        }
    }

    #[test]
    fn dispatch_state_respects_active_id_and_suspension() {
        let state = HotkeyDispatchState::new();
        assert!(!state.should_trigger(42));
        state.set_active_ids(&[42, 99]);
        assert!(state.should_trigger(42));
        assert!(state.should_trigger(99));
        assert!(!state.should_trigger(7));
        state.set_suspended(true);
        assert!(!state.should_trigger(42));
        state.set_suspended(false);
        assert!(state.should_trigger(99));
        state.set_active_ids(&[]);
        assert!(!state.should_trigger(42));
    }
}
