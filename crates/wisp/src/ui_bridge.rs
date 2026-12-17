//! Read-only projection from Wisp's application model into the UI contract.
//!
//! The bridge borrows core metadata and the active Rope. Painting requests only
//! visible lines through [`TextLines`], so a frame never clones the workspace or
//! materializes the complete active block as a `String`.

use crate::model::{AppModel, IndentStyle as ModelIndentStyle, LineEnding as ModelLineEnding};
use anyhow::Result;
use std::borrow::Cow;
use wisp_core::{Config, LanguageMode};
use wisp_editor::Editor;
use wisp_tools::diff::{
    DiffImageBuffer, DiffOptions, DiffResult, DiffRowKind as ModelDiffRowKind, FolderDiffResult,
    FolderDiffStatus as ModelFolderDiffStatus, ImageDiffResult,
};
use wisp_tools::math::MathBlockCache;
use wisp_ui::{
    BlockView, CodecToolView, DiffPane, DiffPaneSelection, DiffRowKind, DiffRowView,
    DiffSummaryView, DocumentView, EditorOptions, EditorView, IndentStyle, JsonToolView,
    JwtToolView, LineEnding, RegexToolView, SearchResultView, SelectionView, ShortcutView,
    SyntaxLine, TextLines, TextPosition, TextToolView, TimeToolView, TypographyOptions, UiModel,
    UpdateView, UrlToolView, WindowOptions,
};

/// Visible-line adapter over the active editor's Rope.
pub struct EditorText<'a> {
    editor: &'a Editor,
}

impl<'a> EditorText<'a> {
    fn new(editor: &'a Editor) -> Self {
        Self { editor }
    }
}

impl TextLines for EditorText<'_> {
    fn line_count(&self) -> usize {
        self.editor.content.len_lines().max(1)
    }

    fn line(&self, index: usize) -> Option<Cow<'_, str>> {
        let line = self.editor.content.get_line(index)?;
        match line.as_str() {
            Some(text) => Some(Cow::Borrowed(without_line_ending(text))),
            None => {
                let mut text = line.to_string();
                remove_owned_line_ending(&mut text);
                Some(Cow::Owned(text))
            }
        }
    }

    fn syntax_line(&self, index: usize, max_chars: usize) -> Option<SyntaxLine<'_>> {
        let line = self.editor.content.get_line(index)?;
        let mut visible_chars = line.len_chars();
        if visible_chars > 0 && line.char(visible_chars - 1) == '\n' {
            visible_chars -= 1;
            if visible_chars > 0 && line.char(visible_chars - 1) == '\r' {
                visible_chars -= 1;
            }
        }
        if visible_chars > max_chars {
            return Some(SyntaxLine::TooLong);
        }

        match line.as_str() {
            Some(text) => Some(SyntaxLine::Complete(Cow::Borrowed(without_line_ending(
                text,
            )))),
            None => Some(SyntaxLine::Complete(Cow::Owned(
                line.slice(..visible_chars).to_string(),
            ))),
        }
    }
}

/// One frame's borrowing projection of [`AppModel`].
pub struct AppView<'a> {
    model: &'a AppModel,
    indent: ModelIndentStyle,
    font_size: u32,
    line_height_percent: u32,
    show_line_numbers: bool,
    word_wrap: bool,
    show_color_swatches: bool,
    markdown_live_preview: bool,
    show_boundary_whitespace: bool,
    show_control_characters: bool,
    rainbow_brackets: bool,
    caret_blink: bool,
    window_options: WindowOptions,
    typography: TypographyOptions<'a>,
    global_hotkey_display: &'a str,
    global_hotkey_status: Option<&'a str>,
    math_annotations: Option<&'a MathBlockCache>,
    diff_result: Option<&'a DiffResult>,
    diff_options: DiffOptions,
    diff_active_hunk: Option<usize>,
    diff_manual_language: Option<&'static str>,
    diff_left_label: Option<&'a str>,
    diff_right_label: Option<&'a str>,
    diff_left_image: Option<&'a DiffImageBuffer>,
    diff_right_image: Option<&'a DiffImageBuffer>,
    diff_image_result: Option<&'a ImageDiffResult>,
    diff_folder_result: Option<&'a FolderDiffResult>,
    diff_folder_drilldown: bool,
    diff_left_selection: DiffPaneSelection,
    diff_right_selection: DiffPaneSelection,
    text_tool_view: TextToolView<'a>,
    text_tool_input: Option<EditorText<'a>>,
    text_tool_output_lines: &'a [String],
    codec_tool_view: CodecToolView<'a>,
    codec_tool_input: Option<EditorText<'a>>,
    codec_tool_output_lines: &'a [String],
    time_tool_view: TimeToolView<'a>,
    time_tool_input: Option<EditorText<'a>>,
    time_tool_output_lines: &'a [String],
    jwt_tool_view: JwtToolView<'a>,
    jwt_tool_input: Option<EditorText<'a>>,
    jwt_tool_output_lines: &'a [String],
    url_tool_view: UrlToolView<'a>,
    url_tool_input: Option<EditorText<'a>>,
    url_tool_output_lines: &'a [String],
    regex_tool_view: RegexToolView<'a>,
    regex_tool_input: Option<EditorText<'a>>,
    regex_tool_output_lines: &'a [String],
    json_tool_view: JsonToolView<'a>,
    json_tool_input: Option<EditorText<'a>>,
    json_tool_output_lines: &'a [String],
    update_view: UpdateView<'a>,
    editor_text: Option<EditorText<'a>>,
}

