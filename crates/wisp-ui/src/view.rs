// SPDX-License-Identifier: GPL-3.0-or-later

//! Read-only application model consumed by the UI.
//!
//! These borrowed views deliberately contain no Wisp domain types. The
//! executable owns persistence, editing, tab state, and search; `wisp-ui`
//! only asks for the small slices needed by the current frame.

use std::borrow::Cow;

/// A logical line prepared for bounded syntax-state scanning.
///
/// Very long lines are represented without materializing their text. WinC's
/// lexer deliberately preserves the incoming state for such lines, so the UI
/// only needs to know that the limit was exceeded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SyntaxLine<'a> {
    /// The complete line, without a trailing LF or CRLF.
    Complete(Cow<'a, str>),
    /// The complete line contains more than the requested character limit.
    TooLong,
}

impl<'a> SyntaxLine<'a> {
    /// Classify an already materialized line against a Unicode-scalar limit.
    pub fn bounded(text: Cow<'a, str>, max_chars: usize) -> Self {
        if text.chars().nth(max_chars).is_some() {
            Self::TooLong
        } else {
            Self::Complete(text)
        }
    }
}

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

    /// Return a line for syntax-state scanning without requiring implementations
    /// to allocate text beyond `max_chars` Unicode scalar values.
    ///
    /// The default is suitable for small/in-memory adapters. Rope-backed or
    /// virtual text stores should override this method so [`SyntaxLine::TooLong`]
    /// can be returned before the full line is copied.
    fn syntax_line(&self, index: usize, max_chars: usize) -> Option<SyntaxLine<'_>> {
        self.line(index)
            .map(|line| SyntaxLine::bounded(line, max_chars))
    }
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
    /// Whether this document tab is pinned to the left of the tab strip.
    pub pinned: bool,
}

/// One stored block. Active editor text is supplied separately by
/// [`EditorView`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BlockView<'a> {
    /// Stable block ID.
    pub id: &'a str,
    /// Effective language hint currently used for syntax highlighting.
    ///
    /// In automatic mode this is the application-provided detection result,
    /// not necessarily the language hint persisted by the domain model.
    pub language: &'a str,
    /// Whether the block is using automatic rather than manual language selection.
    pub language_auto: bool,
    /// Last synchronized core text. It may still be unsaved; active in-memory
    /// text comes from [`EditorView`].
    pub stored_text: &'a str,
    /// Monotonic stored-block display/content revision.
    ///
    /// Implementations must increment this when text or other rendered block
    /// metadata changes while keeping `id` stable. The line-visual cache also
    /// keys directly on the effective [`Self::language`].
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

/// Floating window behavior options projected to the settings panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct WindowOptions {
    /// Whether the window floats above other applications and fullscreen spaces.
    pub always_on_top: bool,
    /// Whether showing the window follows the display containing the mouse cursor.
    pub follow_cursor_screen: bool,
    /// Whether Wisp launches automatically at OS login.
    pub launch_at_login: bool,
    /// Whether Wisp shows an application icon in the macOS Dock.
    pub show_dock_icon: bool,
    /// Selected runtime application icon style.
    pub app_icon: crate::AppIconStyle,
    /// Whether Wisp automatically checks for updates in the background.
    pub auto_check_updates: bool,
}

impl Default for WindowOptions {
    fn default() -> Self {
        Self {
            always_on_top: false,
            follow_cursor_screen: true,
            launch_at_login: false,
            show_dock_icon: false,
            app_icon: crate::AppIconStyle::Default,
            auto_check_updates: true,
        }
    }
}

