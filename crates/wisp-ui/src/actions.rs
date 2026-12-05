// SPDX-License-Identifier: Apache-2.0

//! Semantic actions emitted by shell hit testing.

use crate::{IndentStyle, LineEnding, ThemeMode};

/// Top-level page in the modal settings panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SettingsPage {
    /// Theme and shell appearance controls.
    #[default]
    Appearance,
    /// Editor typography and layout controls.
    Editor,
    /// Application-provided keyboard shortcut reference.
    Shortcuts,
}

impl SettingsPage {
    /// Localized page title used by the built-in settings chrome.
    pub const fn title(self) -> &'static str {
        match self {
            Self::Appearance => "外观",
            Self::Editor => "编辑器",
            Self::Shortcuts => "快捷键",
        }
    }
}

/// Select-style control that can own a settings popover.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SettingsChoice {
    /// Editor indentation convention.
    Indent,
    /// Editor body font family.
    EditorFont,
    /// Application interface font family.
    UiFont,
}

/// Built-in standalone developer tools hosted in the unified Tools workspace.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ToolKind {
    /// Side-by-side line and inline character text comparison.
    #[default]
    Diff,
    /// Dual-pane multi-step text cleaning, deduplication, sorting, and joining.
    Text,
    /// Dual-pane Base64 / URL / Unicode / JSON escape / Hex codec and Hash digests.
    Codec,
}

impl ToolKind {
    /// All built-in tools in sidebar display order.
    pub const fn all() -> &'static [Self] {
        &[Self::Diff, Self::Text, Self::Codec]
    }

    /// Primary localized display title.
    pub const fn title(self) -> &'static str {
        match self {
            Self::Diff => "文本对比",
            Self::Text => "文本处理",
            Self::Codec => "编解码 & 哈希",
        }
    }

    /// Short subtitle shown in the Tools sidebar directory.
    pub const fn subtitle(self) -> &'static str {
        match self {
            Self::Diff => "左右双栏行级与字符级 Diff",
            Self::Text => "去重、排序、清洗与 SQL / JSON 拼接",
            Self::Codec => "Base64、URL、Unicode、Hex 与 SHA 摘要",
        }
    }
}

/// Line sorting mode in the Text Workbench tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum TextSortKind {
    /// Keep original line order.
    #[default]
    None,
    /// Sort lines ascending (A -> Z).
    Asc,
    /// Sort lines descending (Z -> A).
    Desc,
    /// Reverse line order.
    Reverse,
}

/// Character case conversion mode in the Text Workbench tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum TextCaseKind {
    /// Leave original casing untouched.
    #[default]
    Original,
    /// Convert characters to uppercase.
    Upper,
    /// Convert characters to lowercase.
    Lower,
}

/// Output joining / formatting mode in the Text Workbench tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum TextJoinKind {
    /// Emit one item per line.
    #[default]
    Lines,
    /// Join items with `, `.
    Comma,
    /// Format items as SQL single-quoted list (`'a', 'b'`).
    SqlSingleQuote,
    /// Format items as a compact JSON string array.
    JsonArray,
}

/// Semantic actions inside the Text Workbench tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TextToolAction {
    /// Toggle trimming leading/trailing whitespace on each line.
    ToggleTrim,
    /// Toggle removing empty or whitespace-only lines.
    ToggleRemoveEmpty,
    /// Toggle deduplicating lines while preserving first-seen order.
    ToggleDedupe,
    /// Select line sorting mode.
    SetSort(TextSortKind),
    /// Select character case conversion mode.
    SetCase(TextCaseKind),
    /// Select output joining / formatting mode.
    SetJoin(TextJoinKind),
    /// Paste clipboard text into the input pane.
    PasteInput,
    /// Clear the input pane.
    ClearInput,
    /// Copy the processed output text to the clipboard.
    CopyOutput,
    /// Replace input with the processed output and reset options.
    ApplyOutputToInput,
    /// Reset all Text Workbench options to defaults.
    ResetOptions,
}

