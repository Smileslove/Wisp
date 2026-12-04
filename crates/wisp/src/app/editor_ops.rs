//! Note/block editing commands, clipboard operations, async formatting,
//! in-block find/replace, Math Block evaluation cache, and Command Palette execution.

use super::{concise_error, WispApp, LANGUAGE_DETECT_DELAY};
use crate::format_worker::{FormatJob, FormatToken};
use crate::model::LineEnding as ModelLineEnding;
use crate::shortcuts::Command;
use anyhow::{Context, Result};
use std::sync::Arc;
use std::time::Instant;
use wisp_core::LanguageMode;
use wisp_editor::{CharSelection as EditorCharSelection, EditBatch, TextEdit};
use wisp_format::{
    map_selection, CancellationToken, CharSelection as FormatSelection, FormatError, FormatOutcome,
    FormatRequest, FormatScope, FormatStyle, IndentStyle as FormatIndentStyle, LanguageOrigin,
    LineEnding as FormatLineEnding,
};
use wisp_syntax::Language;
use wisp_tools::math;
use wisp_tools::transforms::{self, PaletteCommandId};
use wisp_ui::{DiffPane, ToolKind, UiAction};

impl WispApp {
    pub(super) fn format_style(&self) -> FormatStyle {
        let indent = match self.session.config.indent_spaces {
            0 => FormatIndentStyle::Tabs,
            width => FormatIndentStyle::Spaces(width),
        };
        let line_ending = match self.session.model.line_ending() {
            ModelLineEnding::Lf => FormatLineEnding::Lf,
            ModelLineEnding::CrLf => FormatLineEnding::CrLf,
        };
        FormatStyle {
            indent,
            line_ending,
        }
    }

    pub(super) fn start_format(&mut self) -> Result<()> {
        self.cancel_ime_composition();

        // Resolve the active automatic language before capturing the immutable job.
        // Detection is bounded and prioritizes the active block.
        self.session.model.refresh_language_detections(1);
        let (block_id, block_revision, language_revision, language, origin, raw_hint) = {
            let model = &self.session.model;
            let block = model
                .workspace()
                .current_document()
                .and_then(|document| document.current_block())
                .context("workspace has no active block to format")?;
            let language = Language::from_hint(model.effective_language(block));
            let origin = match block.language_mode {
                LanguageMode::Auto => LanguageOrigin::Automatic,
                LanguageMode::Manual => LanguageOrigin::Manual,
            };
            let raw_hint = (block.language_mode == LanguageMode::Manual)
                .then(|| Arc::<str>::from(block.language.as_str()));
            (
                block.id.clone(),
                model.block_revision(&block.id),
                model.language_detection_revision(),
                language,
                origin,
                raw_hint,
            )
        };
        let source = Arc::<str>::from(self.session.model.editor()?.get_content());
        let selection = self.session.model.editor()?.selection_offsets();
        let selection_only = !selection.is_cursor();
        let scope = if selection_only {
            FormatScope::Selection(selection.range())
        } else {
            FormatScope::WholeBlock
        };
        let style = self.format_style();

        self.next_format_request = self.next_format_request.wrapping_add(1).max(1);
        let request_id = self.next_format_request;
        self.format_worker.submit(FormatJob {
            token: FormatToken {
                request_id,
                block_id,
                block_revision,
                language_revision,
                style,
            },
            request: FormatRequest {
                language,
                language_origin: origin,
                raw_language_hint: raw_hint,
                text: source,
                selection: FormatSelection::new(selection.anchor, selection.head),
                scope,
                style,
            },
            cancel: CancellationToken::default(),
        })?;
        self.active_format_request = Some(request_id);
        self.format_status = Some(if selection_only {
            "正在格式化选区…".to_owned()
        } else {
            "正在格式化当前块…".to_owned()
        });
        self.request_redraw();
        Ok(())
    }