/// Read-only projection of updater state and What's New modal content.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct UpdateView<'a> {
    /// Whether the update / What's New modal is currently visible.
    pub modal_open: bool,
    /// Active modal mode (Update center vs. What's New).
    pub modal_mode: crate::UpdateModalMode,
    /// Currently running application version string (e.g. `"0.2.1"`).
    pub current_version: &'a str,
    /// High-level updater lifecycle state.
    pub status: crate::UpdateStatusKind,
    /// Available or staged target version string, if any.
    pub latest_version: Option<&'a str>,
    /// Short human-readable status / error message shown in the modal.
    pub status_message: &'a str,
    /// Formatted release-note lines shown in the modal body.
    pub notes_lines: &'a [String],
    /// Bytes downloaded so far during `UpdateStatusKind::Downloading`.
    pub downloaded_bytes: u64,
    /// Expected archive byte size, when known.
    pub total_bytes: Option<u64>,
    /// Whether an archive asset is available for in-app download on this platform.
    pub can_download: bool,
    /// Whether the status bar should show a subtle update badge.
    pub show_status_badge: bool,
}

/// Active editor rendering options.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct EditorOptions {
    /// Line-ending convention.
    pub line_ending: LineEnding,
    /// Indentation convention.
    pub indent: IndentStyle,
    /// Editor text size in logical pixels.
    pub font_size: u32,
    /// Editor line-height multiplier in percent (120-250; default 170 = 1.7x).
    pub line_height_percent: u32,
    /// Whether line numbers and the complete number gutter are visible.
    pub show_line_numbers: bool,
    /// Whether long lines soft-wrap to the editor viewport width.
    pub word_wrap: bool,
    /// Whether color literals show an inline color swatch bar.
    pub show_color_swatches: bool,
    /// Whether Markdown blocks default to live preview editing mode.
    pub markdown_live_preview: bool,
    /// Whether leading and trailing whitespace markers are drawn.
    pub show_boundary_whitespace: bool,
    /// Whether invisible Unicode/ASCII control characters are highlighted.
    /// Highlight invisible control characters (ZWSP, BOM, NBSP, etc.).
    pub show_control_characters: bool,
    /// Colorize nested bracket pairs by nesting depth.
    pub rainbow_brackets: bool,
    /// Whether the editor caret blinks while focused.
    pub caret_blink: bool,
}

impl Default for EditorOptions {
    fn default() -> Self {
        Self {
            line_ending: LineEnding::default(),
            indent: IndentStyle::default(),
            font_size: 14,
            line_height_percent: crate::layout::DEFAULT_LINE_HEIGHT_PERCENT,
            show_line_numbers: true,
            word_wrap: true,
            show_color_swatches: true,
            markdown_live_preview: true,
            show_boundary_whitespace: false,
            show_control_characters: false,
            rainbow_brackets: true,
            caret_blink: true,
        }
    }
}

impl EditorOptions {
    /// Font size clamped to the range exposed by the settings panel.
    pub fn clamped_font_size(self) -> u32 {
        self.font_size.clamp(10, 32)
    }

    /// Line-height multiplier in percent clamped to the range exposed by the settings panel.
    pub fn clamped_line_height_percent(self) -> u32 {
        self.line_height_percent.clamp(
            crate::layout::MIN_LINE_HEIGHT_PERCENT,
            crate::layout::MAX_LINE_HEIGHT_PERCENT,
        )
    }

    /// Line-height multiplier ratio derived from [`Self::clamped_line_height_percent`].
    pub fn line_height_ratio(self) -> f32 {
        self.clamped_line_height_percent() as f32 / 100.0
    }
}

/// Font families and interface size selected by the application.
///
/// Empty family names preserve Wisp's platform defaults. The renderer owns
/// family resolution while layout consumes only the clamped interface size.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TypographyOptions<'a> {
    /// Editor font family, or an empty string for the platform default.
    pub editor_font_family: &'a str,
    /// Shell/interface font family, or an empty string for the WinC default.
    pub ui_font_family: &'a str,
    /// Shell/interface font size in logical pixels.
    pub ui_font_size: u32,
}

impl Default for TypographyOptions<'_> {
    fn default() -> Self {
        Self {
            editor_font_family: "",
            ui_font_family: "",
            ui_font_size: 14,
        }
    }
}

impl TypographyOptions<'_> {
    /// Return the interface size supported by the shell layout.
    pub fn clamped_ui_font_size(self) -> u32 {
        self.ui_font_size.clamp(10, 24)
    }
}