/// Algorithm selector for the Codec & Hash tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum CodecToolKind {
    /// Standard and URL-safe Base64 encoding/decoding.
    #[default]
    Base64,
    /// RFC 3986 percent-encoding / decoding.
    Url,
    /// Unicode `\uXXXX` escape / unescape.
    Unicode,
    /// JSON string literal escape / unescape.
    JsonEscape,
    /// Hexadecimal UTF-8 encoding / decoding.
    Hex,
    /// One-way MD5, SHA-1, SHA-256, and SHA-512 hash digests.
    Hash,
}

impl CodecToolKind {
    /// All supported algorithms in toolbar display order.
    pub const fn all() -> &'static [Self] {
        &[
            Self::Base64,
            Self::Url,
            Self::Unicode,
            Self::JsonEscape,
            Self::Hex,
            Self::Hash,
        ]
    }

    /// Short localized tab label.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Base64 => "Base64",
            Self::Url => "URL",
            Self::Unicode => "Unicode",
            Self::JsonEscape => "JSON转义",
            Self::Hex => "Hex",
            Self::Hash => "哈希摘要",
        }
    }
}

/// Semantic actions inside the Codec & Hash tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CodecToolAction {
    /// Switch active codec or hash algorithm.
    SelectKind(CodecToolKind),
    /// Switch between encode (`false`) and decode (`true`).
    SetDecode(bool),
    /// Move current output into input and flip encode/decode direction.
    Swap,
    /// Paste clipboard text into the input pane.
    PasteInput,
    /// Clear the input pane.
    ClearInput,
    /// Copy the output text (or all hashes) to the clipboard.
    CopyOutput,
    /// Copy one specific hash digest row (`0`=MD5, `1`=SHA-1, `2`=SHA-256, `3`=SHA-512).
    CopyHash(u8),
}

/// Active input side in the dual-pane Diff tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum DiffPane {
    /// Left (original) text pane.
    #[default]
    Left,
    /// Right (modified) text pane.
    Right,
}

/// Presentation layout for the Diff tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum DiffViewMode {
    /// Side-by-side split view with left/right panes.
    #[default]
    Split,
    /// Git-style unified single-column view with stacked `-` and `+` lines.
    Unified,
}

/// Context-aware transformation or workflow action executed on a specific block.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BlockTransformAction {
    /// Format the block using Wisp's built-in language formatter.
    Format,
    /// Compact JSON onto a single minified line.
    JsonMinify,
    /// Escape text as a JSON string literal's inner content.
    JsonEscape,
    /// Unescape a JSON-escaped string.
    JsonUnescape,
    /// Sort lines ascending (A -> Z).
    LinesSortAsc,
    /// Sort lines descending (Z -> A).
    LinesSortDesc,
    /// Remove duplicate lines preserving first-seen order.
    LinesDedupe,
    /// Remove empty and whitespace-only lines.
    LinesRemoveEmpty,
    /// Trim leading and trailing whitespace on every line.
    LinesTrim,
    /// Send the block's full text into the left Diff pane and open Diff.
    SendToDiffLeft,
    /// Send the block's full text into the right Diff pane and open Diff.
    SendToDiffRight,
}

