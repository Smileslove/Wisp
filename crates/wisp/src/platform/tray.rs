//! System tray / macOS menu bar residency powered by `tray-icon`.

use anyhow::{anyhow, Result};
use std::sync::Arc;
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

/// Semantic action dispatched by the tray icon or its menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TrayAction {
    ToggleWindow,
    NewNote,
    ToggleAlwaysOnTop,
    CheckForUpdates,
    OpenSettings,
    Quit,
}

const MENU_TOGGLE_ID: &str = "wisp.tray.toggle";
const MENU_NEW_NOTE_ID: &str = "wisp.tray.new_note";
const MENU_ALWAYS_ON_TOP_ID: &str = "wisp.tray.always_on_top";
const MENU_CHECK_UPDATES_ID: &str = "wisp.tray.check_updates";
const MENU_SETTINGS_ID: &str = "wisp.tray.settings";
const MENU_QUIT_ID: &str = "wisp.tray.quit";

/// Owns the native tray icon and its menu handles for the lifetime of the app.
pub(crate) struct TrayController {
    _tray: TrayIcon,
    toggle_item: MenuItem,
    always_on_top_item: CheckMenuItem,
}

impl TrayController {
    /// Create the native tray / menu bar icon and install its event handlers.
    pub(crate) fn new<F>(hotkey_display: &str, always_on_top: bool, on_action: F) -> Result<Self>
    where
        F: Fn(TrayAction) + Send + Sync + Clone + 'static,
    {
        let toggle_item = MenuItem::with_id(
            MenuId::new(MENU_TOGGLE_ID),
            toggle_menu_label(hotkey_display),
            true,
            None,
        );
        let new_note_item =
            MenuItem::with_id(MenuId::new(MENU_NEW_NOTE_ID), "新建笔记", true, None);
        let always_on_top_item = CheckMenuItem::with_id(
            MenuId::new(MENU_ALWAYS_ON_TOP_ID),
            "始终置顶",
            true,
            always_on_top,
            None,
        );
        let check_updates_item =
            MenuItem::with_id(MenuId::new(MENU_CHECK_UPDATES_ID), "检查更新…", true, None);
        let settings_item = MenuItem::with_id(MenuId::new(MENU_SETTINGS_ID), "设置…", true, None);
        let quit_item = MenuItem::with_id(MenuId::new(MENU_QUIT_ID), "退出 Wisp", true, None);

        let menu = Menu::new();
        menu.append(&toggle_item)
            .map_err(|error| anyhow!("无法添加托盘切换菜单项：{error}"))?;
        menu.append(&new_note_item)
            .map_err(|error| anyhow!("无法添加托盘新建笔记菜单项：{error}"))?;
        menu.append(&PredefinedMenuItem::separator())
            .map_err(|error| anyhow!("无法添加托盘分隔线：{error}"))?;
        menu.append(&always_on_top_item)
            .map_err(|error| anyhow!("无法添加托盘置顶菜单项：{error}"))?;
        menu.append(&check_updates_item)
            .map_err(|error| anyhow!("无法添加托盘检查更新菜单项：{error}"))?;
        menu.append(&settings_item)
            .map_err(|error| anyhow!("无法添加托盘设置菜单项：{error}"))?;
        menu.append(&PredefinedMenuItem::separator())
            .map_err(|error| anyhow!("无法添加托盘分隔线：{error}"))?;
        menu.append(&quit_item)
            .map_err(|error| anyhow!("无法添加托盘退出菜单项：{error}"))?;

        let icon = build_tray_icon()?;
        let builder = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip("Wisp")
            .with_menu_on_left_click(cfg!(target_os = "macos"));

        #[cfg(target_os = "macos")]
        let builder = builder.with_icon_templated(icon);
        #[cfg(not(target_os = "macos"))]
        let builder = builder.with_icon(icon);

        let tray = builder
            .build()
            .map_err(|error| anyhow!("无法创建系统托盘图标：{error}"))?;

        let menu_callback = on_action.clone();
        MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
            let action = match event.id.0.as_str() {
                MENU_TOGGLE_ID => Some(TrayAction::ToggleWindow),
                MENU_NEW_NOTE_ID => Some(TrayAction::NewNote),
                MENU_ALWAYS_ON_TOP_ID => Some(TrayAction::ToggleAlwaysOnTop),
                MENU_CHECK_UPDATES_ID => Some(TrayAction::CheckForUpdates),
                MENU_SETTINGS_ID => Some(TrayAction::OpenSettings),
                MENU_QUIT_ID => Some(TrayAction::Quit),
                _ => None,
            };
            if let Some(action) = action {
                menu_callback(action);
            }
        })));

        if !cfg!(target_os = "macos") {
            TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
                if let TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                } = event
                {
                    on_action(TrayAction::ToggleWindow);
                }
            }));
        }

        Ok(Self {
            _tray: tray,
            toggle_item,
            always_on_top_item,
        })
    }

    /// Refresh the toggle menu item label when the user customizes the global hotkey.
    pub(crate) fn update_hotkey_label(&self, hotkey_display: &str) {
        self.toggle_item.set_text(toggle_menu_label(hotkey_display));
    }

    /// Keep the tray's always-on-top checkmark synchronized with settings.
    pub(crate) fn set_always_on_top_checked(&self, checked: bool) {
        self.always_on_top_item.set_checked(checked);
    }
}

