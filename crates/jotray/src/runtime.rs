//! Native Winit lifecycle and controller for the WinC-rendered shell.
//!
//! Dependencies: `jotray-ui` provides layout, drawing, hit testing, and the native window;
//! this module owns keyboard semantics, clipboard access, persistence, and event routing.

use crate::autostart;
use crate::diff::{self, DiffOptions, DiffResult};
use crate::format_worker::{FormatJob, FormatToken, FormatWorker};
use crate::hotkey::{self, GlobalHotkeyController, HotkeyDispatchState};
use crate::math::{self, MathBlockCache};
use crate::model::{LineEnding as ModelLineEnding, PersistentSession};
use crate::save::SaveWorker;
use crate::shortcuts::{self, Command};
use crate::single_instance::{InstanceAcquire, PendingSingleInstance};
use crate::transforms::{self, PaletteCommandId, PaletteEntry};
use crate::tray::{TrayAction, TrayController};
use crate::ui_bridge::{model_indent, model_line_ending, AppView};
use anyhow::{bail, Context, Result};
use arboard::Clipboard;
use jotray_core::{LanguageMode, Storage};
use jotray_editor::{CharSelection as EditorCharSelection, EditBatch, Editor, TextEdit};
use jotray_format::{
    map_selection, CancellationToken, CharSelection as FormatSelection, FormatError, FormatOutcome,
    FormatRequest, FormatScope, FormatStyle, IndentStyle as FormatIndentStyle, LanguageOrigin,
    LineEnding as FormatLineEnding,
};
use jotray_syntax::Language;
#[cfg(test)]
use jotray_ui::layout::MIN_SIDEBAR_WIDTH;
use jotray_ui::{
    CursorKind, DiffPane, DiffPaneSelection, Layout, ShellState, SidebarView, TextPosition,
    ThemeMode, ToolKind, UiAction, UiRenderer, Window,
};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalPosition, LogicalSize};
use winit::event::{ElementState, Ime, KeyEvent, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::{Key, ModifiersState, NamedKey, PhysicalKey};
use winit::window::{CursorIcon, WindowId};

const CARET_BLINK: Duration = Duration::from_millis(530);
const BLUR_HIDE_GRACE: Duration = Duration::from_millis(250);
const MULTI_CLICK_INTERVAL: Duration = Duration::from_millis(400);
const MULTI_CLICK_SLOP: f32 = 5.0;
const DRAG_SCROLL_FRAME: Duration = Duration::from_millis(16);
const LANGUAGE_DETECT_DELAY: Duration = Duration::from_millis(180);
const LANGUAGE_DETECT_BATCH: usize = 8;
const SCROLL_LINES: f32 = 48.0;
const SIDEBAR_MAX: f32 = 420.0;
const SIDEBAR_GRAB: f32 = 6.0;

/// Run the desktop application using an optional isolated data directory.
pub fn run_desktop(data_dir: Option<PathBuf>) -> Result<()> {
    let instance_dir = match &data_dir {
        Some(path) => path.clone(),
        None => Storage::default_path().context("failed to resolve Jotray data directory")?,
    };
    let pending_instance = match PendingSingleInstance::acquire(&instance_dir)? {
        InstanceAcquire::Primary(pending) => pending,
        InstanceAcquire::AlreadyRunning { notified } => {
            tracing::info!(
                notified,
                data_dir = %instance_dir.display(),
                "Jotray is already running; activated existing instance and exiting"
            );
            return Ok(());
        }
    };

    let mut session = PersistentSession::load(data_dir.as_deref())?;
    session.config.launch_at_login = autostart::is_enabled();
    let event_loop = EventLoop::<AppEvent>::with_user_event()
        .build()
        .context("failed to create the native event loop")?;
    let proxy = event_loop.create_proxy();
    let activate_proxy = proxy.clone();
    let _single_instance_guard = pending_instance.start_listener(move || {
        let _ = activate_proxy.send_event(AppEvent::ActivateInstance);
    })?;
    let save_proxy = proxy.clone();
    let worker = SaveWorker::new(move || {
        let _ = save_proxy.send_event(AppEvent::SaveComplete);
    })?;
    let format_proxy = proxy.clone();
    let format_worker = FormatWorker::new(move || {
        let _ = format_proxy.send_event(AppEvent::FormatComplete);
    })?;
    let hotkey_dispatch = HotkeyDispatchState::new();
    let hotkey_proxy = proxy.clone();
    hotkey::install_event_handler(Arc::clone(&hotkey_dispatch), move || {
        let _ = hotkey_proxy.send_event(AppEvent::GlobalHotkeyToggle);
    });
    let mut app = JotrayApp::new(session, worker, format_worker);
    app.hotkey_dispatch = Some(hotkey_dispatch);
    app.event_proxy = Some(proxy);
    let event_result = event_loop.run_app(&mut app);

    // Formatting never applies after the event loop has stopped. Cancel and join its
    // worker before taking the final persistence snapshot.
    let format_error = app.format_worker.finish().err();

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
    app.session
        .sync_session_state(app.shell.collapsed_block_ids());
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
    if let Some(error) = format_error {
        return Err(error).context("background formatter stopped unexpectedly");
    }
    event_result.context("native event loop failed")
}

enum AppEvent {
    SaveComplete,
    FormatComplete,
    FontsLoaded,
    GlobalHotkeyToggle,
    ActivateInstance,
    Tray(TrayAction),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EditorDrag {
    Chars {
        block_index: usize,
        anchor_offset: usize,
    },
    Words {
        block_index: usize,
        origin: (usize, usize),
    },
    Lines {
        block_index: usize,
        anchor_line: usize,
    },
}

struct JotrayApp {
    session: PersistentSession,
    worker: SaveWorker,
    format_worker: FormatWorker,
    next_format_request: u64,
    active_format_request: Option<u64>,
    format_status: Option<String>,
    closing: bool,
    quit_requested: bool,
    window_visible: bool,
    save_requested: bool,
    shell: ShellState,
    window: Option<Window>,
    renderer: Option<UiRenderer>,
    event_proxy: Option<EventLoopProxy<AppEvent>>,
    hotkey_dispatch: Option<Arc<HotkeyDispatchState>>,
    hotkey: Option<GlobalHotkeyController>,
    hotkey_display: String,
    hotkey_status: Option<String>,
    palette_entries: Vec<PaletteEntry>,
    palette_scope_label: String,
    math_cache: MathBlockCache,
    diff_left_editor: Editor,
    diff_right_editor: Editor,
    diff_options: DiffOptions,
    diff_result: DiffResult,
    diff_active_hunk: Option<usize>,
    tray: Option<TrayController>,
    font_catalog_started: bool,
    modifiers: ModifiersState,
    clipboard: Option<Clipboard>,
    clipboard_whole_line: Option<String>,
    pointer: Option<(f32, f32)>,
    sidebar_dragging: bool,
    editor_drag: Option<EditorDrag>,
    drag_scrolled_at: Option<Instant>,
    last_click: Option<(Instant, (f32, f32), u8)>,
    last_cursor_kind: CursorKind,
    window_focused: bool,
    last_shown_at: Option<Instant>,
    occluded: bool,
    last_save_attempt: Instant,
    language_detection_due: Option<Instant>,
    next_caret_blink: Instant,
    save_error: Option<String>,
    action_error: Option<String>,
    fatal_error: Option<String>,
}

impl JotrayApp {
    fn new(session: PersistentSession, worker: SaveWorker, format_worker: FormatWorker) -> Self {
        let theme = theme_from_config(&session.config.theme);
        let mut shell = ShellState::new(theme);
        shell.sidebar_visible = session.config.sidebar_visible;
        shell.restore_collapsed_blocks(&session.config.collapsed_block_ids);
        let now = Instant::now();
        let language_detection_due = session
            .model
            .has_pending_language_detection()
            .then_some(now);
        let hotkey_display = hotkey::format_hotkey_display(&session.config.hotkey_toggle);
        Self {
            session,
            worker,
            format_worker,
            next_format_request: 0,
            active_format_request: None,
            format_status: None,
            closing: false,
            quit_requested: false,
            window_visible: true,
            save_requested: false,
            shell,
            window: None,
            renderer: None,
            event_proxy: None,
            hotkey_dispatch: None,
            hotkey: None,
            hotkey_display,
            hotkey_status: None,
            palette_entries: Vec::new(),
            palette_scope_label: String::new(),
            math_cache: HashMap::new(),
            diff_left_editor: Editor::new(),
            diff_right_editor: Editor::new(),
            diff_options: DiffOptions::default(),
            diff_result: DiffResult::default(),
            diff_active_hunk: None,
            tray: None,
            font_catalog_started: false,
            modifiers: ModifiersState::empty(),
            clipboard: None,
            clipboard_whole_line: None,
            pointer: None,
            sidebar_dragging: false,
            editor_drag: None,
            drag_scrolled_at: None,
            last_click: None,
            last_cursor_kind: CursorKind::Default,
            window_focused: true,
            last_shown_at: None,
            occluded: false,
            last_save_attempt: now,
            language_detection_due,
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

    fn set_hotkey_suspended(&self, suspended: bool) {
        if let Some(controller) = &self.hotkey {
            controller.set_suspended(suspended);
        } else if let Some(dispatch) = &self.hotkey_dispatch {
            dispatch.set_suspended(suspended);
        }
    }

    fn update_global_hotkey(&mut self, spec: &str) -> bool {
        let trimmed = spec.trim();
        let canonical = if let Some(controller) = self.hotkey.as_mut() {
            match controller.apply(trimmed) {
                Ok(canonical) => canonical,
                Err(error) => {
                    tracing::warn!(%error, "Failed to apply custom global hotkey");
                    self.hotkey_status = Some(concise_error(&error));
                    return false;
                }
            }
        } else if trimmed.is_empty() {
            String::new()
        } else {
            match hotkey::parse_hotkey_spec(trimmed) {
                Ok((canonical, _)) => canonical,
                Err(error) => {
                    self.hotkey_status = Some(concise_error(&error));
                    return false;
                }
            }
        };

        self.session.set_hotkey_toggle(&canonical);
        self.hotkey_display = hotkey::format_hotkey_display(&canonical);
        self.hotkey_status = hotkey::platform_hotkey_hint(&canonical).map(str::to_owned);
        if let Some(tray) = &self.tray {
            tray.update_hotkey_label(&self.hotkey_display);
        }
        true
    }

    fn show_window(&mut self) {
        self.window_visible = true;
        self.last_shown_at = Some(Instant::now());
        if let Some(window) = &self.window {
            window.present_popup(
                self.session.config.always_on_top,
                self.session.config.follow_cursor_screen,
            );
        }
        self.window_focused = true;
        self.occluded = false;
        self.normalize_restored_focus();
        if let Some(renderer) = self.renderer.as_mut() {
            renderer.set_occluded(false);
            renderer.set_foreground(true);
        }
        self.reset_caret();
        self.request_redraw();
    }

    fn hide_window(&mut self) {
        self.hide_window_inner(true);
    }

    fn hide_window_on_blur(&mut self) {
        self.hide_window_inner(false);
    }

    fn hide_window_inner(&mut self, deactivate_app: bool) {
        self.cancel_ime_composition();
        self.sidebar_dragging = false;
        self.editor_drag = None;
        self.drag_scrolled_at = None;
        if let Err(error) = self.save_now() {
            tracing::error!(%error, "Background save failed while hiding Jotray");
        }
        if let Some(window) = &self.window {
            if deactivate_app {
                window.hide_to_background();
            } else {
                window.hide_without_deactivating();
            }
        }
        self.window_visible = false;
        self.window_focused = false;
        self.shell.editor_focused = false;
        if let Some(renderer) = self.renderer.as_mut() {
            renderer.set_foreground(false);
        }
    }

    fn handle_window_focus_change(&mut self, focused: bool) {
        self.window_focused = focused;
        if !focused {
            self.editor_drag = None;
            self.drag_scrolled_at = None;
            self.sidebar_dragging = false;
            let within_show_grace = self
                .last_shown_at
                .is_some_and(|shown_at| shown_at.elapsed() < BLUR_HIDE_GRACE);
            if !self.session.config.always_on_top
                && self.window_visible
                && !self.closing
                && !within_show_grace
            {
                self.hide_window_on_blur();
                return;
            }
        }
        self.shell.editor_focused = focused
            && !self.shell.settings_is_open()
            && !self.shell.language_menu_is_open()
            && !self.shell.search_focused
            && !self.shell.is_renaming_document()
            && self.session.model.has_open_documents();
        if let Some(renderer) = self.renderer.as_mut() {
            renderer.set_foreground(focused && !self.occluded);
        }
        if focused {
            self.reset_caret();
        }
        self.request_redraw();
    }

    fn toggle_window(&mut self) {
        if self.window_visible && self.window_focused {
            self.hide_window();
        } else {
            self.show_window();
        }
    }

    fn begin_quit(&mut self, event_loop: &ActiveEventLoop) {
        self.closing = true;
        self.format_worker.cancel();
        self.active_format_request = None;
        self.format_status = None;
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
    }

    fn handle_tray_action(&mut self, event_loop: &ActiveEventLoop, action: TrayAction) {
        match action {
            TrayAction::ToggleWindow => self.toggle_window(),
            TrayAction::NewNote => {
                self.show_window();
                if let Err(error) = self.apply_ui_action(UiAction::NewDocument) {
                    tracing::error!(%error, "Tray new-note action failed");
                    self.action_error = Some(concise_error(&error));
                }
                self.request_redraw();
            }
            TrayAction::ToggleAlwaysOnTop => {
                let next = !self.session.config.always_on_top;
                if let Err(error) = self.apply_ui_action(UiAction::SetAlwaysOnTop(next)) {
                    tracing::error!(%error, "Tray always-on-top toggle failed");
                    self.action_error = Some(concise_error(&error));
                }
                self.request_redraw();
            }
            TrayAction::OpenSettings => {
                self.show_window();
                if !self.shell.settings_is_open() {
                    if let Err(error) = self.apply_ui_action(UiAction::ToggleSettingsMenu) {
                        tracing::error!(%error, "Tray settings action failed");
                        self.action_error = Some(concise_error(&error));
                    }
                }
                self.request_redraw();
            }
            TrayAction::Quit => self.begin_quit(event_loop),
        }
    }

    fn prepare_font_catalog(&mut self) -> Result<()> {
        if self.font_catalog_started || jotray_ui::font_catalog().is_some() {
            return Ok(());
        }
        let Some(proxy) = self.event_proxy.clone() else {
            // Offscreen callers can load the catalog explicitly without an event loop.
            return Ok(());
        };
        std::thread::Builder::new()
            .name("jotray-font-catalog".to_owned())
            .spawn(move || {
                jotray_ui::load_font_catalog();
                let _ = proxy.send_event(AppEvent::FontsLoaded);
            })
            .context("failed to start the system font catalog reader")?;
        self.font_catalog_started = true;
        Ok(())
    }

    fn reset_caret(&mut self) {
        self.shell.caret_visible = true;
        if self.shell.editor_focused && !self.shell.settings_is_open() {
            self.shell.request_reveal_caret();
        }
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
        self.session
            .sync_session_state(self.shell.collapsed_block_ids());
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

    fn format_style(&self) -> FormatStyle {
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

    fn start_format(&mut self) -> Result<()> {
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

    fn finish_format(&mut self) -> Result<()> {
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

    fn redraw(&mut self) -> Result<()> {
        self.sync_math_annotations();
        let diff_left_sel = self.diff_pane_selection(DiffPane::Left);
        let diff_right_sel = self.diff_pane_selection(DiffPane::Right);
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
        } else if let Some(status) = &self.format_status {
            status.clone()
        } else if self.format_worker.is_busy() {
            "正在格式化…".to_owned()
        } else {
            String::new()
        };
        let view = AppView::from_config(&self.session.model, &self.session.config)?
            .with_global_hotkey(&self.hotkey_display, self.hotkey_status.as_deref())
            .with_palette(&self.palette_entries, &self.palette_scope_label)
            .with_math_annotations(&self.math_cache)
            .with_diff(
                &self.diff_result,
                self.diff_options,
                self.diff_active_hunk,
                diff_left_sel,
                diff_right_sel,
            );
        let drawn = self.shell.draw(renderer, &view, &status);
        if !drawn {
            self.request_redraw();
        }
        if self.shell.editor_focused
            || self.shell.search_focused
            || self.shell.language_menu_is_open()
            || self.shell.settings_search_focused()
            || self.shell.palette_is_open()
            || (self.shell.sidebar_view == SidebarView::Tools && !self.shell.settings_is_open())
        {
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

    fn apply_ui_action(&mut self, action: UiAction) -> Result<()> {
        let settings_open = self.shell.settings_is_open();
        if settings_open {
            // A settings control can take focus from a composing search field.
            // Reset the native composition as well as the UI's preedit display.
            self.cancel_ime_composition();
        }
        match action {
            UiAction::ToggleSidebar => self.toggle_sidebar(),
            UiAction::NewDocument => {
                self.cancel_ime_composition();
                self.session.model.new_document()?;
                self.shell.scroll_y = 0.0;
                self.shell.scroll_x = 0.0;
                self.shell.editor_focused = true;
            }
            UiAction::SelectDocument(index) => {
                self.cancel_ime_composition();
                if self.session.model.select_document(index)? {
                    self.shell.scroll_y = 0.0;
                    self.shell.scroll_x = 0.0;
                }
                self.shell.editor_focused = true;
            }
            UiAction::SelectBlock(index) => {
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
                self.cancel_ime_composition();
                self.session.model.new_block()?;
                self.shell.editor_focused = true;
            }
            UiAction::DeleteBlock(index) => {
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
            UiAction::MoveBlockUp(index) => {
                if index > 0 {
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
            UiAction::FocusRenameInput => {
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
            UiAction::RequestDeleteDocument(index) => {
                self.cancel_ime_composition();
                self.shell.request_delete_document(index);
                self.request_redraw();
                return Ok(());
            }
            UiAction::ConfirmDeleteDocument(index) => {
                self.cancel_ime_composition();
                self.shell.clear_pending_delete();
                self.session.model.delete_document(index)?;
                self.shell.scroll_y = 0.0;
                self.shell.scroll_x = 0.0;
                self.shell.editor_focused = self.session.model.has_open_documents();
            }
            UiAction::CancelDeleteDocument => {
                self.shell.clear_pending_delete();
                self.request_redraw();
                return Ok(());
            }
            UiAction::ToggleTheme => self.toggle_theme(),
            UiAction::SetTheme(theme) => self.set_theme(theme),
            UiAction::SetEditorFontSize(size) => self.session.set_editor_font_size(size),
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
                    self.format_status = Some(if enabled {
                        "已开启开机自动启动".to_owned()
                    } else {
                        "已关闭开机自动启动".to_owned()
                    });
                }
                Err(error) => {
                    self.action_error = Some(concise_error(&error));
                }
            },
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
            UiAction::SetLanguage("auto") => {
                self.session.model.set_language_auto()?;
                self.language_detection_due = Some(Instant::now());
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
                self.cut_selection()?;
            }
            UiAction::EditorCopy => {
                self.shell.close_popup_menu();
                self.shell.editor_focused = true;
                self.copy_selection()?;
            }
            UiAction::EditorPaste => {
                self.shell.close_popup_menu();
                self.shell.editor_focused = true;
                self.paste()?;
            }
            UiAction::EditorSelectAll => {
                self.shell.close_popup_menu();
                self.shell.editor_focused = true;
                self.session.model.select_all()?;
            }
            UiAction::EditorFormat => {
                self.shell.close_popup_menu();
                self.shell.editor_focused = true;
                self.start_format()?;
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
            UiAction::OpenPalette => {
                self.open_palette();
                self.request_redraw();
                return Ok(());
            }
            UiAction::ClosePalette => {
                self.close_palette();
                self.request_redraw();
                return Ok(());
            }
            UiAction::FocusPaletteSearch => {
                self.shell.apply_local(action);
                self.reset_caret();
                self.request_redraw();
                return Ok(());
            }
            UiAction::ClearPaletteSearch => {
                self.shell.apply_local(action);
                self.refresh_palette_entries();
                self.reset_caret();
                self.request_redraw();
                return Ok(());
            }
            UiAction::RunPaletteCommand(index) => {
                self.execute_palette_index(index)?;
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
                self.reset_caret();
                self.request_redraw();
                return Ok(());
            }
            UiAction::SelectTool(_) | UiAction::DiffFocusPane(_) => {
                self.cancel_ime_composition();
                self.shell.apply_local(action);
                self.reset_caret();
                self.request_redraw();
                return Ok(());
            }
            UiAction::DiffPosition { pane, line, column } => {
                self.cancel_ime_composition();
                let extend = self.modifiers.shift_key() && self.shell.diff_focused_pane == pane;
                self.shell.apply_local(action);
                let editor = self.diff_editor_mut(pane);
                if extend {
                    editor.extend_selection_to((line, column));
                } else {
                    editor.move_cursor_to((line, column));
                }
                self.reset_caret();
                self.request_redraw();
                return Ok(());
            }
            UiAction::DiffPastePane(pane) => {
                self.shell.diff_focused_pane = pane;
                if let Ok(pasted) = self
                    .clipboard_mut()
                    .and_then(|cb| cb.get_text().context("clipboard unavailable"))
                {
                    self.set_diff_pane_text(pane, pasted);
                    self.recompute_diff();
                    self.format_status = Some(match pane {
                        DiffPane::Left => "已粘贴到左侧原文本".to_owned(),
                        DiffPane::Right => "已粘贴到右侧新文本".to_owned(),
                    });
                }
                self.reset_caret();
                self.request_redraw();
                return Ok(());
            }
            UiAction::DiffClearPane(pane) => {
                self.shell.diff_focused_pane = pane;
                self.set_diff_pane_text(pane, String::new());
                self.recompute_diff();
                self.reset_caret();
                self.request_redraw();
                return Ok(());
            }
            UiAction::DiffSwap => {
                std::mem::swap(&mut self.diff_left_editor, &mut self.diff_right_editor);
                self.recompute_diff();
                self.reset_caret();
                self.request_redraw();
                return Ok(());
            }
            UiAction::DiffClearAll => {
                self.set_diff_pane_text(DiffPane::Left, String::new());
                self.set_diff_pane_text(DiffPane::Right, String::new());
                self.shell.tool_scroll_y = 0.0;
                self.recompute_diff();
                self.reset_caret();
                self.request_redraw();
                return Ok(());
            }
            UiAction::DiffToggleOnlyChanges => {
                self.diff_options.only_changes = !self.diff_options.only_changes;
                self.shell.tool_scroll_y = 0.0;
                self.recompute_diff();
                self.request_redraw();
                return Ok(());
            }
            UiAction::DiffToggleIgnoreWhitespace => {
                self.diff_options.ignore_whitespace = !self.diff_options.ignore_whitespace;
                self.recompute_diff();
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
            UiAction::DiffToggleViewMode | UiAction::DiffScrollToRatio(_) => {
                self.shell.apply_local(action);
                self.request_redraw();
                return Ok(());
            }
            UiAction::DiffSaveToNote => {
                self.save_diff_to_new_note()?;
                self.request_redraw();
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

    fn toggle_sidebar(&mut self) {
        if self.shell.sidebar_visible && self.shell.search_focused {
            self.cancel_ime_composition();
            self.shell.search_focused = false;
            self.shell.editor_focused = self.session.model.has_open_documents();
        }
        self.shell.sidebar_visible = !self.shell.sidebar_visible;
        self.session.set_sidebar_visible(self.shell.sidebar_visible);
    }

    fn toggle_theme(&mut self) {
        let mut theme = self.shell.theme;
        theme.toggle();
        self.set_theme(theme);
    }

    fn set_theme(&mut self, theme: ThemeMode) {
        self.shell.theme = theme;
        let name = match theme {
            ThemeMode::Dark => "dark",
            ThemeMode::Light => "light",
        };
        self.session.set_theme(name);
        if let Some(renderer) = self.renderer.as_mut() {
            renderer.set_theme(self.shell.theme);
        }
    }

    fn normalize_restored_focus(&mut self) {
        if !self.shell.settings_is_open() {
            if !self.shell.sidebar_visible && self.shell.search_focused {
                self.shell.search_focused = false;
                self.shell.editor_focused = self.session.model.has_open_documents();
            }
            self.shell.editor_focused &= self.session.model.has_open_documents();
        }
    }

    fn update_language_detection_schedule(
        &mut self,
        detection_revision_before: u64,
        pending_before: bool,
    ) {
        if !self.session.model.has_pending_language_detection() {
            self.language_detection_due = None;
        } else if self.session.model.language_detection_revision() != detection_revision_before {
            self.language_detection_due = Some(Instant::now() + LANGUAGE_DETECT_DELAY);
        } else if !pending_before || self.language_detection_due.is_none() {
            self.language_detection_due = Some(Instant::now());
        }
    }

    fn handle_key(&mut self, event: KeyEvent) -> Result<()> {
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
    fn handle_key_input(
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
        match logical_key {
            Key::Named(NamedKey::Backspace) => {
                if cfg!(target_os = "macos") && primary && !alt && !ctrl {
                    self.session.model.delete_to_line_start()?;
                } else if word_mod {
                    self.session.model.backspace_word(indent_spaces)?;
                } else {
                    self.session.model.backspace_smart(indent_spaces)?;
                }
            }
            Key::Named(NamedKey::Delete) => {
                if word_mod {
                    self.session.model.delete_word()?;
                } else {
                    self.session.model.delete()?;
                }
            }
            Key::Named(NamedKey::Enter) => {
                self.session.model.insert_smart_newline(indent_spaces)?;
            }
            Key::Named(NamedKey::Tab) => {
                if shift {
                    self.session.model.outdent_selection(indent_spaces)?;
                } else {
                    self.session.model.indent_selection(indent_spaces)?;
                }
            }
            Key::Named(NamedKey::ArrowLeft) => {
                if cfg!(target_os = "macos") && primary && !alt && !ctrl {
                    self.session.model.move_smart_home(shift)?;
                } else {
                    self.session.model.move_left_ext(word_mod, shift)?;
                }
            }
            Key::Named(NamedKey::ArrowRight) => {
                if cfg!(target_os = "macos") && primary && !alt && !ctrl {
                    self.session.model.move_line_end(shift)?;
                } else {
                    self.session.model.move_right_ext(word_mod, shift)?;
                }
            }
            Key::Named(NamedKey::F7) if !primary => {
                self.navigate_diff_hunk(!shift);
                return Ok(());
            }
            Key::Named(NamedKey::ArrowUp) if self.modifiers.alt_key() && !primary => {
                self.navigate_diff_hunk(false);
                return Ok(());
            }
            Key::Named(NamedKey::ArrowDown) if self.modifiers.alt_key() && !primary => {
                self.navigate_diff_hunk(true);
                return Ok(());
            }
            Key::Named(NamedKey::ArrowUp) => {
                if alt && !primary && !ctrl {
                    if shift {
                        self.session.model.copy_lines(false, indent_spaces)?;
                    } else {
                        self.session.model.move_lines(false)?;
                    }
                } else if cfg!(target_os = "macos") && primary && !alt && !ctrl {
                    self.session.model.move_doc_start(shift)?;
                } else {
                    self.session.model.move_vertical_ext(-1, shift, tab_width)?;
                }
            }
            Key::Named(NamedKey::ArrowDown) => {
                if alt && !primary && !ctrl {
                    if shift {
                        self.session.model.copy_lines(true, indent_spaces)?;
                    } else {
                        self.session.model.move_lines(true)?;
                    }
                } else if cfg!(target_os = "macos") && primary && !alt && !ctrl {
                    self.session.model.move_doc_end(shift)?;
                } else {
                    self.session.model.move_vertical_ext(1, shift, tab_width)?;
                }
            }
            Key::Named(NamedKey::Home) => {
                if primary {
                    self.session.model.move_doc_start(shift)?;
                } else {
                    self.session.model.move_smart_home(shift)?;
                }
            }
            Key::Named(NamedKey::End) => {
                if primary {
                    self.session.model.move_doc_end(shift)?;
                } else {
                    self.session.model.move_line_end(shift)?;
                }
            }
            Key::Named(NamedKey::PageUp) => {
                let lines = self.shell.editor_page_lines() as isize;
                self.session
                    .model
                    .move_vertical_ext(-lines, shift, tab_width)?;
            }
            Key::Named(NamedKey::PageDown) => {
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
                self.session.model.delete_to_line_end()?;
            }
            _ if !alt && !primary && !ctrl => {
                if let Some(text) = text.filter(|text| !text.is_empty()) {
                    self.session.model.insert_typed(text)?;
                }
            }
            _ => {}
        }
        self.reset_caret();
        Ok(())
    }

    fn open_find_bar(&mut self, show_replace: bool) -> Result<()> {
        let seed = self
            .session
            .model
            .selected_text()?
            .filter(|s| !s.is_empty() && !s.contains('\n') && !s.contains('\r'));
        self.shell.open_find(show_replace, seed.as_deref());
        self.refresh_find_matches()?;
        Ok(())
    }

    fn refresh_find_matches(&mut self) -> Result<()> {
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

    fn run_find_step(&mut self, forward: bool, include_current: bool) -> Result<()> {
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

    fn handle_find_key(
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

    fn handle_rename_key(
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

    fn run_command(&mut self, command: Command) -> Result<()> {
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
            Command::NewBlock if self.session.model.has_open_documents() => {
                self.apply_ui_action(UiAction::NewBlock)?;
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
                    Command::SelectAll => self.session.model.select_all()?,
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

    fn sync_math_annotations(&mut self) {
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

    fn diff_editor(&self, pane: DiffPane) -> &Editor {
        match pane {
            DiffPane::Left => &self.diff_left_editor,
            DiffPane::Right => &self.diff_right_editor,
        }
    }

    fn diff_editor_mut(&mut self, pane: DiffPane) -> &mut Editor {
        match pane {
            DiffPane::Left => &mut self.diff_left_editor,
            DiffPane::Right => &mut self.diff_right_editor,
        }
    }

    fn diff_pane_selection(&self, pane: DiffPane) -> DiffPaneSelection {
        let editor = self.diff_editor(pane);
        DiffPaneSelection {
            anchor: TextPosition {
                line: editor.selection.start.0,
                column: editor.selection.start.1,
            },
            caret: TextPosition {
                line: editor.selection.end.0,
                column: editor.selection.end.1,
            },
        }
    }

    fn set_diff_pane_text(&mut self, pane: DiffPane, text: String) {
        let editor = self.diff_editor_mut(pane);
        let before = editor.selection_offsets();
        let len_chars = editor.content.len_chars();
        let removed = editor.content.to_string();
        if removed == text {
            editor.move_to_end();
            return;
        }
        let after = EditorCharSelection::cursor(text.chars().count());
        let batch = EditBatch::new(
            vec![TextEdit::new(0..len_chars, removed, text)],
            before,
            after,
        );
        if editor.apply_batch(batch).is_err() {
            *editor = Editor::new();
        }
    }

    fn selected_diff_text(&self, pane: DiffPane) -> String {
        let editor = self.diff_editor(pane);
        let range = editor.selection_offsets().range();
        if range.is_empty() {
            editor.get_content()
        } else {
            editor.content.slice(range).to_string()
        }
    }

    fn recompute_diff(&mut self) {
        let left = self.diff_left_editor.get_content();
        let right = self.diff_right_editor.get_content();
        self.diff_result = diff::compute_diff(&left, &right, self.diff_options);
        let hunk_count = self.diff_result.hunk_rows.len();
        if hunk_count == 0 {
            self.diff_active_hunk = None;
        } else if let Some(active) = self.diff_active_hunk {
            if active >= hunk_count {
                self.diff_active_hunk = Some(hunk_count - 1);
            }
        }
    }

    fn navigate_diff_hunk(&mut self, forward: bool) {
        let count = self.diff_result.hunk_rows.len();
        if count == 0 {
            self.diff_active_hunk = None;
            return;
        }
        let next = match (self.diff_active_hunk, forward) {
            (None, true) => 0,
            (None, false) => count - 1,
            (Some(idx), true) => (idx + 1) % count,
            (Some(idx), false) => (idx + count - 1) % count,
        };
        self.diff_active_hunk = Some(next);
        if let Some(&(start_row, _)) = self.diff_result.hunk_rows.get(next) {
            let row_h = 24.0 * (self.session.config.ui_font_size as f32 / 14.0).clamp(0.85, 1.5);
            let target_y = (start_row as f32 * row_h - row_h * 3.0).max(0.0);
            self.shell.tool_scroll_y = target_y;
        }
    }

    fn save_diff_to_new_note(&mut self) -> Result<()> {
        let left = self.diff_left_editor.get_content();
        let right = self.diff_right_editor.get_content();
        if left.is_empty() && right.is_empty() {
            self.action_error = Some("对比内容为空，无法保存".to_owned());
            return Ok(());
        }
        let summary = diff::format_unified_summary(&left, &right, self.diff_options);
        self.apply_ui_action(UiAction::ShowNotes)?;
        self.apply_ui_action(UiAction::NewDocument)?;
        self.session.model.insert(summary)?;
        self.format_status = Some("已将对比结果存为新笔记".to_owned());
        Ok(())
    }

    fn handle_tools_key(
        &mut self,
        logical_key: &Key,
        command: Option<Command>,
        text: Option<&str>,
    ) -> Result<()> {
        let pane = self.shell.diff_focused_pane;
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
                Command::Undo => {
                    if self.diff_editor_mut(pane).undo() {
                        self.recompute_diff();
                    }
                    self.reset_caret();
                    return Ok(());
                }
                Command::Redo => {
                    if self.diff_editor_mut(pane).redo() {
                        self.recompute_diff();
                    }
                    self.reset_caret();
                    return Ok(());
                }
                Command::SelectAll => {
                    let editor = self.diff_editor_mut(pane);
                    let len = editor.content.len_chars();
                    let _ = editor.set_selection_offsets(EditorCharSelection::new(0, len));
                    self.reset_caret();
                    return Ok(());
                }
                Command::Copy => {
                    let copied = self.selected_diff_text(pane);
                    if let Ok(cb) = self.clipboard_mut() {
                        let _ = cb.set_text(copied);
                    }
                    self.format_status = Some("已复制对比栏文本".to_owned());
                    return Ok(());
                }
                Command::Cut => {
                    let copied = self.selected_diff_text(pane);
                    if let Ok(cb) = self.clipboard_mut() {
                        let _ = cb.set_text(copied);
                    }
                    let editor = self.diff_editor_mut(pane);
                    if editor.selection_offsets().range().is_empty() {
                        self.set_diff_pane_text(pane, String::new());
                    } else {
                        editor.backspace();
                    }
                    self.recompute_diff();
                    self.reset_caret();
                    return Ok(());
                }
                Command::Paste => {
                    if let Ok(pasted) = self
                        .clipboard_mut()
                        .and_then(|cb| cb.get_text().context("clipboard unavailable"))
                    {
                        self.diff_editor_mut(pane).insert(pasted);
                        self.recompute_diff();
                        self.reset_caret();
                    }
                    return Ok(());
                }
                _ => return Ok(()),
            }
        }

        let primary = shortcuts::primary_pressed(self.modifiers);
        let shift = self.modifiers.shift_key();
        let word = if cfg!(target_os = "macos") {
            self.modifiers.alt_key()
        } else {
            self.modifiers.control_key()
        };
        let tab_width = usize::from(self.session.config.indent_spaces.max(1));

        match logical_key {
            Key::Named(NamedKey::Escape) => {
                self.apply_ui_action(UiAction::ShowNotes)?;
                return Ok(());
            }
            Key::Named(NamedKey::Tab) if !primary => {
                self.shell.diff_focused_pane = match self.shell.diff_focused_pane {
                    DiffPane::Left => DiffPane::Right,
                    DiffPane::Right => DiffPane::Left,
                };
                self.reset_caret();
                return Ok(());
            }
            Key::Named(NamedKey::ArrowLeft) => {
                let editor = self.diff_editor_mut(pane);
                if cfg!(target_os = "macos") && primary {
                    editor.move_line_start(shift);
                } else {
                    editor.move_left_ext(word, shift);
                }
                self.reset_caret();
                return Ok(());
            }
            Key::Named(NamedKey::ArrowRight) => {
                let editor = self.diff_editor_mut(pane);
                if cfg!(target_os = "macos") && primary {
                    editor.move_line_end(shift);
                } else {
                    editor.move_right_ext(word, shift);
                }
                self.reset_caret();
                return Ok(());
            }
            Key::Named(NamedKey::F7) if !primary => {
                self.navigate_diff_hunk(!shift);
                return Ok(());
            }
            Key::Named(NamedKey::ArrowUp) if self.modifiers.alt_key() && !primary => {
                self.navigate_diff_hunk(false);
                return Ok(());
            }
            Key::Named(NamedKey::ArrowDown) if self.modifiers.alt_key() && !primary => {
                self.navigate_diff_hunk(true);
                return Ok(());
            }
            Key::Named(NamedKey::ArrowUp) => {
                let editor = self.diff_editor_mut(pane);
                if cfg!(target_os = "macos") && primary {
                    editor.move_doc_start(shift);
                } else {
                    editor.move_vertical_by(-1, shift, tab_width);
                }
                self.reset_caret();
                return Ok(());
            }
            Key::Named(NamedKey::ArrowDown) => {
                let editor = self.diff_editor_mut(pane);
                if cfg!(target_os = "macos") && primary {
                    editor.move_doc_end(shift);
                } else {
                    editor.move_vertical_by(1, shift, tab_width);
                }
                self.reset_caret();
                return Ok(());
            }
            Key::Named(NamedKey::Home) => {
                let editor = self.diff_editor_mut(pane);
                if primary {
                    editor.move_doc_start(shift);
                } else {
                    editor.move_line_start(shift);
                }
                self.reset_caret();
                return Ok(());
            }
            Key::Named(NamedKey::End) => {
                let editor = self.diff_editor_mut(pane);
                if primary {
                    editor.move_doc_end(shift);
                } else {
                    editor.move_line_end(shift);
                }
                self.reset_caret();
                return Ok(());
            }
            Key::Named(NamedKey::Backspace) => {
                let indent = self.session.config.indent_spaces;
                let editor = self.diff_editor_mut(pane);
                let changed = if cfg!(target_os = "macos") && primary {
                    editor.delete_to_line_start()
                } else if word {
                    editor.backspace_word(indent)
                } else {
                    editor.backspace().is_some()
                };
                if changed {
                    self.recompute_diff();
                }
                self.reset_caret();
                return Ok(());
            }
            Key::Named(NamedKey::Delete) => {
                let editor = self.diff_editor_mut(pane);
                let changed = if word {
                    editor.delete_word()
                } else {
                    editor.delete().is_some()
                };
                if changed {
                    self.recompute_diff();
                }
                self.reset_caret();
                return Ok(());
            }
            Key::Named(NamedKey::Enter) if !primary => {
                self.diff_editor_mut(pane).insert("\n");
                self.recompute_diff();
                self.reset_caret();
                return Ok(());
            }
            _ => {}
        }

        if primary || self.modifiers.alt_key() {
            return Ok(());
        }
        if let Some(text) =
            text.filter(|text| !text.is_empty() && !text.chars().any(char::is_control))
        {
            self.diff_editor_mut(pane).insert(text);
            self.recompute_diff();
            self.reset_caret();
        }
        Ok(())
    }

    fn copy_full_block(&mut self, block_index: usize) -> Result<()> {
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

    fn copy_math_annotation(&mut self, block_index: usize, line: usize) -> Result<()> {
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

    fn open_palette(&mut self) {
        self.cancel_ime_composition();
        self.sidebar_dragging = false;
        self.editor_drag = None;
        self.shell.open_palette();
        self.refresh_palette_entries();
        self.reset_caret();
    }

    fn close_palette(&mut self) {
        self.cancel_ime_composition();
        self.shell.close_palette();
        self.shell.editor_focused = self.session.model.has_open_documents();
        self.normalize_restored_focus();
        self.reset_caret();
    }

    fn refresh_palette_entries(&mut self) {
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

    fn execute_palette_index(&mut self, index: usize) -> Result<()> {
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
                        self.set_diff_pane_text(DiffPane::Left, text);
                        self.recompute_diff();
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
                        self.set_diff_pane_text(DiffPane::Right, text);
                        self.recompute_diff();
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

    fn handle_palette_key(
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

    fn handle_settings_key(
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

    fn handle_language_menu_key(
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

    fn handle_search_command(&mut self, command: Command) -> Result<()> {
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

    fn handle_ime_commit(&mut self, text: String) -> Result<()> {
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
            self.diff_editor_mut(pane).insert(text);
            self.recompute_diff();
        } else if self.shell.search_focused {
            self.shell.search_insert(&text);
        } else if self.shell.editor_focused && self.session.model.has_open_documents() {
            self.session.model.insert(text)?;
        }
        self.reset_caret();
        Ok(())
    }

    fn copy_selection(&mut self) -> Result<()> {
        let Some((text, whole_line)) = self.session.model.copy_selection_or_line()? else {
            return Ok(());
        };
        self.clipboard_mut()?
            .set_text(text.clone())
            .context("clipboard rejected copied text")?;
        self.clipboard_whole_line = whole_line.then_some(text);
        Ok(())
    }

    fn cut_selection(&mut self) -> Result<()> {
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

    fn paste(&mut self) -> Result<()> {
        let text = self
            .clipboard_mut()?
            .get_text()
            .context("clipboard does not contain readable text")?;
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

    fn next_click_count(&mut self, x: f32, y: f32) -> u8 {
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

    fn sync_cursor_icon(&mut self, x: f32, y: f32) {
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

    fn drag_autoscroll(&mut self, x: f32, y: f32, allow_horizontal: bool) -> bool {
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

    fn update_editor_drag(&mut self, x: f32, y: f32) -> Result<bool> {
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

    fn clipboard_mut(&mut self) -> Result<&mut Clipboard> {
        if self.clipboard.is_none() {
            self.clipboard = Some(Clipboard::new().context("clipboard is unavailable")?);
        }
        self.clipboard
            .as_mut()
            .context("clipboard initialization did not produce a handle")
    }

    fn update_sidebar_drag(&mut self, x: f32) {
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
}

impl ApplicationHandler<AppEvent> for JotrayApp {
    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: AppEvent) {
        match event {
            AppEvent::FontsLoaded => self.request_redraw(),
            AppEvent::FormatComplete => {
                if let Err(error) = self.finish_format() {
                    tracing::error!(%error, "Background formatting failed");
                    self.active_format_request = None;
                    self.format_status = None;
                    self.action_error = Some(concise_error(&error));
                    self.request_redraw();
                }
            }
            AppEvent::SaveComplete => {
                if let Err(error) = self.finish_save(event_loop) {
                    tracing::error!(%error, "Background save failed; notes remain dirty");
                    self.closing = false;
                    self.save_error = Some(concise_error(&error));
                    self.request_redraw();
                }
            }
            AppEvent::GlobalHotkeyToggle => {
                if !self.shell.is_recording_hotkey() {
                    self.toggle_window();
                }
            }
            AppEvent::ActivateInstance => {
                self.show_window();
            }
            AppEvent::Tray(action) => self.handle_tray_action(event_loop, action),
        }
    }

    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        jotray_ui::configure_accessory_app();
        let saved_position = if self.session.config.remember_window_position {
            self.session
                .config
                .window_x
                .zip(self.session.config.window_y)
        } else {
            None
        };
        let window = match Window::new_at(
            event_loop,
            self.session.config.window_width,
            self.session.config.window_height,
            saved_position,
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
        window.set_always_on_top(self.session.config.always_on_top);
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
        self.window_visible = true;

        if let Some(dispatch) = self.hotkey_dispatch.clone() {
            match GlobalHotkeyController::new(dispatch) {
                Ok(mut controller) => {
                    let configured = self.session.config.hotkey_toggle.clone();
                    match controller.apply(&configured) {
                        Ok(canonical) => {
                            self.session.set_hotkey_toggle(&canonical);
                            self.hotkey_display = hotkey::format_hotkey_display(&canonical);
                            self.hotkey_status =
                                hotkey::platform_hotkey_hint(&canonical).map(str::to_owned);
                        }
                        Err(error) => {
                            tracing::warn!(%error, "Could not register configured global hotkey");
                            self.hotkey_status = Some(concise_error(&error));
                        }
                    }
                    self.hotkey = Some(controller);
                }
                Err(error) => {
                    tracing::warn!(%error, "Global hotkey manager unavailable");
                    self.hotkey_status = Some(concise_error(&error));
                }
            }
        }

        if let Some(proxy) = self.event_proxy.clone() {
            match TrayController::new(
                &self.hotkey_display,
                self.session.config.always_on_top,
                move |action| {
                    let _ = proxy.send_event(AppEvent::Tray(action));
                },
            ) {
                Ok(tray) => {
                    self.tray = Some(tray);
                }
                Err(error) => {
                    tracing::warn!(%error, "System tray / menu bar icon unavailable");
                }
            }
        }
        if !self.session.config.editor_font_family.is_empty()
            || !self.session.config.ui_font_family.is_empty()
        {
            if let Err(error) = self.prepare_font_catalog() {
                tracing::warn!(%error, "Could not load configured fonts; keeping the default fonts");
                self.action_error = Some(concise_error(&error));
            }
        }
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

        let language_detection_revision_before = self.session.model.language_detection_revision();
        let language_detection_pending_before = self.session.model.has_pending_language_detection();
        let result = match event {
            WindowEvent::CloseRequested => {
                if self.tray.is_some() && !self.closing {
                    self.hide_window();
                } else {
                    self.begin_quit(event_loop);
                }
                Ok(())
            }
            WindowEvent::Moved(position) => {
                let minimized = self.window.as_ref().is_some_and(Window::is_minimized);
                if self.window_visible && !minimized {
                    self.session.set_window_position(position.x, position.y);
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
                if self.shell.palette_is_open()
                    || self.shell.settings_search_focused()
                    || self.shell.language_menu_is_open()
                    || (!self.shell.settings_is_open()
                        && (self.shell.editor_focused
                            || self.shell.search_focused
                            || self.shell.sidebar_view == SidebarView::Tools))
                {
                    self.shell.set_preedit(text, cursor);
                } else {
                    self.shell.clear_preedit();
                }
                self.reset_caret();
                self.request_redraw();
                Ok(())
            }
            WindowEvent::Ime(Ime::Commit(text)) => {
                let result = self.handle_ime_commit(text);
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
                    let drag_result = self.update_editor_drag(x, y);
                    self.sync_cursor_icon(x, y);
                    match drag_result {
                        Ok(drag_changed) => {
                            if hover_changed || self.sidebar_dragging || drag_changed {
                                self.request_redraw();
                            }
                            Ok(())
                        }
                        Err(err) => Err(err),
                    }
                } else {
                    Ok(())
                }
            }
            WindowEvent::CursorLeft { .. } => {
                self.pointer = None;
                if self.shell.pointer_left() {
                    self.request_redraw();
                }
                Ok(())
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Right,
                ..
            } => {
                self.sidebar_dragging = false;
                self.editor_drag = None;
                self.drag_scrolled_at = None;
                let mut result = Ok(());
                if !self.shell.settings_is_open() && self.session.model.has_open_documents() {
                    if let Some((x, y)) = self.pointer {
                        if self.shell.editor_viewport_rect().contains(x, y) {
                            self.cancel_ime_composition();
                            if let Some((block_index, line, column)) =
                                self.shell.editor_position_at(x, y, None)
                            {
                                let current_block = self
                                    .session
                                    .model
                                    .workspace()
                                    .current_document()
                                    .map(|doc| doc.current_block_index);
                                let keep_selection = current_block == Some(block_index)
                                    && self
                                        .session
                                        .model
                                        .editor()
                                        .is_ok_and(|ed| !ed.selection.is_cursor());
                                if !keep_selection {
                                    result = self.session.model.select_block(block_index).and_then(
                                        |_| self.session.model.move_cursor_to(line, column),
                                    );
                                }
                            }
                            if result.is_ok() {
                                self.shell.open_editor_context_menu(x, y);
                                self.request_redraw();
                            }
                        }
                    }
                }
                result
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
                        self.editor_drag = None;
                        self.drag_scrolled_at = None;
                        if let Some((x, y)) = self.pointer {
                            self.sync_cursor_icon(x, y);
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
                let (logical_x, logical_y) = match delta {
                    MouseScrollDelta::LineDelta(x, y) => (x * SCROLL_LINES, y * SCROLL_LINES),
                    MouseScrollDelta::PixelDelta(position) => {
                        (position.x as f32 / scale, position.y as f32 / scale)
                    }
                };
                let mut changed = false;
                if self.modifiers.shift_key() && logical_x.abs() <= f32::EPSILON {
                    changed |= self.shell.scroll_horizontal(logical_y);
                } else {
                    if logical_y.abs() > f32::EPSILON {
                        changed |= self.shell.wheel(logical_y);
                    }
                    if logical_x.abs() > f32::EPSILON {
                        changed |= self.shell.scroll_horizontal(logical_x);
                    }
                }
                if changed {
                    self.request_redraw();
                }
                Ok(())
            }
            WindowEvent::Focused(focused) => {
                self.handle_window_focus_change(focused);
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
        self.update_language_detection_schedule(
            language_detection_revision_before,
            language_detection_pending_before,
        );
        if self.quit_requested {
            self.quit_requested = false;
            self.begin_quit(event_loop);
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let now = Instant::now();
        if self
            .language_detection_due
            .is_some_and(|deadline| now >= deadline)
        {
            let changed = self
                .session
                .model
                .refresh_language_detections(LANGUAGE_DETECT_BATCH);
            self.language_detection_due = self
                .session
                .model
                .has_pending_language_detection()
                .then_some(now);
            if changed {
                self.request_redraw();
            }
        }
        let save_interval = self.session.auto_save_interval();
        let save_due = self.last_save_attempt + save_interval;
        if self.session.needs_save() && !self.worker.is_busy() && now >= save_due {
            if let Err(error) = self.save_now() {
                tracing::error!(%error, "Autosave failed; notes remain dirty");
                self.request_redraw();
            }
        }

        let caret_active = self.shell.editor_focused
            || self.shell.search_focused
            || self.shell.find_is_focused()
            || self.shell.language_menu_is_open()
            || self.shell.settings_search_focused()
            || (self.shell.sidebar_view == SidebarView::Tools
                && !self.shell.settings_is_open()
                && !self.shell.palette_is_open());
        if self.window_focused && !self.occluded && caret_active && now >= self.next_caret_blink {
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

        if self.editor_drag.is_some() {
            if let Some((x, y)) = self.pointer {
                if self.drag_scrolled_at.is_some() {
                    if let Ok(true) = self.update_editor_drag(x, y) {
                        self.request_redraw();
                    }
                }
            }
        }

        let mut wake_at = None;
        if self.editor_drag.is_some() && self.drag_scrolled_at.is_some() {
            wake_at = Some(now + DRAG_SCROLL_FRAME);
        }
        if self.session.needs_save() && !self.worker.is_busy() {
            let deadline = self.last_save_attempt + save_interval;
            wake_at = Some(match wake_at {
                Some(current) => current.min(deadline),
                None => deadline,
            });
        }
        if self.window_focused && !self.occluded && caret_active {
            wake_at = Some(match wake_at {
                Some(deadline) => deadline.min(self.next_caret_blink),
                None => self.next_caret_blink,
            });
        }
        if let Some(deadline) = self.language_detection_due {
            wake_at = Some(match wake_at {
                Some(current) => current.min(deadline),
                None => deadline,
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
    use jotray_ui::{SettingsChoice, SettingsPage, UiModel};
    use std::time::{Duration, Instant};
    use winit::keyboard::KeyCode;

    fn offscreen_app(directory: &std::path::Path) -> Result<JotrayApp> {
        let session = PersistentSession::load(Some(directory))?;
        let mut app = JotrayApp::new(session, SaveWorker::new(|| {})?, FormatWorker::new(|| {})?);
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

    fn wait_for_format(app: &mut JotrayApp) -> Result<()> {
        let deadline = Instant::now() + Duration::from_secs(2);
        while app.active_format_request.is_some() {
            app.finish_format()?;
            if Instant::now() >= deadline {
                bail!("format worker did not complete");
            }
            std::thread::yield_now();
        }
        Ok(())
    }

    #[test]
    fn format_shortcut_applies_json_as_one_undoable_transaction() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let mut app = offscreen_app(directory.path())?;
        let compact = "{\"mode\":\"quick-note\",\"local\":true}";
        app.session.model.set_language("json")?;
        app.session.model.insert(compact)?;

        app.run_command(Command::Format)?;
        assert!(app.format_status.is_some());
        wait_for_format(&mut app)?;

        let formatted = app.session.model.editor()?.get_content();
        assert_eq!(
            formatted,
            "{\n    \"mode\": \"quick-note\",\n    \"local\": true\n}"
        );
        assert!(app.format_status.is_none());
        assert!(app.session.model.undo()?);
        assert_eq!(app.session.model.editor()?.get_content(), compact);
        assert!(app.session.model.redo()?);
        assert_eq!(app.session.model.editor()?.get_content(), formatted);
        Ok(())
    }

    #[test]
    fn bundled_javascript_formatter_uses_the_same_undoable_runtime_path() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let mut app = offscreen_app(directory.path())?;
        let compact = "const note={title:'Jotray',local:true};";
        app.session.model.set_language("javascript")?;
        app.session.model.insert(compact)?;

        app.run_command(Command::Format)?;
        wait_for_format(&mut app)?;

        let formatted = "const note = { title: \"Jotray\", local: true };";
        assert_eq!(app.session.model.editor()?.get_content(), formatted);
        assert!(app.session.model.undo()?);
        assert_eq!(app.session.model.editor()?.get_content(), compact);
        assert!(app.session.model.redo()?);
        assert_eq!(app.session.model.editor()?.get_content(), formatted);
        Ok(())
    }

    #[test]
    fn canonical_typescript_from_the_ui_formats_tsx_without_a_filename() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let mut app = offscreen_app(directory.path())?;
        let compact = "const view=<main><span>note</span></main>;";
        app.session.model.set_language("typescript")?;
        app.session.model.insert(compact)?;

        app.run_command(Command::Format)?;
        wait_for_format(&mut app)?;

        let formatted = app.session.model.editor()?.get_content();
        assert_ne!(formatted, compact);
        assert!(formatted.starts_with("const view ="));
        assert!(formatted.contains("<span>note</span>"));
        assert!(app.session.model.undo()?);
        assert_eq!(app.session.model.editor()?.get_content(), compact);
        Ok(())
    }

    #[test]
    fn backward_unicode_crlf_selection_formats_only_its_json() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let mut app = offscreen_app(directory.path())?;
        let prefix = "前🙂\r\n";
        let compact = "{\"界\":{\"值\":1}}";
        let suffix = "\r\n后";
        let original = format!("{prefix}{compact}{suffix}");
        let start = prefix.chars().count();
        let end = start + compact.chars().count();
        let backward = EditorCharSelection::new(end, start);
        app.session.model.set_language("json")?;
        app.session.config.indent_spaces = 0;
        app.session.model.insert(&original)?;
        app.session
            .model
            .editor_mut()?
            .set_selection_offsets(backward)?;

        app.start_format()?;
        assert_eq!(app.format_status.as_deref(), Some("正在格式化选区…"));
        wait_for_format(&mut app)?;

        let expected_json = "{\r\n\t\"界\": {\r\n\t\t\"值\": 1\r\n\t}\r\n}";
        let expected = format!("{prefix}{expected_json}{suffix}");
        assert_eq!(app.session.model.editor()?.get_content(), expected);
        let formatted_selection = app.session.model.editor()?.selection_offsets();
        assert_eq!(formatted_selection.head, start);
        assert_eq!(
            formatted_selection.anchor,
            start + expected_json.chars().count()
        );

        assert!(app.session.model.undo()?);
        assert_eq!(app.session.model.editor()?.get_content(), original);
        assert_eq!(app.session.model.editor()?.selection_offsets(), backward);
        assert!(app.session.model.redo()?);
        assert_eq!(app.session.model.editor()?.get_content(), expected);
        assert_eq!(
            app.session.model.editor()?.selection_offsets(),
            formatted_selection
        );
        Ok(())
    }

    #[test]
    fn invalid_json_selection_does_not_fall_back_to_the_whole_block() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let mut app = offscreen_app(directory.path())?;
        let original = "before {\"a\":1} after";
        let start = original
            .chars()
            .position(|character| character == '{')
            .context("json start")?;
        let full_end = start + "{\"a\":1}".chars().count();
        let partial = EditorCharSelection::new(start, full_end - 1);
        app.session.model.set_language("json")?;
        app.session.model.insert(original)?;
        app.session
            .model
            .editor_mut()?
            .set_selection_offsets(partial)?;
        let block_id = app
            .session
            .model
            .workspace()
            .current_document()
            .and_then(|document| document.current_block())
            .context("active block")?
            .id
            .clone();
        let revision = app.session.model.block_revision(&block_id);
        let undo_count = app.session.model.editor()?.undo_stack.undo_count();

        app.start_format()?;
        wait_for_format(&mut app)?;

        assert_eq!(app.session.model.editor()?.get_content(), original);
        assert_eq!(app.session.model.editor()?.selection_offsets(), partial);
        assert_eq!(app.session.model.block_revision(&block_id), revision);
        assert_eq!(
            app.session.model.editor()?.undo_stack.undo_count(),
            undo_count
        );
        assert!(app.action_error.is_some());
        Ok(())
    }

    #[test]
    fn moving_cursor_during_selection_format_maps_the_live_position() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let mut app = offscreen_app(directory.path())?;
        let prefix = "before ";
        let compact = "{\"a\":1}";
        let suffix = " after";
        let original = format!("{prefix}{compact}{suffix}");
        let start = prefix.chars().count();
        let end = start + compact.chars().count();
        app.session.model.set_language("json")?;
        app.session.model.insert(&original)?;
        app.session
            .model
            .editor_mut()?
            .set_selection_offsets(EditorCharSelection::new(start, end))?;

        app.start_format()?;
        app.session
            .model
            .editor_mut()?
            .set_selection_offsets(EditorCharSelection::cursor(original.chars().count()))?;
        wait_for_format(&mut app)?;

        let formatted = app.session.model.editor()?.get_content();
        assert!(formatted.starts_with("before {\n"));
        assert!(formatted.ends_with("} after"));
        assert_eq!(
            app.session.model.editor()?.selection_offsets(),
            EditorCharSelection::cursor(formatted.chars().count())
        );
        Ok(())
    }

    #[test]
    fn repeated_selection_format_keeps_only_the_latest_range() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let mut app = offscreen_app(directory.path())?;
        let first = "{\"first\":1}";
        let separator = "\n---\n";
        let second = "{\"second\":2}";
        let original = format!("{first}{separator}{second}");
        let second_start = first.chars().count() + separator.chars().count();
        app.session.model.set_language("json")?;
        app.session.model.insert(&original)?;
        app.session
            .model
            .editor_mut()?
            .set_selection_offsets(EditorCharSelection::new(0, first.chars().count()))?;
        app.start_format()?;
        app.session
            .model
            .editor_mut()?
            .set_selection_offsets(EditorCharSelection::new(
                second_start,
                original.chars().count(),
            ))?;
        app.start_format()?;

        wait_for_format(&mut app)?;

        let formatted = app.session.model.editor()?.get_content();
        assert!(formatted.starts_with(&format!("{first}{separator}")));
        assert!(formatted.ends_with("{\n    \"second\": 2\n}"));
        assert!(!formatted.contains("\"first\": 1"));
        Ok(())
    }

    #[test]
    fn automatic_json_can_format_but_stale_result_never_overwrites_new_input() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let mut app = offscreen_app(directory.path())?;
        let compact = "{\"mode\":\"quick-note\"}";
        app.session.model.insert(compact)?;

        app.start_format()?;
        // The worker owns the old snapshot; this edit advances the block revision
        // before the event-loop thread accepts any completion.
        app.session.model.insert("x")?;
        wait_for_format(&mut app)?;

        assert_eq!(
            app.session.model.editor()?.get_content(),
            format!("{compact}x")
        );
        assert!(app.action_error.is_none());
        Ok(())
    }

    #[test]
    fn format_result_is_stale_after_indentation_setting_changes() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let mut app = offscreen_app(directory.path())?;
        let compact = "{\"mode\":\"quick-note\"}";
        app.session.model.set_language("json")?;
        app.session.model.insert(compact)?;

        app.start_format()?;
        app.session.config.indent_spaces = 2;
        wait_for_format(&mut app)?;

        assert_eq!(app.session.model.editor()?.get_content(), compact);
        assert!(app.action_error.is_none());
        Ok(())
    }

    #[test]
    fn unsupported_manual_language_reports_a_recoverable_action_error() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let mut app = offscreen_app(directory.path())?;
        app.session.model.set_language("java")?;
        app.session.model.insert("class Main {}")?;

        app.start_format()?;
        wait_for_format(&mut app)?;

        assert!(app
            .action_error
            .as_deref()
            .is_some_and(|error| error.contains("暂不支持格式化 java")));
        assert_eq!(app.session.model.editor()?.get_content(), "class Main {}");
        Ok(())
    }

    #[test]
    fn rust_and_go_never_fall_back_to_host_formatters() -> Result<()> {
        for (language, source) in [
            ("rust", "fn main(){println!(\"local\");}"),
            ("go", "package main\nfunc main(){}"),
        ] {
            let directory = tempfile::tempdir()?;
            let mut app = offscreen_app(directory.path())?;
            app.session.model.set_language(language)?;
            app.session.model.insert(source)?;
            let undo_count = app.session.model.editor()?.undo_stack.undo_count();

            app.start_format()?;
            wait_for_format(&mut app)?;

            assert_eq!(app.session.model.editor()?.get_content(), source);
            assert_eq!(
                app.session.model.editor()?.undo_stack.undo_count(),
                undo_count
            );
            let expected = format!("暂不支持格式化 {language}");
            assert!(app
                .action_error
                .as_deref()
                .is_some_and(|error| error.contains(&expected)));
        }
        Ok(())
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
        assert!(app.shell.language_menu_insert("rust"));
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
        click_painted_action(&mut app, UiAction::ToggleTheme)?;
        assert_ne!(app.shell.theme, theme);
        assert_eq!(
            theme_from_config(&app.session.config.theme),
            app.shell.theme
        );

        click_painted_action(&mut app, UiAction::ToggleSettingsMenu)?;
        assert!(app.shell.settings_is_open());
        click_painted_action(&mut app, UiAction::ToggleSidebar)?;
        assert!(!app.shell.sidebar_visible);
        assert!(!app.session.config.sidebar_visible);
        assert!(app.shell.settings_is_open());
        click_painted_action(&mut app, UiAction::ToggleSidebar)?;
        assert!(app.shell.sidebar_visible);
        assert!(app.session.config.sidebar_visible);
        click_painted_action(&mut app, UiAction::CloseSettings)?;
        assert!(!app.shell.settings_is_open());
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
        app.session.set_ui_font_size(24);
        app.update_sidebar_drag(-100.0);
        assert_eq!(
            app.shell.sidebar_width,
            Layout::clamped_sidebar_width(1100.0, -100.0, 24)
        );
        app.update_sidebar_drag(2000.0);
        assert_eq!(app.shell.sidebar_width, SIDEBAR_MAX);
        app.sidebar_dragging = false;
        app.update_sidebar_drag(0.0);
        assert_eq!(app.shell.sidebar_width, SIDEBAR_MAX);
        assert_eq!(app.session.model.editor()?.get_content(), "unchanged 笔记");
        assert_eq!(app.session.model.workspace().documents.len(), 1);
        Ok(())
    }

    fn primary_modifier() -> ModifiersState {
        if cfg!(target_os = "macos") {
            ModifiersState::SUPER
        } else {
            ModifiersState::CONTROL
        }
    }

    fn key(app: &mut JotrayApp, code: KeyCode, logical: Key, text: Option<&str>) -> Result<()> {
        app.handle_key_input(&logical, PhysicalKey::Code(code), text)
    }

    #[test]
    fn modal_routes_keyboard_and_ime_without_editing_the_note() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let mut app = offscreen_app(directory.path())?;
        app.session.model.insert("keep this note 原文")?;
        let selection = app.session.model.editor()?.selection;
        app.modifiers = primary_modifier();
        key(&mut app, KeyCode::Comma, Key::Character(",".into()), None)?;
        assert!(app.shell.settings_is_open());
        assert!(!app.shell.editor_focused);
        app.apply_ui_action(UiAction::SelectSettingsPage(SettingsPage::Editor))?;
        app.redraw()?;
        for code in [
            KeyCode::KeyN,
            KeyCode::KeyW,
            KeyCode::KeyZ,
            KeyCode::KeyX,
            KeyCode::KeyV,
        ] {
            key(&mut app, code, Key::Character("x".into()), None)?;
        }
        app.modifiers = ModifiersState::empty();
        key(
            &mut app,
            KeyCode::KeyX,
            Key::Character("x".into()),
            Some("x"),
        )?;
        key(
            &mut app,
            KeyCode::Backspace,
            Key::Named(NamedKey::Backspace),
            None,
        )?;
        app.handle_ime_commit("不应进入笔记".to_owned())?;
        assert_eq!(
            app.session.model.editor()?.get_content(),
            "keep this note 原文"
        );
        assert_eq!(app.session.model.editor()?.selection, selection);
        assert_eq!(app.session.model.workspace().documents.len(), 1);
        assert!(app.session.model.has_open_documents());

        app.apply_ui_action(UiAction::FocusSettingsSearch)?;
        key(
            &mut app,
            KeyCode::KeyA,
            Key::Character("a".into()),
            Some("a"),
        )?;
        app.modifiers = primary_modifier();
        key(&mut app, KeyCode::KeyA, Key::Character("a".into()), None)?;
        app.handle_ime_commit("字号".to_owned())?;
        assert_eq!(app.shell.settings_query(), "字号");
        app.redraw()?;
        assert!(app.shell.caret_rect().is_some());
        assert_eq!(
            app.session.model.editor()?.get_content(),
            "keep this note 原文"
        );

        app.shell.set_preedit("输入中".to_owned(), Some((0, 3)));
        app.modifiers = ModifiersState::empty();
        key(
            &mut app,
            KeyCode::Escape,
            Key::Named(NamedKey::Escape),
            None,
        )?;
        assert!(app.shell.settings_is_open());
        assert!(app.shell.preedit.is_none());
        key(
            &mut app,
            KeyCode::Escape,
            Key::Named(NamedKey::Escape),
            None,
        )?;
        assert!(!app.shell.settings_is_open());
        assert!(app.shell.editor_focused);
        key(
            &mut app,
            KeyCode::KeyX,
            Key::Character("x".into()),
            Some("x"),
        )?;
        assert!(app.session.model.editor()?.get_content().ends_with('x'));
        Ok(())
    }

    #[test]
    fn manual_language_menu_enter_keeps_the_active_language() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let mut app = offscreen_app(directory.path())?;
        app.session.model.insert("fn main() {}")?;
        app.apply_ui_action(UiAction::SetLanguage("rust"))?;

        app.apply_ui_action(UiAction::ToggleLanguageMenu)?;
        app.redraw()?;
        assert_eq!(
            app.shell.language_menu_activate_focused(),
            Some(UiAction::SetLanguage("rust"))
        );
        key(&mut app, KeyCode::Enter, Key::Named(NamedKey::Enter), None)?;

        let block = app
            .session
            .model
            .workspace()
            .current_document()
            .and_then(|document| document.current_block())
            .context("active block disappeared")?;
        assert_eq!(block.language, "rust");
        assert_eq!(block.language_mode, jotray_core::LanguageMode::Manual);
        assert!(!app.shell.language_menu_is_open());
        Ok(())
    }

    #[test]
    fn language_menu_routes_search_keyboard_and_ime_without_editing_the_note() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let mut app = offscreen_app(directory.path())?;
        app.session.model.insert("keep this note 原文")?;
        let original = app.session.model.editor()?.get_content();
        let document_count = app.session.model.workspace().documents.len();

        app.apply_ui_action(UiAction::ToggleLanguageMenu)?;
        assert!(app.shell.language_menu_is_open());
        assert!(!app.shell.editor_focused);
        app.redraw()?;
        app.modifiers = primary_modifier();
        key(&mut app, KeyCode::KeyN, Key::Character("n".into()), None)?;
        assert_eq!(
            app.session.model.workspace().documents.len(),
            document_count
        );
        assert!(app.shell.language_menu_is_open());

        app.modifiers = ModifiersState::empty();
        key(
            &mut app,
            KeyCode::ArrowDown,
            Key::Named(NamedKey::ArrowDown),
            None,
        )?;
        key(&mut app, KeyCode::Enter, Key::Named(NamedKey::Enter), None)?;
        let block = app
            .session
            .model
            .workspace()
            .current_document()
            .and_then(|document| document.current_block())
            .context("active block disappeared")?;
        assert_eq!(block.language, "text");
        assert_eq!(block.language_mode, jotray_core::LanguageMode::Manual);
        assert!(!app.shell.language_menu_is_open());
        assert!(app.shell.editor_focused);

        app.apply_ui_action(UiAction::ToggleLanguageMenu)?;
        app.shell.set_preedit("ty".to_owned(), Some((0, 2)));
        app.redraw()?;
        assert!(app.shell.caret_rect().is_some());
        app.handle_ime_commit("type".to_owned())?;
        assert_eq!(app.shell.language_menu_query(), "type");
        assert_eq!(app.session.model.editor()?.get_content(), original);
        key(&mut app, KeyCode::Enter, Key::Named(NamedKey::Enter), None)?;
        let block = app
            .session
            .model
            .workspace()
            .current_document()
            .and_then(|document| document.current_block())
            .context("active block disappeared")?;
        assert_eq!(block.language, "typescript");
        assert_eq!(block.language_mode, jotray_core::LanguageMode::Manual);

        app.apply_ui_action(UiAction::ToggleLanguageMenu)?;
        app.shell.set_preedit("输入中".to_owned(), Some((0, 3)));
        key(
            &mut app,
            KeyCode::Escape,
            Key::Named(NamedKey::Escape),
            None,
        )?;
        assert!(!app.shell.language_menu_is_open());
        assert!(app.shell.language_menu_query().is_empty());
        assert!(app.shell.preedit.is_none());
        assert!(app.shell.editor_focused);
        assert_eq!(app.session.model.editor()?.get_content(), original);
        Ok(())
    }

    #[test]
    fn settings_changes_stay_open_and_reach_rendered_model_and_storage() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let mut app = offscreen_app(directory.path())?;
        app.session.model.insert("note body")?;
        app.session.save()?;
        click_painted_action(&mut app, UiAction::ToggleSettingsMenu)?;
        click_painted_action(&mut app, UiAction::SetTheme(ThemeMode::Light))?;
        click_painted_action(&mut app, UiAction::SelectSettingsPage(SettingsPage::Editor))?;
        click_painted_action(&mut app, UiAction::SetEditorFontSize(15))?;
        click_painted_action(&mut app, UiAction::SetLineNumbers(false))?;
        click_painted_action(
            &mut app,
            UiAction::ToggleSettingsChoice(SettingsChoice::Indent),
        )?;
        app.redraw()?;
        key(
            &mut app,
            KeyCode::ArrowDown,
            Key::Named(NamedKey::ArrowDown),
            None,
        )?;
        key(&mut app, KeyCode::Enter, Key::Named(NamedKey::Enter), None)?;
        assert!(app.shell.settings_is_open());
        let options = AppView::from_config(&app.session.model, &app.session.config)?.options();
        assert_eq!(options.font_size, 15);
        assert!(!options.show_line_numbers);
        assert_eq!(options.indent, jotray_ui::IndentStyle::Spaces(8));
        assert_eq!(app.shell.theme, ThemeMode::Light);
        app.session.save()?;
        let reloaded = PersistentSession::load(Some(directory.path()))?;
        assert_eq!(reloaded.config.font_size, 15);
        assert!(!reloaded.config.show_line_numbers);
        assert_eq!(reloaded.config.indent_spaces, 8);
        assert_eq!(reloaded.config.theme, "light");
        assert_eq!(reloaded.model.editor()?.get_content(), "note body");
        Ok(())
    }

    #[test]
    fn font_picker_keeps_input_modal_and_persists_independent_typography() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let mut app = offscreen_app(directory.path())?;
        let catalog = jotray_ui::load_font_catalog();
        let editor_family = catalog
            .iter()
            .find(|font| font.monospace)
            .or_else(|| catalog.first())
            .context("system font catalog is empty")?
            .name;
        let ui_family = catalog
            .iter()
            .filter(|font| !font.monospace)
            .max_by_key(|font| font.name.len())
            .context("system catalog has no interface font")?
            .name;
        app.session.model.insert("Original 中文 🙂 note")?;
        let original_selection = app.session.model.editor()?.selection;
        app.redraw()?;
        let original_top_bar = app.shell.layout(1100.0, 740.0).top_bar.h;

        click_painted_action(&mut app, UiAction::ToggleSettingsMenu)?;
        click_painted_action(&mut app, UiAction::SelectSettingsPage(SettingsPage::Editor))?;
        click_painted_action(
            &mut app,
            UiAction::ToggleSettingsChoice(SettingsChoice::EditorFont),
        )?;
        app.handle_ime_commit(editor_family.to_owned())?;
        assert_eq!(app.shell.settings_query(), editor_family);
        click_painted_action(&mut app, UiAction::SetEditorFontFamily(editor_family))?;
        assert!(app.shell.settings_is_open());
        assert_eq!(app.session.config.editor_font_family, editor_family);

        click_painted_action(
            &mut app,
            UiAction::SelectSettingsPage(SettingsPage::Appearance),
        )?;
        click_painted_action(&mut app, UiAction::SetUiFontSize(15))?;
        click_painted_action(
            &mut app,
            UiAction::ToggleSettingsChoice(SettingsChoice::UiFont),
        )?;
        app.handle_ime_commit(ui_family.to_owned())?;
        app.redraw()?;
        key(&mut app, KeyCode::Enter, Key::Named(NamedKey::Enter), None)?;
        app.redraw()?;
        assert_eq!(app.session.config.ui_font_family, ui_family);
        assert!(app.shell.settings_is_open());
        assert!(app.shell.layout(1100.0, 740.0).top_bar.h > original_top_bar);

        let view = AppView::from_config(&app.session.model, &app.session.config)?;
        assert_eq!(view.typography().editor_font_family, editor_family);
        assert_eq!(view.typography().ui_font_family, ui_family);
        assert_eq!(view.typography().ui_font_size, 15);
        assert_eq!(view.options().font_size, 14);
        assert_eq!(
            app.session.model.editor()?.get_content(),
            "Original 中文 🙂 note"
        );
        assert_eq!(app.session.model.editor()?.selection, original_selection);
        app.session.save()?;
        let reloaded = PersistentSession::load(Some(directory.path()))?;
        assert_eq!(reloaded.config.editor_font_family, editor_family);
        assert_eq!(reloaded.config.ui_font_family, ui_family);
        assert_eq!(reloaded.config.ui_font_size, 15);
        Ok(())
    }

    #[test]
    fn modal_blocks_background_drag_and_restores_visible_focus() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let mut app = offscreen_app(directory.path())?;
        app.apply_ui_action(UiAction::ShowSearch)?;
        app.shell.search_insert("existing note search");
        app.redraw()?;
        app.sidebar_dragging = true;
        app.apply_ui_action(UiAction::ToggleSettingsMenu)?;
        assert!(!app.sidebar_dragging);
        app.redraw()?;
        let width = app.shell.sidebar_width;
        let edge = app.shell.layout(1100.0, 740.0).sidebar_width;
        app.pointer = Some((edge, 100.0));
        app.handle_pointer_down()?;
        app.update_sidebar_drag(400.0);
        assert!(!app.sidebar_dragging);
        assert_eq!(app.shell.sidebar_width, width);
        assert!(app.shell.settings_is_open());
        app.apply_ui_action(UiAction::ToggleSidebar)?;
        app.apply_ui_action(UiAction::CloseSettings)?;
        assert!(!app.shell.search_focused);
        assert!(app.shell.editor_focused);
        assert_eq!(app.shell.search_query, "existing note search");
        Ok(())
    }

    #[test]
    fn hiding_search_returns_input_to_a_visible_editor() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let session = PersistentSession::load(Some(directory.path()))?;
        let mut app = JotrayApp::new(session, SaveWorker::new(|| {})?, FormatWorker::new(|| {})?);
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

    #[test]
    fn mouse_drag_multi_click_gutter_and_shift_keys_select_text() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let mut app = offscreen_app(directory.path())?;
        app.session
            .model
            .insert("alpha beta gamma\nsecond line\nthird line")?;
        app.redraw()?;

        let pos_rect = |app: &JotrayApp, line: usize, column: usize| -> (f32, f32) {
            app.shell
                .hit_regions()
                .iter()
                .find_map(|(rect, target)| match *target {
                    UiAction::EditorPosition {
                        block_index: 0,
                        line: l,
                        column: c,
                    } if l == line && c == column => {
                        Some((rect.x + rect.w * 0.5, rect.y + rect.h * 0.5))
                    }
                    _ => None,
                })
                .expect("expected painted EditorPosition hit")
        };

        // 1. Character drag selection from (0, 6) to (0, 10) selects "beta".
        let p_start = pos_rect(&app, 0, 6);
        let p_end = pos_rect(&app, 0, 10);
        app.pointer = Some(p_start);
        app.handle_pointer_down()?;
        assert_eq!(app.session.model.selected_text()?, None);
        app.pointer = Some(p_end);
        assert!(app.update_editor_drag(p_end.0, p_end.1)?);
        assert_eq!(app.session.model.selected_text()?.as_deref(), Some("beta"));
        app.editor_drag = None;

        // 2. Shift+click extends selection to (0, 16) -> "beta gamma".
        let p_gamma_end = pos_rect(&app, 0, 16);
        app.modifiers = ModifiersState::SHIFT;
        app.pointer = Some(p_gamma_end);
        app.last_click = None;
        app.handle_pointer_down()?;
        assert_eq!(
            app.session.model.selected_text()?.as_deref(),
            Some("beta gamma")
        );
        app.modifiers = ModifiersState::empty();
        app.editor_drag = None;

        // 3. Double-click selects word; triple-click selects entire line.
        let p_beta = pos_rect(&app, 0, 7);
        app.last_click = None;
        app.pointer = Some(p_beta);
        app.handle_pointer_down()?;
        app.editor_drag = None;
        app.handle_pointer_down()?;
        assert_eq!(app.session.model.selected_text()?.as_deref(), Some("beta"));
        app.editor_drag = None;
        app.handle_pointer_down()?;
        assert_eq!(
            app.session.model.selected_text()?.as_deref(),
            Some("alpha beta gamma\n")
        );
        app.editor_drag = None;

        // 4. Clicking gutter selects line 1, and dragging down to line 2 extends to both lines.
        let gutter1 = app
            .shell
            .hit_regions()
            .iter()
            .find_map(|(rect, target)| match *target {
                UiAction::EditorGutter {
                    block_index: 0,
                    line: 1,
                } => Some((rect.x + rect.w * 0.5, rect.y + rect.h * 0.5)),
                _ => None,
            })
            .expect("expected painted gutter hit for line 1");
        app.pointer = Some(gutter1);
        app.handle_pointer_down()?;
        assert_eq!(
            app.session.model.selected_text()?.as_deref(),
            Some("second line\n")
        );
        let p_line2 = pos_rect(&app, 2, 2);
        app.update_editor_drag(p_line2.0, p_line2.1)?;
        assert_eq!(
            app.session.model.selected_text()?.as_deref(),
            Some("second line\nthird line")
        );
        app.editor_drag = None;

        // 5. Cursor icon reports Text over editor text.
        assert_eq!(
            app.shell.cursor_kind_at(p_beta.0, p_beta.1),
            CursorKind::Text
        );
        Ok(())
    }

    #[test]
    fn context_menu_and_in_block_find_replace_work_end_to_end() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let mut app = offscreen_app(directory.path())?;
        app.session.model.insert("Foo bar foo baz FOO")?;
        app.redraw()?;

        // 1. Editor context menu paints cut/copy/paste/select-all/format/new-block hits.
        let vp = app.shell.editor_viewport_rect();
        app.shell.open_editor_context_menu(vp.x + 40.0, vp.y + 40.0);
        app.redraw()?;
        assert!(app
            .shell
            .hit_regions()
            .iter()
            .any(|(_, target)| *target == UiAction::EditorSelectAll));
        app.apply_ui_action(UiAction::EditorSelectAll)?;
        assert_eq!(
            app.session.model.selected_text()?.as_deref(),
            Some("Foo bar foo baz FOO")
        );

        // 2. Open in-block find bar seeded with "foo", verify case-insensitive and case-sensitive counts.
        app.session.model.move_cursor_to(0, 0)?;
        app.open_find_bar(true)?;
        app.shell.find_insert("foo");
        app.run_find_step(true, true)?;
        assert_eq!(app.session.model.selected_text()?.as_deref(), Some("Foo"));
        app.redraw()?;
        assert!(app
            .shell
            .hit_regions()
            .iter()
            .any(|(_, target)| *target == UiAction::FindReplaceAll));

        // Toggle case-sensitive: only lowercase "foo" matches.
        app.apply_ui_action(UiAction::FindToggleCase)?;
        assert_eq!(app.session.model.selected_text()?.as_deref(), Some("foo"));

        // Toggle back to case-insensitive and replace all 3 occurrences in one undoable batch.
        app.apply_ui_action(UiAction::FindToggleCase)?;
        app.shell.find_set_focus(true);
        app.shell.find_insert("qux");
        app.apply_ui_action(UiAction::FindReplaceAll)?;
        assert_eq!(
            app.session.model.editor()?.get_content(),
            "qux bar qux baz qux"
        );
        assert!(app.session.model.undo()?);
        assert_eq!(
            app.session.model.editor()?.get_content(),
            "Foo bar foo baz FOO"
        );

        // Closing find bar restores focus to the editor.
        app.apply_ui_action(UiAction::FindClose)?;
        assert!(!app.shell.find_is_open());
        assert!(app.shell.editor_focused);
        Ok(())
    }

    #[test]
    fn custom_global_hotkey_recording_window_geometry_and_visibility_toggle_work() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let mut app = offscreen_app(directory.path())?;

        // 1. Open settings -> Shortcuts page and verify the global hotkey controls render.
        app.apply_ui_action(UiAction::ToggleSettingsMenu)?;
        app.apply_ui_action(UiAction::SelectSettingsPage(
            jotray_ui::SettingsPage::Shortcuts,
        ))?;
        app.redraw()?;
        assert!(app
            .shell
            .hit_regions()
            .iter()
            .any(|(_, target)| *target == UiAction::StartRecordGlobalHotkey));
        assert!(app
            .shell
            .hit_regions()
            .iter()
            .any(|(_, target)| *target == UiAction::ResetGlobalHotkey));

        // 2. Record a custom global hotkey (Cmd+Alt+J) and persist it.
        app.apply_ui_action(UiAction::StartRecordGlobalHotkey)?;
        assert!(app.shell.is_recording_hotkey());
        app.modifiers = ModifiersState::SUPER | ModifiersState::ALT;
        app.handle_key_input(
            &Key::Character("j".into()),
            PhysicalKey::Code(KeyCode::KeyJ),
            None,
        )?;
        assert!(!app.shell.is_recording_hotkey());
        assert_eq!(app.session.config.hotkey_toggle, "Cmd+Alt+J");
        assert!(app.hotkey_status.is_none());

        // 3. Persist window size & position and verify round-trip reload.
        app.session.set_window_size(1120, 760);
        app.session.set_window_position(140, 96);
        assert!(app.session.save()?);

        let reloaded = PersistentSession::load(Some(directory.path()))?;
        assert_eq!(reloaded.config.hotkey_toggle, "Cmd+Alt+J");
        assert_eq!(reloaded.config.window_width, 1120);
        assert_eq!(reloaded.config.window_height, 760);
        assert_eq!(reloaded.config.window_x, Some(140));
        assert_eq!(reloaded.config.window_y, Some(96));

        // 4. Clearing via Backspace disables the hotkey; Reset restores platform default.
        app.apply_ui_action(UiAction::StartRecordGlobalHotkey)?;
        app.modifiers = ModifiersState::empty();
        app.handle_key_input(
            &Key::Named(NamedKey::Backspace),
            PhysicalKey::Code(KeyCode::Backspace),
            None,
        )?;
        assert!(!app.shell.is_recording_hotkey());
        assert_eq!(app.session.config.hotkey_toggle, "");
        assert_eq!(app.hotkey_display, "未设置");

        app.apply_ui_action(UiAction::ResetGlobalHotkey)?;
        assert_eq!(
            app.session.config.hotkey_toggle,
            hotkey::default_hotkey_spec()
        );

        // 5. Close settings and verify toggle_window hides and restores visibility.
        app.apply_ui_action(UiAction::CloseSettings)?;
        assert!(app.window_visible);
        app.window_focused = true;
        app.toggle_window();
        assert!(!app.window_visible);
        assert!(!app.window_focused);
        app.toggle_window();
        assert!(app.window_visible);
        assert!(app.window_focused);
        Ok(())
    }

    #[test]
    fn command_palette_transforms_selection_and_supports_undo() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let session = PersistentSession::load(Some(directory.path()))?;
        let mut app = JotrayApp::new(session, SaveWorker::new(|| {})?, FormatWorker::new(|| {})?);

        // 1. Transform an entire JSON block via Command Palette (minify) and undo cleanly.
        app.session.model.insert("{\n  \"b\": 2,\n  \"a\": 1\n}")?;
        app.run_command(Command::Palette)?;
        assert!(app.shell.palette_is_open());
        assert_eq!(app.palette_scope_label, "作用于当前块");

        app.handle_key_input(
            &Key::Character("minify".into()),
            PhysicalKey::Code(KeyCode::KeyM),
            Some("minify"),
        )?;
        assert_eq!(
            app.palette_entries.first().map(|e| e.id),
            Some(PaletteCommandId::JsonMinify)
        );
        app.handle_key_input(
            &Key::Named(NamedKey::Enter),
            PhysicalKey::Code(KeyCode::Enter),
            None,
        )?;
        assert!(!app.shell.palette_is_open());
        assert_eq!(
            app.session.model.editor()?.get_content(),
            r#"{"a":1,"b":2}"#
        );

        app.session.model.undo()?;
        assert_eq!(
            app.session.model.editor()?.get_content(),
            "{\n  \"b\": 2,\n  \"a\": 1\n}"
        );

        // 2. Selection-only Base64 encode keeps surrounding text untouched and preserves selection.
        app.session.model.select_all()?;
        app.session.model.insert("token=hello world!")?;
        app.session.model.move_cursor_to(0, 6)?;
        app.session.model.extend_selection_to(0, 17)?;
        app.run_command(Command::Palette)?;
        assert_eq!(app.palette_scope_label, "作用于选区");
        app.handle_key_input(
            &Key::Character("b64 enc".into()),
            PhysicalKey::Code(KeyCode::KeyB),
            Some("b64 enc"),
        )?;
        app.handle_key_input(
            &Key::Named(NamedKey::Enter),
            PhysicalKey::Code(KeyCode::Enter),
            None,
        )?;
        assert_eq!(
            app.session.model.editor()?.get_content(),
            "token=aGVsbG8gd29ybGQ=!"
        );
        assert_eq!(
            app.session.model.selected_text()?.as_deref(),
            Some("aGVsbG8gd29ybGQ=")
        );

        // 3. Invalid JSON transform never mutates the block and surfaces an action error.
        app.session.model.select_all()?;
        app.session.model.insert("{broken json")?;
        app.run_command(Command::Palette)?;
        app.handle_key_input(
            &Key::Character("json format".into()),
            PhysicalKey::Code(KeyCode::KeyJ),
            Some("json format"),
        )?;
        app.handle_key_input(
            &Key::Named(NamedKey::Enter),
            PhysicalKey::Code(KeyCode::Enter),
            None,
        )?;
        assert_eq!(app.session.model.editor()?.get_content(), "{broken json");
        assert!(app.action_error.is_some());

        // 4. Timestamp live preview floats to the top when a timestamp is selected.
        app.session.model.select_all()?;
        app.session.model.insert("1733282849")?;
        app.run_command(Command::Palette)?;
        assert_eq!(
            app.palette_entries.first().map(|e| e.id),
            Some(PaletteCommandId::TimestampToDate)
        );
        assert!(app.palette_entries[0].hint.starts_with("→ "));
        app.handle_key_input(
            &Key::Named(NamedKey::Escape),
            PhysicalKey::Code(KeyCode::Escape),
            None,
        )?;
        assert!(!app.shell.palette_is_open());
        Ok(())
    }

    #[test]
    fn math_block_mode_evaluates_live_annotations_and_supports_palette_creation() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let session = PersistentSession::load(Some(directory.path()))?;
        let mut app = JotrayApp::new(session, SaveWorker::new(|| {})?, FormatWorker::new(|| {})?);

        // Create a Math block via Command Palette
        app.run_command(Command::Palette)?;
        app.handle_key_input(
            &Key::Character("新建计算".into()),
            PhysicalKey::Code(KeyCode::KeyM),
            Some("新建计算"),
        )?;
        assert_eq!(
            app.palette_entries.first().map(|e| e.id),
            Some(PaletteCommandId::NewMathBlock)
        );
        app.handle_key_input(
            &Key::Named(NamedKey::Enter),
            PhysicalKey::Code(KeyCode::Enter),
            None,
        )?;

        app.session
            .model
            .insert("qps = 1200\ndaily = qps * 86400\n2.5 GB in MB")?;
        app.sync_math_annotations();

        let view = AppView::from_config(&app.session.model, &app.session.config)?
            .with_math_annotations(&app.math_cache);
        let active_block = app
            .session
            .model
            .workspace()
            .current_document()
            .expect("doc")
            .current_block_index;
        assert_eq!(
            jotray_ui::UiModel::block_line_annotation(&view, active_block, 0),
            Some("= 1,200")
        );
        assert_eq!(
            jotray_ui::UiModel::block_line_annotation(&view, active_block, 1),
            Some("= 103,680,000")
        );
        assert_eq!(
            jotray_ui::UiModel::block_line_annotation(&view, active_block, 2),
            Some("= 2,560 MB")
        );
        Ok(())
    }

    #[test]
    fn block_quick_actions_copy_collapse_and_reorder_blocks() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let session = PersistentSession::load(Some(directory.path()))?;
        let mut app = JotrayApp::new(session, SaveWorker::new(|| {})?, FormatWorker::new(|| {})?);

        app.session.model.insert("first block\nline 2")?;
        app.apply_ui_action(UiAction::NewBlock)?;
        app.session.model.insert("second block")?;

        let first_id = app
            .session
            .model
            .workspace()
            .current_document()
            .expect("doc")
            .blocks[0]
            .id
            .clone();
        let second_id = app
            .session
            .model
            .workspace()
            .current_document()
            .expect("doc")
            .blocks[1]
            .id
            .clone();

        // 1. Collapse block 0; collapsed state tracks stable block ID across reorder.
        app.apply_ui_action(UiAction::ToggleCollapseBlock(0))?;
        assert!(app.shell.is_block_collapsed(&first_id));

        // 2. Move active block 1 up to index 0 via shortcut command.
        app.run_command(Command::MoveBlockUp)?;
        let doc = app
            .session
            .model
            .workspace()
            .current_document()
            .expect("doc");
        assert_eq!(doc.blocks[0].id, second_id);
        assert_eq!(doc.blocks[1].id, first_id);
        assert_eq!(doc.current_block_index, 0);
        assert!(app.shell.is_block_collapsed(&first_id));

        // 3. Selecting the collapsed block auto-expands it.
        app.apply_ui_action(UiAction::SelectBlock(1))?;
        assert!(!app.shell.is_block_collapsed(&first_id));

        // 4. Copy full block sets user-visible status confirmation.
        app.apply_ui_action(UiAction::CopyBlock(1))?;
        assert_eq!(app.format_status.as_deref(), Some("已复制整块（2 行）"));
        Ok(())
    }

    #[test]
    fn tools_workspace_diff_compares_blocks_and_saves_to_note() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let session = PersistentSession::load(Some(directory.path()))?;
        let mut app = JotrayApp::new(session, SaveWorker::new(|| {})?, FormatWorker::new(|| {})?);

        // Send block 0 to Diff left, block 1 to Diff right via Command Palette
        app.session.model.insert("line a\nport = 3000\nline c")?;
        app.run_command(Command::Palette)?;
        app.handle_key_input(
            &Key::Character("对比 左侧".into()),
            PhysicalKey::Code(KeyCode::KeyD),
            Some("对比 左侧"),
        )?;
        assert_eq!(
            app.palette_entries.first().map(|e| e.id),
            Some(PaletteCommandId::ToolDiffSendLeft)
        );
        app.handle_key_input(
            &Key::Named(NamedKey::Enter),
            PhysicalKey::Code(KeyCode::Enter),
            None,
        )?;
        assert_eq!(app.shell.sidebar_view, SidebarView::Tools);
        assert_eq!(
            app.diff_left_editor.get_content(),
            "line a\nport = 3000\nline c"
        );

        // Switch back to Notes, create a second block, send it to Diff right
        app.apply_ui_action(UiAction::ShowNotes)?;
        app.apply_ui_action(UiAction::NewBlock)?;
        app.session
            .model
            .insert("line a\nport = 8080\nline c\nextra")?;
        app.run_command(Command::Palette)?;
        app.handle_key_input(
            &Key::Character("对比 右侧".into()),
            PhysicalKey::Code(KeyCode::KeyD),
            Some("对比 右侧"),
        )?;
        app.handle_key_input(
            &Key::Named(NamedKey::Enter),
            PhysicalKey::Code(KeyCode::Enter),
            None,
        )?;
        assert_eq!(app.diff_result.modified_count, 1);
        assert_eq!(app.diff_result.added_count, 1);
        assert_eq!(app.diff_result.removed_count, 0);

        // Toggle context-folding keeps 3 context lines around changes (all 4 rows here are within 3 lines)
        app.apply_ui_action(UiAction::DiffToggleOnlyChanges)?;
        assert_eq!(app.diff_result.hunk_rows.len(), 2);

        // Navigate across hunks forward & backward
        app.apply_ui_action(UiAction::DiffNextHunk)?;
        assert_eq!(app.diff_active_hunk, Some(0));
        app.apply_ui_action(UiAction::DiffNextHunk)?;
        assert_eq!(app.diff_active_hunk, Some(1));
        app.apply_ui_action(UiAction::DiffPrevHunk)?;
        assert_eq!(app.diff_active_hunk, Some(0));

        // Toggle Split <-> Unified view mode
        assert_eq!(app.shell.diff_view_mode, jotray_ui::DiffViewMode::Split);
        app.apply_ui_action(UiAction::DiffToggleViewMode)?;
        assert_eq!(app.shell.diff_view_mode, jotray_ui::DiffViewMode::Unified);
        app.apply_ui_action(UiAction::DiffToggleViewMode)?;
        assert_eq!(app.shell.diff_view_mode, jotray_ui::DiffViewMode::Split);

        // Save unified diff summary into a new note
        let docs_before = app.session.model.workspace().documents.len();
        app.apply_ui_action(UiAction::DiffSaveToNote)?;
        assert_eq!(app.shell.sidebar_view, SidebarView::Notes);
        assert_eq!(
            app.session.model.workspace().documents.len(),
            docs_before + 1
        );
        let saved_note = app.session.model.editor()?.get_content();
        assert!(saved_note.contains("- port = 3000"));
        assert!(saved_note.contains("+ port = 8080"));
        assert!(saved_note.contains("+ extra"));
        Ok(())
    }

    #[test]
    fn session_state_restores_tabs_cursor_and_collapsed_blocks_across_restart() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let (reordered_tabs, collapsed_id) = {
            let session = PersistentSession::load(Some(directory.path()))?;
            let mut app =
                JotrayApp::new(session, SaveWorker::new(|| {})?, FormatWorker::new(|| {})?);

            app.session
                .model
                .insert("note one line 0\nnote one line 1")?;
            app.apply_ui_action(UiAction::NewBlock)?;
            app.session.model.insert("block 1 line 0\nblock 1 line 1")?;
            app.apply_ui_action(UiAction::ToggleCollapseBlock(0))?;

            // Create two more notes, close one, and reorder the remaining tabs
            app.apply_ui_action(UiAction::NewDocument)?;
            app.session.model.insert("second note\nhello jotray")?;
            app.apply_ui_action(UiAction::NewDocument)?;
            app.session.model.insert("third note")?;
            app.apply_ui_action(UiAction::CloseDocument(2))?;
            app.apply_ui_action(UiAction::ReorderDocument { from: 1, to: 0 })?;

            // Place active cursor at (1, 6) inside the active note ("second note\nhello jotray")
            app.session.model.select_document(1)?;
            app.session.model.move_cursor_to(1, 6)?;

            let collapsed_id = app.session.model.workspace().documents[0].blocks[0]
                .id
                .clone();
            let tabs = app.session.model.open_document_ids().to_vec();
            app.session
                .sync_session_state(app.shell.collapsed_block_ids());
            app.session.save()?;
            (tabs, collapsed_id)
        };

        // Reload in a brand-new session and verify full restoration
        let reloaded = PersistentSession::load(Some(directory.path()))?;
        let app2 = JotrayApp::new(reloaded, SaveWorker::new(|| {})?, FormatWorker::new(|| {})?);
        assert_eq!(
            app2.session.model.open_document_ids(),
            reordered_tabs.as_slice()
        );
        assert_eq!(app2.session.model.active_cursor_position(), (1, 6));
        assert!(app2.shell.is_block_collapsed(&collapsed_id));
        Ok(())
    }

    #[test]
    fn unpinned_window_hides_on_blur_and_pinned_window_stays_visible() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let session = PersistentSession::load(Some(directory.path()))?;
        let mut app = JotrayApp::new(session, SaveWorker::new(|| {})?, FormatWorker::new(|| {})?);

        // Default is unpinned: losing focus hides the popup automatically.
        assert!(!app.session.config.always_on_top);
        assert!(app.window_visible);
        app.handle_window_focus_change(false);
        assert!(!app.window_visible);
        assert!(!app.window_focused);

        // Showing the window sets a short grace period so immediate spurious blur does not hide it.
        app.show_window();
        assert!(app.window_visible);
        app.handle_window_focus_change(false);
        assert!(app.window_visible);

        // Once pinned, losing focus keeps the window visible even after the grace period.
        app.apply_ui_action(UiAction::SetAlwaysOnTop(true))?;
        app.last_shown_at = None;
        app.handle_window_focus_change(false);
        assert!(app.window_visible);
        assert!(!app.window_focused);
        Ok(())
    }

    #[test]
    fn diff_tool_supports_inline_cursor_positioning_editing_undo_and_live_recompute() -> Result<()>
    {
        let directory = tempfile::tempdir()?;
        let session = PersistentSession::load(Some(directory.path()))?;
        let mut app = JotrayApp::new(session, SaveWorker::new(|| {})?, FormatWorker::new(|| {})?);

        app.apply_ui_action(UiAction::SelectTool(ToolKind::Diff))?;
        app.set_diff_pane_text(DiffPane::Left, "alpha\nport = 3000\nomega".to_owned());
        app.set_diff_pane_text(DiffPane::Right, "alpha\nport = 8080\nomega".to_owned());
        app.recompute_diff();
        assert_eq!(app.diff_result.modified_count, 1);

        // Place caret at line 1, col 11 ("port = 8080|") in right pane and replace "8080" with "3000"
        app.apply_ui_action(UiAction::DiffPosition {
            pane: DiffPane::Right,
            line: 1,
            column: 11,
        })?;
        assert_eq!(app.shell.diff_focused_pane, DiffPane::Right);
        assert_eq!(
            app.diff_pane_selection(DiffPane::Right).caret,
            TextPosition {
                line: 1,
                column: 11
            }
        );

        for _ in 0..4 {
            app.handle_key_input(
                &Key::Named(NamedKey::Backspace),
                PhysicalKey::Code(KeyCode::Backspace),
                None,
            )?;
        }
        app.handle_key_input(
            &Key::Character("3000".into()),
            PhysicalKey::Code(KeyCode::Digit3),
            Some("3000"),
        )?;
        assert_eq!(
            app.diff_right_editor.get_content(),
            "alpha\nport = 3000\nomega"
        );
        // Diff recomputes live: both sides are now identical
        assert_eq!(app.diff_result.modified_count, 0);
        assert_eq!(app.diff_result.added_count, 0);
        assert_eq!(app.diff_result.removed_count, 0);

        // Undo reverts the typed "3000" and restores the diff immediately
        app.handle_tools_key(&Key::Character("z".into()), Some(Command::Undo), None)?;
        assert_eq!(app.diff_right_editor.get_content(), "alpha\nport = \nomega");
        assert_eq!(app.diff_result.modified_count, 1);

        // Arrow navigation updates caret position cleanly
        app.handle_key_input(
            &Key::Named(NamedKey::ArrowUp),
            PhysicalKey::Code(KeyCode::ArrowUp),
            None,
        )?;
        assert_eq!(app.diff_pane_selection(DiffPane::Right).caret.line, 0);
        Ok(())
    }
}
