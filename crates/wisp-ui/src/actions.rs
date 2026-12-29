// SPDX-License-Identifier: GPL-3.0-or-later

//! Semantic actions emitted by shell hit testing.

use crate::{AppearanceMode, IndentStyle, LineEnding, ThemeMode};

/// Top-level page in the modal settings panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SettingsPage {
    /// General window behavior and startup controls.
    #[default]
    General,
    /// Theme and shell appearance controls.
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
            Self::General => "通用",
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
    /// Dual-pane JSON validator, repair, formatter, nested unescaper, JSONPath query, and type generator.
    Json,
    /// Dual-pane multi-step text cleaning, deduplication, sorting, and joining.
    Text,
    /// Dual-pane Base64 / URL / Unicode / JSON escape / Hex codec and Hash digests.
    Codec,
    /// Unix timestamp bidirectional conversion and Cron expression schedule preview.
    Time,
    /// Offline JWT Header/Payload inspector and expiration analyzer.
    Jwt,
    /// URL & Query string parser, JSON exporter, and encoder/builder.
    Url,
    /// Interactive regex tester with inline match highlights, captures, and replacement.
    Regex,
}

impl ToolKind {
    /// All built-in tools in sidebar display order.
    pub const fn all() -> &'static [Self] {
        &[
            Self::Diff,
            Self::Json,
            Self::Text,
            Self::Codec,
            Self::Time,
            Self::Jwt,
            Self::Url,
            Self::Regex,
        ]
    }

    /// Primary localized display title.
    pub const fn title(self) -> &'static str {
        match self {
            Self::Diff => "内容对比",
            Self::Json => "JSON 工具箱",
            Self::Text => "文本处理",
            Self::Codec => "编解码 & 哈希",
            Self::Time => "时间 & Cron",
            Self::Jwt => "JWT 解析",
            Self::Url => "URL 解析",
            Self::Regex => "正则测试",
        }
    }

    /// Short subtitle shown in the Tools sidebar directory.
    pub const fn subtitle(self) -> &'static str {
        match self {
            Self::Diff => "支持文本、代码、图片、二进制与文件夹 Diff",
            Self::Json => "校验修复、格式化排序、展开嵌套、JSONPath 与类型生成",
            Self::Text => "清洗、去重排序、行过滤、命名风格、查找替换与缩进",
            Self::Codec => "Base64、URL、Unicode、Hex 与 SHA 摘要",
            Self::Time => "时间戳互转与 Cron 触发时间预览",
            Self::Jwt => "离线拆解 Header / Payload 与过期状态",
            Self::Url => "拆解路径与 Query 参数（支持 JSON / 拼装）",
            Self::Regex => "实时匹配高亮、捕获组拆解与替换预览",
        }
    }
}

/// Line deduplication mode in the Text Workbench tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum TextDedupeKind {
    /// Keep all lines including duplicates.
    #[default]
    None,
    /// Remove duplicate lines while preserving first-seen order.
    Unique,
    /// Keep only lines that appear more than once.
    DuplicatesOnly,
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
    /// Sort lines in natural order (`item2` before `item10`).
    Natural,
    /// Reverse line order.
    Reverse,
}

/// Character case and identifier naming conversion mode in the Text Workbench tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum TextCaseKind {
    /// Leave original casing untouched.
    #[default]
    Original,
    /// Convert characters to uppercase.
    Upper,
    /// Convert characters to lowercase.
    Lower,
    /// Convert line tokens to `camelCase`.
    Camel,
    /// Convert line tokens to `snake_case`.
    Snake,
    /// Convert line tokens to `PascalCase`.
    Pascal,
    /// Convert line tokens to `kebab-case`.
    Kebab,
    /// Convert line tokens to `CONSTANT_CASE`.
    Constant,
}

/// Line filtering mode in the Text Workbench tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum TextFilterKind {
    /// Filtering disabled.
    #[default]
    Off,
    /// Keep only lines containing the filter query.
    Include,
    /// Drop lines containing the filter query.
    Exclude,
}

