//! Native Winit lifecycle and controller for the WinC-rendered shell.
//!
//! Dependencies: `jotray-ui` provides layout, drawing, hit testing, and the native window;
//! this module owns keyboard semantics, clipboard access, persistence, and event routing.

use crate::model::PersistentSession;
use crate::save::SaveWorker;
use crate::ui_bridge::{model_indent, model_line_ending, AppView};
use anyhow::{bail, Context, Result};
use arboard::Clipboard;
use jotray_ui::layout::MIN_SIDEBAR_WIDTH;
use jotray_ui::{ShellState, ThemeMode, UiAction, UiRenderer, Window};
use std::path::PathBuf;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalPosition, LogicalSize};
use winit::event::{ElementState, Ime, KeyEvent, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, KeyCode, ModifiersState, NamedKey, PhysicalKey};
use winit::window::WindowId;

const CARET_BLINK: Duration = Duration::from_millis(530);
const SCROLL_LINES: f32 = 48.0;
const SIDEBAR_MAX: f32 = 420.0;
const SIDEBAR_GRAB: f32 = 6.0;

/// Run the desktop application using an optional isolated data directory.
pub fn run_desktop(data_dir: Option<PathBuf>) -> Result<()> {
    let session = PersistentSession::load(data_dir.as_deref())?;
    let event_loop = EventLoop::<AppEvent>::with_user_event()
        .build()
        .context("failed to create the native event loop")?;
    let proxy = event_loop.create_proxy();
    let worker = SaveWorker::new(move || {
        let _ = proxy.send_event(AppEvent::SaveReady);
    })?;
    let mut app = JotrayApp::new(session, worker);
    let event_result = event_loop.run_app(&mut app);

    // Always drain the old writer before a final synchronous snapshot can be written.
    // Even a worker panic or loop error must not skip a best-effort save of newer edits.
    let worker_error = match app.worker.finish() {
        Ok(completions) => {
            for completion in completions {
                if let Err(error) = app.session.complete_save(&completion) {
                    tracing::error!(%error, "Background save failed during shutdown; retrying latest state");
                }
            }
            None
        }
        Err(error) => Some(error),
    };
    if app.session.needs_save() {
        app.session
            .save()
            .context("failed to save Jotray state after the event loop stopped")?;
    }
    if let Some(error) = app.fatal_error.take() {
        bail!("failed to run Jotray: {error}");
    }
    if let Some(error) = worker_error {
        return Err(error).context("background writer stopped unexpectedly");
    }
    event_result.context("native event loop failed")
}

enum AppEvent {
    SaveReady,
}

struct JotrayApp {
    session: PersistentSession,
    worker: SaveWorker,
    closing: bool,
    save_requested: bool,
    shell: ShellState,
    window: Option<Window>,
    renderer: Option<UiRenderer>,
    modifiers: ModifiersState,
    clipboard: Option<Clipboard>,
    pointer: Option<(f32, f32)>,
    sidebar_dragging: bool,
    window_focused: bool,
    occluded: bool,
    last_save_attempt: Instant,
    next_caret_blink: Instant,
    save_error: Option<String>,
    action_error: Option<String>,
    fatal_error: Option<String>,
}

impl JotrayApp {
    fn new(session: PersistentSession, worker: SaveWorker) -> Self {
        let theme = theme_from_config(&session.config.theme);
        let now = Instant::now();
        Self {
            session,
            worker,
            closing: false,
            save_requested: false,
            shell: ShellState::new(theme),
            window: None,
            renderer: None,
            modifiers: ModifiersState::empty(),
            clipboard: None,
            pointer: None,
            sidebar_dragging: false,
            window_focused: true,
            occluded: false,
            last_save_attempt: now,
            next_caret_blink: now + CARET_BLINK,
            save_error: None,
            action_error: None,
            fatal_error: None,
        }
    }

    fn fail(&mut self, event_loop: &ActiveEventLoop, error: impl std::fmt::Display) {
        let error = error.to_string();
        tracing::error!(%error, "Fatal Jotray runtime error");
        self.fatal_error = Some(error);
        event_loop.exit();
    }

    fn request_redraw(&self) {
        if let Some(window) = &self.window {
            window.inner().request_redraw();
        }
    }

