//! Keyboard, IME, pointer, multi-click, drag selection, and cursor-shape handling.

use super::tools::ToolKeyContext;
use super::{
    concise_error, EditorDrag, WispApp, DRAG_SCROLL_FRAME, MULTI_CLICK_INTERVAL, MULTI_CLICK_SLOP,
    SIDEBAR_GRAB, SIDEBAR_MAX,
};
use crate::platform::hotkey;
use crate::shortcuts::{self, Command};
use anyhow::{Context, Result};
use std::time::{Duration, Instant};
use winit::event::{ElementState, KeyEvent};
use winit::keyboard::{Key, NamedKey, PhysicalKey};
use winit::window::CursorIcon;
use wisp_ui::{CursorKind, Layout, SidebarView, UiAction};

impl WispApp {
    pub(super) fn logical_pointer(&self, physical_x: f64, physical_y: f64) -> Option<(f32, f32)> {
        let scale = self.window.as_ref()?.inner().scale_factor();
        Some(((physical_x / scale) as f32, (physical_y / scale) as f32))
    }

    pub(super) fn handle_pointer_down(&mut self) -> Result<()> {
        self.action_error = None;
        self.shell.all_blocks_selected = false;
        let Some((x, y)) = self.pointer else {
            return Ok(());
        };
        // Modal input must be resolved before the background sidebar resize area.
        let language_menu_open = self.shell.language_menu_is_open();
        if self.shell.settings_is_open() || language_menu_open {
            self.sidebar_dragging = false;
            if language_menu_open {
                self.cancel_ime_composition();
            }
            if let Some(action) = self.shell.pointer_down(x, y) {
                self.apply_ui_action(action)?;
            }
            return Ok(());
        }
        let sidebar_edge = self
            .renderer
            .as_ref()
            .map_or(self.shell.sidebar_width, |renderer| {
                let (width, height) = renderer.logical_size();
                self.shell.layout(width, height).sidebar_width
            });
        if self.shell.sidebar_visible && (x - sidebar_edge).abs() <= SIDEBAR_GRAB && y > 44.0 {
            self.sidebar_dragging = true;
            return Ok(());
        }
        if let Some(action) = self.shell.pointer_down(x, y) {
            if self.shell.is_renaming_document() && action != UiAction::FocusRenameInput {
                if let Some(index) = self.shell.renaming_document_index() {
                    self.apply_ui_action(UiAction::CommitRenameDocument(index))?;
                }
            }
            self.apply_ui_action(action)?;
        } else if self.shell.is_renaming_document() {
            if let Some(index) = self.shell.renaming_document_index() {
                self.apply_ui_action(UiAction::CommitRenameDocument(index))?;
            }
        } else if self.shell.pending_delete_document().is_some() {
            self.shell.clear_pending_delete();
        }
        Ok(())
    }

    pub(super) fn handle_key(&mut self, event: KeyEvent) -> Result<()> {
        if event.state != ElementState::Pressed {
            return Ok(());
        }
        self.handle_key_input(
            &event.logical_key,
            event.physical_key,
            event.text.as_deref(),
        )
    }

