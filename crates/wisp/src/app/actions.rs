//! Top-level `UiAction` routing between the UI shell, model, editor, and tools.

use super::{concise_error, DiffDrag, EditorDrag, WispApp};
use crate::platform::{autostart, hotkey};
use crate::ui_bridge::{model_indent, model_line_ending};
use anyhow::{Context, Result};
use std::time::Instant;
use wisp_ui::{DiffPane, TodoAction, TodoBucket, TodoInputTarget, UiAction};

impl WispApp {
    pub(super) fn apply_ui_action(&mut self, action: UiAction) -> Result<()> {
        let settings_open = self.shell.settings_is_open();
        if settings_open {
            // A settings control can take focus from a composing search field.
            // Reset the native composition as well as the UI's preedit display.
            self.cancel_ime_composition();
        }
        if self.shell.color_picker_is_open()
            && !matches!(
                action,
                UiAction::OpenColorPicker { .. }
                    | UiAction::ColorPickerSv
                    | UiAction::ColorPickerHue
                    | UiAction::ColorPickerAlpha
                    | UiAction::ColorPickerFormat(_)
                    | UiAction::ColorPickerPreset(_)
                    | UiAction::ApplyColorPicker
                    | UiAction::CloseColorPicker
            )
        {
            self.shell.close_color_picker();
        }
        match action {
            UiAction::ToggleSidebar => self.toggle_sidebar(),
            UiAction::NewDocument => {
                if let Some(prev_id) = self
                    .session
                    .model
                    .workspace()
                    .current_document()
                    .map(|doc| doc.id.clone())
                {
                    self.shell.remember_doc_scroll(&prev_id);
                }
                self.shell.all_blocks_selected = false;
                self.shell.todo_input_cancel();
                self.shell.clear_pending_todo_delete();
                self.cancel_ime_composition();
                self.session.model.new_document()?;
                self.shell.scroll_y = 0.0;
                self.shell.scroll_x = 0.0;
                self.shell.editor_focused = true;
            }
            UiAction::SelectDocument(index) => {
                if let Some(prev_id) = self
                    .session
                    .model
                    .workspace()
                    .current_document()
                    .map(|doc| doc.id.clone())
                {
                    self.shell.remember_doc_scroll(&prev_id);
                }
                self.shell.all_blocks_selected = false;
                self.shell.todo_input_cancel();
                self.shell.clear_pending_todo_delete();
                self.cancel_ime_composition();
                if self.session.model.select_document(index)? {
                    if let Some(next_id) = self
                        .session
                        .model
                        .workspace()
                        .current_document()
                        .map(|doc| doc.id.clone())
                    {
                        self.shell.restore_doc_scroll(&next_id);
                    } else {
                        self.shell.scroll_y = 0.0;
                    }
                    self.shell.scroll_x = 0.0;
                }
                self.shell.editor_focused = true;
            }
            UiAction::SelectBlock(index) => {
                self.shell.all_blocks_selected = false;
                self.cancel_ime_composition();
                self.session.model.select_block(index)?;
                if let Some(block_id) = self
                    .session
                    .model
                    .workspace()
                    .current_document()
                    .and_then(|doc| doc.blocks.get(index))
                    .map(|b| b.id.clone())
                {
                    self.shell.expand_block(&block_id);
                }
                self.shell.editor_focused = true;
            }
            UiAction::NewBlock => {
                self.shell.all_blocks_selected = false;
                self.cancel_ime_composition();
                self.session.model.new_block()?;
                self.shell.editor_focused = true;
                self.shell.request_reveal_caret();
            }
            UiAction::NewTodoBlock => {
                self.shell.all_blocks_selected = false;
                self.cancel_ime_composition();
                let block_index = self.session.model.new_todo_block()?;
                if let Some(block_id) = self
                    .session
                    .model
                    .workspace()
                    .current_document()
                    .and_then(|doc| doc.blocks.get(block_index))
                    .map(|b| b.id.clone())
                {
                    self.shell.expand_block(&block_id);
                    self.shell.todo_input_focus_add(block_id, block_index);
                }
                self.shell.editor_focused = true;
                self.reset_caret();
                self.request_redraw();
                return Ok(());
            }
            UiAction::Todo(todo_action) => {
                self.apply_todo_action(todo_action)?;
                return Ok(());
            }
            UiAction::DeleteBlock(index) => {
                self.shell.all_blocks_selected = false;
                self.shell.todo_input_cancel();
                self.shell.clear_pending_todo_delete();
                self.cancel_ime_composition();
                if let Some(block_id) = self
                    .session
                    .model
                    .workspace()
                    .current_document()
                    .and_then(|doc| doc.blocks.get(index))
                    .map(|b| b.id.clone())
                {
                    self.shell.expand_block(&block_id);
                }
                self.session.model.delete_block(index)?;
                self.shell.editor_focused = self.session.model.has_open_documents();
            }
            UiAction::CopyBlock(index) => {
                self.copy_full_block(index)?;
                self.request_redraw();
                return Ok(());
            }
            UiAction::ToggleCollapseBlock(index) => {
                self.cancel_ime_composition();
                if let Some(block_id) = self
                    .session
                    .model
                    .workspace()
                    .current_document()
                    .and_then(|doc| doc.blocks.get(index))
                    .map(|b| b.id.clone())
                {
                    let collapsed = self.shell.toggle_block_collapsed(&block_id);
                    if !collapsed {
                        self.session.model.select_block(index)?;
                        self.shell.editor_focused = true;
                    }
                }
                self.request_redraw();
                return Ok(());
            }
            UiAction::ToggleMarkdownPreview(index) => {
                self.cancel_ime_composition();
                if let Some((block_id, is_md)) = self
                    .session
                    .model
                    .workspace()
                    .current_document()
                    .and_then(|doc| doc.blocks.get(index))
                    .map(|b| {
                        let lang = self.session.model.effective_language(b);
                        (b.id.clone(), lang.trim().eq_ignore_ascii_case("markdown"))
                    })
                {
                    if is_md {
                        self.shell.toggle_markdown_preview(&block_id);
                        self.session.model.select_block(index)?;
                        self.shell.find_blur();
                        self.shell.editor_focused = true;
                    }
                }
                self.request_redraw();
                return Ok(());
            }
            UiAction::ToggleMarkdownLock(index) => {
                self.cancel_ime_composition();
                if let Some((block_id, is_md)) = self
                    .session
                    .model
                    .workspace()
                    .current_document()
                    .and_then(|doc| doc.blocks.get(index))
                    .map(|b| {
                        let lang = self.session.model.effective_language(b);
                        (b.id.clone(), lang.trim().eq_ignore_ascii_case("markdown"))
                    })
                {
                    if is_md {
                        self.shell.toggle_markdown_lock(&block_id);
                    }
                }
                self.request_redraw();
                return Ok(());
            }
            UiAction::OpenColorPicker {
                block_index,
                line,
                char_start,
                char_end,
                rgba,
                is_rgb_fn,
            } => {
                self.cancel_ime_composition();
                self.shell.open_color_picker(
                    block_index,
                    line,
                    char_start,
                    char_end,
                    rgba,
                    is_rgb_fn,
                );
                self.request_redraw();
                return Ok(());
            }
            UiAction::ColorPickerSv => {
                let (w, h) = self
                    .renderer
                    .as_ref()
                    .map(wisp_ui::UiRenderer::logical_size)
                    .unwrap_or((1000.0, 700.0));
                self.shell.color_picker_pick_sv(w, h);
                self.request_redraw();
                return Ok(());
            }
            UiAction::ColorPickerHue => {
                let (w, h) = self
                    .renderer
                    .as_ref()
                    .map(wisp_ui::UiRenderer::logical_size)
                    .unwrap_or((1000.0, 700.0));
                self.shell.color_picker_pick_hue(w, h);
                self.request_redraw();
                return Ok(());
            }
            UiAction::ColorPickerAlpha => {
                let (w, h) = self
                    .renderer
                    .as_ref()
                    .map(wisp_ui::UiRenderer::logical_size)
                    .unwrap_or((1000.0, 700.0));
                self.shell.color_picker_pick_alpha(w, h);
                self.request_redraw();
                return Ok(());
            }
            UiAction::ColorPickerFormat(code) => {
                self.shell.color_picker_set_format(code);
                self.request_redraw();
                return Ok(());
            }
            UiAction::ColorPickerPreset(rgba) => {
                self.shell.color_picker_set_preset(rgba);
                self.request_redraw();
                return Ok(());
            }
            UiAction::ApplyColorPicker => {
                if let Some((block_index, line, char_start, char_end, formatted)) =
                    self.shell.take_color_picker_replacement()
                {
                    self.session.model.select_block(block_index)?;
                    let new_end = char_start + formatted.chars().count();
                    self.session.model.apply_range_edit(
                        Some(((line, char_start), (line, char_end))),
                        &formatted,
                        (line, new_end),
                        (line, new_end),
                    )?;
                    self.shell.editor_focused = true;
                }
                self.request_redraw();
                return Ok(());
            }
            UiAction::CloseColorPicker => {
                self.shell.close_color_picker();
                self.request_redraw();
                return Ok(());
            }
            UiAction::ToggleMarkdownTask { block_index, line } => {
                self.cancel_ime_composition();
                if let Some(current_line) = self.session.model.block_line_text(block_index, line)? {
                    if let Some((start_col, end_col, ch)) =
                        wisp_ui::toggle_markdown_task_edit(&current_line)
                    {
                        let mut buf = [0u8; 4];
                        let replacement = ch.encode_utf8(&mut buf);
                        if self.session.model.replace_char_range_keep_cursor(
                            line,
                            start_col,
                            end_col,
                            replacement,
                        )? {
                            self.shell.find_blur();
                            self.shell.editor_focused = true;
                        }
                    }
                }
                self.request_redraw();
                return Ok(());
            }
            UiAction::CopyMarkdownCodeBlock {
                block_index,
                start_line,
                line_count,
            } => {
                if let Some(code) =
                    self.session
                        .model
                        .block_lines_text(block_index, start_line, line_count)
                {
                    if let Ok(cb) = self.clipboard_mut() {
                        let _ = cb.set_text(code);
                    }
                    self.shell
                        .mark_markdown_code_copied(block_index, start_line);
                }
                self.request_redraw();
                return Ok(());
            }
            UiAction::CopyMarkdownTable {
                block_index,
                line,
                column,
            } => {
                if let Some(source) = self.session.model.block_text(block_index)? {
                    if let Some((html, plain)) = wisp_ui::export_markdown_table_html(
                        &source,
                        wisp_ui::TextPosition::new(line, column),
                    ) {
                        if let Ok(cb) = self.clipboard_mut() {
                            if cb.set_html(&html, Some(&plain)).is_err() {
                                let _ = cb.set_text(plain);
                            }
                        }
                        self.shell.mark_markdown_code_copied(block_index, line);
                    }
                }
                self.request_redraw();
                return Ok(());
            }
            UiAction::MutateMarkdownTable {
                block_index,
                line,
                column,
                mutation,
            } => {
                self.cancel_ime_composition();
                self.session.model.select_block(block_index)?;
                if self.is_active_block_markdown_locked() {
                    self.request_redraw();
                    return Ok(());
                }
                if let Some(source) = self.session.model.block_text(block_index)? {
                    if let Some(plan) = wisp_ui::mutate_markdown_table(
                        &source,
                        wisp_ui::TextPosition::new(line, column),
                        mutation,
                    ) {
                        let replace = plan
                            .replace
                            .as_ref()
                            .map(|(s, e, _)| ((s.line, s.column), (e.line, e.column)));
                        let inserted = plan
                            .replace
                            .as_ref()
                            .map_or("", |(_, _, text)| text.as_str());
                        self.session.model.apply_range_edit(
                            replace,
                            inserted,
                            (plan.selection_start.line, plan.selection_start.column),
                            (plan.selection_end.line, plan.selection_end.column),
                        )?;
                        self.shell.find_blur();
                        self.shell.editor_focused = true;
                        self.shell.request_reveal_caret();
                    }
                }
                self.request_redraw();
                return Ok(());
            }
            UiAction::MoveBlockUp(index) => {
                if index > 0 {
                    self.shell.todo_input_cancel();
                    self.shell.clear_pending_todo_delete();
                    self.cancel_ime_composition();
                    self.session.model.move_block(index, index - 1)?;
                    self.shell.request_reveal_caret();
                }
            }
            UiAction::MoveBlockDown(index) => {
                let count = self
                    .session
                    .model
                    .workspace()
                    .current_document()
                    .map_or(0, |doc| doc.blocks.len());
                if index + 1 < count {
                    self.shell.todo_input_cancel();
                    self.shell.clear_pending_todo_delete();
                    self.cancel_ime_composition();
                    self.session.model.move_block(index, index + 1)?;
                    self.shell.request_reveal_caret();
                }
            }
            UiAction::StartRenameDocument(index) => {
                self.cancel_ime_composition();
                if let Some(name) = self
                    .session
                    .model
                    .workspace()
                    .documents
                    .get(index)
                    .map(|document| document.name.clone())
                {
                    self.shell.start_rename_document(index, &name);
                }
                self.reset_caret();
                return Ok(());
            }
            UiAction::StartRenameTab(index) => {
                self.start_rename_tab(index);
                return Ok(());
            }
            UiAction::FocusRenameInput => {
                self.shell.clear_rename_selection();
                self.reset_caret();
                return Ok(());
            }
            UiAction::CommitRenameDocument(index) => {
                self.cancel_ime_composition();
                let new_name = self.shell.rename_text().to_owned();
                self.shell.cancel_rename_document();
                self.session.model.rename_document(index, new_name)?;
                self.shell.editor_focused = self.session.model.has_open_documents();
            }
            UiAction::DuplicateDocument(index) => {
                self.cancel_ime_composition();
                if self.session.model.duplicate_document(index)?.is_some() {
                    self.shell.scroll_y = 0.0;
                    self.shell.scroll_x = 0.0;
                    self.shell.editor_focused = self.session.model.has_open_documents();
                }
            }
            UiAction::CloseOtherDocuments(index) => {
                self.cancel_ime_composition();
                if self.session.model.close_other_documents(index)? {
                    self.shell.editor_focused = self.session.model.has_open_documents();
                }
            }
            UiAction::TogglePinDocument(index) => {
                self.shell.close_popup_menu();
                self.session.model.toggle_pin_document(index)?;
            }
            UiAction::CloseDocumentsToRight(index) => {
                self.cancel_ime_composition();
                if self.session.model.close_documents_to_right(index)? {
                    self.shell.editor_focused = self.session.model.has_open_documents();
                }
            }
            UiAction::RequestDeleteDocument(index) => {
                self.cancel_ime_composition();
                self.shell.request_delete_document(index);
                self.request_redraw();
                return Ok(());
            }
            UiAction::ConfirmDeleteDocument(index) => {
                self.cancel_ime_composition();
                self.shell.clear_pending_delete();
                if let Some(deleted_name) = self.session.model.delete_document(index)? {
                    self.shell.show_undo_delete_banner(&deleted_name);
                }
                self.shell.scroll_y = 0.0;
                self.shell.scroll_x = 0.0;
                self.shell.editor_focused = self.session.model.has_open_documents();
            }
            UiAction::CancelDeleteDocument => {
                self.shell.clear_pending_delete();
                self.request_redraw();
                return Ok(());
            }
            UiAction::UndoDeleteDocument => {
                self.cancel_ime_composition();
                self.shell.dismiss_undo_banner();
                if self.session.model.undo_delete_document()?.is_some() {
                    self.shell.scroll_y = 0.0;
                    self.shell.scroll_x = 0.0;
                    self.shell.editor_focused = self.session.model.has_open_documents();
                }
            }
            UiAction::DismissUndoBanner => {
                self.shell.dismiss_undo_banner();
                self.request_redraw();
                return Ok(());
            }
            UiAction::ToggleTheme => self.toggle_theme(),
            UiAction::SetAppearanceMode(mode) => self.set_appearance_mode(mode),
            UiAction::SetTheme(theme) => self.set_theme(theme),
            UiAction::SetEditorFontSize(size) => self.session.set_editor_font_size(size),
            UiAction::SetEditorLineHeight(percent) => {
                self.session.set_editor_line_height_percent(percent)
            }
            UiAction::SetEditorFontFamily(family) => {
                self.session.set_editor_font_family(family);
                self.shell.apply_local(action);
                self.shell.request_reveal_caret();
            }
            UiAction::SetUiFontFamily(family) => {
                self.session.set_ui_font_family(family);
                self.shell.apply_local(action);
                self.shell.request_reveal_caret();
            }
            UiAction::SetUiFontSize(size) => self.session.set_ui_font_size(size),
            UiAction::SetLineNumbers(visible) => self.session.set_line_numbers(visible),
            UiAction::SetWordWrap(enabled) => {
                self.session.set_word_wrap(enabled);
                if enabled {
                    self.shell.scroll_x = 0.0;
                }
                self.shell.request_reveal_caret();
            }
            UiAction::SetColorSwatches(enabled) => self.session.set_color_swatches(enabled),
            UiAction::SetMarkdownLivePreview(enabled) => {
                self.session.set_markdown_live_preview(enabled);
                self.shell.set_markdown_live_preview_default(enabled);
                self.shell.request_reveal_caret();
            }
            UiAction::SetBoundaryWhitespace(enabled) => {
                self.session.set_boundary_whitespace(enabled);
            }
            UiAction::SetControlCharacters(enabled) => {
                self.session.set_control_characters(enabled);
            }
            UiAction::SetRainbowBrackets(enabled) => {
                self.session.set_rainbow_brackets(enabled);
            }
            UiAction::SetCaretBlink(enabled) => {
                self.session.set_caret_blink(enabled);
                if !enabled {
                    self.shell.caret_visible = true;
                }
                self.reset_caret();
            }
            UiAction::SetAlwaysOnTop(enabled) => {
                self.session.set_always_on_top(enabled);
                if let Some(window) = &self.window {
                    window.set_always_on_top(enabled);
                }
                if let Some(tray) = &self.tray {
                    tray.set_always_on_top_checked(enabled);
                }
            }
            UiAction::SetFollowCursorScreen(enabled) => {
                self.session.set_follow_cursor_screen(enabled);
            }
            UiAction::SetLaunchAtLogin(enabled) => match autostart::set_enabled(enabled) {
                Ok(()) => {
                    self.session.set_launch_at_login(enabled);
                }
                Err(error) => {
                    self.action_error = Some(concise_error(&error));
                }
            },
            UiAction::SetShowDockIcon(visible) => {
                self.session.set_show_dock_icon(visible);
                if self.window.is_some() {
                    wisp_ui::set_dock_icon_visible(visible);
                }
                if let Some(window) = &self.window {
                    window.request_focus();
                }
            }
            UiAction::SetAppIcon(style) => {
                self.session.set_app_icon(style.as_id());
                if self.window.is_some() {
                    wisp_ui::set_app_icon_style(style);
                }
            }
            UiAction::SetAutoCheckUpdates(enabled) => {
                self.session.set_auto_check_updates(enabled);
            }
            UiAction::Update(action) => {
                self.apply_update_action(action)?;
            }
            UiAction::CloseDocument(index) => {
                self.cancel_ime_composition();
                self.session.model.close_document(index)?;
                self.shell.editor_focused = self.session.model.has_open_documents();
            }
            UiAction::ReopenClosedDocument => {
                self.cancel_ime_composition();
                self.session.model.reopen_closed_document()?;
                self.shell.editor_focused = self.session.model.has_open_documents();
            }
            UiAction::ShowAllDocuments => {
                self.session.model.show_all_documents();
                self.shell.editor_focused = true;
            }
            UiAction::ReorderDocument { from, to } => {
                self.session.model.reorder_document(from, to)?
            }
            UiAction::ReorderSidebarDocument { from, to } => {
                self.session.model.reorder_sidebar_document(from, to)?
            }
            UiAction::SelectSearchResult(index) => {
                self.cancel_ime_composition();
                self.session
                    .model
                    .refresh_search(&self.shell.search_query)?;
                self.session.model.select_search_result(index)?;
                self.shell.search_focused = false;
                self.shell.editor_focused = true;
            }
            UiAction::SetLanguage("auto") => {
                self.session.model.set_language_auto()?;
                self.language_detection_due = Some(Instant::now());
            }
            UiAction::SetLanguage(language) => {
                self.session.model.set_language(language)?;
                if wisp_core::is_todo_language(language) {
                    if let Some((block_index, block_id)) = self
                        .session
                        .model
                        .workspace()
                        .current_document()
                        .and_then(|doc| {
                            doc.blocks
                                .get(doc.current_block_index)
                                .map(|b| (doc.current_block_index, b.id.clone()))
                        })
                    {
                        self.shell.dismiss_overlays();
                        self.shell.todo_input_focus_add(block_id, block_index);
                        self.shell.editor_focused = true;
                        self.reset_caret();
                        self.request_redraw();
                        return Ok(());
                    }
                }
            }
            UiAction::SetLineEnding(ending) => {
                self.session
                    .model
                    .set_line_ending(model_line_ending(ending))?;
            }
            UiAction::SetIndent(indent) => self.session.set_indent(model_indent(indent)),
            UiAction::EditorPosition {
                block_index,
                line,
                column,
            } => {
                self.cancel_ime_composition();
                self.shell.find_blur();
                let previous_block = self
                    .session
                    .model
                    .workspace()
                    .current_document()
                    .map(|doc| doc.current_block_index);
                let same_block = previous_block == Some(block_index);
                self.session.model.select_block(block_index)?;
                let clicks = self
                    .pointer
                    .map(|(x, y)| self.next_click_count(x, y))
                    .unwrap_or(1);
                match clicks {
                    2 => {
                        let origin = self.session.model.select_word_at(line, column)?;
                        self.editor_drag = Some(EditorDrag::Words {
                            block_index,
                            origin,
                        });
                    }
                    3 => {
                        self.session.model.select_line_at(line)?;
                        self.editor_drag = Some(EditorDrag::Lines {
                            block_index,
                            anchor_line: line,
                        });
                    }
                    _ => {
                        if self.modifiers.shift_key() && same_block {
                            self.session.model.extend_selection_to(line, column)?;
                        } else {
                            self.session.model.move_cursor_to(line, column)?;
                        }
                        let anchor_offset = self.session.model.editor()?.selection_offsets().anchor;
                        self.editor_drag = Some(EditorDrag::Chars {
                            block_index,
                            anchor_offset,
                        });
                    }
                }
                self.drag_scrolled_at = None;
                self.shell.editor_focused = true;
            }
            UiAction::EditorGutter { block_index, line } => {
                self.cancel_ime_composition();
                let previous_block = self
                    .session
                    .model
                    .workspace()
                    .current_document()
                    .map(|doc| doc.current_block_index);
                let same_block = previous_block == Some(block_index);
                self.session.model.select_block(block_index)?;
                let anchor_line = if self.modifiers.shift_key() && same_block {
                    let existing = self.session.model.editor()?.selection.start.0;
                    self.session.model.drag_select_lines(existing, line)?;
                    existing
                } else {
                    self.session.model.select_line_at(line)?;
                    line
                };
                self.editor_drag = Some(EditorDrag::Lines {
                    block_index,
                    anchor_line,
                });
                self.drag_scrolled_at = None;
                self.shell.editor_focused = true;
            }
            UiAction::EditorCut => {
                self.shell.close_popup_menu();
                self.shell.editor_focused = true;
                if !self.is_active_block_markdown_locked() {
                    self.cut_selection()?;
                }
            }
            UiAction::EditorCopy => {
                self.shell.close_popup_menu();
                self.shell.editor_focused = true;
                self.copy_selection()?;
            }
            UiAction::EditorPaste => {
                self.shell.close_popup_menu();
                self.shell.editor_focused = true;
                if !self.is_active_block_markdown_locked() {
                    self.paste()?;
                }
            }
            UiAction::EditorSelectAll => {
                self.shell.close_popup_menu();
                self.shell.editor_focused = true;
                self.select_all_smart()?;
            }
            UiAction::EditorFormat => {
                self.shell.close_popup_menu();
                self.shell.editor_focused = true;
                if !self.is_active_block_markdown_locked() {
                    self.start_format()?;
                }
            }
            UiAction::FindFocusQuery => {
                self.cancel_ime_composition();
                self.shell.find_set_focus(false);
                self.reset_caret();
                self.request_redraw();
                return Ok(());
            }
            UiAction::FindFocusReplace => {
                self.cancel_ime_composition();
                self.shell.find_set_focus(true);
                self.reset_caret();
                self.request_redraw();
                return Ok(());
            }
            UiAction::FindNext => {
                self.run_find_step(true, false)?;
                self.reset_caret();
                self.request_redraw();
                return Ok(());
            }
            UiAction::FindPrev => {
                self.run_find_step(false, false)?;
                self.reset_caret();
                self.request_redraw();
                return Ok(());
            }
            UiAction::FindToggleCase => {
                self.shell.find_toggle_case();
                self.run_find_step(true, true)?;
                self.reset_caret();
                self.request_redraw();
                return Ok(());
            }
            UiAction::FindToggleReplace => {
                self.shell.find_toggle_replace();
                self.reset_caret();
                self.request_redraw();
                return Ok(());
            }
            UiAction::FindReplaceOne => {
                let query = self.shell.find_query().to_owned();
                let replacement = self.shell.find_replacement().to_owned();
                let case_sensitive = self.shell.find_case_sensitive();
                let (_, total, current) = self.session.model.replace_current_match(
                    &query,
                    &replacement,
                    case_sensitive,
                )?;
                self.shell.find_set_matches(total, current);
                self.shell.request_reveal_caret();
                self.reset_caret();
                self.request_redraw();
                return Ok(());
            }
            UiAction::FindReplaceAll => {
                let query = self.shell.find_query().to_owned();
                let replacement = self.shell.find_replacement().to_owned();
                let case_sensitive = self.shell.find_case_sensitive();
                let _ =
                    self.session
                        .model
                        .replace_all_matches(&query, &replacement, case_sensitive)?;
                self.refresh_find_matches()?;
                self.shell.request_reveal_caret();
                self.reset_caret();
                self.request_redraw();
                return Ok(());
            }
            UiAction::StartRecordGlobalHotkey => {
                if self.shell.is_recording_hotkey() {
                    self.shell.stop_recording_hotkey();
                    self.set_hotkey_suspended(false);
                } else {
                    self.hotkey_status = None;
                    self.shell.start_recording_hotkey();
                    self.set_hotkey_suspended(true);
                }
                self.request_redraw();
                return Ok(());
            }
            UiAction::ResetGlobalHotkey => {
                self.shell.stop_recording_hotkey();
                self.set_hotkey_suspended(false);
                self.update_global_hotkey(hotkey::default_hotkey_spec());
                self.request_redraw();
                return Ok(());
            }
            UiAction::FindClose => {
                self.cancel_ime_composition();
                self.shell.close_find();
                self.shell.editor_focused = self.session.model.has_open_documents();
                self.reset_caret();
                self.request_redraw();
                return Ok(());
            }
            UiAction::ToggleBlockActionMenu(_) => {
                self.shell.apply_local(action);
                self.request_redraw();
                return Ok(());
            }
            UiAction::RunBlockAction {
                block_index,
                action: block_action,
            } => {
                self.execute_block_action(block_index, block_action)?;
                return Ok(());
            }
            UiAction::CopyLineAnnotation { block_index, line } => {
                self.copy_math_annotation(block_index, line)?;
                self.request_redraw();
                return Ok(());
            }
            UiAction::ShowTools => {
                self.cancel_ime_composition();
                self.shell.apply_local(action);
                self.refresh_clock_sensitive_tool(self.shell.active_tool);
                self.reset_caret();
                self.request_redraw();
                return Ok(());
            }
            UiAction::SelectTool(tool) => {
                self.cancel_ime_composition();
                self.shell.apply_local(action);
                self.refresh_clock_sensitive_tool(tool);
                self.reset_caret();
                self.request_redraw();
                return Ok(());
            }
            UiAction::DiffFocusPane(_) => {
                self.cancel_ime_composition();
                self.shell.apply_local(action);
                self.reset_caret();
                self.request_redraw();
                return Ok(());
            }
            UiAction::DiffPosition { pane, line, column } => {
                self.cancel_ime_composition();
                let same_pane = self.shell.diff_focused_pane == pane;
                self.shell.apply_local(action);
                let clicks = self
                    .pointer
                    .map(|(x, y)| self.next_click_count(x, y))
                    .unwrap_or(1);
                match clicks {
                    2 => {
                        let origin = self.tools.diff.select_word_at(pane, line, column);
                        self.diff_drag = Some(DiffDrag::Words { pane, origin });
                    }
                    3 => {
                        self.tools.diff.select_line_at(pane, line);
                        self.diff_drag = Some(DiffDrag::Lines {
                            pane,
                            anchor_line: line,
                        });
                    }
                    _ => {
                        let editor = self.tools.diff.editor_mut(pane);
                        if self.modifiers.shift_key() && same_pane {
                            editor.extend_selection_to((line, column));
                        } else {
                            editor.move_cursor_to((line, column));
                        }
                        let anchor_offset = editor.selection_offsets().anchor;
                        self.diff_drag = Some(DiffDrag::Chars {
                            pane,
                            anchor_offset,
                        });
                    }
                }
                self.drag_scrolled_at = None;
                self.reset_caret();
                self.request_redraw();
                return Ok(());
            }
            UiAction::DiffGutter { pane, line } => {
                self.cancel_ime_composition();
                let same_pane = self.shell.diff_focused_pane == pane;
                self.shell.apply_local(action);
                let anchor_line = if self.modifiers.shift_key() && same_pane {
                    let existing = self.tools.diff.editor(pane).selection.start.0;
                    self.tools.diff.drag_select_lines(pane, existing, line);
                    existing
                } else {
                    self.tools.diff.select_line_at(pane, line);
                    line
                };
                self.diff_drag = Some(DiffDrag::Lines { pane, anchor_line });
                self.drag_scrolled_at = None;
                self.reset_caret();
                self.request_redraw();
                return Ok(());
            }
            UiAction::DiffPastePane(pane) => {
                self.shell.close_popup_menu();
                self.shell.diff_focused_pane = pane;
                if let Ok(pasted) = self
                    .clipboard_mut()
                    .and_then(|cb| cb.get_text().context("clipboard unavailable"))
                {
                    self.tools.diff.set_pane_text(pane, pasted);
                    self.tools.diff.recompute();
                }
                self.reset_caret();
                self.request_redraw();
                return Ok(());
            }
            UiAction::DiffPasteAtCursor(pane) => {
                self.shell.close_popup_menu();
                self.shell.diff_focused_pane = pane;
                if let Ok(pasted) = self
                    .clipboard_mut()
                    .and_then(|cb| cb.get_text().context("clipboard unavailable"))
                {
                    self.tools.diff.editor_mut(pane).insert(pasted);
                    self.tools.diff.recompute();
                }
                self.reset_caret();
                self.request_redraw();
                return Ok(());
            }
            UiAction::DiffClearPane(pane) => {
                self.shell.close_popup_menu();
                self.shell.diff_focused_pane = pane;
                self.tools.diff.clear_pane_meta(pane);
                self.tools.diff.set_pane_text(pane, String::new());
                self.tools.diff.recompute();
                self.reset_caret();
                self.request_redraw();
                return Ok(());
            }
            UiAction::DiffCopyPane(pane) => {
                self.shell.close_popup_menu();
                let text = self.tools.diff.selected_text(pane);
                if let Ok(clipboard) = self.clipboard_mut() {
                    let _ = clipboard.set_text(text);
                }
                self.request_redraw();
                return Ok(());
            }
            UiAction::DiffCopyAllPane(pane) => {
                self.shell.close_popup_menu();
                let text = self.tools.diff.editor(pane).get_content();
                if let Ok(clipboard) = self.clipboard_mut() {
                    let _ = clipboard.set_text(text);
                }
                self.request_redraw();
                return Ok(());
            }
            UiAction::DiffCutPane(pane) => {
                self.shell.close_popup_menu();
                self.shell.diff_focused_pane = pane;
                if let Some(cut) = self.tools.diff.peek_selection_or_line(pane) {
                    // Clipboard write must succeed before deleting user text.
                    if self
                        .clipboard_mut()
                        .and_then(|cb| cb.set_text(cut).context("clipboard rejected cut text"))
                        .is_ok()
                    {
                        self.tools.diff.delete_selection_or_line(pane);
                    }
                }
                self.reset_caret();
                self.request_redraw();
                return Ok(());
            }
            UiAction::DiffDeleteSelection(pane) => {
                self.shell.close_popup_menu();
                self.shell.diff_focused_pane = pane;
                self.tools.diff.delete_selection_or_line(pane);
                self.reset_caret();
                self.request_redraw();
                return Ok(());
            }
            UiAction::DiffSelectAllPane(pane) => {
                self.shell.close_popup_menu();
                self.shell.diff_focused_pane = pane;
                self.tools.diff.select_all(pane);
                self.reset_caret();
                self.request_redraw();
                return Ok(());
            }
            UiAction::DiffUndoPane(pane) => {
                self.shell.close_popup_menu();
                self.shell.diff_focused_pane = pane;
                if self.tools.diff.editor_mut(pane).undo() {
                    self.tools.diff.recompute();
                }
                self.reset_caret();
                self.request_redraw();
                return Ok(());
            }
            UiAction::DiffRedoPane(pane) => {
                self.shell.close_popup_menu();
                self.shell.diff_focused_pane = pane;
                if self.tools.diff.editor_mut(pane).redo() {
                    self.tools.diff.recompute();
                }
                self.reset_caret();
                self.request_redraw();
                return Ok(());
            }
            UiAction::DiffCopyPatch => {
                let patch = self.tools.diff.unified_patch();
                if !patch.is_empty() {
                    if let Ok(clipboard) = self.clipboard_mut() {
                        let _ = clipboard.set_text(patch);
                    }
                }
                self.request_redraw();
                return Ok(());
            }
            UiAction::DiffFormatBoth => {
                if self
                    .tools
                    .diff
                    .format_both(self.session.config.indent_spaces)
                {
                    self.reset_caret();
                }
                self.request_redraw();
                return Ok(());
            }
            UiAction::DiffSemanticJson => {
                if self.tools.diff.semantic_sort_both() {
                    self.reset_caret();
                }
                self.request_redraw();
                return Ok(());
            }
            UiAction::DiffApplyHunk {
                hunk_index,
                to_right,
            } => {
                if self.tools.diff.apply_hunk(hunk_index, to_right) {
                    self.reset_caret();
                }
                self.request_redraw();
                return Ok(());
            }
            UiAction::DiffExpandFold(fold_id) => {
                self.tools.diff.expand_fold(fold_id);
                self.request_redraw();
                return Ok(());
            }
            UiAction::DiffSelectLanguage(lang_id) => {
                self.tools.diff.set_manual_language(lang_id);
                self.shell.diff_lang_menu_open = false;
                self.request_redraw();
                return Ok(());
            }
            UiAction::DiffSwap => {
                std::mem::swap(
                    &mut self.tools.diff.left_editor,
                    &mut self.tools.diff.right_editor,
                );
                std::mem::swap(
                    &mut self.tools.diff.left_label,
                    &mut self.tools.diff.right_label,
                );
                std::mem::swap(
                    &mut self.tools.diff.left_path,
                    &mut self.tools.diff.right_path,
                );
                std::mem::swap(
                    &mut self.tools.diff.left_image,
                    &mut self.tools.diff.right_image,
                );
                std::mem::swap(
                    &mut self.tools.diff.left_dir,
                    &mut self.tools.diff.right_dir,
                );
                self.tools.diff.recompute_folder_diff();
                self.tools.diff.recompute_image_diff();
                self.tools.diff.expanded_folds.clear();
                self.tools.diff.recompute();
                self.reset_caret();
                self.request_redraw();
                return Ok(());
            }
            UiAction::DiffClearAll => {
                self.tools.diff.clear_pane_meta(DiffPane::Left);
                self.tools.diff.clear_pane_meta(DiffPane::Right);
                self.tools.diff.set_pane_text(DiffPane::Left, String::new());
                self.tools
                    .diff
                    .set_pane_text(DiffPane::Right, String::new());
                self.tools.diff.expanded_folds.clear();
                self.shell.tool_scroll_y = 0.0;
                self.shell.tool_scroll_x = 0.0;
                self.tools.diff.recompute();
                self.reset_caret();
                self.request_redraw();
                return Ok(());
            }
            UiAction::DiffToggleOnlyChanges => {
                self.tools.diff.options.only_changes = !self.tools.diff.options.only_changes;
                self.tools.diff.expanded_folds.clear();
                self.shell.tool_scroll_y = 0.0;
                self.shell.tool_scroll_x = 0.0;
                self.tools.diff.recompute();
                self.request_redraw();
                return Ok(());
            }
            UiAction::DiffToggleIgnoreWhitespace => {
                self.tools.diff.options.ignore_whitespace =
                    !self.tools.diff.options.ignore_whitespace;
                self.tools.diff.expanded_folds.clear();
                self.tools.diff.recompute();
                self.request_redraw();
                return Ok(());
            }
            UiAction::DiffPrevHunk => {
                self.navigate_diff_hunk(false);
                self.request_redraw();
                return Ok(());
            }
            UiAction::DiffNextHunk => {
                self.navigate_diff_hunk(true);
                self.request_redraw();
                return Ok(());
            }
            UiAction::DiffOpenFolderEntry(entry_idx) => {
                if self.tools.diff.open_folder_entry(entry_idx) {
                    self.shell.tool_scroll_y = 0.0;
                    self.shell.tool_scroll_x = 0.0;
                    self.reset_caret();
                }
                self.request_redraw();
                return Ok(());
            }
            UiAction::DiffReturnToFolder => {
                self.tools.diff.return_to_folder();
                self.shell.tool_scroll_y = 0.0;
                self.shell.tool_scroll_x = 0.0;
                self.request_redraw();
                return Ok(());
            }
            UiAction::DiffToggleViewMode
            | UiAction::DiffToggleWordWrap
            | UiAction::DiffSetImageMode(_)
            | UiAction::DiffToggleLanguageMenu
            | UiAction::DiffOpenFind
            | UiAction::DiffCloseFind
            | UiAction::DiffFindStep(_)
            | UiAction::DiffScrollToRatio(_) => {
                self.shell.apply_local(action);
                self.request_redraw();
                return Ok(());
            }
            UiAction::ToolInputPosition { line, column } => {
                self.cancel_ime_composition();
                self.tools
                    .position_input_caret(self.shell.active_tool, line, column);
                self.reset_caret();
                self.request_redraw();
                return Ok(());
            }
            UiAction::TextTool(text_action) => {
                self.cancel_ime_composition();
                let clipboard_text = if matches!(text_action, wisp_ui::TextToolAction::PasteInput) {
                    self.clipboard_mut().ok().and_then(|cb| cb.get_text().ok())
                } else {
                    None
                };
                let outcome = self.tools.text.apply_action(text_action, clipboard_text);
                self.apply_tool_outcome(outcome);
                return Ok(());
            }
            UiAction::CodecTool(codec_action) => {
                self.cancel_ime_composition();
                let clipboard_text = if matches!(codec_action, wisp_ui::CodecToolAction::PasteInput)
                {
                    self.clipboard_mut().ok().and_then(|cb| cb.get_text().ok())
                } else {
                    None
                };
                let outcome = self.tools.codec.apply_action(codec_action, clipboard_text);
                self.apply_tool_outcome(outcome);
                return Ok(());
            }
            UiAction::TimeTool(time_action) => {
                self.cancel_ime_composition();
                let clipboard_text = if matches!(time_action, wisp_ui::TimeToolAction::PasteInput) {
                    self.clipboard_mut().ok().and_then(|cb| cb.get_text().ok())
                } else {
                    None
                };
                let outcome = self.tools.time.apply_action(time_action, clipboard_text);
                self.apply_tool_outcome(outcome);
                return Ok(());
            }
            UiAction::JwtTool(jwt_action) => {
                self.cancel_ime_composition();
                let clipboard_text = if matches!(jwt_action, wisp_ui::JwtToolAction::PasteInput) {
                    self.clipboard_mut().ok().and_then(|cb| cb.get_text().ok())
                } else {
                    None
                };
                let outcome = self.tools.jwt.apply_action(jwt_action, clipboard_text);
                self.apply_tool_outcome(outcome);
                return Ok(());
            }
            UiAction::UrlTool(url_action) => {
                self.cancel_ime_composition();
                let clipboard_text = if matches!(url_action, wisp_ui::UrlToolAction::PasteInput) {
                    self.clipboard_mut().ok().and_then(|cb| cb.get_text().ok())
                } else {
                    None
                };
                let outcome = self.tools.url.apply_action(url_action, clipboard_text);
                self.apply_tool_outcome(outcome);
                return Ok(());
            }
            UiAction::RegexTool(regex_action) => {
                self.cancel_ime_composition();
                let clipboard_text = if matches!(regex_action, wisp_ui::RegexToolAction::PasteInput)
                {
                    self.clipboard_mut().ok().and_then(|cb| cb.get_text().ok())
                } else {
                    None
                };
                let outcome = self.tools.regex.apply_action(regex_action, clipboard_text);
                self.apply_tool_outcome(outcome);
                return Ok(());
            }
            UiAction::JsonTool(json_action) => {
                self.cancel_ime_composition();
                if matches!(json_action, wisp_ui::JsonToolAction::SaveOutputAsNote) {
                    let content = self.tools.json.result.output.clone();
                    if !content.is_empty() {
                        let lang = self.tools.json.output_language_hint();
                        self.session.model.new_document()?;
                        self.session.model.set_language(lang)?;
                        self.session.model.insert(content)?;
                        self.shell.sidebar_view = wisp_ui::SidebarView::Notes;
                        self.shell.scroll_y = 0.0;
                        self.shell.scroll_x = 0.0;
                        self.shell.editor_focused = true;
                        self.reset_caret();
                    }
                    return Ok(());
                }
                let clipboard_text = if matches!(json_action, wisp_ui::JsonToolAction::PasteInput) {
                    self.clipboard_mut().ok().and_then(|cb| cb.get_text().ok())
                } else {
                    None
                };
                let outcome = self.tools.json.apply_action(json_action, clipboard_text);
                self.apply_tool_outcome(outcome);
                return Ok(());
            }
            UiAction::ShowNotes
            | UiAction::ShowSearch
            | UiAction::FocusSearch
            | UiAction::ClearSearch
            | UiAction::ToggleSettingsMenu
            | UiAction::CloseSettings
            | UiAction::SelectSettingsPage(_)
            | UiAction::FocusSettingsSearch
            | UiAction::ClearSettingsSearch
            | UiAction::ToggleSettingsChoice(_)
            | UiAction::ToggleLanguageMenu
            | UiAction::FocusLanguageSearch
            | UiAction::ClearLanguageSearch
            | UiAction::ToggleLineEndingMenu
            | UiAction::ToggleIndentMenu => {
                if !settings_open {
                    self.cancel_ime_composition();
                }
                self.sidebar_dragging = false;
                self.shell.apply_local(action);
                if !self.shell.is_recording_hotkey() {
                    self.set_hotkey_suspended(false);
                }
                if self.shell.settings_is_open() {
                    self.prepare_font_catalog()?;
                }
                if action == UiAction::ShowNotes {
                    self.shell.editor_focused = self.session.model.has_open_documents();
                }
                if matches!(action, UiAction::ShowSearch | UiAction::FocusSearch) {
                    self.session.set_sidebar_visible(self.shell.sidebar_visible);
                }
                self.normalize_restored_focus();
                self.request_redraw();
                return Ok(());
            }
        }
        if self.shell.settings_is_open() {
            self.request_redraw();
            return Ok(());
        }
        if self.shell.editor_focused {
            self.shell.search_focused = false;
        }
        self.shell.dismiss_overlays();
        self.reset_caret();
        Ok(())
    }

