// SPDX-License-Identifier: Apache-2.0

//! Read-only application model consumed by the UI.
//!
//! These borrowed views deliberately contain no Jotray domain types. The
//! executable owns persistence, editing, tab state, and search; `jotray-ui`
//! only asks for the small slices needed by the current frame.

use std::borrow::Cow;

/// Zero-based text position measured in Unicode scalar values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct TextPosition {
    /// Zero-based logical line.
    pub line: usize,
    /// Zero-based Unicode-scalar column.
    pub column: usize,
}

impl TextPosition {
    /// Construct a text position.
    pub const fn new(line: usize, column: usize) -> Self {
        Self { line, column }
    }
}

/// Editor selection in logical line/Unicode-scalar coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct SelectionView {
    /// Anchor end of the selection.
    pub start: TextPosition,
    /// Moving/caret end of the selection.
    pub end: TextPosition,
}

impl SelectionView {
    /// Construct a selection with explicit ends.
    pub const fn new(start: TextPosition, end: TextPosition) -> Self {
        Self { start, end }
    }

    /// Construct a collapsed selection.
    pub const fn cursor(position: TextPosition) -> Self {
        Self {
            start: position,
            end: position,
        }
    }

    /// Whether the selection is collapsed.
    pub const fn is_cursor(self) -> bool {
        self.start.line == self.end.line && self.start.column == self.end.column
    }

    /// Return ordered `(start, end)` positions.
    pub fn range(self) -> (TextPosition, TextPosition) {
        if self.start <= self.end {
            (self.start, self.end)
        } else {
            (self.end, self.start)
        }
    }
}

/// Borrowed logical lines for the active editor.
pub trait TextLines {
    /// Logical line count, including a trailing empty line after a final line
    /// ending. Implementations must return at least one line.
    fn line_count(&self) -> usize;

    /// Return one line without its trailing LF or CRLF. Column positions in the
    /// returned text are Unicode scalar indices.
    fn line(&self, index: usize) -> Option<Cow<'_, str>>;
}

/// One workspace document row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DocumentView<'a> {
    /// Stable document ID.
    pub id: &'a str,
    /// User-visible title.
    pub name: &'a str,
    /// Number of stored blocks.
    pub block_count: usize,
    /// Selected block index, even when the document has no open tab.
    pub current_block_index: usize,
    /// Whether the document has unsaved edits.
    pub dirty: bool,
}

/// One stored block. Active editor text is supplied separately by
/// [`EditorView`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BlockView<'a> {
    /// Stable block ID.
    pub id: &'a str,
    /// Canonical language hint.
    pub language: &'a str,
    /// Last synchronized core text. It may still be unsaved; active in-memory
    /// text comes from [`EditorView`].
    pub stored_text: &'a str,
    /// Monotonic stored-block display/content revision.
    ///
    /// Implementations must increment this when text, language, or other
    /// rendered block metadata changes while keeping `id` stable.
    pub revision: u64,
}

/// Active in-memory editor state.
#[derive(Clone, Copy)]
pub struct EditorView<'a> {
    /// Active text, exposed line-by-line to avoid whole-buffer clones.
    pub text: &'a dyn TextLines,
    /// Active selection/caret.
    pub selection: SelectionView,
    /// Monotonic active-editor display/content revision.
    ///
    /// Implementations must increment this for any change that can affect the
    /// editor's rendered line content while keeping the active block ID stable.
    pub revision: u64,
}

/// Document line-ending convention shown in the status bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum LineEnding {
    /// Unix line feeds.
    #[default]
    Lf,
    /// Windows carriage-return/line-feed pairs.
    CrLf,
}

impl LineEnding {
    /// Compact status-bar label.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Lf => "LF",
            Self::CrLf => "CRLF",
        }
    }
}

/// Indentation convention shown in the status bar and used for tab layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IndentStyle {
    /// Literal tabs, rendered at four visual columns.
    Tabs,
    /// Spaces per indentation level.
    Spaces(u8),
}

impl IndentStyle {
    /// Visual columns occupied by a tab character.
    pub const fn columns(self) -> usize {
        match self {
            Self::Tabs => 4,
            Self::Spaces(0) => 1,
            Self::Spaces(columns) => columns as usize,
        }
    }
}

impl Default for IndentStyle {
    fn default() -> Self {
        Self::Spaces(4)
    }
}

/// Active editor rendering options.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct EditorOptions {
    /// Line-ending convention.
    pub line_ending: LineEnding,
    /// Indentation convention.
    pub indent: IndentStyle,
}

/// One application-provided search match.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SearchResultView<'a> {
    /// Workspace document index containing the match.
    pub document_index: usize,
    /// Block index within the document.
    pub block_index: usize,
    /// Zero-based line index.
    pub line: usize,
    /// Zero-based Unicode-scalar column.
    pub column: usize,
    /// Short result preview.
    pub preview: &'a str,
}

/// Object-safe read-only UI projection implemented by the executable.
///
/// Document and block IDs remain stable for their lifetime. Corresponding
/// revisions must increase whenever a cached display projection becomes stale.
pub trait UiModel {
    /// Workspace display name.
    fn workspace_name(&self) -> &str;
    /// Total stored document count.
    fn document_count(&self) -> usize;
    /// Borrow one stored document by workspace index.
    fn document(&self, index: usize) -> Option<DocumentView<'_>>;
    /// Borrow one stored block by workspace document/block indices.
    fn block(&self, document: usize, block: usize) -> Option<BlockView<'_>>;
    /// Selected workspace document, even if all tabs are closed.
    fn active_document_index(&self) -> Option<usize>;
    /// Number of open tabs.
    fn open_tab_count(&self) -> usize;
    /// Resolve a tab slot to its stable workspace document index.
    fn open_tab_document(&self, tab: usize) -> Option<usize>;
    /// Active editor when an open document/block is editable.
    fn active_editor(&self) -> Option<EditorView<'_>>;
    /// Active editor rendering options.
    fn options(&self) -> EditorOptions;
    /// Number of search results for the shell's current query.
    fn search_result_count(&self) -> usize;
    /// Borrow one search result by result-list index.
    fn search_result(&self, index: usize) -> Option<SearchResultView<'_>>;
}