    // Keep input routing separate from Winit's platform-owned KeyEvent payload so
    // modal isolation can be exercised through the same controller in tests.
    pub(super) fn handle_key_input(
        &mut self,
        logical_key: &Key,
        physical_key: PhysicalKey,
        text: Option<&str>,
    ) -> Result<()> {
        self.action_error = None;
        let command = match physical_key {
            PhysicalKey::Code(code) => shortcuts::resolve(code, self.modifiers),
            _ => None,
        };
        if self.shell.palette_is_open() {
            return self.handle_palette_key(logical_key, command, text);
        }
        if self.shell.settings_is_open() {
            return self.handle_settings_key(logical_key, physical_key, command, text);
        }
        if self.shell.language_menu_is_open() {
            return self.handle_language_menu_key(logical_key, command, text);
        }
        if self.shell.is_renaming_document() {
            return self.handle_rename_key(logical_key, command, text);
        }
        if self.shell.sidebar_view == SidebarView::Tools {
            return self.handle_tools_key(logical_key, command, text);
        }
        if matches!(logical_key, Key::Named(NamedKey::Escape)) {
            self.cancel_ime_composition();
            if self.shell.all_blocks_selected {
                self.shell.all_blocks_selected = false;
                let (line, col) = self.session.model.active_cursor_position();
                let _ = self.session.model.move_cursor_to(line, col);
                return Ok(());
            }
            let was_searching = self.shell.search_focused;
            let was_finding = self.shell.find_is_open();
            self.shell.dismiss_overlays();
            if (was_searching && !self.shell.search_focused)
                || (was_finding && !self.shell.find_is_open())
            {
                self.shell.editor_focused = self.session.model.has_open_documents();
            }
            return Ok(());
        }
        if self.shell.find_is_focused() {
            return self.handle_find_key(logical_key, command, text);
        }
        if self.shell.pending_delete_document().is_some()
            && matches!(logical_key, Key::Named(NamedKey::Enter))
        {
            if let Some(index) = self.shell.pending_delete_document() {
                self.apply_ui_action(UiAction::ConfirmDeleteDocument(index))?;
            }
            return Ok(());
        }
        if let Some(command) = command {
            self.run_command(command)?;
            self.reset_caret();
            return Ok(());
        }
        if shortcuts::primary_pressed(self.modifiers)
            && !matches!(
                logical_key,
                Key::Named(
                    NamedKey::ArrowLeft
                        | NamedKey::ArrowRight
                        | NamedKey::ArrowUp
                        | NamedKey::ArrowDown
                        | NamedKey::Home
                        | NamedKey::End
                        | NamedKey::Backspace
                        | NamedKey::Delete
                )
            )
        {
            return Ok(());
        }
        // While composing, only the platform's Ime::Commit inserts text.
        if self.shell.preedit.is_some() {
            return Ok(());
        }
        if self.shell.search_focused {
            match logical_key {
                Key::Named(NamedKey::Backspace | NamedKey::Delete) => {
                    self.shell.search_backspace();
                }
                Key::Named(NamedKey::Enter) => {
                    self.session
                        .model
                        .refresh_search(&self.shell.search_query)?;
                    if !self.session.model.search_results().is_empty() {
                        self.apply_ui_action(UiAction::SelectSearchResult(0))?;
                    }
                }
                _ if !self.modifiers.alt_key() => {
                    if let Some(text) =
                        text.filter(|text| !text.is_empty() && !text.chars().any(char::is_control))
                    {
                        self.shell.search_insert(text);
                    }
                }
                _ => {}
            }
            self.reset_caret();
            return Ok(());
        }
        if !self.shell.editor_focused || !self.session.model.has_open_documents() {
            return Ok(());
        }
        let primary = shortcuts::primary_pressed(self.modifiers);
        let shift = self.modifiers.shift_key();
        let alt = self.modifiers.alt_key();
        let ctrl = self.modifiers.control_key();
        let word_mod = if cfg!(target_os = "macos") {
            alt && !primary && !ctrl
        } else {
            ctrl && !alt
        };
        let indent_spaces = self.session.config.indent_spaces;
        let tab_width = if indent_spaces == 0 {
            4
        } else {
            usize::from(indent_spaces)
        };
        let all_selected = self.shell.all_blocks_selected;
        let mut switched_block = false;
        match logical_key {
            Key::Named(NamedKey::Backspace) => {
                if all_selected {
                    self.shell.all_blocks_selected = false;
                    self.session.model.clear_all_blocks()?;
                    self.shell.scroll_y = 0.0;
                    self.shell.scroll_x = 0.0;
                } else if cfg!(target_os = "macos") && primary && !alt && !ctrl {
                    self.session.model.delete_to_line_start()?;
                } else if word_mod {
                    self.session.model.backspace_word(indent_spaces)?;
                } else {
                    self.session.model.backspace_smart(indent_spaces)?;
                }
            }
            Key::Named(NamedKey::Delete) => {
                if all_selected {
                    self.shell.all_blocks_selected = false;
                    self.session.model.clear_all_blocks()?;
                    self.shell.scroll_y = 0.0;
                    self.shell.scroll_x = 0.0;
                } else if word_mod {
                    self.session.model.delete_word()?;
                } else {
                    self.session.model.delete()?;
                }
            }
            Key::Named(NamedKey::Enter) => {
                if all_selected {
                    self.shell.all_blocks_selected = false;
                    self.session.model.clear_all_blocks()?;
                    self.shell.scroll_y = 0.0;
                    self.shell.scroll_x = 0.0;
                }
                self.session.model.insert_smart_newline(indent_spaces)?;
            }
            Key::Named(NamedKey::Tab) => {
                self.shell.all_blocks_selected = false;
                if shift {
                    self.session.model.outdent_selection(indent_spaces)?;
                } else {
                    self.session.model.indent_selection(indent_spaces)?;
                }
            }
            Key::Named(NamedKey::ArrowLeft) => {
                self.shell.all_blocks_selected = false;
                if cfg!(target_os = "macos") && primary && !alt && !ctrl {
                    self.session.model.move_smart_home(shift)?;
                } else {
                    switched_block = self.session.model.move_left_ext(word_mod, shift)?;
                }
            }
            Key::Named(NamedKey::ArrowRight) => {
                self.shell.all_blocks_selected = false;
                if cfg!(target_os = "macos") && primary && !alt && !ctrl {
                    self.session.model.move_line_end(shift)?;
                } else {
                    switched_block = self.session.model.move_right_ext(word_mod, shift)?;
                }
            }
            Key::Named(NamedKey::F7) if !primary => {
                self.navigate_diff_hunk(!shift);
                return Ok(());
            }
            Key::Named(NamedKey::ArrowUp) => {
                self.shell.all_blocks_selected = false;
                if alt && !primary && !ctrl {
                    if shift {
                        self.session.model.copy_lines(false, indent_spaces)?;
                    } else {
                        self.session.model.move_lines(false)?;
                    }
                } else if primary && !alt && (!cfg!(target_os = "macos") || !ctrl) {
                    switched_block = self.session.model.jump_previous_block(shift)?;
                } else {
                    switched_block = self.session.model.move_vertical_ext(-1, shift, tab_width)?;
                }
            }
            Key::Named(NamedKey::ArrowDown) => {
                self.shell.all_blocks_selected = false;
                if alt && !primary && !ctrl {
                    if shift {
                        self.session.model.copy_lines(true, indent_spaces)?;
                    } else {
                        self.session.model.move_lines(true)?;
                    }
                } else if primary && !alt && (!cfg!(target_os = "macos") || !ctrl) {
                    switched_block = self.session.model.jump_next_block(shift)?;
                } else {
                    switched_block = self.session.model.move_vertical_ext(1, shift, tab_width)?;
                }
            }
            Key::Named(NamedKey::Home) => {
                self.shell.all_blocks_selected = false;
                if primary {
                    self.session.model.move_doc_start(shift)?;
                } else {
                    self.session.model.move_smart_home(shift)?;
                }
            }
            Key::Named(NamedKey::End) => {
                self.shell.all_blocks_selected = false;
                if primary {
                    self.session.model.move_doc_end(shift)?;
                } else {
                    self.session.model.move_line_end(shift)?;
                }
            }
            Key::Named(NamedKey::PageUp) => {
                self.shell.all_blocks_selected = false;
                let lines = self.shell.editor_page_lines() as isize;
                self.session
                    .model
                    .move_vertical_ext(-lines, shift, tab_width)?;
            }
            Key::Named(NamedKey::PageDown) => {
                self.shell.all_blocks_selected = false;
                let lines = self.shell.editor_page_lines() as isize;
                self.session
                    .model
                    .move_vertical_ext(lines, shift, tab_width)?;
            }
            Key::Character(ch)
                if cfg!(target_os = "macos")
                    && ctrl
                    && !primary
                    && !alt
                    && !shift
                    && ch.eq_ignore_ascii_case("k") =>
            {
                self.shell.all_blocks_selected = false;
                self.session.model.delete_to_line_end()?;
            }
            _ if !alt && !primary && !ctrl => {
                if let Some(text) = text.filter(|text| !text.is_empty()) {
                    if all_selected {
                        self.shell.all_blocks_selected = false;
                        self.session.model.clear_all_blocks()?;
                        self.shell.scroll_y = 0.0;
                        self.shell.scroll_x = 0.0;
                    }
                    self.session.model.insert_typed(text)?;
                }
            }
            _ => {}
        }
        if switched_block {
            self.expand_active_block();
            self.shell.request_reveal_caret();
        }
        self.reset_caret();
        Ok(())
    }