impl<'a> AppView<'a> {
    /// Construct a view without cloning workspace or editor text.
    pub fn new(model: &'a AppModel, indent_spaces: u8) -> Result<Self> {
        let editor_text = model.editor().ok().map(EditorText::new);
        let indent = if indent_spaces == 0 {
            ModelIndentStyle::Tabs
        } else {
            ModelIndentStyle::Spaces(indent_spaces)
        };
        Ok(Self {
            model,
            indent,
            font_size: EditorOptions::default().font_size,
            line_height_percent: EditorOptions::default().line_height_percent,
            show_line_numbers: true,
            word_wrap: EditorOptions::default().word_wrap,
            show_color_swatches: EditorOptions::default().show_color_swatches,
            markdown_live_preview: EditorOptions::default().markdown_live_preview,
            show_boundary_whitespace: EditorOptions::default().show_boundary_whitespace,
            show_control_characters: EditorOptions::default().show_control_characters,
            rainbow_brackets: EditorOptions::default().rainbow_brackets,
            caret_blink: EditorOptions::default().caret_blink,
            window_options: WindowOptions::default(),
            typography: TypographyOptions::default(),
            global_hotkey_display: "",
            global_hotkey_status: None,
            math_annotations: None,
            diff_result: None,
            diff_options: DiffOptions::default(),
            diff_active_hunk: None,
            diff_manual_language: None,
            diff_left_label: None,
            diff_right_label: None,
            diff_left_image: None,
            diff_right_image: None,
            diff_image_result: None,
            diff_folder_result: None,
            diff_folder_drilldown: false,
            diff_left_selection: DiffPaneSelection::default(),
            diff_right_selection: DiffPaneSelection::default(),
            text_tool_view: TextToolView::default(),
            text_tool_input: None,
            text_tool_output_lines: &[],
            codec_tool_view: CodecToolView::default(),
            codec_tool_input: None,
            codec_tool_output_lines: &[],
            time_tool_view: TimeToolView::default(),
            time_tool_input: None,
            time_tool_output_lines: &[],
            jwt_tool_view: JwtToolView::default(),
            jwt_tool_input: None,
            jwt_tool_output_lines: &[],
            url_tool_view: UrlToolView::default(),
            url_tool_input: None,
            url_tool_output_lines: &[],
            regex_tool_view: RegexToolView::default(),
            regex_tool_input: None,
            regex_tool_output_lines: &[],
            json_tool_view: JsonToolView::default(),
            json_tool_input: None,
            json_tool_output_lines: &[],
            update_view: UpdateView::default(),
            editor_text,
        })
    }

    /// Attach cached Math Block results keyed by block ID for virtual inline display.
    pub(crate) fn with_math_annotations(mut self, cache: &'a MathBlockCache) -> Self {
        self.math_annotations = Some(cache);
        self
    }