    pub(super) fn finish_format(&mut self) -> Result<()> {
        let completions = self.format_worker.try_complete()?;
        let mut redraw = false;
        for completion in completions {
            if self.active_format_request != Some(completion.token.request_id) {
                continue;
            }
            self.active_format_request = None;
            self.format_status = None;
            redraw = true;

            let snapshot_is_current = self
                .session
                .model
                .workspace()
                .current_document()
                .and_then(|document| document.current_block())
                .is_some_and(|block| block.id == completion.token.block_id)
                && self
                    .session
                    .model
                    .block_revision(&completion.token.block_id)
                    == completion.token.block_revision
                && self.session.model.language_detection_revision()
                    == completion.token.language_revision
                && self.format_style() == completion.token.style
                && self.session.model.editor()?.get_content() == completion.source.as_ref();
            if !snapshot_is_current {
                continue;
            }

            match completion.result {
                Err(FormatError::Cancelled) => {}
                Err(error) => self.action_error = Some(error.to_string()),
                Ok(FormatOutcome::Unchanged { .. }) => {}
                Ok(FormatOutcome::Changed {
                    edits, selection, ..
                }) => {
                    // Cursor movement does not invalidate a formatting snapshot. Map the
                    // current live selection through the verified replacements; otherwise
                    // preserve the provider's explicit post-format selection semantics.
                    let live = self.session.model.editor()?.selection_offsets();
                    let mapped = if live.anchor == completion.selection.anchor
                        && live.head == completion.selection.head
                    {
                        selection
                    } else {
                        map_selection(&edits, FormatSelection::new(live.anchor, live.head))?
                    };
                    let edits = edits
                        .into_iter()
                        .map(|edit| TextEdit::new(edit.range, edit.removed, edit.replacement))
                        .collect();
                    let batch = EditBatch::new(
                        edits,
                        EditorCharSelection::new(live.anchor, live.head),
                        EditorCharSelection::new(mapped.anchor, mapped.head),
                    );
                    if self.session.model.apply_format_batch(
                        &completion.token.block_id,
                        completion.token.block_revision,
                        completion.source.as_ref(),
                        batch,
                    )? {
                        self.language_detection_due = self
                            .session
                            .model
                            .has_pending_language_detection()
                            .then_some(Instant::now() + LANGUAGE_DETECT_DELAY);
                    }
                }
            }
        }
        if redraw {
            self.request_redraw();
        }
        Ok(())
    }

    pub(super) fn open_find_bar(&mut self, show_replace: bool) -> Result<()> {
        let seed = self
            .session
            .model
            .selected_text()?
            .filter(|s| !s.is_empty() && !s.contains('\n') && !s.contains('\r'));
        self.shell.open_find(show_replace, seed.as_deref());
        self.refresh_find_matches()?;
        Ok(())
    }

    pub(super) fn refresh_find_matches(&mut self) -> Result<()> {
        let query = self.shell.find_query().to_owned();
        let case_sensitive = self.shell.find_case_sensitive();
        let matches = self
            .session
            .model
            .find_matches_in_active_block(&query, case_sensitive)?;
        if matches.is_empty() {
            self.shell.find_set_matches(0, None);
            return Ok(());
        }
        let sel = self.session.model.editor()?.selection_offsets().range();
        let current = matches
            .iter()
            .position(|&(s, e)| s == sel.start && e == sel.end);
        self.shell.find_set_matches(matches.len(), current);
        Ok(())
    }

    pub(super) fn run_find_step(&mut self, forward: bool, include_current: bool) -> Result<()> {
        let query = self.shell.find_query().to_owned();
        let case_sensitive = self.shell.find_case_sensitive();
        let (total, current) = self.session.model.find_in_active_block(
            &query,
            case_sensitive,
            forward,
            include_current,
        )?;
        self.shell.find_set_matches(total, current);
        if current.is_some() {
            self.shell.request_reveal_caret();
        }
        Ok(())
    }

    pub(super) fn expand_active_block(&mut self) {
        if let Some(block_id) = self
            .session
            .model
            .workspace()
            .current_document()
            .and_then(|doc| doc.current_block())
            .map(|b| b.id.clone())
        {
            self.shell.expand_block(&block_id);
        }
    }