    pub(super) fn handle_find_key(
        &mut self,
        logical_key: &Key,
        command: Option<Command>,
        text: Option<&str>,
    ) -> Result<()> {
        if let Some(command) = command {
            match command {
                Command::Find => {
                    self.open_find_bar(false)?;
                }
                Command::Replace => {
                    self.open_find_bar(true)?;
                }
                Command::SelectAll => {
                    self.shell.find_select_all();
                }
                Command::Copy | Command::Cut => {
                    if let Some(selected) = self.shell.find_selected_text().map(str::to_owned) {
                        self.clipboard_mut()?
                            .set_text(selected)
                            .context("clipboard rejected find text")?;
                        if command == Command::Cut {
                            let is_query = !self.shell.find_focus_is_replace();
                            self.shell.find_clear_focused();
                            if is_query {
                                self.refresh_find_matches()?;
                            }
                        }
                    }
                }
                Command::Paste => {
                    let pasted = self
                        .clipboard_mut()?
                        .get_text()
                        .context("clipboard does not contain readable text")?;
                    let is_query = !self.shell.find_focus_is_replace();
                    self.shell.find_insert(&pasted);
                    if is_query {
                        self.run_find_step(true, true)?;
                    }
                }
                other => {
                    self.run_command(other)?;
                }
            }
            self.reset_caret();
            return Ok(());
        }
        if shortcuts::primary_pressed(self.modifiers) || self.shell.preedit.is_some() {
            return Ok(());
        }
        match logical_key {
            Key::Named(NamedKey::Tab) => {
                if self.shell.find_show_replace() {
                    let next_replace = !self.shell.find_focus_is_replace();
                    self.shell.find_set_focus(next_replace);
                }
            }
            Key::Named(NamedKey::Enter) => {
                if self.shell.find_focus_is_replace() {
                    self.apply_ui_action(UiAction::FindReplaceOne)?;
                } else {
                    self.run_find_step(!self.modifiers.shift_key(), false)?;
                }
            }
            Key::Named(NamedKey::Backspace | NamedKey::Delete) => {
                let is_query = !self.shell.find_focus_is_replace();
                self.shell.find_backspace();
                if is_query {
                    self.run_find_step(true, true)?;
                }
            }
            _ if !self.modifiers.alt_key() => {
                if let Some(text) =
                    text.filter(|text| !text.is_empty() && !text.chars().any(char::is_control))
                {
                    let is_query = !self.shell.find_focus_is_replace();
                    self.shell.find_insert(text);
                    if is_query {
                        self.run_find_step(true, true)?;
                    }
                }
            }
            _ => {}
        }
        self.reset_caret();
        Ok(())
    }