    /// Attach computed Diff tool rows, options, active hunk, manual language, pane labels, and editable pane selections.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn with_diff(
        mut self,
        result: &'a DiffResult,
        options: DiffOptions,
        active_hunk: Option<usize>,
        manual_language: Option<&'static str>,
        left_label: Option<&'a str>,
        right_label: Option<&'a str>,
        left_selection: DiffPaneSelection,
        right_selection: DiffPaneSelection,
    ) -> Self {
        self.diff_result = Some(result);
        self.diff_options = options;
        self.diff_active_hunk = active_hunk;
        self.diff_manual_language = manual_language;
        self.diff_left_label = left_label;
        self.diff_right_label = right_label;
        self.diff_left_selection = left_selection;
        self.diff_right_selection = right_selection;
        self
    }

    /// Attach decoded multimodal image diff buffers and heatmap result.
    pub(crate) fn with_diff_images(
        mut self,
        left: Option<&'a DiffImageBuffer>,
        right: Option<&'a DiffImageBuffer>,
        diff: Option<&'a ImageDiffResult>,
    ) -> Self {
        self.diff_left_image = left;
        self.diff_right_image = right;
        self.diff_image_result = diff;
        self
    }

    /// Attach recursive folder comparison results and drill-down state.
    pub(crate) fn with_diff_folder(
        mut self,
        folder: Option<&'a FolderDiffResult>,
        drilldown_active: bool,
    ) -> Self {
        self.diff_folder_result = folder;
        self.diff_folder_drilldown = drilldown_active;
        self
    }

    /// Attach the Text Workbench state, input editor, and output lines.
    pub(crate) fn with_text_tool(
        mut self,
        view: TextToolView<'a>,
        input_editor: &'a Editor,
        output_lines: &'a [String],
    ) -> Self {
        self.text_tool_view = view;
        self.text_tool_input = Some(EditorText::new(input_editor));
        self.text_tool_output_lines = output_lines;
        self
    }

    /// Attach the Codec & Hash state, input editor, and output lines.
    pub(crate) fn with_codec_tool(
        mut self,
        view: CodecToolView<'a>,
        input_editor: &'a Editor,
        output_lines: &'a [String],
    ) -> Self {
        self.codec_tool_view = view;
        self.codec_tool_input = Some(EditorText::new(input_editor));
        self.codec_tool_output_lines = output_lines;
        self
    }

    /// Attach the Timestamp & Cron tool state, input editor, and output lines.
    pub(crate) fn with_time_tool(
        mut self,
        view: TimeToolView<'a>,
        input_editor: &'a Editor,
        output_lines: &'a [String],
    ) -> Self {
        self.time_tool_view = view;
        self.time_tool_input = Some(EditorText::new(input_editor));
        self.time_tool_output_lines = output_lines;
        self
    }

    /// Attach the JWT Inspector state, input editor, and output lines.
    pub(crate) fn with_jwt_tool(
        mut self,
        view: JwtToolView<'a>,
        input_editor: &'a Editor,
        output_lines: &'a [String],
    ) -> Self {
        self.jwt_tool_view = view;
        self.jwt_tool_input = Some(EditorText::new(input_editor));
        self.jwt_tool_output_lines = output_lines;
        self
    }

    /// Attach the URL Inspector state, input editor, and output lines.
    pub(crate) fn with_url_tool(
        mut self,
        view: UrlToolView<'a>,
        input_editor: &'a Editor,
        output_lines: &'a [String],
    ) -> Self {
        self.url_tool_view = view;
        self.url_tool_input = Some(EditorText::new(input_editor));
        self.url_tool_output_lines = output_lines;
        self
    }

    /// Attach the Regex Tester state, input editor, and output lines.
    pub(crate) fn with_regex_tool(
        mut self,
        view: RegexToolView<'a>,
        input_editor: &'a Editor,
        output_lines: &'a [String],
    ) -> Self {
        self.regex_tool_view = view;
        self.regex_tool_input = Some(EditorText::new(input_editor));
        self.regex_tool_output_lines = output_lines;
        self
    }

    /// Attach the JSON Workbench state, input editor, and output lines.
    pub(crate) fn with_json_tool(
        mut self,
        view: JsonToolView<'a>,
        input_editor: &'a Editor,
        output_lines: &'a [String],
    ) -> Self {
        self.json_tool_view = view;
        self.json_tool_input = Some(EditorText::new(input_editor));
        self.json_tool_output_lines = output_lines;
        self
    }

    /// Attach the in-app updater and What's New modal projection.
    pub(crate) fn with_update_view(mut self, view: UpdateView<'a>) -> Self {
        self.update_view = view;
        self
    }

    /// Attach the formatted global hotkey label and optional status message for settings UI.
    pub fn with_global_hotkey(mut self, display: &'a str, status: Option<&'a str>) -> Self {
        self.global_hotkey_display = display;
        self.global_hotkey_status = status;
        self
    }

    /// Project persisted display settings without exposing storage types to the UI.
    pub fn from_config(model: &'a AppModel, config: &'a Config) -> Result<Self> {
        let mut view = Self::new(model, config.indent_spaces)?;
        view.font_size = config.font_size.clamp(10, 32);
        view.line_height_percent = config.line_height_percent.clamp(120, 250);
        view.show_line_numbers = config.show_line_numbers;
        view.word_wrap = config.word_wrap;
        view.show_color_swatches = config.show_color_swatches;
        view.markdown_live_preview = config.markdown_live_preview;
        view.show_boundary_whitespace = config.show_boundary_whitespace;
        view.show_control_characters = config.show_control_characters;
        view.rainbow_brackets = config.rainbow_brackets;
        view.caret_blink = config.caret_blink;
        view.window_options = WindowOptions {
            always_on_top: config.always_on_top,
            follow_cursor_screen: config.follow_cursor_screen,
            launch_at_login: config.launch_at_login,
            show_dock_icon: config.show_dock_icon,
            app_icon: wisp_ui::AppIconStyle::from_id(&config.app_icon),
            auto_check_updates: config.auto_check_updates,
        };
        view.typography = TypographyOptions {
            editor_font_family: &config.editor_font_family,
            ui_font_family: &config.ui_font_family,
            ui_font_size: config.ui_font_size.clamp(10, 24),
        };
        Ok(view)
    }
}

