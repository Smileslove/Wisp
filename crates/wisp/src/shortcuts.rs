//! Application commands shared by native key dispatch and the settings reference.

use winit::keyboard::{KeyCode, ModifiersState};
use wisp_ui::ShortcutView;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Command {
    Settings,
    Sidebar,
    Search,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    Find,
    Replace,
    NewNote,
    RenameNote,
    NewBlockAfter,
    NewBlockBefore,
    NewBlockAtEnd,
    NewBlockAtStart,
    SplitBlock,
    MergeBlockWithPrevious,
    ToggleBlockCollapse,
    ToggleMarkdownPreview,
    OpenLanguageMenu,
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
    PastePlain,
    DeleteLine,
    ToggleCase,
    ToggleComment,
    ToggleBlockComment,
    IndentLines,
    OutdentLines,
    MoveParagraphUp,
    MoveParagraphDown,
    SelectParagraphUp,
    SelectParagraphDown,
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
    (
        $(($command:ident, $key:ident, $primary:literal, $shift:literal, $alt:literal, $category:literal,
            $label:literal, $mac:literal, $other:literal)),* $(,)?;
        reference_only:
        $(($ref_category:literal, $ref_label:literal, $ref_mac:literal, $ref_other:literal)),* $(,)?
    ) => {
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
            },)*
            $(ShortcutView {
                category: $ref_category,
                label: $ref_label,
                keys: if cfg!(target_os = "macos") { $ref_mac } else { $ref_other },
            },)*
        ];
    };
}