    pub(super) fn run_command(&mut self, command: Command) -> Result<()> {
        if !matches!(command, Command::SelectAll | Command::Copy) {
            self.shell.all_blocks_selected = false;
        }
        match command {
            Command::Palette => self.open_palette(),
            Command::Settings => self.apply_ui_action(UiAction::ToggleSettingsMenu)?,
            Command::Sidebar => self.toggle_sidebar(),
            Command::Search => self.apply_ui_action(UiAction::FocusSearch)?,
            Command::Find if self.session.model.has_open_documents() => {
                self.open_find_bar(false)?;
            }
            Command::Replace if self.session.model.has_open_documents() => {
                self.open_find_bar(true)?;
            }
            Command::NewNote => self.apply_ui_action(UiAction::NewDocument)?,
            Command::RenameNote if !self.session.model.workspace().documents.is_empty() => {
                let index = self.session.model.workspace().current_document_index;
                self.apply_ui_action(UiAction::StartRenameDocument(index))?;
            }
            Command::NewBlockAfter if self.session.model.has_open_documents() => {
                self.cancel_ime_composition();
                self.session.model.new_block_after_current()?;
                self.shell.editor_focused = true;
                self.shell.request_reveal_caret();
            }
            Command::NewBlockBefore if self.session.model.has_open_documents() => {
                self.cancel_ime_composition();
                self.session.model.new_block_before_current()?;
                self.shell.editor_focused = true;
                self.shell.request_reveal_caret();
            }
            Command::NewBlockAtEnd if self.session.model.has_open_documents() => {
                self.apply_ui_action(UiAction::NewBlock)?;
            }
            Command::NewBlockAtStart if self.session.model.has_open_documents() => {
                self.cancel_ime_composition();
                self.session.model.new_block_at_start()?;
                self.shell.scroll_y = 0.0;
                self.shell.editor_focused = true;
                self.shell.request_reveal_caret();
            }
            Command::SplitBlock if self.session.model.has_open_documents() => {
                self.cancel_ime_composition();
                self.session.model.split_current_block_at_cursor()?;
                self.expand_active_block();
                self.shell.editor_focused = true;
                self.shell.request_reveal_caret();
            }
            Command::MergeBlockWithPrevious if self.session.model.has_open_documents() => {
                self.cancel_ime_composition();
                if self.session.model.merge_current_block_with_previous()? {
                    self.expand_active_block();
                    self.shell.editor_focused = true;
                    self.shell.request_reveal_caret();
                }
            }
            Command::ToggleBlockCollapse if self.session.model.has_open_documents() => {
                if let Some(index) = self
                    .session
                    .model
                    .workspace()
                    .current_document()
                    .map(|document| document.current_block_index)
                {
                    self.apply_ui_action(UiAction::ToggleCollapseBlock(index))?;
                }
            }
            Command::OpenLanguageMenu if self.session.model.has_open_documents() => {
                self.apply_ui_action(UiAction::ToggleLanguageMenu)?;
            }
            Command::DeleteBlock if self.session.model.has_open_documents() => {
                if let Some(index) = self
                    .session
                    .model
                    .workspace()
                    .current_document()
                    .map(|document| document.current_block_index)
                {
                    self.apply_ui_action(UiAction::DeleteBlock(index))?;
                }
            }
            Command::MoveBlockUp if self.session.model.has_open_documents() => {
                if let Some(index) = self
                    .session
                    .model
                    .workspace()
                    .current_document()
                    .map(|document| document.current_block_index)
                {
                    self.apply_ui_action(UiAction::MoveBlockUp(index))?;
                }
            }
            Command::MoveBlockDown if self.session.model.has_open_documents() => {
                if let Some(index) = self
                    .session
                    .model
                    .workspace()
                    .current_document()
                    .map(|document| document.current_block_index)
                {
                    self.apply_ui_action(UiAction::MoveBlockDown(index))?;
                }
            }
            Command::ToggleWordWrap => {
                let next = !self.session.config.word_wrap;
                self.apply_ui_action(UiAction::SetWordWrap(next))?;
            }
            Command::Quit => {
                self.quit_requested = true;
            }
            Command::CloseTab if self.session.model.has_open_documents() => {
                self.apply_ui_action(UiAction::CloseDocument(
                    self.session.model.workspace().current_document_index,
                ))?;
            }
            Command::ReopenTab => self.apply_ui_action(UiAction::ReopenClosedDocument)?,
            Command::Save => self.save_now()?,
            _ if self.shell.search_focused => self.handle_search_command(command)?,
            _ if self.shell.editor_focused && self.session.model.has_open_documents() => {
                match command {
                    Command::Undo => {
                        self.session.model.undo()?;
                    }
                    Command::Redo => {
                        self.session.model.redo()?;
                    }
                    Command::SelectAll => {
                        if self.shell.all_blocks_selected {
                            // Keep whole-note selection active on repeated Cmd+A / Ctrl+A.
                        } else if self.session.model.active_document_block_count() > 1
                            && self.session.model.is_active_block_fully_selected()?
                        {
                            self.shell.all_blocks_selected = true;
                        } else {
                            self.session.model.select_all()?;
                        }
                    }
                    Command::Copy => self.copy_selection()?,
                    Command::Cut => self.cut_selection()?,
                    Command::Paste => self.paste()?,
                    Command::DeleteLine => {
                        self.session.model.delete_lines()?;
                    }
                    Command::Format => self.start_format()?,
                    _ => {}
                }
            }
            _ => {}
        }
        Ok(())
    }