    pub(super) fn handle_rename_key(
        &mut self,
        logical_key: &Key,
        command: Option<Command>,
        text: Option<&str>,
    ) -> Result<()> {
        if matches!(logical_key, Key::Named(NamedKey::Escape)) {
            self.cancel_ime_composition();
            self.shell.cancel_rename_document();
            self.shell.editor_focused = self.session.model.has_open_documents();
            self.reset_caret();
            return Ok(());
        }
        if self.shell.preedit.is_some() {
            return Ok(());
        }
        if let Some(command) = command {
            match command {
                Command::SelectAll => {
                    self.shell.rename_select_all();
                    self.reset_caret();
                    return Ok(());
                }
                Command::Paste => {
                    if let Ok(pasted) = self
                        .clipboard_mut()
                        .and_then(|cb| cb.get_text().context("clipboard unavailable"))
                    {
                        self.shell.rename_insert(&pasted);
                    }
                    self.reset_caret();
                    return Ok(());
                }
                _ => return Ok(()),
            }
        }
        if shortcuts::primary_pressed(self.modifiers) {
            return Ok(());
        }
        match logical_key {
            Key::Named(NamedKey::Enter) => {
                if let Some(index) = self.shell.renaming_document_index() {
                    self.apply_ui_action(UiAction::CommitRenameDocument(index))?;
                }
            }
            Key::Named(NamedKey::Backspace | NamedKey::Delete) => {
                self.shell.rename_backspace();
                self.reset_caret();
            }
            _ if !self.modifiers.alt_key() => {
                if let Some(text) =
                    text.filter(|text| !text.is_empty() && !text.chars().any(char::is_control))
                {
                    self.shell.rename_insert(text);
                    self.reset_caret();
                }
            }
            _ => {}
        }
        Ok(())
    }