/// One application-provided row on the keyboard-shortcut settings page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShortcutView<'a> {
    /// Group heading, such as “编辑” or “窗口”.
    pub category: &'a str,
    /// User-facing command label.
    pub label: &'a str,
    /// Preformatted platform-aware key sequence.
    pub keys: &'a str,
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

/// Classification of one aligned side-by-side row in the Diff tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffRowKind {
    /// Identical line on both sides.
    Equal,
    /// Line present only on the right side.
    Added,
    /// Line present only on the left side.
    Removed,
    /// Paired modified line with optional inline character highlight spans.
    Modified,
    /// Folded banner representing hidden unchanged context lines.
    Collapsed,
}

/// Read-only projection of one side-by-side Diff row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiffRowView<'a> {
    /// 1-based line number on the left side, if present.
    pub left_line: Option<usize>,
    /// 1-based line number on the right side, if present.
    pub right_line: Option<usize>,
    /// Text displayed on the left side.
    pub left_text: &'a str,
    /// Text displayed on the right side.
    pub right_text: &'a str,
    /// Row diff classification.
    pub kind: DiffRowKind,
    /// Character ranges highlighted as changed on the left side.
    pub left_highlights: &'a [(usize, usize)],
    /// Character ranges highlighted as changed on the right side.
    pub right_highlights: &'a [(usize, usize)],
    /// Stable fold identifier when `kind == DiffRowKind::Collapsed`.
    pub collapsed_id: Option<usize>,
}

/// Summary statistics and active option flags for the Diff tool header.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DiffSummaryView {
    /// Count of added-only rows.
    pub added: usize,
    /// Count of removed-only rows.
    pub removed: usize,
    /// Count of paired modified rows.
    pub modified: usize,
    /// Total lines in the left input.
    pub left_lines: usize,
    /// Total lines in the right input.
    pub right_lines: usize,
    /// Number of contiguous diff hunks available for navigation.
    pub hunk_count: usize,
    /// Zero-based index of the currently focused diff hunk, if any.
    pub active_hunk: Option<usize>,
    /// Whether leading/trailing whitespace is ignored.
    pub ignore_whitespace: bool,
    /// Whether unchanged rows are hidden.
    pub only_changes: bool,
}

/// Status of one relative path entry in a folder diff.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FolderDiffStatus {
    /// Exists only in the left directory.
    OnlyLeft,
    /// Exists only in the right directory.
    OnlyRight,
    /// Exists in both directories with different content.
    Modified,
    /// Identical in both directories.
    Equal,
}

/// Read-only projection of one folder diff entry row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FolderDiffEntryView<'a> {
    /// Original index inside the folder diff result (used for drill-down).
    pub index: usize,
    /// Relative path using `/` separators.
    pub relative_path: &'a str,
    /// Comparison status.
    pub status: FolderDiffStatus,
    /// Left file size in bytes, if present.
    pub left_size: Option<u64>,
    /// Right file size in bytes, if present.
    pub right_size: Option<u64>,
}

/// Read-only summary of an active folder comparison in the Diff tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FolderDiffSummaryView<'a> {
    /// Display name of the left root directory.
    pub left_root: &'a str,
    /// Display name of the right root directory.
    pub right_root: &'a str,
    /// Number of entries present only in the left directory.
    pub only_left: usize,
    /// Number of entries present only in the right directory.
    pub only_right: usize,
    /// Number of modified entries present in both directories.
    pub modified: usize,
    /// Number of identical entries.
    pub equal: usize,
    /// Total entries available.
    pub entry_count: usize,
    /// Whether scanning stopped at the safety cap.
    pub truncated: bool,
}

/// Read-only projection of one decoded image pane in the Diff tool.
#[derive(Debug, Clone, Copy)]
pub struct DiffImagePaneView<'a> {
    /// Original image width in pixels.
    pub orig_width: u32,
    /// Original image height in pixels.
    pub orig_height: u32,
    /// Buffer width in pixels stored in `rgba`.
    pub width: u32,
    /// Buffer height in pixels stored in `rgba`.
    pub height: u32,
    /// Original file size in bytes.
    pub file_size: u64,
    /// Human-readable image format label (e.g. `"PNG"`).
    pub format_label: &'a str,
    /// Packed RGBA8 pixel data.
    pub rgba: &'a [u8],
}

