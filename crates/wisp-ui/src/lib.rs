//! Winc-derived desktop UI for Wisp's document/block quick-note model.
//!
//! Native lifecycle and domain mutation stay in the `wisp` executable. This
//! crate owns logical layout, Winc rendering, pointer hit testing, theme state,
//! and a small native-window wrapper.

#![warn(missing_docs)]

pub mod actions;
pub mod app_icon;
mod backend;
mod cache;
mod components;
pub mod geometry;
mod icons;
pub mod layout;
mod renderer;
mod state;
#[cfg(test)]
mod test_support;
mod theme;
pub mod view;
pub mod window;

pub use actions::{
    BlockTransformAction, CodecToolAction, CodecToolKind, DiffImageMode, DiffPane, DiffViewMode,
    HitTarget, JsonCodegenLang, JsonEscapeOp, JsonFormatStyle, JsonToolAction, JsonToolFocus,
    JsonToolMode, JwtToolAction, MarkdownTableMutation, RegexToolAction, RegexToolFocus,
    RegexToolMode, SettingsChoice, SettingsPage, TextCaseKind, TextDedupeKind, TextFilterKind,
    TextSortKind, TextToolAction, TextToolFocus, TimeToolAction, TimeToolMode, TodoAction,
    TodoBucket, TodoFilter, ToolKind, UiAction, UpdateAction, UpdateModalMode, UpdateStatusKind,
    UrlToolAction, UrlToolMode,
};
pub use app_icon::AppIconStyle;
pub use backend::{font_catalog, load_font_catalog, FontFamily, ImageView, UiRenderer};
pub use components::markdown::table::{
    export_markdown_table_html, is_cursor_in_markdown_table, markdown_fenced_code_inner_range,
    markdown_list_or_quote_enter, markdown_table_step, mutate_markdown_table,
    toggle_markdown_task_edit, toggle_markdown_task_line, MarkdownEditPlan, MarkdownTableStep,
};
pub use geometry::{HitRegion, Rect};
pub use layout::{Layout, ShellMetrics};
pub use state::{
    CursorKind, PendingTodoDelete, Preedit, ShellState, SidebarView, TodoInputState,
    TodoInputTarget,
};
pub use theme::{AppearanceMode, ThemeMode};
pub use view::{
    BlockView, CodecToolView, DiffImageCompareView, DiffImagePaneView, DiffPaneSelection,
    DiffRowKind, DiffRowView, DiffSummaryView, DocumentView, EditorOptions, EditorView,
    FolderDiffEntryView, FolderDiffStatus, FolderDiffSummaryView, IndentStyle, JsonToolView,
    JwtToolView, LineEnding, RegexHighlightView, RegexToolView, SearchResultView, SelectionView,
    ShortcutView, SyntaxLine, TextLines, TextPosition, TextToolView, TimeToolView, TodoBlockView,
    TodoItemView, TypographyOptions, UiModel, UpdateView, UrlToolView, WindowOptions,
};
pub use window::{
    configure_accessory_app, set_app_icon_style, set_direct_ime_insert_notifier,
    set_dock_icon_visible, take_pending_direct_ime_insert, take_pending_direct_ime_insert_for_key,
    Window,
};