    pub(super) fn handle_palette_key(
        &mut self,
        logical_key: &Key,
        command: Option<Command>,
        text: Option<&str>,
    ) -> Result<()> {
        if matches!(logical_key, Key::Named(NamedKey::Escape))
            || matches!(command, Some(Command::Palette))
        {
            self.close_palette();
            return Ok(());
        }
        if self.shell.preedit.is_some() {
            return Ok(());
        }
        if let Some(command) = command {
            match command {
                Command::SelectAll => {
                    self.shell.palette_select_all();
                    self.reset_caret();
                    return Ok(());
                }
                Command::Copy => {
                    if let Some(preview) = self
                        .palette_entries
                        .get(self.shell.palette_selected_index())
                        .and_then(|entry| entry.copy_preview.clone())
                    {
                        if let Ok(cb) = self.clipboard_mut() {
                            let _ = cb.set_text(preview);
                        }
                        self.close_palette();
                    }
                    return Ok(());
                }
                Command::Paste => {
                    if let Ok(pasted) = self
                        .clipboard_mut()
                        .and_then(|cb| cb.get_text().context("clipboard unavailable"))
                    {
                        self.shell.palette_insert(&pasted);
                        self.refresh_palette_entries();
                    }
                    self.reset_caret();
                    return Ok(());
                }
                Command::Quit => {
                    self.quit_requested = true;
                    return Ok(());
                }
                _ => return Ok(()),
            }
        }
        if shortcuts::primary_pressed(self.modifiers) {
            return Ok(());
        }
        match logical_key {
            Key::Named(NamedKey::ArrowDown) => {
                self.shell
                    .palette_move_selection(1, self.palette_entries.len());
            }
            Key::Named(NamedKey::ArrowUp) => {
                self.shell
                    .palette_move_selection(-1, self.palette_entries.len());
            }
            Key::Named(NamedKey::Enter) => {
                self.execute_palette_index(self.shell.palette_selected_index())?;
                return Ok(());
            }
            Key::Named(NamedKey::Backspace | NamedKey::Delete) => {
                self.shell.palette_backspace();
                self.refresh_palette_entries();
            }
            _ if !self.modifiers.alt_key() => {
                if let Some(text) =
                    text.filter(|text| !text.is_empty() && !text.chars().any(char::is_control))
                {
                    self.shell.palette_insert(text);
                    self.refresh_palette_entries();
                }
            }
            _ => {}
        }
        self.reset_caret();
        Ok(())
    }

    pub(super) fn handle_settings_key(
        &mut self,
        logical_key: &Key,
        physical_key: PhysicalKey,
        command: Option<Command>,
        text: Option<&str>,
    ) -> Result<()> {
        if self.shell.is_recording_hotkey() {
            if matches!(logical_key, Key::Named(NamedKey::Escape)) {
                self.shell.stop_recording_hotkey();
                self.set_hotkey_suspended(false);
                self.hotkey_status = None;
                return Ok(());
            }
            if matches!(
                logical_key,
                Key::Named(NamedKey::Backspace | NamedKey::Delete)
            ) && self.modifiers.is_empty()
            {
                self.update_global_hotkey("");
                self.shell.stop_recording_hotkey();
                self.set_hotkey_suspended(false);
                return Ok(());
            }
            match hotkey::record_hotkey_from_winit(logical_key, physical_key, self.modifiers) {
                Ok(None) => {}
                Ok(Some(spec)) => {
                    if self.update_global_hotkey(&spec) {
                        self.shell.stop_recording_hotkey();
                        self.set_hotkey_suspended(false);
                    }
                }
                Err(error) => {
                    self.hotkey_status = Some(concise_error(&error));
                }
            }
            return Ok(());
        }
        if matches!(logical_key, Key::Named(NamedKey::Escape)) {
            if self.shell.preedit.is_some() {
                self.cancel_ime_composition();
            } else {
                self.shell.dismiss_overlays();
                self.set_hotkey_suspended(false);
                self.normalize_restored_focus();
            }
            return Ok(());
        }
        match command {
            Some(Command::Quit) => {
                self.quit_requested = true;
                return Ok(());
            }
            Some(Command::Settings) => return self.apply_ui_action(UiAction::CloseSettings),
            Some(Command::Search | Command::Find) => {
                return self.apply_ui_action(UiAction::FocusSettingsSearch);
            }
            Some(command) if self.shell.settings_search_focused() => {
                match command {
                    Command::SelectAll => {
                        self.shell.settings_select_all();
                    }
                    Command::Copy | Command::Cut => {
                        let text = self.shell.settings_query().to_owned();
                        self.clipboard_mut()?
                            .set_text(text)
                            .context("clipboard rejected settings search text")?;
                        if command == Command::Cut {
                            self.shell.settings_clear_search();
                        }
                    }
                    Command::Paste => {
                        let text = self
                            .clipboard_mut()?
                            .get_text()
                            .context("clipboard does not contain text")?;
                        self.shell.settings_insert(&text.replace(['\r', '\n'], " "));
                    }
                    _ => {}
                }
                return Ok(());
            }
            Some(_) => return Ok(()),
            None => {}
        }
        if shortcuts::primary_pressed(self.modifiers) || self.shell.preedit.is_some() {
            return Ok(());
        }
        if matches!(
            logical_key,
            Key::Named(NamedKey::ArrowUp | NamedKey::ArrowDown)
        ) && self
            .shell
            .settings_choice_move(matches!(logical_key, Key::Named(NamedKey::ArrowUp)))
        {
            return Ok(());
        }
        if matches!(logical_key, Key::Named(NamedKey::Tab)) {
            self.cancel_ime_composition();
            self.shell.settings_focus_next(self.modifiers.shift_key());
        } else if matches!(logical_key, Key::Named(NamedKey::Enter))
            && self.shell.settings_search_focused()
        {
            if let Some(
                action @ (UiAction::SetEditorFontFamily(_) | UiAction::SetUiFontFamily(_)),
            ) = self.shell.settings_activate_focused()
            {
                self.apply_ui_action(action)?;
            }
        } else if self.shell.settings_search_focused() {
            match logical_key {
                Key::Named(NamedKey::Backspace | NamedKey::Delete) => {
                    self.shell.settings_backspace();
                }
                _ if !self.modifiers.alt_key() => {
                    if let Some(text) =
                        text.filter(|text| !text.is_empty() && !text.chars().any(char::is_control))
                    {
                        self.shell.settings_insert(text);
                    }
                }
                _ => {}
            }
        } else if matches!(logical_key, Key::Named(NamedKey::Enter | NamedKey::Space))
            || matches!(logical_key, Key::Character(key) if key == " ")
        {
            if let Some(action) = self.shell.settings_activate_focused() {
                self.apply_ui_action(action)?;
            }
        }
        self.reset_caret();
        Ok(())
    }

