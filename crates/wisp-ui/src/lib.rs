//! Winc-derived desktop UI for Wisp's document/block quick-note model.
//!
//! Native lifecycle and domain mutation stay in the `wisp` executable. This
//! crate owns logical layout, Winc rendering, pointer hit testing, theme state,
//! and a small native-window wrapper.

#![warn(missing_docs)]

pub mod actions;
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
    BlockTransformAction, CodecToolAction, CodecToolKind, DiffPane, DiffViewMode, HitTarget,
    SettingsChoice, SettingsPage, TextCaseKind, TextJoinKind, TextSortKind, TextToolAction,
    ToolKind, UiAction,
};
pub use backend::{font_catalog, load_font_catalog, FontFamily, ImageView, UiRenderer};
pub use geometry::{HitRegion, Rect};
pub use layout::{Layout, ShellMetrics};
pub use state::{CursorKind, Preedit, ShellState, SidebarView};
pub use theme::ThemeMode;
pub use view::{
    BlockView, CodecToolView, DiffPaneSelection, DiffRowKind, DiffRowView, DiffSummaryView,
    DocumentView, EditorOptions, EditorView, IndentStyle, LineEnding, SearchResultView,
    SelectionView, ShortcutView, SyntaxLine, TextLines, TextPosition, TextToolView,
    TypographyOptions, UiModel, WindowOptions,
};
pub use window::{configure_accessory_app, Window};