/// Read-only projection of multimodal image comparison state in the Diff tool.
#[derive(Debug, Clone, Copy)]
pub struct DiffImageCompareView<'a> {
    /// Left image pane, if loaded.
    pub left: Option<DiffImagePaneView<'a>>,
    /// Right image pane, if loaded.
    pub right: Option<DiffImagePaneView<'a>>,
    /// Diff heatmap width in pixels.
    pub diff_width: u32,
    /// Diff heatmap height in pixels.
    pub diff_height: u32,
    /// Pixel diff RGBA heatmap, if both images are loaded.
    pub diff_rgba: Option<&'a [u8]>,
    /// Number of pixels exceeding the diff threshold.
    pub changed_pixels: u64,
    /// Total pixels compared across the union canvas.
    pub total_pixels: u64,
    /// Percentage of changed pixels (`0.0..=100.0`).
    pub diff_percent: f32,
    /// Whether both images share identical original dimensions.
    pub dimensions_match: bool,
}

/// Caret and selection state projected for one editable Diff pane.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DiffPaneSelection {
    /// Selection anchor (0-based line, 0-based Unicode scalar column).
    pub anchor: TextPosition,
    /// Active caret head (0-based line, 0-based Unicode scalar column).
    pub caret: TextPosition,
}

/// Read-only state projection for the Text Workbench tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TextToolView<'a> {
    /// Whether ANSI terminal escape stripping is enabled.
    pub strip_ansi: bool,
    /// Whether common leading indentation removal is enabled.
    pub dedent: bool,
    /// Whether leading/trailing whitespace trimming is enabled.
    pub trim_lines: bool,
    /// Whether collapsing repeated spaces is enabled.
    pub collapse_spaces: bool,
    /// Whether empty line removal is enabled.
    pub remove_empty: bool,
    /// Whether aligned 1-based line numbers are prepended to output lines.
    pub add_line_numbers: bool,
    /// Active line deduplication mode.
    pub dedupe: crate::TextDedupeKind,
    /// Active line sorting order.
    pub sort: crate::TextSortKind,
    /// Active character case / identifier style conversion mode.
    pub case: crate::TextCaseKind,
    /// Active line filtering mode.
    pub filter_mode: crate::TextFilterKind,
    /// Current line-filter keyword text.
    pub filter_query: &'a str,
    /// Character cursor inside `filter_query`.
    pub filter_cursor: usize,
    /// Whether `filter_query` is currently select-all highlighted.
    pub filter_selected_all: bool,
    /// Whether line filtering is case-sensitive.
    pub filter_case_sensitive: bool,
    /// Current literal find query text.
    pub find_query: &'a str,
    /// Character cursor inside `find_query`.
    pub find_cursor: usize,
    /// Whether `find_query` is currently select-all highlighted.
    pub find_selected_all: bool,
    /// Current literal replacement text.
    pub replace_with: &'a str,
    /// Character cursor inside `replace_with`.
    pub replace_cursor: usize,
    /// Whether `replace_with` is currently select-all highlighted.
    pub replace_selected_all: bool,
    /// Whether literal find & replace is case-sensitive.
    pub find_case_sensitive: bool,
    /// Active keyboard focus field inside the Text Workbench tool.
    pub focus: crate::TextToolFocus,
    /// Logical line count of the raw input.
    pub input_line_count: usize,
    /// Word count of the raw input.
    pub input_word_count: usize,
    /// Character count of the raw input.
    pub input_char_count: usize,
    /// UTF-8 byte count of the raw input.
    pub input_byte_count: usize,
    /// Logical line count of the processed output.
    pub output_line_count: usize,
    /// Word count of the processed output.
    pub output_word_count: usize,
    /// Character count of the processed output.
    pub output_char_count: usize,
    /// UTF-8 byte count of the processed output.
    pub output_byte_count: usize,
    /// Number of duplicate lines removed by deduplication.
    pub removed_duplicates: usize,
    /// Number of lines removed by line filtering.
    pub filtered_out_lines: usize,
    /// Number of literal occurrences replaced by find & replace.
    pub replace_count: usize,
    /// Caret and selection state for the editable left input pane.
    pub input_selection: DiffPaneSelection,
}