    pub(super) fn sync_math_annotations(&mut self) {
        let Some(doc) = self.session.model.workspace().current_document() else {
            return;
        };
        let active_index = doc.current_block_index;
        let mut updates: Vec<(String, u64, String)> = Vec::new();
        for (idx, block) in doc.blocks.iter().enumerate() {
            if !block.language.trim().eq_ignore_ascii_case("math") {
                continue;
            }
            let rev = self.session.model.block_revision(&block.id);
            let up_to_date = self
                .math_cache
                .get(&block.id)
                .is_some_and(|(cached_rev, _)| *cached_rev == rev);
            if !up_to_date {
                let content = if idx == active_index {
                    self.session
                        .model
                        .editor()
                        .map(|editor| editor.get_content())
                        .unwrap_or_else(|_| block.content.clone())
                } else {
                    block.content.clone()
                };
                updates.push((block.id.clone(), rev, content));
            }
        }
        for (block_id, rev, content) in updates {
            let evaluated = math::evaluate_math_block(&content);
            self.math_cache.insert(block_id, (rev, evaluated));
        }
    }

    pub(super) fn copy_full_block(&mut self, block_index: usize) -> Result<()> {
        let Some(text) = self.session.model.block_text(block_index)? else {
            return Ok(());
        };
        let line_count = text.split('\n').count().max(1);
        if let Ok(cb) = self.clipboard_mut() {
            let _ = cb.set_text(text);
        }
        self.format_status = Some(format!("已复制整块（{line_count} 行）"));
        Ok(())
    }

    pub(super) fn copy_math_annotation(&mut self, block_index: usize, line: usize) -> Result<()> {
        self.sync_math_annotations();
        let Some(block_id) = self
            .session
            .model
            .workspace()
            .current_document()
            .and_then(|doc| doc.blocks.get(block_index))
            .map(|block| block.id.clone())
        else {
            return Ok(());
        };
        let Some(copy_value) = self
            .math_cache
            .get(&block_id)
            .and_then(|(_, lines)| lines.get(line))
            .and_then(|entry| entry.as_ref())
            .map(|entry| entry.copy_value.clone())
        else {
            return Ok(());
        };
        if let Ok(cb) = self.clipboard_mut() {
            let _ = cb.set_text(copy_value.clone());
        }
        self.format_status = Some(format!("已复制：{copy_value}"));
        Ok(())
    }

    pub(super) fn open_palette(&mut self) {
        self.cancel_ime_composition();
        self.sidebar_dragging = false;
        self.editor_drag = None;
        self.shell.open_palette();
        self.refresh_palette_entries();
        self.reset_caret();
    }

    pub(super) fn close_palette(&mut self) {
        self.cancel_ime_composition();
        self.shell.close_palette();
        self.shell.editor_focused = self.session.model.has_open_documents();
        self.normalize_restored_focus();
        self.reset_caret();
    }