impl UiModel for AppView<'_> {
    fn workspace_name(&self) -> &str {
        &self.model.workspace().name
    }

    fn document_count(&self) -> usize {
        self.model.workspace().documents.len()
    }

    fn document(&self, index: usize) -> Option<DocumentView<'_>> {
        let document = self.model.workspace().documents.get(index)?;
        Some(DocumentView {
            id: &document.id,
            name: &document.name,
            block_count: document.blocks.len(),
            current_block_index: document.current_block_index,
            dirty: self.model.document_is_dirty(&document.id),
            pinned: document.pinned,
        })
    }

    fn block(&self, document_index: usize, block_index: usize) -> Option<BlockView<'_>> {
        let block = self
            .model
            .workspace()
            .documents
            .get(document_index)?
            .blocks
            .get(block_index)?;
        Some(BlockView {
            id: &block.id,
            language: self.model.effective_language(block),
            language_auto: block.language_mode == LanguageMode::Auto,
            stored_text: &block.content,
            revision: self.model.block_revision(&block.id),
        })
    }

    fn active_document_index(&self) -> Option<usize> {
        (!self.model.workspace().documents.is_empty())
            .then_some(self.model.workspace().current_document_index)
    }

    fn open_tab_count(&self) -> usize {
        self.model.open_document_ids().len()
    }

    fn open_tab_document(&self, tab: usize) -> Option<usize> {
        self.model.open_document_index(tab)
    }

    fn active_editor(&self) -> Option<EditorView<'_>> {
        if !self.model.active_document_is_open() {
            return None;
        }
        let editor = self.model.editor().ok()?;
        let editor_text = self.editor_text.as_ref()?;
        let block = self.model.workspace().current_document()?.current_block()?;
        Some(EditorView {
            text: editor_text,
            selection: SelectionView::new(
                text_position(editor.selection.start),
                text_position(editor.selection.end),
            ),
            revision: self.model.block_revision(&block.id),
        })
    }

    fn active_matching_brackets(&self) -> Option<(TextPosition, TextPosition)> {
        if !self.model.active_document_is_open() {
            return None;
        }
        let editor = self.model.editor().ok()?;
        let (open, close) = editor.matching_bracket()?;
        Some((text_position(open), text_position(close)))
    }

    fn options(&self) -> EditorOptions {
        EditorOptions {
            line_ending: ui_line_ending(self.model.line_ending()),
            indent: ui_indent(self.indent),
            font_size: self.font_size,
            line_height_percent: self.line_height_percent,
            show_line_numbers: self.show_line_numbers,
            word_wrap: self.word_wrap,
            show_color_swatches: self.show_color_swatches,
            markdown_live_preview: self.markdown_live_preview,
            show_boundary_whitespace: self.show_boundary_whitespace,
            show_control_characters: self.show_control_characters,
            rainbow_brackets: self.rainbow_brackets,
            caret_blink: self.caret_blink,
        }
    }

    fn window_options(&self) -> WindowOptions {
        self.window_options
    }

    fn shortcuts(&self) -> &[ShortcutView<'static>] {
        crate::shortcuts::SHORTCUTS
    }

    fn global_hotkey_display(&self) -> &str {
        self.global_hotkey_display
    }

    fn global_hotkey_status(&self) -> Option<&str> {
        self.global_hotkey_status
    }

    fn typography(&self) -> TypographyOptions<'_> {
        self.typography
    }

    fn search_result_count(&self) -> usize {
        self.model.search_results().len()
    }

    fn search_result(&self, index: usize) -> Option<SearchResultView<'_>> {
        let result = self.model.search_results().get(index)?;
        Some(SearchResultView {
            document_index: result.document_index,
            block_index: result.block_index,
            line: result.line,
            column: result.column,
            preview: &result.preview,
        })
    }

    fn block_line_annotation(&self, block_index: usize, line_index: usize) -> Option<&str> {
        let cache = self.math_annotations?;
        let doc = self.model.workspace().current_document()?;
        let block = doc.blocks.get(block_index)?;
        if !block.language.trim().eq_ignore_ascii_case("math") {
            return None;
        }
        let (_, lines) = cache.get(&block.id)?;
        lines.get(line_index)?.as_ref().map(|r| r.display.as_str())
    }

    fn todo_block_view(
        &self,
        document_index: usize,
        block_index: usize,
    ) -> Option<wisp_ui::TodoBlockView> {
        let list = self
            .model
            .todo_list_for_block(document_index, block_index)?;
        let (today_label, yesterday_label) = wisp_core::TodoList::today_and_yesterday_labels();
        let groups = list.grouped_indices_today();
        let mut items = Vec::with_capacity(list.items.len());
        for (bucket_idx, indices) in groups.into_iter().enumerate() {
            let bucket = match bucket_idx {
                0 => wisp_ui::TodoBucket::Today,
                1 => wisp_ui::TodoBucket::Yesterday,
                _ => wisp_ui::TodoBucket::Earlier,
            };
            for item_index in indices {
                if let Some(item) = list.items.get(item_index) {
                    items.push(wisp_ui::TodoItemView {
                        item_index,
                        text: item.text.clone(),
                        done: item.done,
                        bucket,
                        time_label: list.item_time_label_today(item_index),
                    });
                }
            }
        }
        Some(wisp_ui::TodoBlockView {
            today_label,
            yesterday_label,
            items,
        })
    }

    fn diff_summary(&self) -> DiffSummaryView {
        let Some(result) = self.diff_result else {
            return DiffSummaryView {
                ignore_whitespace: self.diff_options.ignore_whitespace,
                only_changes: self.diff_options.only_changes,
                ..DiffSummaryView::default()
            };
        };
        DiffSummaryView {
            added: result.added_count,
            removed: result.removed_count,
            modified: result.modified_count,
            left_lines: result.left_lines,
            right_lines: result.right_lines,
            hunk_count: result.hunk_rows.len(),
            active_hunk: self
                .diff_active_hunk
                .filter(|&idx| idx < result.hunk_rows.len()),
            ignore_whitespace: self.diff_options.ignore_whitespace,
            only_changes: self.diff_options.only_changes,
        }
    }

    fn diff_row_count(&self) -> usize {
        self.diff_result.map_or(0, |r| r.rows.len())
    }

    fn diff_row(&self, index: usize) -> Option<DiffRowView<'_>> {
        let row = self.diff_result?.rows.get(index)?;
        let kind = match row.kind {
            ModelDiffRowKind::Equal => DiffRowKind::Equal,
            ModelDiffRowKind::Added => DiffRowKind::Added,
            ModelDiffRowKind::Removed => DiffRowKind::Removed,
            ModelDiffRowKind::Modified => DiffRowKind::Modified,
            ModelDiffRowKind::Collapsed => DiffRowKind::Collapsed,
        };
        Some(DiffRowView {
            left_line: row.left_line,
            right_line: row.right_line,
            left_text: &row.left_text,
            right_text: &row.right_text,
            kind,
            left_highlights: &row.left_highlights,
            right_highlights: &row.right_highlights,
            collapsed_id: row.collapsed_id,
        })
    }

    fn diff_pane_selection(&self, pane: DiffPane) -> DiffPaneSelection {
        match pane {
            DiffPane::Left => self.diff_left_selection,
            DiffPane::Right => self.diff_right_selection,
        }
    }

    fn diff_language(&self) -> &str {
        self.diff_manual_language
            .unwrap_or_else(|| self.diff_result.map_or("text", |r| r.language_hint))
    }

    fn diff_language_is_manual(&self) -> bool {
        self.diff_manual_language.is_some()
    }

    fn diff_active_hunk_rows(&self) -> Option<(usize, usize)> {
        let idx = self.diff_active_hunk?;
        self.diff_result?.hunk_rows.get(idx).copied()
    }

    fn diff_hunk_start_at_row(&self, row_index: usize) -> Option<usize> {
        self.diff_result?
            .hunks
            .iter()
            .position(|h| h.row_start == row_index)
    }

    fn diff_pane_label(&self, pane: DiffPane) -> Option<&str> {
        match pane {
            DiffPane::Left => self.diff_left_label,
            DiffPane::Right => self.diff_right_label,
        }
    }

    fn diff_image_compare(&self) -> Option<wisp_ui::DiffImageCompareView<'_>> {
        if self.diff_left_image.is_none() && self.diff_right_image.is_none() {
            return None;
        }
        fn to_view(img: &DiffImageBuffer) -> wisp_ui::DiffImagePaneView<'_> {
            wisp_ui::DiffImagePaneView {
                orig_width: img.orig_width,
                orig_height: img.orig_height,
                width: img.width,
                height: img.height,
                file_size: img.file_size,
                format_label: &img.format_label,
                rgba: &img.rgba,
            }
        }
        let (
            diff_width,
            diff_height,
            diff_rgba,
            changed_pixels,
            total_pixels,
            diff_percent,
            dimensions_match,
        ) = if let Some(res) = self.diff_image_result {
            (
                res.diff_width,
                res.diff_height,
                Some(res.diff_rgba.as_slice()),
                res.changed_pixels,
                res.total_pixels,
                res.diff_percent,
                res.dimensions_match,
            )
        } else {
            (0, 0, None, 0, 0, 0.0, true)
        };
        Some(wisp_ui::DiffImageCompareView {
            left: self.diff_left_image.map(to_view),
            right: self.diff_right_image.map(to_view),
            diff_width,
            diff_height,
            diff_rgba,
            changed_pixels,
            total_pixels,
            diff_percent,
            dimensions_match,
        })
    }

    fn diff_folder_summary(&self) -> Option<wisp_ui::FolderDiffSummaryView<'_>> {
        if self.diff_folder_drilldown {
            return None;
        }
        let folder = self.diff_folder_result?;
        Some(wisp_ui::FolderDiffSummaryView {
            left_root: &folder.left_root,
            right_root: &folder.right_root,
            only_left: folder.only_left,
            only_right: folder.only_right,
            modified: folder.modified,
            equal: folder.equal,
            entry_count: folder.entries.len(),
            truncated: folder.truncated,
        })
    }

    fn diff_folder_entry(&self, index: usize) -> Option<wisp_ui::FolderDiffEntryView<'_>> {
        let entry = self.diff_folder_result?.entries.get(index)?;
        let status = match entry.status {
            ModelFolderDiffStatus::OnlyLeft => wisp_ui::FolderDiffStatus::OnlyLeft,
            ModelFolderDiffStatus::OnlyRight => wisp_ui::FolderDiffStatus::OnlyRight,
            ModelFolderDiffStatus::Modified => wisp_ui::FolderDiffStatus::Modified,
            ModelFolderDiffStatus::Equal => wisp_ui::FolderDiffStatus::Equal,
        };
        Some(wisp_ui::FolderDiffEntryView {
            index,
            relative_path: &entry.relative_path,
            status,
            left_size: entry.left_size,
            right_size: entry.right_size,
        })
    }

    fn diff_can_return_to_folder(&self) -> bool {
        self.diff_folder_drilldown && self.diff_folder_result.is_some()
    }

    fn text_tool_view(&self) -> TextToolView<'_> {
        self.text_tool_view
    }

    fn text_tool_input_lines(&self) -> Option<&dyn TextLines> {
        self.text_tool_input
            .as_ref()
            .map(|text| text as &dyn TextLines)
    }

    fn text_tool_output_line_count(&self) -> usize {
        self.text_tool_output_lines.len()
    }

    fn text_tool_output_line(&self, index: usize) -> Option<&str> {
        self.text_tool_output_lines.get(index).map(String::as_str)
    }

    fn codec_tool_view(&self) -> CodecToolView<'_> {
        self.codec_tool_view
    }

    fn codec_tool_input_lines(&self) -> Option<&dyn TextLines> {
        self.codec_tool_input
            .as_ref()
            .map(|text| text as &dyn TextLines)
    }

    fn codec_tool_output_line_count(&self) -> usize {
        self.codec_tool_output_lines.len()
    }

    fn codec_tool_output_line(&self, index: usize) -> Option<&str> {
        self.codec_tool_output_lines.get(index).map(String::as_str)
    }

    fn time_tool_view(&self) -> TimeToolView<'_> {
        self.time_tool_view
    }

    fn time_tool_input_lines(&self) -> Option<&dyn TextLines> {
        self.time_tool_input
            .as_ref()
            .map(|text| text as &dyn TextLines)
    }

    fn time_tool_output_line_count(&self) -> usize {
        self.time_tool_output_lines.len()
    }

    fn time_tool_output_line(&self, index: usize) -> Option<&str> {
        self.time_tool_output_lines.get(index).map(String::as_str)
    }

    fn jwt_tool_view(&self) -> JwtToolView<'_> {
        self.jwt_tool_view
    }

    fn jwt_tool_input_lines(&self) -> Option<&dyn TextLines> {
        self.jwt_tool_input
            .as_ref()
            .map(|text| text as &dyn TextLines)
    }

    fn jwt_tool_output_line_count(&self) -> usize {
        self.jwt_tool_output_lines.len()
    }

    fn jwt_tool_output_line(&self, index: usize) -> Option<&str> {
        self.jwt_tool_output_lines.get(index).map(String::as_str)
    }

    fn url_tool_view(&self) -> UrlToolView<'_> {
        self.url_tool_view
    }

    fn url_tool_input_lines(&self) -> Option<&dyn TextLines> {
        self.url_tool_input
            .as_ref()
            .map(|text| text as &dyn TextLines)
    }

    fn url_tool_output_line_count(&self) -> usize {
        self.url_tool_output_lines.len()
    }

    fn url_tool_output_line(&self, index: usize) -> Option<&str> {
        self.url_tool_output_lines.get(index).map(String::as_str)
    }

    fn regex_tool_view(&self) -> RegexToolView<'_> {
        self.regex_tool_view
    }

    fn regex_tool_input_lines(&self) -> Option<&dyn TextLines> {
        self.regex_tool_input
            .as_ref()
            .map(|text| text as &dyn TextLines)
    }

    fn regex_tool_output_line_count(&self) -> usize {
        self.regex_tool_output_lines.len()
    }

    fn regex_tool_output_line(&self, index: usize) -> Option<&str> {
        self.regex_tool_output_lines.get(index).map(String::as_str)
    }

    fn json_tool_view(&self) -> JsonToolView<'_> {
        self.json_tool_view
    }

    fn json_tool_input_lines(&self) -> Option<&dyn TextLines> {
        self.json_tool_input
            .as_ref()
            .map(|text| text as &dyn TextLines)
    }

    fn json_tool_output_line_count(&self) -> usize {
        self.json_tool_output_lines.len()
    }

    fn json_tool_output_line(&self, index: usize) -> Option<&str> {
        self.json_tool_output_lines.get(index).map(String::as_str)
    }

    fn update_view(&self) -> UpdateView<'_> {
        self.update_view
    }
}