/// Focused input field inside the Text Workbench tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum TextToolFocus {
    /// Main multi-line text input pane.
    #[default]
    Input,
    /// Inline line-filter keyword input.
    Filter,
    /// Inline literal find query input.
    Find,
    /// Inline literal replacement input.
    Replace,
}

/// Semantic actions inside the Text Workbench tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TextToolAction {
    /// Toggle trimming leading/trailing whitespace on each line.
    ToggleTrim,
    /// Toggle removing empty or whitespace-only lines.
    ToggleRemoveEmpty,
    /// Toggle collapsing runs of horizontal whitespace into a single space.
    ToggleCollapseSpaces,
    /// Toggle stripping ANSI terminal escape sequences.
    ToggleStripAnsi,
    /// Toggle removing shared leading indentation across non-empty lines.
    ToggleDedent,
    /// Toggle prefixing each output line with an aligned 1-based line number.
    ToggleLineNumbers,
    /// Select line deduplication mode.
    SetDedupe(TextDedupeKind),
    /// Select line sorting mode.
    SetSort(TextSortKind),
    /// Select character case / identifier style conversion mode.
    SetCase(TextCaseKind),
    /// Select line filtering mode.
    SetFilterMode(TextFilterKind),
    /// Toggle case sensitivity for line filtering.
    ToggleFilterCaseSensitive,
    /// Toggle case sensitivity for literal find & replace.
    ToggleFindCaseSensitive,
    /// Move keyboard focus to a Text Workbench input field.
    Focus(TextToolFocus),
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

/// Active mode in the Timestamp & Cron workbench.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum TimeToolMode {
    /// Unix timestamp <-> human date-time conversion.
    #[default]
    Timestamp,
    /// Cron expression parser and upcoming trigger schedule preview.
    Cron,
}

/// Semantic actions inside the Timestamp & Cron workbench.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TimeToolAction {
    /// Switch between Timestamp and Cron modes.
    SetMode(TimeToolMode),
    /// Fill the current Unix timestamp in seconds.
    FillNowSecs,
    /// Fill the current Unix timestamp in milliseconds.
    FillNowMillis,
    /// Fill a preset Cron expression (`0`=`*/5 * * * *`, `1`=`0 9 * * 1-5`, `2`=`0 0 1 * *`).
    FillCronPreset(u8),
    /// Paste clipboard text into the input pane.
    PasteInput,
    /// Clear the input pane.
    ClearInput,
    /// Copy the formatted result to the clipboard.
    CopyOutput,
}

/// Semantic actions inside the offline JWT Inspector tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum JwtToolAction {
    /// Fill a sample JWT token for quick inspection.
    FillSample,
    /// Copy the decoded Header JSON to the clipboard.
    CopyHeader,
    /// Copy the decoded Payload JSON to the clipboard.
    CopyPayload,
    /// Paste clipboard text into the input pane.
    PasteInput,
    /// Clear the input pane.
    ClearInput,
    /// Copy the full inspection report to the clipboard.
    CopyOutput,
}

/// Active mode in the URL Inspector workbench.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum UrlToolMode {
    /// Parse a URL or query string into structured parts and decoded parameters.
    #[default]
    Parse,
    /// Build a URL-encoded query string / full URL from key-value lines or JSON.
    Build,
}

/// Semantic actions inside the URL Inspector workbench.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UrlToolAction {
    /// Switch between Parse and Build modes.
    SetMode(UrlToolMode),
    /// Toggle exporting Query parameters as formatted JSON in Parse mode.
    ToggleJsonOutput,
    /// Fill a sample URL (in Parse mode) or key-value list (in Build mode).
    FillSample,
    /// Paste clipboard text into the input pane.
    PasteInput,
    /// Clear the input pane.
    ClearInput,
    /// Copy the output text to the clipboard.
    CopyOutput,
}

/// Active mode in the Regex Tester workbench.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum RegexToolMode {
    /// Inspect matches and capture groups.
    #[default]
    Match,
    /// Preview `replace_all` output using the replacement template.
    Replace,
}