    fn apply_todo_action(&mut self, action: TodoAction) -> Result<()> {
        self.shell.all_blocks_selected = false;
        self.shell.editor_focused = true;
        if !matches!(
            action,
            TodoAction::RequestDeleteItem { .. }
                | TodoAction::ConfirmDeleteItem { .. }
                | TodoAction::RequestClearCompleted { .. }
                | TodoAction::ConfirmClearCompleted { .. }
                | TodoAction::CancelDelete
        ) {
            self.shell.clear_pending_todo_delete();
        }
        match action {
            TodoAction::FocusInput { block_index } => {
                let already_focused = self.current_doc_block_id(block_index).is_some_and(|id| {
                    self.shell.todo_input_state().is_some_and(|input| {
                        matches!(
                            &input.target,
                            TodoInputTarget::Add { block_id, .. } if *block_id == id
                        )
                    })
                });
                if already_focused {
                    self.cancel_ime_composition();
                    if let Some((px, _)) = self.pointer {
                        if let Some(col) = self.shell.todo_input_cursor_for_x(px) {
                            self.shell.todo_input_set_cursor(col);
                        }
                    }
                } else {
                    self.commit_active_todo_edit()?;
                    self.cancel_ime_composition();
                    self.session.model.select_block(block_index)?;
                    if let Some(block_id) = self.current_doc_block_id(block_index) {
                        self.shell.todo_input_focus_add(block_id, block_index);
                    }
                }
            }
            TodoAction::SetFilter {
                block_index,
                filter,
            } => {
                self.commit_active_todo_edit()?;
                if let Some(block_id) = self.current_doc_block_id(block_index) {
                    self.shell.set_todo_filter(&block_id, filter);
                }
            }
            TodoAction::ToggleBucket {
                block_index,
                bucket,
            } => {
                self.commit_active_todo_edit()?;
                if let Some(block_id) = self.current_doc_block_id(block_index) {
                    let doc_index = self.session.model.workspace().current_document_index;
                    let has_open = self
                        .session
                        .model
                        .todo_list_for_block(doc_index, block_index)
                        .is_some_and(|list| {
                            list.bucket_has_open_today(todo_bucket_to_core(bucket))
                        });
                    self.shell.toggle_todo_bucket(&block_id, bucket, has_open);
                }
            }
            TodoAction::ToggleItem {
                block_index,
                item_index,
            } => {
                self.commit_active_todo_edit()?;
                let _ = self.session.model.mutate_todo_block(block_index, |list| {
                    let Some(id) = list.items.get(item_index).map(|item| item.id.clone()) else {
                        return false;
                    };
                    list.toggle_item_now(&id)
                })?;
            }
            TodoAction::StartEditItem {
                block_index,
                item_index,
            } => {
                let already_editing = self.current_doc_block_id(block_index).is_some_and(|id| {
                    self.shell.todo_input_state().is_some_and(|input| {
                        matches!(
                            &input.target,
                            TodoInputTarget::Edit {
                                block_id,
                                item_index: active_item,
                                ..
                            } if *block_id == id && *active_item == item_index
                        )
                    })
                });
                if already_editing {
                    self.cancel_ime_composition();
                    if let Some((px, _)) = self.pointer {
                        if let Some(col) = self.shell.todo_input_cursor_for_x(px) {
                            self.shell.todo_input_set_cursor(col);
                        }
                    }
                } else {
                    self.commit_active_todo_edit()?;
                    self.cancel_ime_composition();
                    self.session.model.select_block(block_index)?;
                    let doc_index = self.session.model.workspace().current_document_index;
                    if let (Some(block_id), Some(initial_text)) = (
                        self.current_doc_block_id(block_index),
                        self.session
                            .model
                            .todo_list_for_block(doc_index, block_index)
                            .and_then(|list| list.items.get(item_index).map(|i| i.text.clone())),
                    ) {
                        self.shell.todo_input_start_edit(
                            block_id,
                            block_index,
                            item_index,
                            initial_text,
                        );
                    }
                }
            }
            TodoAction::RequestDeleteItem {
                block_index,
                item_index,
            } => {
                self.commit_active_todo_edit()?;
                if let Some(block_id) = self.current_doc_block_id(block_index) {
                    self.shell
                        .request_delete_todo_item(block_id, block_index, item_index);
                }
            }
            TodoAction::ConfirmDeleteItem {
                block_index,
                item_index,
            } => {
                self.shell.clear_pending_todo_delete();
                self.cancel_active_todo_edit_if_matching(block_index, item_index);
                let _ = self.session.model.mutate_todo_block(block_index, |list| {
                    let Some(id) = list.items.get(item_index).map(|item| item.id.clone()) else {
                        return false;
                    };
                    list.delete_item(&id)
                })?;
            }
            TodoAction::MoveToToday {
                block_index,
                item_index,
            } => {
                self.commit_active_todo_edit()?;
                let _ = self.session.model.mutate_todo_block(block_index, |list| {
                    let Some(id) = list.items.get(item_index).map(|item| item.id.clone()) else {
                        return false;
                    };
                    list.move_to_today_now(&id)
                })?;
            }
            TodoAction::RequestClearCompleted { block_index } => {
                self.commit_active_todo_edit()?;
                if let Some(block_id) = self.current_doc_block_id(block_index) {
                    self.shell
                        .request_clear_todo_completed(block_id, block_index);
                }
            }
            TodoAction::ConfirmClearCompleted { block_index } => {
                self.shell.clear_pending_todo_delete();
                self.commit_active_todo_edit()?;
                let _ = self
                    .session
                    .model
                    .mutate_todo_block(block_index, |list| list.clear_completed() > 0)?;
            }
            TodoAction::CancelDelete => {
                self.shell.clear_pending_todo_delete();
            }
        }
        self.reset_caret();
        self.request_redraw();
        Ok(())
    }