/// Read-only state projection for the Codec & Hash tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CodecToolView<'a> {
    /// Active codec or hash algorithm.
    pub kind: crate::CodecToolKind,
    /// `true` when decoding, `false` when encoding.
    pub decode: bool,
    /// Optional decoding error message displayed in the output pane.
    pub error: Option<&'a str>,
    /// Four computed `(label, hex_digest)` pairs when in Hash mode.
    pub hashes: Option<[(&'static str, &'a str); 4]>,
    /// Character count of the raw input.
    pub input_char_count: usize,
    /// Character count of the converted output.
    pub output_char_count: usize,
    /// Caret and selection state for the editable left input pane.
    pub input_selection: DiffPaneSelection,
}

/// Read-only state projection for the Timestamp & Cron tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TimeToolView<'a> {
    /// Active Timestamp or Cron mode.
    pub mode: crate::TimeToolMode,
    /// Short status summary shown in the right pane header.
    pub summary: &'a str,
    /// Optional parsing error message displayed in the output pane.
    pub error: Option<&'a str>,
    /// Character count of the raw input.
    pub input_char_count: usize,
    /// Caret and selection state for the editable left input pane.
    pub input_selection: DiffPaneSelection,
}

/// Read-only state projection for the offline JWT Inspector tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct JwtToolView<'a> {
    /// Short algorithm & expiration summary shown in the right pane header.
    pub summary: &'a str,
    /// Optional decoding error message displayed in the output pane.
    pub error: Option<&'a str>,
    /// Whether a valid Header JSON is available to copy.
    pub has_header: bool,
    /// Whether a valid Payload JSON is available to copy.
    pub has_payload: bool,
    /// Character count of the raw input.
    pub input_char_count: usize,
    /// Caret and selection state for the editable left input pane.
    pub input_selection: DiffPaneSelection,
}

/// Read-only state projection for the URL Inspector tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct UrlToolView<'a> {
    /// Active Parse or Build mode.
    pub mode: crate::UrlToolMode,
    /// Whether Parse mode renders Query parameters as formatted JSON.
    pub as_json: bool,
    /// Short summary shown in the right pane header.
    pub summary: &'a str,
    /// Optional parsing/building error message displayed in the output pane.
    pub error: Option<&'a str>,
    /// Character count of the raw input.
    pub input_char_count: usize,
    /// Caret and selection state for the editable left input pane.
    pub input_selection: DiffPaneSelection,
}

/// One highlighted match span on a single logical line in the Regex test input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RegexHighlightView {
    /// Zero-based logical line index.
    pub line: usize,
    /// Zero-based inclusive Unicode-scalar start column.
    pub start_col: usize,
    /// Zero-based exclusive Unicode-scalar end column.
    pub end_col: usize,
}

/// Read-only state projection for the Regex Tester tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RegexToolView<'a> {
    /// Active Match or Replace mode.
    pub mode: crate::RegexToolMode,
    /// Which input inside the Regex tool currently holds keyboard focus.
    pub focus: crate::RegexToolFocus,
    /// Raw regular expression pattern text.
    pub pattern: &'a str,
    /// Zero-based Unicode-scalar caret column inside `pattern`.
    pub pattern_cursor: usize,
    /// Whether all characters in `pattern` are currently selected.
    pub pattern_selected_all: bool,
    /// Replacement template text (used in Replace mode).
    pub replacement: &'a str,
    /// Zero-based Unicode-scalar caret column inside `replacement`.
    pub replacement_cursor: usize,
    /// Whether all characters in `replacement` are currently selected.
    pub replacement_selected_all: bool,
    /// Case-insensitive flag (`i`).
    pub case_insensitive: bool,
    /// Multi-line flag (`m`).
    pub multi_line: bool,
    /// Dot-matches-newline flag (`s`).
    pub dot_all: bool,
    /// Short summary shown in the right pane header.
    pub summary: &'a str,
    /// Optional regex syntax error message displayed in the output pane.
    pub error: Option<&'a str>,
    /// Character count of the test text input.
    pub input_char_count: usize,
    /// Inline match highlight spans inside the editable test text pane.
    pub highlights: &'a [RegexHighlightView],
    /// Caret and selection state for the editable test text pane.
    pub input_selection: DiffPaneSelection,
}

