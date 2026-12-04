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
    OpenSettings,
    Quit,
}

const MENU_TOGGLE_ID: &str = "jotray.tray.toggle";
const MENU_NEW_NOTE_ID: &str = "jotray.tray.new_note";
const MENU_ALWAYS_ON_TOP_ID: &str = "jotray.tray.always_on_top";
const MENU_SETTINGS_ID: &str = "jotray.tray.settings";
const MENU_QUIT_ID: &str = "jotray.tray.quit";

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
        let settings_item = MenuItem::with_id(MenuId::new(MENU_SETTINGS_ID), "设置…", true, None);
        let quit_item = MenuItem::with_id(MenuId::new(MENU_QUIT_ID), "退出 Jotray", true, None);

        let menu = Menu::new();
        menu.append(&toggle_item)
            .map_err(|error| anyhow!("无法添加托盘切换菜单项：{error}"))?;
        menu.append(&new_note_item)
            .map_err(|error| anyhow!("无法添加托盘新建笔记菜单项：{error}"))?;
        menu.append(&PredefinedMenuItem::separator())
            .map_err(|error| anyhow!("无法添加托盘分隔线：{error}"))?;
        menu.append(&always_on_top_item)
            .map_err(|error| anyhow!("无法添加托盘置顶菜单项：{error}"))?;
        menu.append(&settings_item)
            .map_err(|error| anyhow!("无法添加托盘设置菜单项：{error}"))?;
        menu.append(&PredefinedMenuItem::separator())
            .map_err(|error| anyhow!("无法添加托盘分隔线：{error}"))?;
        menu.append(&quit_item)
            .map_err(|error| anyhow!("无法添加托盘退出菜单项：{error}"))?;

        let icon = build_tray_icon()?;
        let builder = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip("Jotray")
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
        "显示 / 隐藏 Jotray".to_owned()
    } else {
        format!("显示 / 隐藏 Jotray ({trimmed})")
    }
}

/// Generate a crisp 32×32 monochrome template notepad icon (no external asset files required).
fn build_tray_icon() -> Result<Icon> {
    const SIZE: usize = 32;
    let mut rgba = vec![0_u8; SIZE * SIZE * 4];
    let mut set_px = |x: usize, y: usize, alpha: u8| {
        if x < SIZE && y < SIZE {
            let idx = (y * SIZE + x) * 4;
            rgba[idx] = 0;
            rgba[idx + 1] = 0;
            rgba[idx + 2] = 0;
            rgba[idx + 3] = alpha;
        }
    };

    // Rounded notepad frame: x in [5..=26], y in [4..=27], stroke thickness 2px.
    for y in 4..=27 {
        for x in 5..=26 {
            let corner = (x <= 6 || x >= 25) && (y <= 5 || y >= 26);
            if corner {
                continue;
            }
            let border = x <= 6 || x >= 25 || y <= 5 || y >= 26;
            if border {
                set_px(x, y, 255);
            }
        }
    }

    // Three horizontal note lines inside the frame.
    for &(line_y, end_x) in &[(11_usize, 21_usize), (16, 21), (21, 17)] {
        for x in 10..=end_x {
            set_px(x, line_y, 235);
            set_px(x, line_y + 1, 235);
        }
    }

    Icon::from_rgba(rgba, SIZE as u32, SIZE as u32)
        .map_err(|error| anyhow!("无法构建托盘图标：{error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tray_icon_builds_and_label_reflects_hotkey() -> Result<()> {
        let _icon = build_tray_icon()?;
        assert_eq!(toggle_menu_label(""), "显示 / 隐藏 Jotray");
        assert_eq!(toggle_menu_label("未设置"), "显示 / 隐藏 Jotray");
        assert_eq!(toggle_menu_label("⌘⇧D"), "显示 / 隐藏 Jotray (⌘⇧D)");
        Ok(())
    }
}