    pub(super) fn refresh_palette_entries(&mut self) {
        let (scope, sample) = if !self.session.model.has_open_documents() {
            ("全局命令", None)
        } else if let Ok(Some(selected)) = self.session.model.selected_text() {
            let trimmed = selected.trim();
            let sample =
                (!trimmed.is_empty() && trimmed.chars().count() <= 128).then(|| trimmed.to_owned());
            ("作用于选区", sample)
        } else {
            let sample = self.session.model.editor().ok().and_then(|editor| {
                if editor.content.len_chars() <= 128 {
                    let text = editor.get_content();
                    let trimmed = text.trim();
                    (!trimmed.is_empty()).then(|| trimmed.to_owned())
                } else {
                    None
                }
            });
            ("作用于当前块", sample)
        };
        self.palette_scope_label = scope.to_owned();
        self.palette_entries =
            transforms::filter_palette_commands(self.shell.palette_query(), sample.as_deref());
        self.shell.palette_sync_count(self.palette_entries.len());
    }

    pub(super) fn execute_palette_index(&mut self, index: usize) -> Result<()> {
        let Some(entry) = self.palette_entries.get(index).cloned() else {
            return Ok(());
        };
        self.close_palette();
        match entry.id {
            PaletteCommandId::NewMathBlock => {
                if self.session.model.has_open_documents() {
                    self.apply_ui_action(UiAction::NewBlock)?;
                    self.apply_ui_action(UiAction::SetLanguage("math"))?;
                }
            }
            PaletteCommandId::SwitchToMathBlock => {
                if self.session.model.has_open_documents() {
                    self.apply_ui_action(UiAction::SetLanguage("math"))?;
                }
            }
            PaletteCommandId::BlockCopy => {
                if let Some(index) = self
                    .session
                    .model
                    .workspace()
                    .current_document()
                    .map(|doc| doc.current_block_index)
                {
                    self.apply_ui_action(UiAction::CopyBlock(index))?;
                }
            }
            PaletteCommandId::BlockToggleCollapse => {
                if let Some(index) = self
                    .session
                    .model
                    .workspace()
                    .current_document()
                    .map(|doc| doc.current_block_index)
                {
                    self.apply_ui_action(UiAction::ToggleCollapseBlock(index))?;
                }
            }
            PaletteCommandId::BlockMoveUp => {
                if let Some(index) = self
                    .session
                    .model
                    .workspace()
                    .current_document()
                    .map(|doc| doc.current_block_index)
                {
                    self.apply_ui_action(UiAction::MoveBlockUp(index))?;
                }
            }
            PaletteCommandId::BlockMoveDown => {
                if let Some(index) = self
                    .session
                    .model
                    .workspace()
                    .current_document()
                    .map(|doc| doc.current_block_index)
                {
                    self.apply_ui_action(UiAction::MoveBlockDown(index))?;
                }
            }
            PaletteCommandId::ToolOpenDiff => {
                self.apply_ui_action(UiAction::SelectTool(ToolKind::Diff))?;
            }
            PaletteCommandId::ToolDiffSendLeft => {
                if let Some(index) = self
                    .session
                    .model
                    .workspace()
                    .current_document()
                    .map(|doc| doc.current_block_index)
                {
                    if let Some(text) = self.session.model.block_text(index)? {
                        self.tools.diff.set_pane_text(DiffPane::Left, text);
                        self.tools.diff.recompute();
                        self.shell.diff_focused_pane = DiffPane::Right;
                        self.apply_ui_action(UiAction::SelectTool(ToolKind::Diff))?;
                        self.format_status = Some("已发送当前块到左侧原文本".to_owned());
                    }
                }
            }
            PaletteCommandId::ToolDiffSendRight => {
                if let Some(index) = self
                    .session
                    .model
                    .workspace()
                    .current_document()
                    .map(|doc| doc.current_block_index)
                {
                    if let Some(text) = self.session.model.block_text(index)? {
                        self.tools.diff.set_pane_text(DiffPane::Right, text);
                        self.tools.diff.recompute();
                        self.shell.diff_focused_pane = DiffPane::Left;
                        self.apply_ui_action(UiAction::SelectTool(ToolKind::Diff))?;
                        self.format_status = Some("已发送当前块到右侧新文本".to_owned());
                    }
                }
            }
            PaletteCommandId::AppFormat => {
                if self.session.model.has_open_documents() {
                    self.start_format()?;
                }
            }
            PaletteCommandId::AppNewNote => {
                self.apply_ui_action(UiAction::NewDocument)?;
            }
            PaletteCommandId::AppNewBlock => {
                if self.session.model.has_open_documents() {
                    self.apply_ui_action(UiAction::NewBlock)?;
                }
            }
            PaletteCommandId::AppToggleTheme => {
                self.toggle_theme();
            }
            PaletteCommandId::AppToggleSidebar => {
                self.toggle_sidebar();
            }
            PaletteCommandId::AppToggleAlwaysOnTop => {
                let next = !self.session.config.always_on_top;
                self.apply_ui_action(UiAction::SetAlwaysOnTop(next))?;
                self.format_status = Some(if next {
                    "已钉住窗口（始终置顶）".to_owned()
                } else {
                    "已取消置顶（点击其他软件自动隐藏）".to_owned()
                });
            }
            PaletteCommandId::AppToggleWordWrap => {
                let next = !self.session.config.word_wrap;
                self.apply_ui_action(UiAction::SetWordWrap(next))?;
            }
            PaletteCommandId::AppOpenSettings => {
                self.apply_ui_action(UiAction::ToggleSettingsMenu)?;
            }
            id => {
                if !self.session.model.has_open_documents() {
                    self.action_error = Some("请先打开或新建一篇笔记".to_owned());
                } else if let Some(generated) = transforms::generate_value(id) {
                    self.session.model.insert(generated)?;
                } else {
                    match self.session.model.transform_selection_or_block(|input| {
                        transforms::apply_text_transform(id, input)
                    }) {
                        Ok(_) => {}
                        Err(error) => {
                            self.action_error = Some(concise_error(&error));
                        }
                    }
                }
            }
        }
        self.reset_caret();
        self.request_redraw();
        Ok(())
    }