    fn reset_caret(&mut self) {
        self.shell.caret_visible = true;
        self.shell.request_reveal_caret();
        self.next_caret_blink = Instant::now() + CARET_BLINK;
    }

    fn cancel_ime_composition(&mut self) {
        self.shell.clear_preedit();
        if let Some(window) = &self.window {
            // Reset the platform IME so a composition started in one block cannot be
            // committed into a newly selected block.
            window.inner().set_ime_allowed(false);
            window.inner().set_ime_allowed(true);
        }
    }

    fn save_now(&mut self) -> Result<()> {
        self.save_requested = true;
        if self.worker.is_busy() {
            return Ok(());
        }
        self.last_save_attempt = Instant::now();
        let result = (|| -> Result<()> {
            if let Some(save) = self.session.prepare_save()? {
                self.worker.submit(save)?;
            }
            self.save_requested = false;
            Ok(())
        })();
        if let Err(error) = &result {
            self.save_error = Some(concise_error(error));
        }
        result
    }

    fn finish_save(&mut self, event_loop: &ActiveEventLoop) -> Result<()> {
        if let Some(completion) = self.worker.try_complete()? {
            if let Err(error) = self.session.complete_save(&completion) {
                self.closing = false;
                self.save_requested = false;
                self.save_error = Some(concise_error(&error));
                self.last_save_attempt = Instant::now();
                return Err(error);
            }
            self.save_error = None;
            if self.closing || self.save_requested {
                self.save_now()?;
            }
            if self.closing && !self.worker.is_busy() && !self.session.needs_save() {
                event_loop.exit();
            }
            self.request_redraw();
        }
        Ok(())
    }

    fn redraw(&mut self) -> Result<()> {
        let renderer = self
            .renderer
            .as_mut()
            .context("redraw requested before renderer initialization")?;
        self.session
            .model
            .refresh_search(&self.shell.search_query)?;
        let status = if let Some(error) = &self.save_error {
            format!("Save error — {error}")
        } else if let Some(error) = &self.action_error {
            format!("Action error — {error}")
        } else {
            String::new()
        };
        let view = AppView::new(&self.session.model, self.session.config.indent_spaces)?;
        let drawn = self.shell.draw(renderer, &view, &status);
        if !drawn {
            self.request_redraw();
        }
        if self.shell.editor_focused || self.shell.search_focused {
            if let (Some(window), Some(caret)) = (&self.window, self.shell.caret_rect()) {
                window.inner().set_ime_cursor_area(
                    LogicalPosition::new(f64::from(caret.x), f64::from(caret.y)),
                    LogicalSize::new(f64::from(caret.w), f64::from(caret.h)),
                );
            }
        }
        Ok(())
    }

    fn logical_pointer(&self, physical_x: f64, physical_y: f64) -> Option<(f32, f32)> {
        let scale = self.window.as_ref()?.inner().scale_factor();
        Some(((physical_x / scale) as f32, (physical_y / scale) as f32))
    }