    pub(super) fn handle_language_menu_key(
        &mut self,
        logical_key: &Key,
        command: Option<Command>,
        text: Option<&str>,
    ) -> Result<()> {
        if matches!(logical_key, Key::Named(NamedKey::Escape)) {
            self.cancel_ime_composition();
            self.shell.dismiss_overlays();
            self.normalize_restored_focus();
            self.reset_caret();
            return Ok(());
        }
        match command {
            Some(Command::SelectAll) => {
                self.shell.language_menu_select_all();
                return Ok(());
            }
            Some(Command::Copy | Command::Cut) => {
                let text = self.shell.language_menu_query().to_owned();
                self.clipboard_mut()?
                    .set_text(text)
                    .context("clipboard rejected language search text")?;
                if command == Some(Command::Cut) {
                    self.shell.language_menu_clear_search();
                }
                return Ok(());
            }
            Some(Command::Paste) => {
                let text = self
                    .clipboard_mut()?
                    .get_text()
                    .context("clipboard does not contain text")?;
                self.shell
                    .language_menu_insert(&text.replace(['\r', '\n'], " "));
                return Ok(());
            }
            Some(_) => return Ok(()),
            None => {}
        }
        if shortcuts::primary_pressed(self.modifiers) || self.shell.preedit.is_some() {
            return Ok(());
        }
        match logical_key {
            Key::Named(NamedKey::ArrowUp) => {
                self.shell.language_menu_move(true);
            }
            Key::Named(NamedKey::ArrowDown) => {
                self.shell.language_menu_move(false);
            }
            Key::Named(NamedKey::Enter) => {
                if let Some(action) = self.shell.language_menu_activate_focused() {
                    self.apply_ui_action(action)?;
                }
            }
            Key::Named(NamedKey::Backspace | NamedKey::Delete) => {
                self.shell.language_menu_backspace();
            }
            _ if !self.modifiers.alt_key() => {
                if let Some(text) =
                    text.filter(|text| !text.is_empty() && !text.chars().any(char::is_control))
                {
                    self.shell.language_menu_insert(text);
                }
            }
            _ => {}
        }
        self.reset_caret();
        Ok(())
    }