/// Read-only state projection for the JSON Workbench tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct JsonToolView<'a> {
    /// Active primary mode (`Format`, `Escape`, `Query`, `Codegen`).
    pub mode: crate::JsonToolMode,
    /// Active indentation / minify style.
    pub format_style: crate::JsonFormatStyle,
    /// Whether object keys are recursively sorted alphabetically.
    pub sort_keys: bool,
    /// Whether relaxed JSON repair is enabled.
    pub tolerant_repair: bool,
    /// Active escape / unescape / deep-expand operation.
    pub escape_op: crate::JsonEscapeOp,
    /// Active codegen target language.
    pub codegen_lang: crate::JsonCodegenLang,
    /// Which editable input inside the JSON workbench currently holds keyboard focus.
    pub focus: crate::JsonToolFocus,
    /// Current JSONPath query string.
    pub query: &'a str,
    /// Zero-based Unicode-scalar caret column inside `query`.
    pub query_cursor: usize,
    /// Whether all characters in `query` are currently selected.
    pub query_selected_all: bool,
    /// Current root type name used by Codegen mode.
    pub root_name: &'a str,
    /// Zero-based Unicode-scalar caret column inside `root_name`.
    pub root_name_cursor: usize,
    /// Whether all characters in `root_name` are currently selected.
    pub root_name_selected_all: bool,
    /// Short summary or structural metadata displayed in the right pane header.
    pub summary: &'a str,
    /// Optional parse/query error message displayed in the output pane.
    pub error: Option<&'a str>,
    /// Character count of the left input pane.
    pub input_char_count: usize,
    /// Caret and selection state for the left editable JSON input pane.
    pub input_selection: DiffPaneSelection,
}

/// Read-only projection of a single item inside a structured todo block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TodoItemView {
    /// Backing index in the block's todo list.
    pub item_index: usize,
    /// Task text.
    pub text: String,
    /// Whether this item is completed.
    pub done: bool,
    /// Creation-date bucket (`Today`, `Yesterday`, `Earlier`).
    pub bucket: crate::TodoBucket,
    /// Compact right-aligned time label (`HH:MM` for today/yesterday, `MM-DD` for earlier).
    pub time_label: String,
}