// Keep categories contiguous (`界面` -> `笔记` -> `编辑` -> `块`) because
// `settings::draw_shortcuts` groups adjacent rows with the same category into one card.
bindings! {
    (Settings, Comma, true, false, false, "界面", "打开设置", "⌘,", "Ctrl+,"),
    (Sidebar, KeyB, true, false, false, "界面", "显示 / 隐藏侧栏", "⌘B", "Ctrl+B"),
    (Search, KeyF, true, true, false, "界面", "搜索全部笔记", "⌘⇧F", "Ctrl+Shift+F"),
    (ZoomIn, Equal, true, false, false, "界面", "放大界面", "⌘+", "Ctrl++"),
    (ZoomOut, Minus, true, false, false, "界面", "缩小界面", "⌘-", "Ctrl+-"),
    (ZoomReset, Digit0, true, false, false, "界面", "重置缩放", "⌘0", "Ctrl+0"),
    (Quit, KeyQ, true, false, false, "界面", "退出 Wisp", "⌘Q", "Ctrl+Q"),
    (NewNote, KeyN, true, false, false, "笔记", "新建笔记", "⌘N", "Ctrl+N"),
    (RenameNote, F2, false, false, false, "笔记", "重命名当前笔记", "F2", "F2"),
    (CloseTab, KeyW, true, false, false, "笔记", "关闭当前标签", "⌘W", "Ctrl+W"),
    (ReopenTab, KeyT, true, true, false, "笔记", "重新打开关闭的标签", "⌘⇧T", "Ctrl+Shift+T"),
    (Save, KeyS, true, false, false, "笔记", "立即保存", "⌘S", "Ctrl+S"),
    (Find, KeyF, true, false, false, "编辑", "块内查找", "⌘F", "Ctrl+F"),
    (Replace, KeyF, true, false, true, "编辑", "块内查找与替换", "⌘⌥F", "Ctrl+Alt+F"),
    (Undo, KeyZ, true, false, false, "编辑", "撤销", "⌘Z", "Ctrl+Z"),
    (Redo, KeyZ, true, true, false, "编辑", "重做", "⌘⇧Z", "Ctrl+Shift+Z"),
    (Redo, KeyY, true, false, false, "编辑", "重做（备用）", "⌘Y", "Ctrl+Y"),
    (SelectAll, KeyA, true, false, false, "编辑", "全选当前块 / 再按全选整篇笔记", "⌘A", "Ctrl+A"),
    (Copy, KeyC, true, false, false, "编辑", "复制", "⌘C", "Ctrl+C"),
    (Cut, KeyX, true, false, false, "编辑", "剪切", "⌘X", "Ctrl+X"),
    (Paste, KeyV, true, false, false, "编辑", "粘贴", "⌘V", "Ctrl+V"),
    (PastePlain, KeyV, true, true, false, "编辑", "纯文本粘贴", "⌘⇧V", "Ctrl+Shift+V"),
    (DeleteLine, KeyK, true, true, false, "编辑", "删除当前行", "⌘⇧K", "Ctrl+Shift+K"),
    (ToggleCase, KeyU, true, true, false, "编辑", "切换大小写", "⌘⇧U", "Ctrl+Shift+U"),
    (ToggleComment, Slash, true, false, false, "编辑", "切换行注释", "⌘/", "Ctrl+/"),
    (ToggleBlockComment, KeyA, false, true, true, "编辑", "切换块注释", "⇧⌥A", "Shift+Alt+A"),
    (IndentLines, BracketRight, true, false, false, "编辑", "增加行缩进", "⌘]", "Ctrl+]"),
    (OutdentLines, BracketLeft, true, false, false, "编辑", "减少行缩进", "⌘[", "Ctrl+["),
    (MoveParagraphUp, BracketLeft, false, false, true, "编辑", "跳到上一段", "⌥[", "Alt+["),
    (MoveParagraphDown, BracketRight, false, false, true, "编辑", "跳到下一段", "⌥]", "Alt+]"),
    (SelectParagraphUp, BracketLeft, false, true, true, "编辑", "向上按段扩选", "⇧⌥[", "Shift+Alt+["),
    (SelectParagraphDown, BracketRight, false, true, true, "编辑", "向下按段扩选", "⇧⌥]", "Shift+Alt+]"),
    (Format, KeyF, false, true, true, "编辑", "格式化选区 / 当前块", "⇧⌥F", "Shift+Alt+F"),
    (ToggleWordWrap, KeyZ, false, false, true, "编辑", "切换自动换行", "⌥Z", "Alt+Z"),
    (NewBlockAfter, Enter, true, false, false, "块", "在当前块下方新建块", "⌘↵", "Ctrl+Enter"),
    (NewBlockBefore, Enter, false, false, true, "块", "在当前块上方新建块", "⌥↵", "Alt+Enter"),
    (NewBlockAtEnd, Enter, true, true, false, "块", "在笔记末尾新建块", "⌘⇧↵", "Ctrl+Shift+Enter"),
    (NewBlockAtEnd, KeyN, true, true, false, "块", "在笔记末尾新建块（备用）", "⌘⇧N", "Ctrl+Shift+N"),
    (NewBlockAtStart, Enter, false, true, true, "块", "在笔记顶部新建块", "⌥⇧↵", "Alt+Shift+Enter"),
    (SplitBlock, Enter, true, false, true, "块", "在光标处切分块", "⌘⌥↵", "Ctrl+Alt+Enter"),
    (MergeBlockWithPrevious, KeyM, true, true, false, "块", "与上一块合并", "⌘⇧M", "Ctrl+Shift+M"),
    (ToggleBlockCollapse, Period, true, false, true, "块", "折叠 / 展开当前块", "⌥⌘.", "Ctrl+Alt+."),
    (ToggleMarkdownPreview, KeyE, true, false, false, "块", "切换 Markdown 预览 / 源码", "⌘E", "Ctrl+E"),
    (OpenLanguageMenu, KeyL, true, false, false, "块", "切换当前块语言", "⌘L", "Ctrl+L"),
    (DeleteBlock, Backspace, true, true, false, "块", "删除当前块", "⌘⇧⌫", "Ctrl+Shift+Backspace"),
    (MoveBlockUp, ArrowUp, true, false, true, "块", "上移当前块", "⌥⌘↑", "Ctrl+Alt+Up"),
    (MoveBlockDown, ArrowDown, true, false, true, "块", "下移当前块", "⌥⌘↓", "Ctrl+Alt+Down");
    reference_only:
    ("块", "跳到块首 / 上一块", "⌘↑", "Ctrl+Up"),
    ("块", "跳到块尾 / 下一块", "⌘↓", "Ctrl+Down"),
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
    if primary && !modifiers.alt_key() {
        match (key, modifiers.shift_key()) {
            (KeyCode::Equal, true) | (KeyCode::NumpadAdd, false) => return Some(Command::ZoomIn),
            (KeyCode::NumpadSubtract, false) => return Some(Command::ZoomOut),
            (KeyCode::Numpad0, false) => return Some(Command::ZoomReset),
            _ => {}
        }
    }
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
            Some(Command::NewBlockAtEnd)
        );
        assert_eq!(
            resolve(KeyCode::Enter, primary),
            Some(Command::NewBlockAfter)
        );
        assert_eq!(
            resolve(KeyCode::Enter, ModifiersState::ALT),
            Some(Command::NewBlockBefore)
        );
        assert_eq!(
            resolve(KeyCode::Enter, primary | ModifiersState::SHIFT),
            Some(Command::NewBlockAtEnd)
        );
        assert_eq!(
            resolve(KeyCode::Enter, ModifiersState::ALT | ModifiersState::SHIFT),
            Some(Command::NewBlockAtStart)
        );
        assert_eq!(
            resolve(KeyCode::Enter, primary | ModifiersState::ALT),
            Some(Command::SplitBlock)
        );
        assert_eq!(
            resolve(KeyCode::KeyM, primary | ModifiersState::SHIFT),
            Some(Command::MergeBlockWithPrevious)
        );
        assert_eq!(
            resolve(KeyCode::Period, primary | ModifiersState::ALT),
            Some(Command::ToggleBlockCollapse)
        );
        assert_eq!(
            resolve(KeyCode::KeyL, primary),
            Some(Command::OpenLanguageMenu)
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
        assert_eq!(resolve(KeyCode::Equal, primary), Some(Command::ZoomIn));
        assert_eq!(
            resolve(KeyCode::Equal, primary | ModifiersState::SHIFT),
            Some(Command::ZoomIn)
        );
        assert_eq!(resolve(KeyCode::NumpadAdd, primary), Some(Command::ZoomIn));
        assert_eq!(resolve(KeyCode::Minus, primary), Some(Command::ZoomOut));
        assert_eq!(
            resolve(KeyCode::NumpadSubtract, primary),
            Some(Command::ZoomOut)
        );
        assert_eq!(resolve(KeyCode::Digit0, primary), Some(Command::ZoomReset));
        assert_eq!(resolve(KeyCode::Numpad0, primary), Some(Command::ZoomReset));
        assert_eq!(
            resolve(KeyCode::Slash, primary),
            Some(Command::ToggleComment)
        );
        assert_eq!(
            resolve(KeyCode::BracketRight, primary),
            Some(Command::IndentLines)
        );
        assert_eq!(
            resolve(KeyCode::BracketLeft, primary),
            Some(Command::OutdentLines)
        );
    }

    #[test]
    fn shortcut_categories_are_contiguous_for_settings_cards() {
        let mut seen = std::collections::HashSet::new();
        let mut current = None;
        for shortcut in SHORTCUTS {
            if current != Some(shortcut.category) {
                assert!(
                    seen.insert(shortcut.category),
                    "shortcut category {:?} appears in multiple non-contiguous groups",
                    shortcut.category
                );
                current = Some(shortcut.category);
            }
        }
        assert!(SHORTCUTS.iter().any(|s| s.label.contains("跳到块首")));
        assert!(SHORTCUTS.iter().any(|s| s.label.contains("跳到块尾")));
    }
}