/// Active keyboard focus target inside the Regex Tester workbench.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum RegexToolFocus {
    /// Single-line regular expression pattern input.
    #[default]
    Pattern,
    /// Single-line replacement template input (visible in Replace mode).
    Replacement,
    /// Multi-line test text input pane.
    Input,
}

/// Semantic actions inside the Regex Tester workbench.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RegexToolAction {
    /// Switch between Match and Replace modes.
    SetMode(RegexToolMode),
    /// Toggle case-insensitive flag (`i`).
    ToggleCaseInsensitive,
    /// Toggle multi-line flag (`m`).
    ToggleMultiLine,
    /// Toggle dot-matches-newline flag (`s`).
    ToggleDotAll,
    /// Focus one of the editable inputs inside the Regex workbench.
    Focus(RegexToolFocus),
    /// Fill a sample pattern and log text for quick testing.
    FillSample,
    /// Paste clipboard text into the test text pane.
    PasteInput,
    /// Clear the test text pane.
    ClearInput,
    /// Copy the match report or replacement result to the clipboard.
    CopyOutput,
}

/// Top-level functional mode in the JSON Workbench tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum JsonToolMode {
    /// Validate, repair, pretty-print, minify, and sort keys.
    #[default]
    Format,
    /// Escape, unescape, or deeply expand nested JSON strings.
    Escape,
    /// Query the parsed JSON document with JSONPath expressions.
    Query,
    /// Generate strongly-typed model definitions from JSON.
    Codegen,
}

/// Indentation and layout style in the JSON Workbench tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum JsonFormatStyle {
    /// Two-space indentation.
    #[default]
    Pretty2,
    /// Four-space indentation.
    Pretty4,
    /// Tab indentation.
    PrettyTab,
    /// Single-line minified JSON.
    Compact,
}

/// Escape / unescape operation in the JSON Workbench tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum JsonEscapeOp {
    /// Recursively expand nested escaped JSON strings inside string fields.
    #[default]
    DeepUnescape,
    /// Unescape a single escaped JSON string literal.
    Unescape,
    /// Escape JSON into a single-line quoted string literal.
    Escape,
}

/// Target language for typed model generation in the JSON Workbench tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum JsonCodegenLang {
    /// TypeScript `interface` definitions.
    #[default]
    TypeScript,
    /// Rust `serde` `struct` definitions.
    Rust,
    /// Go `struct` definitions with `json` tags.
    Go,
    /// Java `class` definitions.
    Java,
    /// Python `@dataclass` definitions.
    Python,
}

/// Focused editable field inside the JSON Workbench tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum JsonToolFocus {
    /// Multi-line JSON input editor pane.
    #[default]
    Input,
    /// Single-line JSONPath expression input.
    Query,
    /// Single-line root type name input in Codegen mode.
    RootName,
}

/// Interactive action emitted by the JSON Workbench tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum JsonToolAction {
    /// Switch the primary mode (`Format`, `Escape`, `Query`, `Codegen`).
    SetMode(JsonToolMode),
    /// Select indentation or compact formatting style.
    SetFormatStyle(JsonFormatStyle),
    /// Toggle recursive alphabetical key sorting.
    ToggleSortKeys,
    /// Toggle relaxed JSON repair (comments, single quotes, unquoted keys, trailing commas).
    ToggleTolerantRepair,
    /// Select escape/unescape/deep-expand operation.
    SetEscapeOp(JsonEscapeOp),
    /// Select target codegen language.
    SetCodegenLang(JsonCodegenLang),
    /// Focus one of the editable inputs inside the JSON workbench.
    Focus(JsonToolFocus),
    /// Fill the input pane with a sample JSON document.
    FillSample,
    /// Paste clipboard text into the JSON input pane.
    PasteInput,
    /// Clear the JSON input pane.
    ClearInput,
    /// Copy the current output pane text to the clipboard.
    CopyOutput,
    /// Replace the left input pane with the current output for chained transforms.
    UseOutputAsInput,
    /// Save the current output as a new note in the workspace.
    SaveOutputAsNote,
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