    fn handle_pointer_down(&mut self) -> Result<()> {
        self.action_error = None;
        let Some((x, y)) = self.pointer else {
            return Ok(());
        };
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
            self.apply_ui_action(action)?;
        }
        Ok(())
    }

    fn apply_ui_action(&mut self, action: UiAction) -> Result<()> {
        match action {
            UiAction::ToggleSidebar => self.toggle_sidebar(),
            UiAction::NewDocument => {
                self.cancel_ime_composition();
                self.session.model.new_document()?;
                self.shell.scroll_y = 0.0;
                self.shell.editor_focused = true;
            }
            UiAction::SelectDocument(index) => {
                self.cancel_ime_composition();
                if self.session.model.select_document(index)? {
                    self.shell.scroll_y = 0.0;
                }
                self.shell.editor_focused = true;
            }
            UiAction::SelectBlock(index) => {
                self.cancel_ime_composition();
                self.session.model.select_block(index)?;
                self.shell.editor_focused = true;
            }
            UiAction::NewBlock => {
                self.cancel_ime_composition();
                self.session.model.new_block()?;
                self.shell.editor_focused = true;
            }
            UiAction::ToggleTheme => self.toggle_theme(),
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
            UiAction::SelectSearchResult(index) => {
                self.cancel_ime_composition();
                self.session
                    .model
                    .refresh_search(&self.shell.search_query)?;
                self.session.model.select_search_result(index)?;
                self.shell.search_focused = false;
                self.shell.editor_focused = true;
            }
            UiAction::SetLanguage(language) => self.session.model.set_language(language)?,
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
                self.session.model.select_block(block_index)?;
                self.session.model.move_cursor_to(line, column)?;
                self.shell.editor_focused = true;
            }
            UiAction::ShowNotes
            | UiAction::ShowSearch
            | UiAction::FocusSearch
            | UiAction::ClearSearch
            | UiAction::ToggleSettingsMenu
            | UiAction::ToggleLanguageMenu
            | UiAction::ToggleLineEndingMenu
            | UiAction::ToggleIndentMenu => {
                self.cancel_ime_composition();
                self.shell.apply_local(action);
                if action == UiAction::ShowNotes {
                    self.shell.editor_focused = self.session.model.has_open_documents();
                }
                self.request_redraw();
                return Ok(());
            }
        }
        if self.shell.editor_focused {
            self.shell.search_focused = false;
        }
        self.shell.dismiss_overlays();
        self.reset_caret();
        Ok(())
    }

    fn toggle_sidebar(&mut self) {
        if self.shell.sidebar_visible && self.shell.search_focused {
            self.cancel_ime_composition();
            self.shell.search_focused = false;
            self.shell.editor_focused = self.session.model.has_open_documents();
        }
        self.shell.sidebar_visible = !self.shell.sidebar_visible;
    }

    fn toggle_theme(&mut self) {
        self.shell.theme.toggle();
        let name = match self.shell.theme {
            ThemeMode::Dark => "dark",
            ThemeMode::Light => "light",
        };
        self.session.set_theme(name);
        if let Some(renderer) = self.renderer.as_mut() {
            renderer.set_theme(self.shell.theme);
        }
    }

    fn handle_key(&mut self, event: KeyEvent) -> Result<()> {
        if event.state != ElementState::Pressed {
            return Ok(());
        }
        self.action_error = None;
        let command = if cfg!(target_os = "macos") {
            self.modifiers.super_key()
        } else {
            self.modifiers.control_key()
        };
        let shift = self.modifiers.shift_key();
        if matches!(event.logical_key, Key::Named(NamedKey::Escape)) {
            self.cancel_ime_composition();
            let was_searching = self.shell.search_focused;
            self.shell.dismiss_overlays();
            if was_searching && !self.shell.search_focused {
                self.shell.editor_focused = self.session.model.has_open_documents();
            }
            return Ok(());
        }
        if command {
            if let PhysicalKey::Code(code) = event.physical_key {
                match code {
                    KeyCode::KeyB => self.toggle_sidebar(),
                    KeyCode::KeyF => {
                        self.cancel_ime_composition();
                        self.shell.focus_search();
                    }
                    KeyCode::KeyN if shift && self.session.model.has_open_documents() => {
                        self.apply_ui_action(UiAction::NewBlock)?
                    }
                    KeyCode::KeyN => self.apply_ui_action(UiAction::NewDocument)?,
                    KeyCode::KeyW if self.session.model.has_open_documents() => self
                        .apply_ui_action(UiAction::CloseDocument(
                            self.session.model.workspace().current_document_index,
                        ))?,
                    KeyCode::KeyT if shift => {
                        self.apply_ui_action(UiAction::ReopenClosedDocument)?
                    }
                    KeyCode::KeyS => self.save_now()?,
                    _ if self.shell.search_focused => self.handle_search_shortcut(code)?,
                    _ if self.shell.editor_focused && self.session.model.has_open_documents() => {
                        match code {
                            KeyCode::KeyZ if shift => {
                                self.session.model.redo()?;
                            }
                            KeyCode::KeyZ => {
                                self.session.model.undo()?;
                            }
                            KeyCode::KeyY => {
                                self.session.model.redo()?;
                            }
                            KeyCode::KeyA => self.session.model.select_all()?,
                            KeyCode::KeyC => self.copy_selection()?,
                            KeyCode::KeyX => self.cut_selection()?,
                            KeyCode::KeyV => self.paste()?,
                            _ => {}
                        }
                    }
                    _ => {}
                }
            }
            self.reset_caret();
            return Ok(());
        }
        // While composing, only the platform's Ime::Commit inserts text.
        if self.shell.preedit.is_some() {
            return Ok(());
        }
        if self.shell.search_focused {
            match event.logical_key {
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
                    if let Some(text) = event
                        .text
                        .filter(|text| !text.is_empty() && !text.chars().any(char::is_control))
                    {
                        self.shell.search_insert(&text);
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
        match event.logical_key {
            Key::Named(NamedKey::Backspace) => {
                self.session.model.backspace()?;
            }
            Key::Named(NamedKey::Delete) => {
                self.session.model.delete()?;
            }
            Key::Named(NamedKey::Enter) => {
                self.session.model.insert_newline()?;
            }
            Key::Named(NamedKey::Tab) => {
                let indent = match self.session.config.indent_spaces {
                    0 => "\t".to_owned(),
                    width => " ".repeat(usize::from(width)),
                };
                self.session.model.insert(indent)?;
            }
            Key::Named(NamedKey::ArrowLeft) => self.session.model.editor_mut()?.move_left(),
            Key::Named(NamedKey::ArrowRight) => self.session.model.editor_mut()?.move_right(),
            Key::Named(NamedKey::ArrowUp) => self.session.model.editor_mut()?.move_up(),
            Key::Named(NamedKey::ArrowDown) => self.session.model.editor_mut()?.move_down(),
            Key::Named(NamedKey::Home) => self.session.model.editor_mut()?.move_home(),
            Key::Named(NamedKey::End) => self.session.model.editor_mut()?.move_end(),
            _ if !self.modifiers.alt_key() => {
                if let Some(text) = event.text.filter(|text| !text.is_empty()) {
                    self.session.model.insert(text.to_string())?;
                }
            }
            _ => {}
        }
        self.reset_caret();
        Ok(())
    }

    fn handle_search_shortcut(&mut self, code: KeyCode) -> Result<()> {
        match code {
            KeyCode::KeyA => {
                self.shell.search_select_all();
            }
            KeyCode::KeyC | KeyCode::KeyX => {
                let text = self.shell.search_query.clone();
                self.clipboard_mut()?
                    .set_text(text)
                    .context("clipboard rejected search text")?;
                if code == KeyCode::KeyX {
                    self.shell.clear_search();
                }
            }
            KeyCode::KeyV => {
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

    fn copy_selection(&mut self) -> Result<()> {
        let Some(text) = self.session.model.selected_text()? else {
            return Ok(());
        };
        self.clipboard_mut()?
            .set_text(text)
            .context("clipboard rejected copied text")
    }

    fn cut_selection(&mut self) -> Result<()> {
        let Some(text) = self.session.model.selected_text()? else {
            return Ok(());
        };
        // Clipboard success comes first: a clipboard failure must never delete user text.
        self.clipboard_mut()?
            .set_text(text)
            .context("clipboard rejected cut text")?;
        self.session.model.cut_selection()?;
        Ok(())
    }

    fn paste(&mut self) -> Result<()> {
        let text = self
            .clipboard_mut()?
            .get_text()
            .context("clipboard does not contain readable text")?;
        self.session.model.insert(text)?;
        Ok(())
    }

    fn clipboard_mut(&mut self) -> Result<&mut Clipboard> {
        if self.clipboard.is_none() {
            self.clipboard = Some(Clipboard::new().context("clipboard is unavailable")?);
        }
        self.clipboard
            .as_mut()
            .context("clipboard initialization did not produce a handle")
    }

    fn update_sidebar_drag(&mut self, x: f32) {
        if !self.sidebar_dragging {
            return;
        }
        let window_limit = self
            .renderer
            .as_ref()
            .map(|renderer| (renderer.logical_size().0 * 0.48).max(MIN_SIDEBAR_WIDTH))
            .unwrap_or(SIDEBAR_MAX);
        self.shell.sidebar_width = x.clamp(MIN_SIDEBAR_WIDTH, SIDEBAR_MAX.min(window_limit));
    }
}

impl ApplicationHandler<AppEvent> for JotrayApp {
    fn user_event(&mut self, event_loop: &ActiveEventLoop, _event: AppEvent) {
        if let Err(error) = self.finish_save(event_loop) {
            tracing::error!(%error, "Background save failed; notes remain dirty");
            self.closing = false;
            self.save_error = Some(concise_error(&error));
            self.request_redraw();
        }
    }

    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let window = match Window::new(
            event_loop,
            self.session.config.window_width,
            self.session.config.window_height,
        ) {
            Ok(window) => window,
            Err(error) => {
                self.fail(
                    event_loop,
                    format!("failed to create native window: {error}"),
                );
                return;
            }
        };
        window.inner().set_ime_allowed(true);
        let mut renderer = match UiRenderer::new(&window, self.shell.theme) {
            Ok(renderer) => renderer,
            Err(error) => {
                self.fail(
                    event_loop,
                    format!("failed to initialize the WinC renderer: {error}"),
                );
                return;
            }
        };
        // Renderer creation and all subsequent use remain on this event-loop thread.
        renderer.resize();
        self.renderer = Some(renderer);
        self.window = Some(window);
        self.shell.request_reveal_caret();
        self.request_redraw();
        tracing::info!("Native Jotray window and WinC renderer are ready");
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        window_id: WindowId,
        event: WindowEvent,
    ) {
        if self.window.as_ref().map(|window| window.inner().id()) != Some(window_id) {
            return;
        }

        let result = match event {
            WindowEvent::CloseRequested => {
                self.closing = true;
                match self.save_now() {
                    Ok(()) => {
                        if !self.worker.is_busy() && !self.session.needs_save() {
                            event_loop.exit();
                        }
                    }
                    Err(error) => {
                        self.closing = false;
                        // A failed save deliberately prevents exit and retains dirty state.
                        tracing::error!(%error, "Could not save notes; keeping Jotray open");
                        self.request_redraw();
                    }
                }
                Ok(())
            }
            WindowEvent::Resized(size) => {
                if let Some(renderer) = self.renderer.as_mut() {
                    renderer.resize();
                }
                if size.width > 0 && size.height > 0 {
                    let scale = self
                        .window
                        .as_ref()
                        .map(|window| window.inner().scale_factor())
                        .unwrap_or(1.0);
                    let width = (f64::from(size.width) / scale).round() as u32;
                    let height = (f64::from(size.height) / scale).round() as u32;
                    self.session.set_window_size(width, height);
                }
                self.request_redraw();
                Ok(())
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                if let Some(renderer) = self.renderer.as_mut() {
                    renderer.resize();
                }
                self.request_redraw();
                Ok(())
            }
            WindowEvent::RedrawRequested => self.redraw(),
            WindowEvent::ModifiersChanged(modifiers) => {
                self.modifiers = modifiers.state();
                Ok(())
            }
            WindowEvent::KeyboardInput { event, .. } => {
                let result = self.handle_key(event);
                self.request_redraw();
                result
            }
            WindowEvent::Ime(Ime::Preedit(text, cursor)) => {
                self.shell.set_preedit(text, cursor);
                self.reset_caret();
                self.request_redraw();
                Ok(())
            }
            WindowEvent::Ime(Ime::Commit(text)) => {
                self.shell.clear_preedit();
                let result = if self.shell.search_focused {
                    self.shell.search_insert(&text);
                    Ok(())
                } else if self.shell.editor_focused && self.session.model.has_open_documents() {
                    self.session.model.insert(text).map(|_| ())
                } else {
                    Ok(())
                };
                self.reset_caret();
                self.request_redraw();
                result
            }
            WindowEvent::Ime(Ime::Disabled) => {
                self.shell.clear_preedit();
                self.request_redraw();
                Ok(())
            }
            WindowEvent::Ime(Ime::Enabled) => Ok(()),
            WindowEvent::CursorMoved { position, .. } => {
                if let Some((x, y)) = self.logical_pointer(position.x, position.y) {
                    self.pointer = Some((x, y));
                    let hover_changed = self.shell.pointer_moved(x, y);
                    self.update_sidebar_drag(x);
                    if hover_changed || self.sidebar_dragging {
                        self.request_redraw();
                    }
                }
                Ok(())
            }
            WindowEvent::CursorLeft { .. } => {
                self.pointer = None;
                if self.shell.pointer_left() {
                    self.request_redraw();
                }
                Ok(())
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => {
                let pointer_result = match state {
                    ElementState::Pressed => self.handle_pointer_down(),
                    ElementState::Released => {
                        self.sidebar_dragging = false;
                        if let Some((x, y)) = self.pointer {
                            match self.shell.pointer_up(x, y) {
                                Some(action) => self.apply_ui_action(action),
                                None => Ok(()),
                            }
                        } else {
                            Ok(())
                        }
                    }
                };
                self.request_redraw();
                pointer_result
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let scale = self
                    .window
                    .as_ref()
                    .map(|window| window.inner().scale_factor() as f32)
                    .unwrap_or(1.0);
                let logical_y = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y * SCROLL_LINES,
                    MouseScrollDelta::PixelDelta(position) => position.y as f32 / scale,
                };
                if self.shell.wheel(logical_y) {
                    self.request_redraw();
                }
                Ok(())
            }
            WindowEvent::Focused(focused) => {
                self.window_focused = focused;
                self.shell.editor_focused = focused
                    && !self.shell.search_focused
                    && self.session.model.has_open_documents();
                if let Some(renderer) = self.renderer.as_mut() {
                    renderer.set_foreground(focused && !self.occluded);
                }
                if focused {
                    self.reset_caret();
                }
                self.request_redraw();
                Ok(())
            }
            WindowEvent::Occluded(occluded) => {
                self.occluded = occluded;
                if let Some(renderer) = self.renderer.as_mut() {
                    renderer.set_occluded(occluded);
                    renderer.set_foreground(self.window_focused && !occluded);
                }
                if !occluded {
                    self.request_redraw();
                }
                Ok(())
            }
            _ => Ok(()),
        };

        if let Err(error) = result {
            // Stale hit regions or another recoverable controller error must not close the
            // window and discard unsaved edits. Surface it and keep the event loop alive.
            tracing::error!(%error, "Jotray interaction failed");
            self.action_error = Some(concise_error(&error));
            self.request_redraw();
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let now = Instant::now();
        let save_interval = self.session.auto_save_interval();
        let save_due = self.last_save_attempt + save_interval;
        if self.session.needs_save() && !self.worker.is_busy() && now >= save_due {
            if let Err(error) = self.save_now() {
                tracing::error!(%error, "Autosave failed; notes remain dirty");
                self.request_redraw();
            }
        }

        if self.window_focused && !self.occluded && now >= self.next_caret_blink {
            self.shell.caret_visible = !self.shell.caret_visible;
            self.next_caret_blink = now + CARET_BLINK;
            self.request_redraw();
        }

        if let Some(renderer) = self.renderer.as_mut() {
            if renderer
                .purgeable_at()
                .is_some_and(|deadline| now >= deadline)
            {
                renderer.make_idle_purgeable();
            }
        }

        let mut wake_at = None;
        if self.session.needs_save() && !self.worker.is_busy() {
            wake_at = Some(self.last_save_attempt + save_interval);
        }
        if self.window_focused && !self.occluded {
            wake_at = Some(match wake_at {
                Some(deadline) => deadline.min(self.next_caret_blink),
                None => self.next_caret_blink,
            });
        }
        if let Some(deadline) = self.renderer.as_ref().and_then(UiRenderer::purgeable_at) {
            wake_at = Some(match wake_at {
                Some(current) => current.min(deadline),
                None => deadline,
            });
        }
        event_loop.set_control_flow(match wake_at {
            Some(deadline) => ControlFlow::WaitUntil(deadline),
            None => ControlFlow::Wait,
        });
    }
}

fn theme_from_config(theme: &str) -> ThemeMode {
    if theme.eq_ignore_ascii_case("light") || theme.eq_ignore_ascii_case("day") {
        ThemeMode::Light
    } else {
        ThemeMode::Dark
    }
}

fn concise_error(error: &anyhow::Error) -> String {
    let message = error.to_string();
    let mut chars = message.chars();
    let clipped: String = chars.by_ref().take(72).collect();
    if chars.next().is_some() {
        format!("{clipped}…")
    } else {
        clipped
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn offscreen_app(directory: &std::path::Path) -> Result<JotrayApp> {
        let session = PersistentSession::load(Some(directory))?;
        let mut app = JotrayApp::new(session, SaveWorker::new(|| {})?);
        app.renderer = Some(
            UiRenderer::offscreen(1100.0, 740.0, 1.0, app.shell.theme)
                .map_err(anyhow::Error::msg)?,
        );
        Ok(app)
    }

    fn click_painted_action(app: &mut JotrayApp, action: UiAction) -> Result<()> {
        app.redraw()?;
        let (rect, _) = app
            .shell
            .hit_regions()
            .iter()
            .rfind(|(_, target)| *target == action)
            .context("requested action has no painted control")?;
        app.pointer = Some((rect.x + rect.w / 2.0, rect.y + rect.h / 2.0));
        app.handle_pointer_down()
    }

    fn painted_action_count(app: &mut JotrayApp, action: UiAction) -> Result<usize> {
        app.redraw()?;
        Ok(app
            .shell
            .hit_regions()
            .iter()
            .filter(|(_, target)| *target == action)
            .count())
    }

    #[test]
    fn painted_controls_route_options_and_selection_through_the_bridge() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let mut app = offscreen_app(directory.path())?;
        click_painted_action(&mut app, UiAction::NewDocument)?;
        assert_eq!(app.session.model.workspace().documents.len(), 2);
        app.session.model.insert("前🙂note\r\nsecond")?;
        click_painted_action(&mut app, UiAction::NewBlock)?;
        app.session.model.insert("second block")?;
        app.shell.set_preedit("输入中".to_owned(), Some((0, 3)));
        app.apply_ui_action(UiAction::SelectBlock(0))?;
        assert!(app.shell.preedit.is_none());

        click_painted_action(&mut app, UiAction::ToggleLanguageMenu)?;
        click_painted_action(&mut app, UiAction::SetLanguage("rust"))?;
        let block = app
            .session
            .model
            .workspace()
            .current_document()
            .and_then(|document| document.current_block())
            .context("selected block disappeared")?;
        assert_eq!(block.language, "rust");

        click_painted_action(&mut app, UiAction::ToggleLineEndingMenu)?;
        click_painted_action(&mut app, UiAction::SetLineEnding(jotray_ui::LineEnding::Lf))?;
        assert_eq!(
            app.session.model.editor()?.get_content(),
            "前🙂note\nsecond"
        );
        assert_eq!(
            app.session.model.line_ending(),
            crate::model::LineEnding::Lf
        );
        click_painted_action(&mut app, UiAction::ToggleIndentMenu)?;
        click_painted_action(&mut app, UiAction::SetIndent(jotray_ui::IndentStyle::Tabs))?;
        assert_eq!(app.session.config.indent_spaces, 0);

        app.apply_ui_action(UiAction::EditorPosition {
            block_index: 0,
            line: 0,
            column: 2,
        })?;
        assert_eq!(app.session.model.editor()?.selection.start, (0, 2));
        assert!(app.shell.editor_focused);
        assert!(!app.shell.search_focused);
        app.redraw()?;
        Ok(())
    }

    #[test]
    fn routed_tabs_and_search_keep_document_identity_and_restore_focus() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let mut app = offscreen_app(directory.path())?;
        app.apply_ui_action(UiAction::NewDocument)?;
        app.apply_ui_action(UiAction::NewDocument)?;
        app.session.model.insert("前🙂needle")?;
        let document_id = app.session.model.workspace().documents[2].id.clone();
        app.apply_ui_action(UiAction::ReorderDocument { from: 2, to: 0 })?;
        assert_eq!(app.session.model.open_document_index(0), Some(2));
        app.apply_ui_action(UiAction::SelectDocument(0))?;
        for index in 0..3 {
            app.apply_ui_action(UiAction::CloseDocument(index))?;
        }
        assert!(!app.shell.editor_focused);
        assert!(!app.session.model.has_open_documents());

        app.apply_ui_action(UiAction::FocusSearch)?;
        app.shell.search_insert("needle");
        app.redraw()?;
        assert_eq!(app.session.model.search_results().len(), 1);
        click_painted_action(&mut app, UiAction::SelectSearchResult(0))?;
        assert_eq!(
            app.session
                .model
                .workspace()
                .current_document()
                .context("search lost document")?
                .id,
            document_id
        );
        assert!(app.shell.editor_focused);
        assert!(!app.shell.search_focused);
        assert_eq!(app.session.model.editor()?.selection.start, (0, 2));

        app.apply_ui_action(UiAction::CloseDocument(2))?;
        app.apply_ui_action(UiAction::ReopenClosedDocument)?;
        assert_eq!(app.session.model.editor()?.get_content(), "前🙂needle");
        app.apply_ui_action(UiAction::ShowAllDocuments)?;
        assert_eq!(app.session.model.open_document_ids().len(), 3);
        app.apply_ui_action(UiAction::ShowSearch)?;
        click_painted_action(&mut app, UiAction::ClearSearch)?;
        assert!(app.shell.search_query.is_empty());
        app.apply_ui_action(UiAction::ShowNotes)?;
        assert!(app.shell.editor_focused);
        app.redraw()?;
        Ok(())
    }

    #[test]
    fn shell_only_controls_preserve_content_and_respect_resize_bounds() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let mut app = offscreen_app(directory.path())?;
        app.session.model.insert("unchanged 笔记")?;
        let theme = app.shell.theme;

        assert_eq!(painted_action_count(&mut app, UiAction::ToggleTheme)?, 1);
        click_painted_action(&mut app, UiAction::ToggleSettingsMenu)?;
        assert_eq!(painted_action_count(&mut app, UiAction::ToggleTheme)?, 2);
        click_painted_action(&mut app, UiAction::ToggleTheme)?;
        assert_ne!(app.shell.theme, theme);
        assert_eq!(
            theme_from_config(&app.session.config.theme),
            app.shell.theme
        );
        assert_eq!(painted_action_count(&mut app, UiAction::ToggleTheme)?, 1);

        click_painted_action(&mut app, UiAction::ToggleSettingsMenu)?;
        assert_eq!(painted_action_count(&mut app, UiAction::ToggleTheme)?, 2);
        click_painted_action(&mut app, UiAction::ToggleSidebar)?;
        assert!(!app.shell.sidebar_visible);
        assert_eq!(painted_action_count(&mut app, UiAction::ToggleTheme)?, 1);
        click_painted_action(&mut app, UiAction::ToggleSettingsMenu)?;
        assert_eq!(painted_action_count(&mut app, UiAction::ToggleTheme)?, 2);
        click_painted_action(&mut app, UiAction::ToggleSidebar)?;
        assert!(app.shell.sidebar_visible);
        assert_eq!(painted_action_count(&mut app, UiAction::ToggleTheme)?, 1);

        click_painted_action(&mut app, UiAction::ToggleLanguageMenu)?;
        app.shell.dismiss_overlays();

        app.redraw()?;
        let edge = app.shell.layout(1100.0, 740.0).sidebar_width;
        app.pointer = Some((edge, 100.0));
        app.handle_pointer_down()?;
        assert!(app.sidebar_dragging);
        app.update_sidebar_drag(-100.0);
        assert_eq!(app.shell.sidebar_width, MIN_SIDEBAR_WIDTH);
        app.update_sidebar_drag(2000.0);
        assert_eq!(app.shell.sidebar_width, SIDEBAR_MAX);
        app.sidebar_dragging = false;
        app.update_sidebar_drag(0.0);
        assert_eq!(app.shell.sidebar_width, SIDEBAR_MAX);
        assert_eq!(app.session.model.editor()?.get_content(), "unchanged 笔记");
        assert_eq!(app.session.model.workspace().documents.len(), 1);
        Ok(())
    }

    #[test]
    fn hiding_search_returns_input_to_a_visible_editor() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let session = PersistentSession::load(Some(directory.path()))?;
        let mut app = JotrayApp::new(session, SaveWorker::new(|| {})?);
        app.apply_ui_action(UiAction::ShowSearch)?;
        app.shell.set_preedit("输入中".to_owned(), Some((0, 3)));
        assert!(app.shell.search_focused);
        assert!(!app.shell.editor_focused);
        app.apply_ui_action(UiAction::ToggleSidebar)?;
        assert!(!app.shell.sidebar_visible);
        assert!(!app.shell.search_focused);
        assert!(app.shell.editor_focused);
        assert!(app.shell.preedit.is_none());

        app.apply_ui_action(UiAction::ShowSearch)?;
        assert!(app.shell.sidebar_visible);
        assert!(app.shell.search_focused);
        app.apply_ui_action(UiAction::ShowNotes)?;
        assert!(app.shell.editor_focused);
        assert!(!app.shell.search_focused);
        Ok(())
    }
}