    pub(super) fn handle_search_command(&mut self, command: Command) -> Result<()> {
        match command {
            Command::SelectAll => {
                self.shell.search_select_all();
            }
            Command::Copy | Command::Cut => {
                let text = self.shell.search_query.clone();
                self.clipboard_mut()?
                    .set_text(text)
                    .context("clipboard rejected search text")?;
                if command == Command::Cut {
                    self.shell.clear_search();
                }
            }
            Command::Paste => {
                let text = self
                    .clipboard_mut()?
                    .get_text()
                    .context("clipboard does not contain text")?;
                self.shell.search_insert(&text.replace(['\r', '\n'], " "));
            }
            _ => {}
        }
        Ok(())
    }

    pub(super) fn handle_ime_commit(&mut self, text: String) -> Result<()> {
        self.shell.clear_preedit();
        if self.shell.palette_is_open() {
            self.shell.palette_insert(&text);
            self.refresh_palette_entries();
        } else if self.shell.settings_is_open() {
            if self.shell.settings_search_focused() {
                self.shell.settings_insert(&text);
            }
        } else if self.shell.language_menu_is_open() {
            self.shell.language_menu_insert(&text);
        } else if self.shell.is_renaming_document() {
            self.shell.rename_insert(&text);
        } else if self.shell.find_is_focused() {
            let is_query = !self.shell.find_focus_is_replace();
            self.shell.find_insert(&text);
            if is_query {
                self.run_find_step(true, true)?;
            }
        } else if self.shell.sidebar_view == SidebarView::Tools {
            let pane = self.shell.diff_focused_pane;
            self.tools.diff.editor_mut(pane).insert(text);
            self.tools.diff.recompute();
        } else if self.shell.search_focused {
            self.shell.search_insert(&text);
        } else if self.shell.editor_focused && self.session.model.has_open_documents() {
            if self.shell.all_blocks_selected {
                self.shell.all_blocks_selected = false;
                self.session.model.clear_all_blocks()?;
                self.shell.scroll_y = 0.0;
                self.shell.scroll_x = 0.0;
            }
            self.session.model.insert(text)?;
        }
        self.reset_caret();
        Ok(())
    }

    pub(super) fn next_click_count(&mut self, x: f32, y: f32) -> u8 {
        let now = Instant::now();
        let count = match self.last_click {
            Some((prev_time, (px, py), prev_count))
                if now.saturating_duration_since(prev_time) <= MULTI_CLICK_INTERVAL
                    && (x - px).abs() <= MULTI_CLICK_SLOP
                    && (y - py).abs() <= MULTI_CLICK_SLOP =>
            {
                if prev_count >= 3 {
                    1
                } else {
                    prev_count + 1
                }
            }
            _ => 1,
        };
        self.last_click = Some((now, (x, y), count));
        count
    }

    pub(super) fn sync_cursor_icon(&mut self, x: f32, y: f32) {
        let kind = if self.sidebar_dragging {
            CursorKind::ColResize
        } else if self.editor_drag.is_some() {
            CursorKind::Text
        } else {
            self.shell.cursor_kind_at(x, y)
        };
        if kind == self.last_cursor_kind {
            return;
        }
        self.last_cursor_kind = kind;
        if let Some(window) = self.window.as_ref() {
            let icon = match kind {
                CursorKind::Default => CursorIcon::Default,
                CursorKind::Text => CursorIcon::Text,
                CursorKind::Pointer => CursorIcon::Pointer,
                CursorKind::ColResize => CursorIcon::ColResize,
            };
            window.inner().set_cursor(icon);
        }
    }

    pub(super) fn drag_autoscroll(&mut self, x: f32, y: f32, allow_horizontal: bool) -> bool {
        let vp = self.shell.editor_viewport_rect();
        if vp.w <= 0.0 || vp.h <= 0.0 {
            return false;
        }
        let outside_y = if y < vp.y {
            y - vp.y
        } else if y > vp.bottom() {
            y - vp.bottom()
        } else {
            0.0
        };
        let clip = self.shell.editor_text_clip();
        let outside_x = if allow_horizontal && !self.session.config.word_wrap && clip.w > 0.0 {
            if x < clip.x {
                x - clip.x
            } else if x > clip.right() {
                x - clip.right()
            } else {
                0.0
            }
        } else {
            0.0
        };
        if outside_y == 0.0 && outside_x == 0.0 {
            self.drag_scrolled_at = None;
            return false;
        }
        let now = Instant::now();
        let elapsed = self
            .drag_scrolled_at
            .map_or(DRAG_SCROLL_FRAME, |at| now.saturating_duration_since(at))
            .min(Duration::from_millis(100));
        self.drag_scrolled_at = Some(now);
        let seconds = elapsed.as_secs_f32();
        let speed = |px: f32| (120.0 + px * 6.0).min(1400.0);
        let dy = if outside_y != 0.0 {
            speed(outside_y.abs()) * seconds * outside_y.signum()
        } else {
            0.0
        };
        let dx = if outside_x != 0.0 {
            speed(outside_x.abs()) * seconds * outside_x.signum()
        } else {
            0.0
        };
        self.shell.scroll_editor_by(dx, dy)
    }

