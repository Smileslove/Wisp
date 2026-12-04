//! Application commands shared by native key dispatch and the settings reference.

use jotray_ui::ShortcutView;
use winit::keyboard::{KeyCode, ModifiersState};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Command {
    Palette,
    Settings,
    Sidebar,
    Search,
    Find,
    Replace,
    NewNote,
    RenameNote,
    NewBlock,
    DeleteBlock,
    MoveBlockUp,
    MoveBlockDown,
    CloseTab,
    ReopenTab,
    Save,
    Undo,
    Redo,
    SelectAll,
    Copy,
    Cut,
    Paste,
    DeleteLine,
    Format,
    ToggleWordWrap,
    Quit,
}

struct Binding {
    command: Command,
    key: KeyCode,
    primary: bool,
    shift: bool,
    alt: bool,
}

// One declaration generates both dispatch bindings and the visible reference.
// These are application shortcuts, not OS-wide hotkeys.
macro_rules! bindings {
    ($(($command:ident, $key:ident, $primary:literal, $shift:literal, $alt:literal, $category:literal,
        $label:literal, $mac:literal, $other:literal)),* $(,)?) => {
        const BINDINGS: &[Binding] = &[
            $(Binding {
                command: Command::$command,
                key: KeyCode::$key,
                primary: $primary,
                shift: $shift,
                alt: $alt,
            }),*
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
    (Palette, KeyK, true, false, false, "界面", "打开命令面板", "⌘K", "Ctrl+K"),
    (Palette, KeyP, true, true, false, "界面", "打开命令面板（备用）", "⌘⇧P", "Ctrl+Shift+P"),
    (Settings, Comma, true, false, false, "界面", "打开设置", "⌘,", "Ctrl+,"),
    (Sidebar, KeyB, true, false, false, "界面", "显示 / 隐藏侧栏", "⌘B", "Ctrl+B"),
    (Search, KeyF, true, true, false, "界面", "搜索全部笔记", "⌘⇧F", "Ctrl+Shift+F"),
    (Find, KeyF, true, false, false, "编辑", "块内查找", "⌘F", "Ctrl+F"),
    (Replace, KeyF, true, false, true, "编辑", "块内查找与替换", "⌘⌥F", "Ctrl+Alt+F"),
    (NewNote, KeyN, true, false, false, "笔记", "新建笔记", "⌘N", "Ctrl+N"),
    (RenameNote, F2, false, false, false, "笔记", "重命名当前笔记", "F2", "F2"),
    (NewBlock, KeyN, true, true, false, "笔记", "新建块", "⌘⇧N", "Ctrl+Shift+N"),
    (DeleteBlock, Backspace, true, true, false, "笔记", "删除当前块", "⌘⇧⌫", "Ctrl+Shift+Backspace"),
    (MoveBlockUp, ArrowUp, true, false, true, "笔记", "上移当前块", "⌥⌘↑", "Ctrl+Alt+Up"),
    (MoveBlockDown, ArrowDown, true, false, true, "笔记", "下移当前块", "⌥⌘↓", "Ctrl+Alt+Down"),
    (CloseTab, KeyW, true, false, false, "笔记", "关闭当前标签", "⌘W", "Ctrl+W"),
    (ReopenTab, KeyT, true, true, false, "笔记", "重新打开关闭的标签", "⌘⇧T", "Ctrl+Shift+T"),
    (Save, KeyS, true, false, false, "笔记", "立即保存", "⌘S", "Ctrl+S"),
    (Undo, KeyZ, true, false, false, "编辑", "撤销", "⌘Z", "Ctrl+Z"),
    (Redo, KeyZ, true, true, false, "编辑", "重做", "⌘⇧Z", "Ctrl+Shift+Z"),
    (Redo, KeyY, true, false, false, "编辑", "重做（备用）", "⌘Y", "Ctrl+Y"),
    (SelectAll, KeyA, true, false, false, "编辑", "全选", "⌘A", "Ctrl+A"),
    (Copy, KeyC, true, false, false, "编辑", "复制", "⌘C", "Ctrl+C"),
    (Cut, KeyX, true, false, false, "编辑", "剪切", "⌘X", "Ctrl+X"),
    (Paste, KeyV, true, false, false, "编辑", "粘贴", "⌘V", "Ctrl+V"),
    (DeleteLine, KeyK, true, true, false, "编辑", "删除当前行", "⌘⇧K", "Ctrl+Shift+K"),
    (Format, KeyF, false, true, true, "编辑", "格式化选区 / 当前块", "⇧⌥F", "Shift+Alt+F"),
    (ToggleWordWrap, KeyZ, false, false, true, "编辑", "切换自动换行", "⌥Z", "Alt+Z"),
    (Quit, KeyQ, true, false, false, "界面", "退出 Jotray", "⌘Q", "Ctrl+Q"),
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
    if extra_primary {
        return None;
    }
    let primary = primary_pressed(modifiers);
    BINDINGS
        .iter()
        .find(|binding| {
            binding.key == key
                && binding.primary == primary
                && binding.shift == modifiers.shift_key()
                && binding.alt == modifiers.alt_key()
        })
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
            resolve(KeyCode::KeyF, ModifiersState::SHIFT | ModifiersState::ALT),
            Some(Command::Format)
        );
        assert_eq!(
            resolve(
                KeyCode::KeyF,
                primary | ModifiersState::SHIFT | ModifiersState::ALT
            ),
            None
        );
        assert_eq!(
            resolve(KeyCode::KeyW, primary | ModifiersState::SHIFT),
            None
        );
    }
}