/// Visual comparison mode when images are loaded in the Diff tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum DiffImageMode {
    /// Side-by-side left and right image previews.
    #[default]
    SideBySide,
    /// Interactive before/after curtain slider over a shared canvas.
    Slider,
    /// Pixel-level diff heatmap highlighting changed regions.
    PixelDiff,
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
}

/// Time-bucket filter for a structured todo block.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum TodoFilter {
    /// Show all creation-date buckets.
    #[default]
    All,
    /// Show only items created today.
    Today,
    /// Show only items created yesterday.
    Yesterday,
    /// Show only items created before yesterday.
    Earlier,
}

impl TodoFilter {
    /// All filter tabs in display order.
    pub const ALL: [Self; 4] = [Self::All, Self::Today, Self::Yesterday, Self::Earlier];

    /// Localized Chinese tab label.
    pub const fn label(self) -> &'static str {
        match self {
            Self::All => "全部",
            Self::Today => "今天",
            Self::Yesterday => "昨天",
            Self::Earlier => "更早",
        }
    }
}

/// Creation-date bucket shown inside a structured todo block.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TodoBucket {
    /// Created today.
    Today,
    /// Created yesterday.
    Yesterday,
    /// Created before yesterday.
    Earlier,
}

impl TodoBucket {
    /// All buckets in display order.
    pub const ALL: [Self; 3] = [Self::Today, Self::Yesterday, Self::Earlier];

    /// Localized Chinese bucket heading.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Today => "今天",
            Self::Yesterday => "昨天",
            Self::Earlier => "更早",
        }
    }
}

/// Interactive action emitted by a structured todo block.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TodoAction {
    /// Focus the fixed top "+ 添加待办..." input field of a todo block.
    FocusInput {
        /// Block index within the active document.
        block_index: usize,
    },
    /// Change the active time-bucket filter tab for a todo block.
    SetFilter {
        /// Block index within the active document.
        block_index: usize,
        /// Selected filter tab.
        filter: TodoFilter,
    },
    /// Collapse or expand a creation-date bucket in a todo block.
    ToggleBucket {
        /// Block index within the active document.
        block_index: usize,
        /// Target bucket.
        bucket: TodoBucket,
    },
    /// Toggle completion state for one todo item (completed items sink to the bottom).
    ToggleItem {
        /// Block index within the active document.
        block_index: usize,
        /// Backing item index in the block's todo list.
        item_index: usize,
    },
    /// Begin inline editing of an existing todo item.
    StartEditItem {
        /// Block index within the active document.
        block_index: usize,
        /// Backing item index in the block's todo list.
        item_index: usize,
    },
    /// Request inline confirmation before deleting a todo item.
    RequestDeleteItem {
        /// Block index within the active document.
        block_index: usize,
        /// Backing item index in the block's todo list.
        item_index: usize,
    },
    /// Confirm and execute deletion of a todo item.
    ConfirmDeleteItem {
        /// Block index within the active document.
        block_index: usize,
        /// Backing item index in the block's todo list.
        item_index: usize,
    },
    /// Move a yesterday/earlier todo item into today's bucket.
    MoveToToday {
        /// Block index within the active document.
        block_index: usize,
        /// Backing item index in the block's todo list.
        item_index: usize,
    },
    /// Request inline confirmation before clearing all completed items in a todo block.
    RequestClearCompleted {
        /// Block index within the active document.
        block_index: usize,
    },
    /// Confirm and remove all completed items in a todo block.
    ConfirmClearCompleted {
        /// Block index within the active document.
        block_index: usize,
    },
    /// Cancel any pending todo delete or clear confirmation.
    CancelDelete,
}

/// Display mode of the update / What's New modal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum UpdateModalMode {
    /// Update center: check, preview release notes, download, install, restart.
    #[default]
    Updates,
    /// Post-upgrade What's New release notes for the currently running version.
    WhatsNew,
}

