//! Application commands shared by native key dispatch and the settings reference.

use jotray_ui::ShortcutView;
use winit::keyboard::{KeyCode, ModifiersState};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Command {
    Settings,
    Sidebar,
    Search,
    NewNote,
    NewBlock,
    CloseTab,
    ReopenTab,
    Save,
    Undo,
    Redo,
    SelectAll,
    Copy,
    Cut,
    Paste,
}

struct Binding {
    command: Command,
    key: KeyCode,
    shift: bool,
}

// One declaration generates both dispatch bindings and the visible reference.
// These are application shortcuts, not OS-wide hotkeys.
macro_rules! bindings {
    ($(($command:ident, $key:ident, $shift:literal, $category:literal,
        $label:literal, $mac:literal, $other:literal)),* $(,)?) => {
        const BINDINGS: &[Binding] = &[
            $(Binding { command: Command::$command, key: KeyCode::$key, shift: $shift }),*
        ];
        pub(crate) const SHORTCUTS: &[ShortcutView<'static>] = &[
            $(ShortcutView {
                category: $category,
                label: $label,
                keys: if cfg!(target_os = "macos") { $mac } else { $other },
            }),*
        ];
    };
}

bindings! {
    (Settings, Comma, false, "界面", "打开设置", "⌘,", "Ctrl+,"),
    (Sidebar, KeyB, false, "界面", "显示 / 隐藏侧栏", "⌘B", "Ctrl+B"),
    (Search, KeyF, false, "界面", "搜索全部笔记", "⌘F", "Ctrl+F"),
    (NewNote, KeyN, false, "笔记", "新建笔记", "⌘N", "Ctrl+N"),
    (NewBlock, KeyN, true, "笔记", "新建块", "⌘⇧N", "Ctrl+Shift+N"),
    (CloseTab, KeyW, false, "笔记", "关闭当前标签", "⌘W", "Ctrl+W"),
    (ReopenTab, KeyT, true, "笔记", "重新打开关闭的标签", "⌘⇧T", "Ctrl+Shift+T"),
    (Save, KeyS, false, "笔记", "立即保存", "⌘S", "Ctrl+S"),
    (Undo, KeyZ, false, "编辑", "撤销", "⌘Z", "Ctrl+Z"),
    (Redo, KeyZ, true, "编辑", "重做", "⌘⇧Z", "Ctrl+Shift+Z"),
    (Redo, KeyY, false, "编辑", "重做（备用）", "⌘Y", "Ctrl+Y"),
    (SelectAll, KeyA, false, "编辑", "全选", "⌘A", "Ctrl+A"),
    (Copy, KeyC, false, "编辑", "复制", "⌘C", "Ctrl+C"),
    (Cut, KeyX, false, "编辑", "剪切", "⌘X", "Ctrl+X"),
    (Paste, KeyV, false, "编辑", "粘贴", "⌘V", "Ctrl+V"),
}

pub(crate) fn primary_pressed(modifiers: ModifiersState) -> bool {
    if cfg!(target_os = "macos") {
        modifiers.super_key()
    } else {
        modifiers.control_key()
    }
}

pub(crate) fn resolve(key: KeyCode, modifiers: ModifiersState) -> Option<Command> {
    let extra_primary = if cfg!(target_os = "macos") {
        modifiers.control_key()
    } else {
        modifiers.super_key()
    };
    if !primary_pressed(modifiers) || modifiers.alt_key() || extra_primary {
        return None;
    }
    BINDINGS
        .iter()
        .find(|binding| binding.key == key && binding.shift == modifiers.shift_key())
        .map(|binding| binding.command)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_modifier_matching_keeps_shortcuts_distinct() {
        let primary = if cfg!(target_os = "macos") {
            ModifiersState::SUPER
        } else {
            ModifiersState::CONTROL
        };
        assert_eq!(resolve(KeyCode::KeyN, primary), Some(Command::NewNote));
        assert_eq!(
            resolve(KeyCode::KeyN, primary | ModifiersState::SHIFT),
            Some(Command::NewBlock)
        );
        assert_eq!(resolve(KeyCode::Comma, primary), Some(Command::Settings));
        assert_eq!(resolve(KeyCode::Comma, ModifiersState::empty()), None);
        assert_eq!(resolve(KeyCode::KeyN, primary | ModifiersState::ALT), None);
        assert_eq!(
            resolve(KeyCode::KeyW, primary | ModifiersState::SHIFT),
            None
        );
    }
}