    pub(super) fn commit_active_todo_edit(&mut self) -> Result<()> {
        let Some(input) = self.shell.todo_input_state().cloned() else {
            return Ok(());
        };
        if let TodoInputTarget::Edit {
            block_id,
            block_index,
            item_index,
        } = input.target
        {
            self.shell.todo_input_cancel();
            if self.current_doc_block_id(block_index).as_deref() != Some(block_id.as_str()) {
                return Ok(());
            }
            let _ = self.session.model.mutate_todo_block(block_index, |list| {
                let Some(id) = list.items.get(item_index).map(|item| item.id.clone()) else {
                    return false;
                };
                list.update_item_text(&id, &input.text)
            })?;
        }
        Ok(())
    }

    fn cancel_active_todo_edit_if_matching(&mut self, block_index: usize, item_index: usize) {
        let matches = self.shell.todo_input_state().is_some_and(|input| {
            matches!(
                input.target,
                TodoInputTarget::Edit {
                    block_index: b,
                    item_index: i,
                    ..
                } if b == block_index && i == item_index
            )
        });
        if matches {
            self.shell.todo_input_cancel();
        }
    }

    fn current_doc_block_id(&self, block_index: usize) -> Option<String> {
        self.session
            .model
            .workspace()
            .current_document()
            .and_then(|doc| doc.blocks.get(block_index))
            .map(|b| b.id.clone())
    }

    fn apply_tool_outcome(&mut self, outcome: super::tools::ToolKeyOutcome) {
        if let Some(copy_text) = outcome.copy_to_clipboard {
            if let Ok(cb) = self.clipboard_mut() {
                let _ = cb.set_text(copy_text);
            }
        }
        if outcome.reset_caret {
            self.reset_caret();
        }
        self.request_redraw();
    }

    fn refresh_clock_sensitive_tool(&mut self, tool: wisp_ui::ToolKind) {
        match tool {
            wisp_ui::ToolKind::Time => self.tools.time.recompute(),
            wisp_ui::ToolKind::Jwt => self.tools.jwt.recompute(),
            _ => {}
        }
    }
}

fn todo_bucket_to_core(bucket: TodoBucket) -> wisp_core::TodoTimeBucket {
    match bucket {
        TodoBucket::Today => wisp_core::TodoTimeBucket::Today,
        TodoBucket::Yesterday => wisp_core::TodoTimeBucket::Yesterday,
        TodoBucket::Earlier => wisp_core::TodoTimeBucket::Earlier,
    }
}