/// High-level lifecycle state of the background updater projected to the UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum UpdateStatusKind {
    /// No check has run yet in this session.
    #[default]
    Idle,
    /// Querying GitHub Releases for the latest manifest.
    Checking,
    /// Already running the latest published version.
    UpToDate,
    /// A newer version is available to download or inspect.
    Available,
    /// Actively downloading the platform release archive.
    Downloading,
    /// Verifying SHA-256 integrity and staging replacement.
    Verifying,
    /// Replacement succeeded; ready to launch the new app and exit.
    ReadyToRestart,
    /// Archive downloaded & verified, but manual installation is required.
    ManualInstallReady,
    /// Network, verification, or installation error.
    Error,
}

/// Semantic actions for the in-app updater and What's New modal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UpdateAction {
    /// Open the update modal and check for updates when idle.
    OpenUpdates,
    /// Open the What's New release notes modal for the current version.
    OpenWhatsNew,
    /// Close the update / What's New modal.
    CloseModal,
    /// Trigger an immediate update check.
    CheckNow,
    /// Download, verify, and install the available release.
    DownloadAndInstall,
    /// Cancel an active download.
    CancelDownload,
    /// Launch the newly installed version and exit the current process.
    RestartToApply,
    /// Open the GitHub Release page in the system browser.
    OpenReleasePage,
    /// Reveal or open the downloaded archive folder in the system file manager.
    OpenDownloadedArchive,
    /// Dismiss status-bar reminders for the currently offered version.
    SkipVersion,
}