/// Application or shell action associated with a hit region.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiAction {
    /// Open or close the modal settings panel.
    ToggleSettingsMenu,
    /// Close the modal settings panel.
    CloseSettings,
    /// Select one of the settings panel's three pages.
    SelectSettingsPage(SettingsPage),
    /// Focus the settings search field.
    FocusSettingsSearch,
    /// Clear the settings search query.
    ClearSettingsSearch,
    /// Open or close a select-style settings choice list.
    ToggleSettingsChoice(SettingsChoice),
    /// Enter keyboard recording mode for the customizable global toggle hotkey.
    StartRecordGlobalHotkey,
    /// Restore the platform default global toggle hotkey.
    ResetGlobalHotkey,
    /// Show or hide the complete sidebar island.
    ToggleSidebar,
    /// Create a new workspace document.
    NewDocument,
    /// Select a document by workspace document index.
    SelectDocument(usize),
    /// Select a block by index within the active document.
    SelectBlock(usize),
    /// Append a block to the active document.
    NewBlock,
    /// Delete a block by index within the active document.
    DeleteBlock(usize),
    /// Copy the full text of a block by index within the active document.
    CopyBlock(usize),
    /// Collapse or expand a block by index within the active document.
    ToggleCollapseBlock(usize),
    /// Move a block up by one position within the active document.
    MoveBlockUp(usize),
    /// Move a block down by one position within the active document.
    MoveBlockDown(usize),
    /// Begin inline renaming for a workspace document in the sidebar.
    StartRenameDocument(usize),
    /// Keep keyboard/IME focus on the active sidebar inline rename field.
    FocusRenameInput,
    /// Commit the active inline rename for a workspace document.
    CommitRenameDocument(usize),
    /// Request inline delete confirmation for a workspace document in the sidebar.
    RequestDeleteDocument(usize),
    /// Confirm permanent deletion of a workspace document.
    ConfirmDeleteDocument(usize),
    /// Cancel pending inline delete confirmation.
    CancelDeleteDocument,
    /// Switch between light and dark themes locally.
    ToggleTheme,
    /// Select an explicit light or dark theme from settings.
    SetTheme(ThemeMode),
    /// Switch the sidebar to its notes segment locally.
    ShowNotes,
    /// Switch the sidebar to its search segment locally.
    ShowSearch,
    /// Switch to the unified developer Tools workspace.
    ShowTools,
    /// Select a built-in tool inside the Tools workspace.
    SelectTool(ToolKind),
    /// Focus the left or right pane in the Diff tool.
    DiffFocusPane(DiffPane),
    /// Focus the left or right Diff pane and place the caret at `(line, column)`.
    DiffPosition {
        /// Target side in the Diff tool.
        pane: DiffPane,
        /// Zero-based logical line in that pane's editor.
        line: usize,
        /// Zero-based Unicode scalar column in that line.
        column: usize,
    },
    /// Paste clipboard text directly into the left or right Diff pane.
    DiffPastePane(DiffPane),
    /// Clear the left or right Diff pane.
    DiffClearPane(DiffPane),
    /// Swap left and right texts in the Diff tool.
    DiffSwap,
    /// Clear both panes in the Diff tool.
    DiffClearAll,
    /// Toggle showing only changed rows in the Diff tool.
    DiffToggleOnlyChanges,
    /// Toggle ignoring leading/trailing whitespace in the Diff tool.
    DiffToggleIgnoreWhitespace,
    /// Jump to the previous changed hunk in the Diff tool.
    DiffPrevHunk,
    /// Jump to the next changed hunk in the Diff tool.
    DiffNextHunk,
    /// Toggle between side-by-side (Split) and Git-style Unified diff layout.
    DiffToggleViewMode,
    /// Scroll the Diff viewport to a fractional vertical position (0..=1000 per-mille) from the overview ruler.
    DiffScrollToRatio(u16),
    /// Focus the editable left input pane of the active workbench tool (Text / Codec) at `(line, column)`.
    ToolInputPosition {
        /// Zero-based logical line in the tool's input editor.
        line: usize,
        /// Zero-based Unicode scalar column in that line.
        column: usize,
    },
    /// Execute an action inside the Text Workbench tool.
    TextTool(TextToolAction),
    /// Execute an action inside the Codec & Hash tool.
    CodecTool(CodecToolAction),
    /// Open the sidebar search segment and focus its query locally.
    FocusSearch,
    /// Clear the local search query.
    ClearSearch,
    /// Open or close the language status menu locally.
    ToggleLanguageMenu,
    /// Move keyboard and IME focus to the language menu search field.
    FocusLanguageSearch,
    /// Clear the language menu search query.
    ClearLanguageSearch,
    /// Open or close the line-ending status menu locally.
    ToggleLineEndingMenu,
    /// Open or close the indentation status menu locally.
    ToggleIndentMenu,
    /// Close the tab for a workspace document index.
    CloseDocument(usize),
    /// Reopen the most recently closed document tab.
    ReopenClosedDocument,
    /// Reopen all workspace documents as tabs.
    ShowAllDocuments,
    /// Move an open tab between workspace document indices.
    ///
    /// The application resolves both workspace indices to stable document IDs
    /// before changing the separate open-tab order. Workspace indices must
    /// remain valid while a pointer gesture is being handled.
    ReorderDocument {
        /// Workspace document index at drag start.
        from: usize,
        /// Workspace document index at the drop slot.
        to: usize,
    },
    /// Select an application-provided result by search-result list index.
    SelectSearchResult(usize),
    /// Set the active block's language selection.
    ///
    /// The `"auto"` hint enables automatic selection; every other hint selects
    /// that manual language.
    SetLanguage(&'static str),
    /// Set the active document's line-ending convention.
    SetLineEnding(LineEnding),
    /// Set the active document's indentation convention.
    SetIndent(IndentStyle),
    /// Set editor text size in logical pixels.
    SetEditorFontSize(u32),
    /// Set editor line-height multiplier in percent (120-250).
    SetEditorLineHeight(u32),
    /// Set the editor body font family; an empty family restores the default.
    SetEditorFontFamily(&'static str),
    /// Set the interface font family; an empty family restores the default.
    SetUiFontFamily(&'static str),
    /// Set interface text size in logical pixels.
    SetUiFontSize(u32),
    /// Show or hide editor line numbers and their gutter.
    SetLineNumbers(bool),
    /// Enable or disable soft word wrapping in the editor.
    SetWordWrap(bool),
    /// Enable or disable floating above other applications and fullscreen spaces.
    SetAlwaysOnTop(bool),
    /// Enable or disable moving the window to the cursor's display on popup.
    SetFollowCursorScreen(bool),
    /// Enable or disable automatic launch at OS login.
    SetLaunchAtLogin(bool),
    /// Place the editor selection in the active document.
    EditorPosition {
        /// Block index within the active document.
        block_index: usize,
        /// Zero-based logical line.
        line: usize,
        /// Zero-based Unicode-scalar column.
        column: usize,
    },
    /// Click or drag on the line-number gutter to select whole logical lines.
    EditorGutter {
        /// Block index within the active document.
        block_index: usize,
        /// Zero-based logical line.
        line: usize,
    },
    /// Cut the active selection or current line from the editor context menu.
    EditorCut,
    /// Copy the active selection or current line from the editor context menu.
    EditorCopy,
    /// Paste clipboard text from the editor context menu.
    EditorPaste,
    /// Select all text in the active block from the editor context menu.
    EditorSelectAll,
    /// Format the selection or active block from the editor context menu.
    EditorFormat,
    /// Focus the in-block find query input.
    FindFocusQuery,
    /// Focus the in-block replace input.
    FindFocusReplace,
    /// Jump to the next match in the active block.
    FindNext,
    /// Jump to the previous match in the active block.
    FindPrev,
    /// Toggle case sensitivity for in-block find and replace.
    FindToggleCase,
    /// Toggle visibility of the replace input row in the find bar.
    FindToggleReplace,
    /// Replace the currently selected match in the active block.
    FindReplaceOne,
    /// Replace all matches in the active block in one undoable batch.
    FindReplaceAll,
    /// Close the in-block find/replace bar.
    FindClose,
    /// Open or close the per-block context action menu (`···`) for a block.
    ToggleBlockActionMenu(usize),
    /// Execute one context-aware action on a specific block.
    RunBlockAction {
        /// Target block index within the active document.
        block_index: usize,
        /// Action to execute on the target block.
        action: BlockTransformAction,
    },
    /// Copy the virtual inline result annotation (e.g. Math Block answer) on a line.
    CopyLineAnnotation {
        /// Block index within the active document.
        block_index: usize,
        /// Zero-based logical line index.
        line: usize,
    },
}

/// Compatibility name for existing shell integrations.
pub type HitTarget = UiAction;