    pub(super) fn update_editor_drag(&mut self, x: f32, y: f32) -> Result<bool> {
        let Some(drag) = self.editor_drag else {
            return Ok(false);
        };
        let allow_x = !matches!(drag, EditorDrag::Lines { .. });
        let scrolled = self.drag_autoscroll(x, y, allow_x);
        let block_index = match drag {
            EditorDrag::Chars { block_index, .. }
            | EditorDrag::Words { block_index, .. }
            | EditorDrag::Lines { block_index, .. } => block_index,
        };
        let Some((_, line, column)) = self.shell.editor_position_at(x, y, Some(block_index)) else {
            return Ok(scrolled);
        };
        let before = self.session.model.editor()?.selection;
        match drag {
            EditorDrag::Chars { anchor_offset, .. } => {
                self.session
                    .model
                    .drag_select_chars(anchor_offset, line, column)?;
            }
            EditorDrag::Words { origin, .. } => {
                self.session.model.drag_select_words(origin, line, column)?;
            }
            EditorDrag::Lines { anchor_line, .. } => {
                self.session.model.drag_select_lines(anchor_line, line)?;
            }
        }
        let after = self.session.model.editor()?.selection;
        Ok(scrolled || after != before)
    }

    pub(super) fn update_sidebar_drag(&mut self, x: f32) {
        if !self.sidebar_dragging || self.shell.settings_is_open() {
            return;
        }
        let Some(renderer) = self.renderer.as_ref() else {
            return;
        };
        let width = renderer.logical_size().0;
        self.shell.sidebar_width = Layout::clamped_sidebar_width(
            width,
            x.min(SIDEBAR_MAX),
            self.session.config.ui_font_size,
        );
    }

    pub(super) fn navigate_diff_hunk(&mut self, forward: bool) {
        if let Some(target_y) = self
            .tools
            .diff
            .navigate_hunk(forward, self.session.config.ui_font_size)
        {
            self.shell.tool_scroll_y = target_y;
        }
    }

    pub(super) fn handle_tools_key(
        &mut self,
        logical_key: &Key,
        command: Option<Command>,
        text: Option<&str>,
    ) -> Result<()> {
        if let Some(command) = command {
            match command {
                Command::Palette => {
                    self.open_palette();
                    return Ok(());
                }
                Command::Settings => {
                    self.apply_ui_action(UiAction::ToggleSettingsMenu)?;
                    return Ok(());
                }
                Command::Sidebar => {
                    self.toggle_sidebar();
                    return Ok(());
                }
                Command::Quit => {
                    self.quit_requested = true;
                    return Ok(());
                }
                _ => {}
            }
        } else if matches!(logical_key, Key::Named(NamedKey::Escape)) {
            self.apply_ui_action(UiAction::ShowNotes)?;
            return Ok(());
        }

        let clipboard_text = if matches!(command, Some(Command::Paste)) {
            self.clipboard_mut()
                .and_then(|cb| cb.get_text().context("clipboard unavailable"))
                .ok()
        } else {
            None
        };

        let mut ctx = ToolKeyContext {
            shell: &mut self.shell,
            modifiers: self.modifiers,
            indent_spaces: self.session.config.indent_spaces,
            ui_font_size: self.session.config.ui_font_size,
            clipboard_text,
        };
        let outcome = self.tools.handle_key(&mut ctx, logical_key, command, text);

        if let Some(copied) = outcome.copy_to_clipboard {
            if let Ok(cb) = self.clipboard_mut() {
                let _ = cb.set_text(copied);
            }
        }
        if let Some(status) = outcome.status_message {
            self.format_status = Some(status);
        }
        if outcome.reset_caret {
            self.reset_caret();
        }
        Ok(())
    }
}