/// Read-only projection of a structured todo block (`language == "todo"`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TodoBlockView {
    /// Local calendar date label for Today (`MM-DD`).
    pub today_label: String,
    /// Local calendar date label for Yesterday (`MM-DD`).
    pub yesterday_label: String,
    /// Items already sorted per bucket (open newest-first, completed sunk to bottom).
    pub items: Vec<TodoItemView>,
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
    /// Optional matching bracket pair `(open, close)` for the active editor's caret.
    ///
    /// Returns `None` when a selection is active or the caret is not adjacent to a paired bracket.
    fn active_matching_brackets(&self) -> Option<(TextPosition, TextPosition)> {
        None
    }
    /// Active editor rendering options.
    fn options(&self) -> EditorOptions;
    /// Floating window behavior options shown in settings.
    fn window_options(&self) -> WindowOptions {
        WindowOptions::default()
    }
    /// Editor and shell typography selected by the application.
    fn typography(&self) -> TypographyOptions<'_> {
        TypographyOptions::default()
    }
    /// Keyboard shortcuts shown in settings.
    ///
    /// The executable should project the same static binding table used for
    /// command dispatch so the reference never drifts from actual behavior.
    fn shortcuts(&self) -> &[ShortcutView<'static>] {
        &[]
    }
    /// Formatted global toggle hotkey displayed in the shortcuts settings page.
    fn global_hotkey_display(&self) -> &str {
        ""
    }
    /// Optional status or registration error for the global toggle hotkey.
    fn global_hotkey_status(&self) -> Option<&str> {
        None
    }
    /// Number of search results for the shell's current query.
    fn search_result_count(&self) -> usize;
    /// Borrow one search result by result-list index.
    fn search_result(&self, index: usize) -> Option<SearchResultView<'_>>;
    /// Optional virtual inline annotation rendered at the end of one logical line
    /// (for example, a live Math Block calculation result like `= 2,560 MB`).
    fn block_line_annotation(&self, _block_index: usize, _line_index: usize) -> Option<&str> {
        None
    }
    /// Summary statistics and flags for the dual-pane Diff tool.
    fn diff_summary(&self) -> DiffSummaryView {
        DiffSummaryView::default()
    }
    /// Number of aligned side-by-side rows in the Diff tool.
    fn diff_row_count(&self) -> usize {
        0
    }
    /// Borrow one side-by-side Diff row by index.
    fn diff_row(&self, _index: usize) -> Option<DiffRowView<'_>> {
        None
    }
    /// Caret and selection state for the left or right editable Diff pane.
    fn diff_pane_selection(&self, _pane: crate::DiffPane) -> DiffPaneSelection {
        DiffPaneSelection::default()
    }
    /// Canonical syntax language hint effective for the Diff tool.
    fn diff_language(&self) -> &str {
        "text"
    }
    /// Whether the Diff syntax language was manually selected by the user.
    fn diff_language_is_manual(&self) -> bool {
        false
    }
    /// Row range `(start_row, end_row_exclusive)` of the active navigated diff hunk.
    fn diff_active_hunk_rows(&self) -> Option<(usize, usize)> {
        None
    }
    /// Zero-based hunk index if `row_index` is the first displayed row of a hunk.
    fn diff_hunk_start_at_row(&self, _row_index: usize) -> Option<usize> {
        None
    }
    /// Optional custom file/folder title for the left or right Diff pane header.
    fn diff_pane_label(&self, _pane: crate::DiffPane) -> Option<&str> {
        None
    }
    /// Multimodal image comparison projection when images are loaded in the Diff tool.
    fn diff_image_compare(&self) -> Option<DiffImageCompareView<'_>> {
        None
    }
    /// Folder comparison summary when two directories are active (and not drilled down).
    fn diff_folder_summary(&self) -> Option<FolderDiffSummaryView<'_>> {
        None
    }
    /// Borrow one folder diff entry by index.
    fn diff_folder_entry(&self, _index: usize) -> Option<FolderDiffEntryView<'_>> {
        None
    }
    /// Whether the current file/image diff was drilled down from an active folder diff.
    fn diff_can_return_to_folder(&self) -> bool {
        false
    }
    /// Read-only state projection for the Text Workbench tool.
    fn text_tool_view(&self) -> TextToolView<'_> {
        TextToolView::default()
    }
    /// Visible-line reader for the Text Workbench editable input pane.
    fn text_tool_input_lines(&self) -> Option<&dyn TextLines> {
        None
    }
    /// Number of processed output lines in the Text Workbench tool.
    fn text_tool_output_line_count(&self) -> usize {
        0
    }
    /// Borrow one processed output line by zero-based index.
    fn text_tool_output_line(&self, _index: usize) -> Option<&str> {
        None
    }
    /// Read-only state projection for the Codec & Hash tool.
    fn codec_tool_view(&self) -> CodecToolView<'_> {
        CodecToolView::default()
    }
    /// Visible-line reader for the Codec & Hash editable input pane.
    fn codec_tool_input_lines(&self) -> Option<&dyn TextLines> {
        None
    }
    /// Number of processed output lines in the Codec & Hash tool.
    fn codec_tool_output_line_count(&self) -> usize {
        0
    }
    /// Borrow one processed output line by zero-based index.
    fn codec_tool_output_line(&self, _index: usize) -> Option<&str> {
        None
    }
    /// Read-only state projection for the Timestamp & Cron tool.
    fn time_tool_view(&self) -> TimeToolView<'_> {
        TimeToolView::default()
    }
    /// Visible-line reader for the Timestamp & Cron editable input pane.
    fn time_tool_input_lines(&self) -> Option<&dyn TextLines> {
        None
    }
    /// Number of output lines in the Timestamp & Cron tool.
    fn time_tool_output_line_count(&self) -> usize {
        0
    }
    /// Borrow one output line of the Timestamp & Cron tool by zero-based index.
    fn time_tool_output_line(&self, _index: usize) -> Option<&str> {
        None
    }
    /// Read-only state projection for the JWT Inspector tool.
    fn jwt_tool_view(&self) -> JwtToolView<'_> {
        JwtToolView::default()
    }
    /// Visible-line reader for the JWT Inspector editable input pane.
    fn jwt_tool_input_lines(&self) -> Option<&dyn TextLines> {
        None
    }
    /// Number of output lines in the JWT Inspector tool.
    fn jwt_tool_output_line_count(&self) -> usize {
        0
    }
    /// Borrow one output line of the JWT Inspector tool by zero-based index.
    fn jwt_tool_output_line(&self, _index: usize) -> Option<&str> {
        None
    }
    /// Read-only state projection for the URL Inspector tool.
    fn url_tool_view(&self) -> UrlToolView<'_> {
        UrlToolView::default()
    }
    /// Visible-line reader for the URL Inspector editable input pane.
    fn url_tool_input_lines(&self) -> Option<&dyn TextLines> {
        None
    }
    /// Number of output lines in the URL Inspector tool.
    fn url_tool_output_line_count(&self) -> usize {
        0
    }
    /// Borrow one output line of the URL Inspector tool by zero-based index.
    fn url_tool_output_line(&self, _index: usize) -> Option<&str> {
        None
    }
    /// Read-only state projection for the Regex Tester tool.
    fn regex_tool_view(&self) -> RegexToolView<'_> {
        RegexToolView::default()
    }
    /// Visible-line reader for the Regex Tester editable test-text input pane.
    fn regex_tool_input_lines(&self) -> Option<&dyn TextLines> {
        None
    }
    /// Number of output lines in the Regex Tester tool.
    fn regex_tool_output_line_count(&self) -> usize {
        0
    }
    /// Borrow one output line of the Regex Tester tool by zero-based index.
    fn regex_tool_output_line(&self, _index: usize) -> Option<&str> {
        None
    }
    /// Read-only state projection for the JSON Workbench tool.
    fn json_tool_view(&self) -> JsonToolView<'_> {
        JsonToolView::default()
    }
    /// Visible-line reader for the JSON Workbench editable input pane.
    fn json_tool_input_lines(&self) -> Option<&dyn TextLines> {
        None
    }
    /// Number of output lines in the JSON Workbench tool.
    fn json_tool_output_line_count(&self) -> usize {
        0
    }
    /// Borrow one output line of the JSON Workbench tool by zero-based index.
    fn json_tool_output_line(&self, _index: usize) -> Option<&str> {
        None
    }
    /// Read-only structured todo projection for a block whose language is `"todo"`.
    fn todo_block_view(
        &self,
        _document_index: usize,
        _block_index: usize,
    ) -> Option<TodoBlockView> {
        None
    }
    /// Read-only state projection for the in-app updater and What's New modal.
    fn update_view(&self) -> UpdateView<'_> {
        UpdateView::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typography_defaults_preserve_winc_and_clamp_interface_size() {
        let defaults = TypographyOptions::default();
        assert_eq!(defaults.editor_font_family, "");
        assert_eq!(defaults.ui_font_family, "");
        assert_eq!(defaults.clamped_ui_font_size(), 14);
        assert_eq!(
            TypographyOptions {
                ui_font_size: 1,
                ..defaults
            }
            .clamped_ui_font_size(),
            10
        );
        assert_eq!(
            TypographyOptions {
                ui_font_size: u32::MAX,
                ..defaults
            }
            .clamped_ui_font_size(),
            24
        );
    }
}