/// Structural row/column mutation inside a Markdown GFM table.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MarkdownTableMutation {
    /// Insert an empty row directly below the active row (or first body row when on header).
    InsertRowBelow,
    /// Delete the active body row (header and delimiter rows are protected).
    DeleteRow,
    /// Insert a new column to the right of the active column.
    InsertColumnRight,
    /// Delete the active column (disabled when only one column remains).
    DeleteColumn,
    /// Sort body rows ascending by the active column.
    SortColumnAsc,
    /// Sort body rows descending by the active column.
    SortColumnDesc,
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
    /// Toggle between live Markdown preview and raw source view for a Markdown block.
    ToggleMarkdownPreview(usize),
    /// Toggle read-only preview lock for a Markdown block.
    ToggleMarkdownLock(usize),
    /// Open the floating color picker popover anchored to an inline color swatch.
    OpenColorPicker {
        /// Block index within the active document.
        block_index: usize,
        /// Zero-based logical line containing the color literal.
        line: usize,
        /// Start Unicode scalar column of the color literal.
        char_start: usize,
        /// End Unicode scalar column (exclusive) of the color literal.
        char_end: usize,
        /// Initial RGBA bytes.
        rgba: [u8; 4],
        /// Whether the source literal used `rgb(...)`/`rgba(...)` syntax.
        is_rgb_fn: bool,
    },
    /// Interact with the SV gradient pad inside the color picker popover.
    ColorPickerSv,
    /// Interact with the Hue slider bar inside the color picker popover.
    ColorPickerHue,
    /// Interact with the Alpha slider bar inside the color picker popover.
    ColorPickerAlpha,
    /// Switch the color picker output format (`0` = Hex, `1` = RGB, `2` = RGBA).
    ColorPickerFormat(u8),
    /// Select a quick preset RGBA swatch inside the color picker.
    ColorPickerPreset([u8; 4]),
    /// Write the currently picked color back to the source literal and close the popover.
    ApplyColorPicker,
    /// Dismiss the color picker popover without modifying the document.
    CloseColorPicker,
    /// Toggle a GFM task-list checkbox on a specific line inside a Markdown block.
    ToggleMarkdownTask {
        /// Block index within the active document.
        block_index: usize,
        /// Zero-based logical line index containing the checkbox.
        line: usize,
    },
    /// Copy the inner code text of a fenced Markdown code block to the clipboard.
    CopyMarkdownCodeBlock {
        /// Block index within the active document.
        block_index: usize,
        /// Zero-based first content line (after the opening fence).
        start_line: usize,
        /// Number of content lines inside the fenced block.
        line_count: usize,
    },
    /// Copy a rendered Markdown GFM table as Office-compatible rich HTML (with TSV fallback).
    CopyMarkdownTable {
        /// Block index within the active document.
        block_index: usize,
        /// Zero-based logical line of the anchor cell.
        line: usize,
        /// Zero-based Unicode-scalar column of the anchor cell.
        column: usize,
    },
    /// Insert or delete a row or column in a Markdown GFM table.
    MutateMarkdownTable {
        /// Block index within the active document.
        block_index: usize,
        /// Zero-based logical line of the anchor cell.
        line: usize,
        /// Zero-based Unicode-scalar column of the anchor cell.
        column: usize,
        /// Structural table mutation to perform.
        mutation: MarkdownTableMutation,
    },
    /// Toggle default live preview editing for Markdown blocks in settings.
    SetMarkdownLivePreview(bool),
    /// Move a block up by one position within the active document.
    MoveBlockUp(usize),
    /// Move a block down by one position within the active document.
    MoveBlockDown(usize),
    /// Begin inline renaming for a workspace document in the sidebar.
    StartRenameDocument(usize),
    /// Begin inline renaming directly inside a top-bar document tab.
    StartRenameTab(usize),
    /// Keep keyboard/IME focus on the active inline rename field.
    FocusRenameInput,
    /// Commit the active inline rename for a workspace document.
    CommitRenameDocument(usize),
    /// Duplicate a workspace document right after the source document.
    DuplicateDocument(usize),
    /// Close every open tab except the target document.
    CloseOtherDocuments(usize),
    /// Pin or unpin a document tab on the left side of the tab bar.
    TogglePinDocument(usize),
    /// Close every open tab to the right of the target document.
    CloseDocumentsToRight(usize),
    /// Request inline delete confirmation for a workspace document in the sidebar.
    RequestDeleteDocument(usize),
    /// Confirm deletion of a workspace document (reversible via undo).
    ConfirmDeleteDocument(usize),
    /// Cancel pending inline delete confirmation.
    CancelDeleteDocument,
    /// Restore the most recently deleted workspace document.
    UndoDeleteDocument,
    /// Dismiss the floating delete-undo banner.
    DismissUndoBanner,
    /// Switch between light and dark themes locally.
    ToggleTheme,
    /// Select the high-level appearance mode (follow system, light, or dark).
    SetAppearanceMode(AppearanceMode),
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
    /// Click a line-number gutter cell in the Diff tool to select the entire line.
    DiffGutter {
        /// Target side in the Diff tool.
        pane: DiffPane,
        /// Zero-based logical line in that pane's editor.
        line: usize,
    },
    /// Paste clipboard text directly into the left or right Diff pane (replacing its content).
    DiffPastePane(DiffPane),
    /// Paste clipboard text at the current cursor / selection in the left or right Diff pane.
    DiffPasteAtCursor(DiffPane),
    /// Copy the active selection (or full text if no selection) of the Diff pane.
    DiffCopyPane(DiffPane),
    /// Copy the full text of the left or right Diff pane to the clipboard.
    DiffCopyAllPane(DiffPane),
    /// Cut the active selection (or current line if no selection) in the Diff pane.
    DiffCutPane(DiffPane),
    /// Delete the active selection (or current line if no selection) in the Diff pane.
    DiffDeleteSelection(DiffPane),
    /// Select all text in the left or right Diff pane.
    DiffSelectAllPane(DiffPane),
    /// Undo the last edit in the left or right Diff pane.
    DiffUndoPane(DiffPane),
    /// Redo the last undone edit in the left or right Diff pane.
    DiffRedoPane(DiffPane),
    /// Clear the left or right Diff pane.
    DiffClearPane(DiffPane),
    /// Swap left and right texts in the Diff tool.
    DiffSwap,
    /// Clear both panes in the Diff tool.
    DiffClearAll,
    /// Format both Diff panes using the active syntax language before comparing.
    DiffFormatBoth,
    /// Recursively sort JSON object keys and normalize both Diff panes for semantic comparison.
    DiffSemanticJson,
    /// Copy a Git-compatible Unified Diff patch to the clipboard.
    DiffCopyPatch,
    /// Apply one diff hunk from left to right (`to_right = true`) or right to left (`false`).
    DiffApplyHunk {
        /// Zero-based index into the computed diff hunks.
        hunk_index: usize,
        /// Direction: `true` copies left -> right, `false` copies right -> left.
        to_right: bool,
    },
    /// Expand one individual collapsed context stretch by its fold ID.
    DiffExpandFold(usize),
    /// Toggle the inline Diff syntax language picker popup.
    DiffToggleLanguageMenu,
    /// Select a manual syntax language for the Diff tool (`"auto"` restores auto-detection).
    DiffSelectLanguage(&'static str),
    /// Toggle showing only changed rows in the Diff tool.
    DiffToggleOnlyChanges,
    /// Toggle ignoring leading/trailing/internal whitespace in the Diff tool.
    DiffToggleIgnoreWhitespace,
    /// Jump to the previous changed hunk in the Diff tool.
    DiffPrevHunk,
    /// Jump to the next changed hunk in the Diff tool.
    DiffNextHunk,
    /// Toggle between side-by-side (Split) and Git-style Unified diff layout.
    DiffToggleViewMode,
    /// Toggle soft word wrapping inside the Diff tool.
    DiffToggleWordWrap,
    /// Switch image comparison presentation mode (`SideBySide` / `Slider` / `PixelDiff`).
    DiffSetImageMode(DiffImageMode),
    /// Drill down into one file entry from a folder diff comparison.
    DiffOpenFolderEntry(usize),
    /// Return from a drilled-down file diff back to the active folder diff list.
    DiffReturnToFolder,
    /// Open or focus the in-Diff find bar (`⌘F`).
    DiffOpenFind,
    /// Close the in-Diff find bar.
    DiffCloseFind,
    /// Jump to the previous or next find match in the Diff tool.
    DiffFindStep(i8),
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
    /// Execute an action inside the Timestamp & Cron tool.
    TimeTool(TimeToolAction),
    /// Execute an action inside the JWT Inspector tool.
    JwtTool(JwtToolAction),
    /// Execute an action inside the URL Inspector tool.
    UrlTool(UrlToolAction),
    /// Execute an action inside the Regex Tester tool.
    RegexTool(RegexToolAction),
    /// Execute an action inside the JSON Workbench tool.
    JsonTool(JsonToolAction),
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
    /// Move a note within the sidebar list without changing the top tab bar order.
    ReorderSidebarDocument {
        /// Sidebar document index at drag start.
        from: usize,
        /// Sidebar document index at the drop slot.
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
    /// Show or hide inline color swatches for color literals.
    SetColorSwatches(bool),
    /// Show or hide leading and trailing whitespace markers.
    SetBoundaryWhitespace(bool),
    /// Show or hide invisible control character badges (ZWSP, BOM, NBSP, etc.).
    SetControlCharacters(bool),
    /// Enable or disable rainbow bracket pair colorization by nesting depth.
    SetRainbowBrackets(bool),
    /// Enable or disable caret blinking while focused.
    SetCaretBlink(bool),
    /// Enable or disable floating above other applications and fullscreen spaces.
    SetAlwaysOnTop(bool),
    /// Enable or disable moving the window to the cursor's display on popup.
    SetFollowCursorScreen(bool),
    /// Enable or disable automatic launch at OS login.
    SetLaunchAtLogin(bool),
    /// Show or hide the macOS Dock icon and Cmd+Tab entry.
    SetShowDockIcon(bool),
    /// Switch the runtime application icon style (Default, Liquid Glass, Midnight).
    SetAppIcon(crate::AppIconStyle),
    /// Enable or disable background update checks on launch (at most once per 24h).
    SetAutoCheckUpdates(bool),
    /// Semantic action for the updater & What's New modal.
    Update(UpdateAction),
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
    /// Append a new structured todo block at the end of the active document.
    NewTodoBlock,
    /// Structured todo block interaction.
    Todo(TodoAction),
}

/// Compatibility name for existing shell integrations.
pub type HitTarget = UiAction;