fn toggle_menu_label(hotkey_display: &str) -> String {
    let trimmed = hotkey_display.trim();
    if trimmed.is_empty() || trimmed == "未设置" {
        "显示 / 隐藏 Wisp".to_owned()
    } else {
        format!("显示 / 隐藏 Wisp ({trimmed})")
    }
}

/// Generate a crisp 32×32 anti-aliased Wisp ribbon-"W" tray icon.
///
/// On macOS the icon is rendered as pure black alpha for `with_icon_templated` (macOS adapts it
/// automatically to light/dark menu bars). On Windows/Linux, a warm off-white stroke with a dark
/// halo outline ensures clear visibility on both dark and light taskbars.
fn build_tray_icon() -> Result<Icon> {
    const SIZE: usize = 32;
    const RADIUS: f32 = 1.85;
    const OUTLINE_RADIUS: f32 = 2.85;
    const AA: f32 = 0.85;
    const SEGMENTS: [((f32, f32), (f32, f32)); 4] = [
        ((4.8, 9.2), (10.4, 22.8)),
        ((10.4, 22.8), (16.0, 12.2)),
        ((16.0, 12.2), (21.6, 22.8)),
        ((21.6, 22.8), (27.2, 9.2)),
    ];

    let mut rgba = vec![0_u8; SIZE * SIZE * 4];
    for y in 0..SIZE {
        let py = y as f32 + 0.5;
        for x in 0..SIZE {
            let px = x as f32 + 0.5;
            let mut min_dist = f32::MAX;
            for &(a, b) in &SEGMENTS {
                let d = distance_to_segment(px, py, a.0, a.1, b.0, b.1);
                if d < min_dist {
                    min_dist = d;
                }
            }
            let idx = (y * SIZE + x) * 4;
            if cfg!(target_os = "macos") {
                let cov = smoothstep(RADIUS + AA, RADIUS - AA, min_dist);
                if cov > 0.0 {
                    rgba[idx + 3] = (cov * 255.0).round().clamp(0.0, 255.0) as u8;
                }
            } else {
                let outer = smoothstep(OUTLINE_RADIUS + AA, OUTLINE_RADIUS - AA, min_dist);
                if outer > 0.0 {
                    let inner = smoothstep(RADIUS + AA, RADIUS - AA, min_dist);
                    // Blend dark slate outline (#18181B) with crisp bright ivory/amber core (#F4F4F5).
                    let r = (24.0 + (244.0 - 24.0) * inner).round().clamp(0.0, 255.0) as u8;
                    let g = (24.0 + (244.0 - 24.0) * inner).round().clamp(0.0, 255.0) as u8;
                    let b = (27.0 + (245.0 - 27.0) * inner).round().clamp(0.0, 255.0) as u8;
                    let a = (outer * 255.0).round().clamp(0.0, 255.0) as u8;
                    rgba[idx] = r;
                    rgba[idx + 1] = g;
                    rgba[idx + 2] = b;
                    rgba[idx + 3] = a;
                }
            }
        }
    }

    Icon::from_rgba(rgba, SIZE as u32, SIZE as u32)
        .map_err(|error| anyhow!("无法构建托盘图标：{error}"))
}

fn distance_to_segment(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let abx = bx - ax;
    let aby = by - ay;
    let denom = abx * abx + aby * aby;
    let t = if denom > 1e-6 {
        (((px - ax) * abx + (py - ay) * aby) / denom).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let cx = ax + abx * t;
    let cy = ay + aby * t;
    (px - cx).hypot(py - cy)
}

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tray_icon_builds_and_label_reflects_hotkey() -> Result<()> {
        let _icon = build_tray_icon()?;
        assert_eq!(toggle_menu_label(""), "显示 / 隐藏 Wisp");
        assert_eq!(toggle_menu_label("未设置"), "显示 / 隐藏 Wisp");
        assert_eq!(toggle_menu_label("⌘⇧D"), "显示 / 隐藏 Wisp (⌘⇧D)");
        Ok(())
    }
}