    pub(super) fn copy_selection(&mut self) -> Result<()> {
        if self.shell.all_blocks_selected {
            let text = self.session.model.all_blocks_text()?;
            self.clipboard_mut()?
                .set_text(text)
                .context("clipboard rejected copied text")?;
            self.clipboard_whole_line = None;
            return Ok(());
        }
        let Some((text, whole_line)) = self.session.model.copy_selection_or_line()? else {
            return Ok(());
        };
        self.clipboard_mut()?
            .set_text(text.clone())
            .context("clipboard rejected copied text")?;
        self.clipboard_whole_line = whole_line.then_some(text);
        Ok(())
    }

    pub(super) fn cut_selection(&mut self) -> Result<()> {
        if self.shell.all_blocks_selected {
            let text = self.session.model.all_blocks_text()?;
            self.clipboard_mut()?
                .set_text(text)
                .context("clipboard rejected cut text")?;
            self.clipboard_whole_line = None;
            self.session.model.clear_all_blocks()?;
            self.shell.all_blocks_selected = false;
            self.shell.scroll_y = 0.0;
            self.shell.scroll_x = 0.0;
            return Ok(());
        }
        let Some((text, whole_line)) = self.session.model.copy_selection_or_line()? else {
            return Ok(());
        };
        // Clipboard success comes first: a clipboard failure must never delete user text.
        self.clipboard_mut()?
            .set_text(text.clone())
            .context("clipboard rejected cut text")?;
        self.clipboard_whole_line = whole_line.then_some(text);
        if whole_line {
            self.session.model.delete_lines()?;
        } else {
            self.session.model.cut_selection()?;
        }
        Ok(())
    }

    pub(super) fn paste(&mut self) -> Result<()> {
        let text = self
            .clipboard_mut()?
            .get_text()
            .context("clipboard does not contain readable text")?;
        if self.shell.all_blocks_selected {
            self.session.model.clear_all_blocks()?;
            self.shell.all_blocks_selected = false;
            self.shell.scroll_y = 0.0;
            self.shell.scroll_x = 0.0;
            self.session.model.insert(text)?;
            return Ok(());
        }
        let is_cursor = self
            .session
            .model
            .editor()
            .is_ok_and(|editor| editor.selection.is_cursor());
        if is_cursor && self.clipboard_whole_line.as_deref() == Some(text.as_str()) {
            self.session.model.insert_lines_above(&text)?;
        } else {
            self.session.model.insert(text)?;
        }
        Ok(())
    }
}