pub(crate) const fn model_line_ending(ending: LineEnding) -> ModelLineEnding {
    match ending {
        LineEnding::Lf => ModelLineEnding::Lf,
        LineEnding::CrLf => ModelLineEnding::CrLf,
    }
}

pub(crate) const fn model_indent(indent: IndentStyle) -> ModelIndentStyle {
    match indent {
        IndentStyle::Tabs => ModelIndentStyle::Tabs,
        IndentStyle::Spaces(width) => ModelIndentStyle::Spaces(width),
    }
}

const fn ui_line_ending(ending: ModelLineEnding) -> LineEnding {
    match ending {
        ModelLineEnding::Lf => LineEnding::Lf,
        ModelLineEnding::CrLf => LineEnding::CrLf,
    }
}

const fn ui_indent(indent: ModelIndentStyle) -> IndentStyle {
    match indent {
        ModelIndentStyle::Tabs => IndentStyle::Tabs,
        ModelIndentStyle::Spaces(width) => IndentStyle::Spaces(width),
    }
}

fn text_position((line, column): (usize, usize)) -> TextPosition {
    TextPosition::new(line, column)
}

fn without_line_ending(text: &str) -> &str {
    let Some(text) = text.strip_suffix('\n') else {
        return text;
    };
    text.strip_suffix('\r').unwrap_or(text)
}

