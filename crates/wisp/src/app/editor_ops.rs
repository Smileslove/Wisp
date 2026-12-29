//! Note/block editing commands, clipboard operations, async formatting,
//! in-block find/replace, Math Block evaluation cache, and block action execution.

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
use wisp_tools::transforms;
use wisp_ui::{BlockTransformAction, UiAction};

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
        const MAX_FIND_SEED_CHARS: usize = 5000;
        let seed = match self.session.model.selected_text()? {
            Some(selected) => (!selected.is_empty()
                && !selected.contains('\n')
                && !selected.contains('\r')
                && selected.chars().count() <= MAX_FIND_SEED_CHARS)
                .then_some(selected),
            None => self.session.model.word_under_cursor()?,
        };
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

    pub(super) fn is_active_block_markdown_locked(&self) -> bool {
        let Some(doc) = self.session.model.workspace().current_document() else {
            return false;
        };
        let Some(block) = doc.blocks.get(doc.current_block_index) else {
            return false;
        };
        let lang = self.session.model.effective_language(block);
        self.shell.is_markdown_locked(&block.id, lang)
    }

    pub(super) fn select_all_smart(&mut self) -> Result<()> {
        if self.shell.all_blocks_selected {
            return Ok(());
        }
        // In Markdown live preview, Cmd+A / Ctrl+A inside a fenced code block
        // selects the code block body first; pressing again expands to the full block.
        if self.active_markdown_preview_block_index().is_some() {
            if let Ok(editor) = self.session.model.editor() {
                let source = editor.content.to_string();
                let cursor =
                    wisp_ui::TextPosition::new(editor.selection.end.0, editor.selection.end.1);
                let current_range = editor.selection.range();
                if let Some((start, end)) =
                    wisp_ui::markdown_fenced_code_inner_range(&source, cursor)
                {
                    let target = ((start.line, start.column), (end.line, end.column));
                    if current_range != target {
                        self.session.model.select_range(target.0, target.1)?;
                        return Ok(());
                    }
                }
            }
        }
        if self.session.model.active_document_block_count() > 1
            && self.session.model.is_active_block_fully_selected()?
        {
            self.shell.all_blocks_selected = true;
        } else {
            self.session.model.select_all()?;
        }
        Ok(())
    }

    pub(super) fn run_command(&mut self, command: Command) -> Result<()> {
        if !matches!(command, Command::SelectAll | Command::Copy) {
            self.shell.all_blocks_selected = false;
        }
        match command {
            Command::Settings => self.apply_ui_action(UiAction::ToggleSettingsMenu)?,
            Command::Sidebar => self.toggle_sidebar(),
            Command::Search => self.apply_ui_action(UiAction::FocusSearch)?,
            Command::ZoomIn => self.zoom_interface(1),
            Command::ZoomOut => self.zoom_interface(-1),
            Command::ZoomReset => self.reset_zoom(),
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
            Command::ToggleMarkdownPreview if self.session.model.has_open_documents() => {
                if let Some(index) = self
                    .session
                    .model
                    .workspace()
                    .current_document()
                    .map(|document| document.current_block_index)
                {
                    self.apply_ui_action(UiAction::ToggleMarkdownPreview(index))?;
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
            Command::Undo
                if (!self.shell.editor_focused || !self.session.model.has_open_documents())
                    && self.session.model.has_deleted_documents() =>
            {
                self.apply_ui_action(UiAction::UndoDeleteDocument)?;
            }
            _ if self.shell.editor_focused && self.session.model.has_open_documents() => {
                match command {
                    Command::Undo => {
                        if !self.session.model.undo()? && self.shell.has_undo_delete_banner() {
                            self.apply_ui_action(UiAction::UndoDeleteDocument)?;
                        }
                    }
                    Command::Redo => {
                        self.session.model.redo()?;
                    }
                    Command::SelectAll => {
                        self.select_all_smart()?;
                    }
                    Command::Copy => self.copy_selection()?,
                    Command::Cut => {
                        if !self.is_active_block_markdown_locked() {
                            self.cut_selection()?;
                        }
                    }
                    Command::Paste => {
                        if !self.is_active_block_markdown_locked() {
                            self.paste()?;
                        }
                    }
                    Command::PastePlain => {
                        if !self.is_active_block_markdown_locked() {
                            self.paste_plain()?;
                        }
                    }
                    Command::DeleteLine => {
                        if !self.is_active_block_markdown_locked() {
                            self.session.model.delete_lines()?;
                        }
                    }
                    Command::ToggleCase => {
                        if !self.is_active_block_markdown_locked() {
                            self.session.model.toggle_case()?;
                        }
                    }
                    Command::ToggleComment => {
                        if !self.is_active_block_markdown_locked() {
                            self.session.model.toggle_comment()?;
                        }
                    }
                    Command::ToggleBlockComment => {
                        if !self.is_active_block_markdown_locked() {
                            self.session.model.toggle_block_comment()?;
                        }
                    }
                    Command::IndentLines => {
                        if !self.is_active_block_markdown_locked() {
                            let indent_spaces = self.session.config.indent_spaces;
                            self.session.model.indent_lines(indent_spaces)?;
                        }
                    }
                    Command::OutdentLines => {
                        if !self.is_active_block_markdown_locked() {
                            let indent_spaces = self.session.config.indent_spaces;
                            self.session.model.outdent_selection(indent_spaces)?;
                        }
                    }
                    Command::MoveParagraphUp => {
                        self.shell.all_blocks_selected = false;
                        self.session.model.move_paragraph_up(false)?;
                        self.shell.request_reveal_caret();
                    }
                    Command::MoveParagraphDown => {
                        self.shell.all_blocks_selected = false;
                        self.session.model.move_paragraph_down(false)?;
                        self.shell.request_reveal_caret();
                    }
                    Command::SelectParagraphUp => {
                        self.shell.all_blocks_selected = false;
                        self.session.model.move_paragraph_up(true)?;
                        self.shell.request_reveal_caret();
                    }
                    Command::SelectParagraphDown => {
                        self.shell.all_blocks_selected = false;
                        self.session.model.move_paragraph_down(true)?;
                        self.shell.request_reveal_caret();
                    }
                    Command::Format if !self.is_active_block_markdown_locked() => {
                        self.start_format()?;
                    }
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
        let is_todo = self
            .session
            .model
            .workspace()
            .current_document()
            .and_then(|doc| doc.blocks.get(block_index))
            .is_some_and(|block| wisp_core::is_todo_language(&block.language));
        let Some(text) = self.session.model.block_text(block_index)? else {
            return Ok(());
        };
        let exported = if is_todo {
            wisp_core::TodoList::from_storage_str(&text).to_markdown_today()
        } else {
            text
        };
        if let Ok(cb) = self.clipboard_mut() {
            let _ = cb.set_text(exported);
        }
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
            let _ = cb.set_text(copy_value);
        }
        Ok(())
    }

    /// When the active block is a Math Block and the caret sits at the end of a
    /// line ending with a single trailing `=` (not an assignment), accept the
    /// evaluated result directly into the text (e.g. `1 + 1 =` -> `1 + 1 = 2`).
    pub(super) fn try_accept_math_trailing_equals(&mut self) -> Result<bool> {
        let Some(block_id) = self
            .session
            .model
            .workspace()
            .current_document()
            .and_then(|doc| doc.blocks.get(doc.current_block_index))
            .filter(|block| block.language.trim().eq_ignore_ascii_case("math"))
            .map(|block| block.id.clone())
        else {
            return Ok(false);
        };
        let (line_idx, ends_with_space, can_complete) = {
            let Ok(editor) = self.session.model.editor() else {
                return Ok(false);
            };
            if editor.selection.start != editor.selection.end {
                return Ok(false);
            }
            let (line_idx, col) = editor.selection.end;
            if line_idx >= editor.content.len_lines() {
                return Ok(false);
            }
            let raw_line = editor.content.line(line_idx).to_string();
            let line_without_nl = raw_line.trim_end_matches(['\r', '\n']);
            if col != line_without_nl.chars().count() {
                return Ok(false);
            }
            (
                line_idx,
                line_without_nl.ends_with(' '),
                math::is_trailing_equals_completion_line(line_without_nl),
            )
        };
        if !can_complete {
            return Ok(false);
        }
        self.sync_math_annotations();
        let Some(copy_value) = self
            .math_cache
            .get(&block_id)
            .and_then(|(_, lines)| lines.get(line_idx))
            .and_then(|entry| entry.as_ref())
            .map(|entry| entry.copy_value.clone())
        else {
            return Ok(false);
        };
        let insert = if ends_with_space {
            copy_value
        } else {
            format!(" {copy_value}")
        };
        self.session.model.insert(&insert)?;
        Ok(true)
    }

    pub(super) fn zoom_interface(&mut self, delta: i32) {
        let next_ui = self
            .session
            .config
            .ui_font_size
            .saturating_add_signed(delta);
        let next_editor = self.session.config.font_size.saturating_add_signed(delta);
        self.session.set_ui_font_size(next_ui);
        self.session.set_editor_font_size(next_editor);
        self.shell.request_reveal_caret();
        self.request_redraw();
    }

    pub(super) fn reset_zoom(&mut self) {
        let default_ui = wisp_ui::TypographyOptions::default().ui_font_size;
        let default_editor = wisp_ui::EditorOptions::default().font_size;
        self.session.set_ui_font_size(default_ui);
        self.session.set_editor_font_size(default_editor);
        self.shell.request_reveal_caret();
        self.request_redraw();
    }

    pub(super) fn zoom_editor_font(&mut self, delta: i32) -> bool {
        let previous = self.session.config.font_size;
        let next = previous.saturating_add_signed(delta);
        self.session.set_editor_font_size(next);
        let current = self.session.config.font_size;
        if current == previous {
            return false;
        }
        self.shell.request_reveal_caret();
        true
    }

    pub(super) fn execute_block_action(
        &mut self,
        block_index: usize,
        action: BlockTransformAction,
    ) -> Result<()> {
        if !self.session.model.has_open_documents() {
            return Ok(());
        }
        self.session.model.select_block(block_index)?;
        self.shell.editor_focused = true;
        if self.is_active_block_markdown_locked() {
            return Ok(());
        }
        match action {
            BlockTransformAction::Format => {
                self.start_format()?;
            }
            transform => {
                let result =
                    self.session
                        .model
                        .transform_selection_or_block(|input| match transform {
                            BlockTransformAction::JsonMinify => transforms::json_minify(input),
                            BlockTransformAction::JsonEscape => Ok(transforms::json_escape(input)),
                            BlockTransformAction::JsonUnescape => transforms::json_unescape(input),
                            BlockTransformAction::LinesSortAsc => {
                                Ok(transforms::sort_lines(input, false))
                            }
                            BlockTransformAction::LinesSortDesc => {
                                Ok(transforms::sort_lines(input, true))
                            }
                            BlockTransformAction::LinesDedupe => {
                                Ok(transforms::dedupe_lines(input))
                            }
                            BlockTransformAction::LinesRemoveEmpty => {
                                Ok(transforms::remove_empty_lines(input))
                            }
                            BlockTransformAction::LinesTrim => Ok(transforms::trim_lines(input)),
                            BlockTransformAction::Format => Ok(input.to_owned()),
                        });
                if let Err(error) = result {
                    self.action_error = Some(concise_error(&error));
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
        let is_markdown = self.is_active_block_markdown();
        let text = if is_markdown {
            self.read_markdown_clipboard()?
        } else {
            self.clipboard_mut()?
                .get_text()
                .context("clipboard does not contain readable text")?
        };
        self.insert_pasted_text(text)
    }

    pub(super) fn paste_plain(&mut self) -> Result<()> {
        let text = self
            .clipboard_mut()?
            .get_text()
            .context("clipboard does not contain readable text")?;
        self.insert_pasted_text(text)
    }

    pub(super) fn is_active_block_markdown(&self) -> bool {
        let Some(doc) = self.session.model.workspace().current_document() else {
            return false;
        };
        let Some(block) = doc.blocks.get(doc.current_block_index) else {
            return false;
        };
        let lang_hint = self.session.model.effective_language(block);
        matches!(
            wisp_syntax::Language::from_hint(lang_hint),
            wisp_syntax::Language::Markdown
        )
    }

    /// Returns true when the active block is Markdown, there is no selection, and the caret's
    /// line starts with a Markdown unordered/ordered list marker (so Tab indents the list item
    /// instead of inserting spaces mid-line).
    pub(super) fn is_active_markdown_list_item_cursor(&self) -> bool {
        if !self.is_active_block_markdown() {
            return false;
        }
        let Ok(editor) = self.session.model.editor() else {
            return false;
        };
        if !editor.selection.is_cursor() {
            return false;
        }
        let line_idx = editor.selection.end.0;
        if line_idx >= editor.content.len_lines() {
            return false;
        }
        let raw_line = editor.content.line(line_idx).to_string();
        let mut s = raw_line.trim_end_matches(['\r', '\n']);
        loop {
            s = s.trim_start_matches([' ', '\t']);
            if let Some(rest) = s.strip_prefix('>') {
                s = rest;
            } else {
                break;
            }
        }
        if s.starts_with("- ") || s.starts_with("* ") || s.starts_with("+ ") {
            return true;
        }
        let digits = s.bytes().take_while(|b| b.is_ascii_digit()).count();
        digits > 0 && (s[digits..].starts_with(". ") || s[digits..].starts_with(") "))
    }

    fn read_markdown_clipboard(&mut self) -> Result<String> {
        let cb = self.clipboard_mut()?;
        let plain_text = cb.get_text().ok();
        // 1. Rich HTML on clipboard -> convert to clean Markdown when structure is present.
        if let Ok(html) = cb.get().html() {
            if let Some(md) =
                crate::markdown_paste::html_to_markdown_if_rich(&html, plain_text.as_deref())
            {
                return Ok(md);
            }
        }
        // 2. Non-empty plain text takes precedence when present (e.g. copied text/code).
        if let Some(text) = plain_text.filter(|t| !t.is_empty()) {
            return Ok(text);
        }
        // 3. Clipboard image (screenshot / copied image) -> inline Base64 PNG Data URI.
        if let Ok(img) = cb.get_image() {
            if let Ok(md_img) = crate::markdown_paste::rgba_image_to_markdown_data_uri(
                img.width,
                img.height,
                img.bytes.as_ref(),
            ) {
                return Ok(md_img);
            }
        }
        anyhow::bail!("clipboard does not contain readable text or image")
    }

    fn insert_pasted_text(&mut self, text: String) -> Result<()> {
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