fn remove_owned_line_ending(text: &mut String) {
    if text.ends_with('\n') {
        text.pop();
        if text.ends_with('\r') {
            text.pop();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::PersistentSession;
    use anyhow::Context;
    use tempfile::TempDir;
    use wisp_core::Block;

    fn active_block(model: &AppModel) -> &Block {
        model
            .workspace()
            .current_document()
            .and_then(wisp_core::Document::current_block)
            .expect("test model has an active block")
    }

    #[test]
    fn editor_text_preserves_logical_lines_without_terminators() -> Result<()> {
        let mut block = Block::new("text");
        block.set_content("a\r\nb\n界🙂\n");
        let editor = Editor::from_block(&block);
        let text = EditorText::new(&editor);

        assert_eq!(text.line_count(), 4);
        assert_eq!(text.line(0).context("missing first line")?, "a");
        assert_eq!(text.line(1).context("missing second line")?, "b");
        assert_eq!(text.line(2).context("missing Unicode line")?, "界🙂");
        assert_eq!(text.line(3).context("missing trailing empty line")?, "");
        assert!(text.line(4).is_none());

        let empty = Editor::new();
        let empty = EditorText::new(&empty);
        assert_eq!(empty.line_count(), 1);
        assert_eq!(empty.line(0).context("empty Rope lost its line")?, "");

        let mut bare_cr = Block::new("text");
        bare_cr.set_content("keep this carriage return\r");
        let bare_cr = Editor::from_block(&bare_cr);
        assert_eq!(
            EditorText::new(&bare_cr)
                .line(0)
                .context("bare-CR line is missing")?,
            "keep this carriage return\r"
        );

        let long_line = "界".repeat(2_048);
        let mut fragmented = Block::new("text");
        fragmented.set_content(format!("{long_line}\r\nlast\r"));
        let fragmented = Editor::from_block(&fragmented);
        let fragmented = EditorText::new(&fragmented);
        assert_eq!(fragmented.line_count(), 3);
        let fragmented_first = fragmented.line(0).context("fragmented line is missing")?;
        assert!(matches!(&fragmented_first, Cow::Owned(_)));
        assert_eq!(fragmented_first, long_line);
        assert_eq!(
            fragmented.line(1).context("fragmented tail is missing")?,
            "last\r"
        );
        assert_eq!(
            fragmented
                .line(2)
                .context("Rope trailing empty line is missing")?,
            ""
        );
        Ok(())
    }

    #[test]
    fn syntax_projection_rejects_fragmented_long_lines_before_copying_them() {
        let long_line = "界".repeat(wisp_syntax::MAX_LINE_CHARS + 1);
        let mut block = Block::new("rust");
        block.set_content(format!("{long_line}\r\nnext"));
        let editor = Editor::from_block(&block);
        let text = EditorText::new(&editor);

        assert!(matches!(
            text.syntax_line(0, wisp_syntax::MAX_LINE_CHARS),
            Some(SyntaxLine::TooLong)
        ));
        assert_eq!(
            text.syntax_line(1, wisp_syntax::MAX_LINE_CHARS),
            Some(SyntaxLine::Complete(Cow::Borrowed("next")))
        );
    }

    #[test]
    fn same_length_edit_changes_revision_without_materializing_full_text() -> Result<()> {
        let mut model = AppModel::empty()?;
        model.insert("前🙂needle")?;
        let before = AppView::new(&model, 4)?;
        let before_revision = before
            .active_editor()
            .context("open note lost its editor")?
            .revision;

        model.select_all()?;
        model.insert("前🙂planet")?;
        let after = AppView::new(&model, 4)?;
        let editor = after
            .active_editor()
            .context("edited note lost its editor")?;
        assert!(editor.revision > before_revision);
        assert_eq!(
            editor.text.line(0).context("edited line is missing")?,
            "前🙂planet"
        );
        Ok(())
    }

    #[test]
    fn block_projection_separates_auto_mode_from_its_effective_language() -> Result<()> {
        let mut model = AppModel::empty()?;
        model.insert("{\"mode\":\"quick-note\",\"local\":true}")?;
        assert!(model.refresh_language_detections(1));

        let automatic_view = AppView::new(&model, 4)?;
        let automatic = automatic_view
            .block(0, 0)
            .context("automatic block is missing")?;
        assert!(automatic.language_auto);
        assert_eq!(automatic.language, "json");

        model.set_language("text")?;
        let manual_view = AppView::new(&model, 4)?;
        let manual = manual_view.block(0, 0).context("manual block is missing")?;
        assert!(!manual.language_auto);
        assert_eq!(manual.language, "text");
        Ok(())
    }

    #[test]
    fn manual_filename_like_hint_enters_auto_pipeline_only_after_explicit_switch() -> Result<()> {
        const MANUAL_HINT: &str = "Dockerfile.py";
        const JSON: &str = r#"{"kind":"json","ok":true}"#;

        let directory = TempDir::new()?;
        let mut session = PersistentSession::load(Some(directory.path()))?;
        session.model.set_language(MANUAL_HINT)?;
        session.model.insert(JSON)?;
        assert!(session.save()?);

        let mut session = PersistentSession::load(Some(directory.path()))?;
        let block = active_block(&session.model);
        assert_eq!(block.language, MANUAL_HINT);
        assert_eq!(block.language_mode, LanguageMode::Manual);
        assert_eq!(session.model.effective_language(block), MANUAL_HINT);
        assert!(!session.model.has_pending_language_detection());
        {
            let view = AppView::from_config(&session.model, &session.config)?;
            let projected = view.block(0, 0).expect("manual block must be projected");
            assert_eq!(projected.language, MANUAL_HINT);
            assert!(!projected.language_auto);
        }

        session.model.set_language_auto()?;
        assert!(session.model.has_pending_language_detection());
        let mut changed = false;
        while session.model.has_pending_language_detection() {
            changed |= session.model.refresh_language_detections(8);
        }
        assert!(changed);
        assert!(!session.model.has_pending_language_detection());
        let block = active_block(&session.model);
        assert_eq!(session.model.effective_language(block), "json");
        assert_eq!(block.language, MANUAL_HINT);
        assert_eq!(block.language_mode, LanguageMode::Auto);
        {
            let view = AppView::from_config(&session.model, &session.config)?;
            let projected = view.block(0, 0).expect("auto block must be projected");
            assert_eq!(projected.language, "json");
            assert!(projected.language_auto);
        }
        assert!(session.save()?);

        let mut reloaded = PersistentSession::load(Some(directory.path()))?;
        let block = active_block(&reloaded.model);
        assert_eq!(block.language, MANUAL_HINT);
        assert_eq!(block.language_mode, LanguageMode::Auto);
        assert!(reloaded.model.has_pending_language_detection());
        let mut changed = false;
        while reloaded.model.has_pending_language_detection() {
            changed |= reloaded.model.refresh_language_detections(8);
        }
        assert!(changed);
        assert!(!reloaded.model.has_pending_language_detection());
        let block = active_block(&reloaded.model);
        assert_eq!(reloaded.model.effective_language(block), "json");
        assert_eq!(block.language, MANUAL_HINT);
        {
            let view = AppView::from_config(&reloaded.model, &reloaded.config)?;
            let projected = view
                .block(0, 0)
                .expect("reloaded auto block must be projected");
            assert_eq!(projected.language, "json");
            assert!(projected.language_auto);
        }
        assert!(!reloaded.needs_save());
        Ok(())
    }

    #[test]
    fn closed_tabs_keep_selection_but_hide_editor_and_map_ids_in_constant_time() -> Result<()> {
        let mut model = AppModel::empty()?;
        model.new_document()?;
        model.new_document()?;
        model.reorder_document(2, 0)?;

        let view = AppView::new(&model, 0)?;
        assert_eq!(view.open_tab_count(), 3);
        assert_eq!(view.open_tab_document(0), Some(2));
        assert_eq!(view.open_tab_document(1), Some(0));
        assert_eq!(view.open_tab_document(2), Some(1));
        assert_eq!(view.options().indent, IndentStyle::Tabs);

        model.close_document(2)?;
        model.close_document(0)?;
        model.close_document(1)?;
        let closed = AppView::new(&model, 4)?;
        assert_eq!(closed.active_document_index(), Some(1));
        assert_eq!(closed.open_tab_count(), 0);
        assert!(closed.active_editor().is_none());
        Ok(())
    }
}
