//! Native Winit lifecycle and top-level controller for the WinC-rendered shell.
//!
//! Dependencies: `wisp-ui` provides layout, drawing, hit testing, and the native window;
//! this module coordinates the event loop, window ops, input, actions, editor ops, and tools.

mod actions;
mod editor_ops;
mod input;
mod tools;
mod window_ops;

#[cfg(test)]
mod tests;

use self::tools::ToolsController;
use crate::format_worker::FormatWorker;
use crate::model::PersistentSession;
use crate::platform::autostart;
use crate::platform::hotkey::{self, GlobalHotkeyController, HotkeyDispatchState};
use crate::platform::single_instance::{InstanceAcquire, PendingSingleInstance};
use crate::platform::tray::{TrayAction, TrayController};
use crate::save::SaveWorker;
use crate::shortcuts;
use crate::ui_bridge::AppView;
use crate::updater::{
    self, InstallOutcome, UpdateEvent, UpdateState, UpdateWorker, AUTO_CHECK_INTERVAL_SECS,
    CURRENT_VERSION, RELEASES_PAGE_URL,
};
use anyhow::{bail, Context, Result};
use arboard::Clipboard;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalPosition, LogicalSize};
use winit::event::{ElementState, Ime, MouseButton, MouseScrollDelta, TouchPhase, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::ModifiersState;
use winit::window::WindowId;
use wisp_core::Storage;
use wisp_tools::math::MathBlockCache;
use wisp_ui::{
    AppearanceMode, CursorKind, DiffPane, ShellState, SidebarView, ThemeMode, UiRenderer,
    UpdateAction, UpdateModalMode, UpdateStatusKind, UpdateView, Window,
};

const CARET_BLINK: Duration = Duration::from_millis(530);
const MULTI_CLICK_INTERVAL: Duration = Duration::from_millis(400);
const MULTI_CLICK_SLOP: f32 = 5.0;
const DRAG_SCROLL_FRAME: Duration = Duration::from_millis(16);
const LANGUAGE_DETECT_DELAY: Duration = Duration::from_millis(180);
const WHEEL_ZOOM_STEP: f32 = 28.0;
const PINCH_ZOOM_STEP: f64 = 0.08;
const LANGUAGE_DETECT_BATCH: usize = 8;
const SCROLL_LINES: f32 = 48.0;
const SIDEBAR_MAX: f32 = 420.0;
const SIDEBAR_GRAB: f32 = 6.0;

/// Run the desktop application using an optional isolated data directory.
pub fn run_desktop(data_dir: Option<PathBuf>, start_hidden: bool) -> Result<()> {
    let instance_dir = match &data_dir {
        Some(path) => path.clone(),
        None => Storage::default_path().context("failed to resolve Wisp data directory")?,
    };
    let pending_instance = match PendingSingleInstance::acquire(&instance_dir)? {
        InstanceAcquire::Primary(pending) => pending,
        InstanceAcquire::AlreadyRunning { notified } => {
            tracing::info!(
                notified,
                data_dir = %instance_dir.display(),
                "Wisp is already running; activated existing instance and exiting"
            );
            return Ok(());
        }
    };

    let mut session = PersistentSession::load(data_dir.as_deref())?;
    updater::cleanup_old_binary();
    autostart::sync_if_enabled();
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
    let update_proxy = proxy.clone();
    let updater = UpdateWorker::new(move || {
        let _ = update_proxy.send_event(AppEvent::UpdateEvent);
    })?;
    let mut app = WispApp::new(session, worker, format_worker);
    app.start_hidden = start_hidden;
    app.updater = Some(updater);
    app.hotkey_dispatch = Some(hotkey_dispatch);
    app.event_proxy = Some(proxy);
    app.maybe_auto_check_updates();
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
            .context("failed to save Wisp state after the event loop stopped")?;
    }
    if let Some(error) = app.fatal_error.take() {
        bail!("failed to run Wisp: {error}");
    }
    if let Some(error) = worker_error {
        return Err(error).context("background writer stopped unexpectedly");
    }
    if let Some(error) = format_error {
        return Err(error).context("background formatter stopped unexpectedly");
    }
    let restart_target = app.pending_restart_target.take();
    // Release the single-instance lock, hotkey, tray, and worker threads before spawning the
    // updated binary so the new instance does not hit `AlreadyRunning` and exit immediately.
    drop(app);
    drop(_single_instance_guard);
    if let Some(target) = restart_target {
        if let Err(error) = updater::launch_updated_app(&target) {
            tracing::error!(%error, path = %target.display(), "Failed to relaunch updated Wisp");
        }
    }
    event_result.context("native event loop failed")
}

enum AppEvent {
    SaveComplete,
    FormatComplete,
    DiffBackgroundReady,
    UpdateEvent,
    FontsLoaded,
    GlobalHotkeyToggle,
    ActivateInstance,
    DirectImeInsert,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DiffDrag {
    Chars {
        pane: DiffPane,
        anchor_offset: usize,
    },
    Words {
        pane: DiffPane,
        origin: (usize, usize),
    },
    Lines {
        pane: DiffPane,
        anchor_line: usize,
    },
}

struct WispApp {
    session: PersistentSession,
    worker: SaveWorker,
    format_worker: FormatWorker,
    next_format_request: u64,
    active_format_request: Option<u64>,
    closing: bool,
    quit_requested: bool,
    start_hidden: bool,
    window_visible: bool,
    save_requested: bool,
    shell: ShellState,
    system_dark: bool,
    window: Option<Window>,
    renderer: Option<UiRenderer>,
    event_proxy: Option<EventLoopProxy<AppEvent>>,
    hotkey_dispatch: Option<Arc<HotkeyDispatchState>>,
    hotkey: Option<GlobalHotkeyController>,
    hotkey_display: String,
    hotkey_status: Option<String>,
    math_cache: MathBlockCache,
    tools: ToolsController,
    last_file_drop: Option<(Instant, DiffPane)>,
    updater: Option<UpdateWorker>,
    update_state: UpdateState,
    update_modal_open: bool,
    update_modal_mode: UpdateModalMode,
    update_notes_lines: Vec<String>,
    update_status_message: String,
    pending_restart_target: Option<PathBuf>,
    tray: Option<TrayController>,
    font_catalog_started: bool,
    modifiers: ModifiersState,
    wheel_zoom_accum: f32,
    tab_wheel_accum: f32,
    pinch_zoom_accum: f64,
    clipboard: Option<Clipboard>,
    clipboard_whole_line: Option<String>,
    pointer: Option<(f32, f32)>,
    sidebar_dragging: bool,
    editor_drag: Option<EditorDrag>,
    diff_drag: Option<DiffDrag>,
    drag_scrolled_at: Option<Instant>,
    last_animation_tick: Option<Instant>,
    last_click: Option<(Instant, (f32, f32), u8)>,
    last_cursor_kind: CursorKind,
    window_focused: bool,
    occluded: bool,
    last_save_attempt: Instant,
    language_detection_due: Option<Instant>,
    next_caret_blink: Instant,
    save_error: Option<String>,
    action_error: Option<String>,
    fatal_error: Option<String>,
}

impl WispApp {
    fn new(
        mut session: PersistentSession,
        worker: SaveWorker,
        format_worker: FormatWorker,
    ) -> Self {
        let appearance_mode = AppearanceMode::from_id(&session.config.appearance_mode);
        let light_theme = ThemeMode::light_from_id(&session.config.light_theme);
        let dark_theme = ThemeMode::dark_from_id(&session.config.dark_theme);
        let system_dark = true;
        let theme = appearance_mode.resolve(system_dark, light_theme, dark_theme);
        let mut shell = ShellState::new(theme);
        shell.appearance_mode = appearance_mode;
        shell.light_theme = light_theme;
        shell.dark_theme = dark_theme;
        shell.sidebar_visible = session.config.sidebar_visible;
        shell.restore_collapsed_blocks(&session.config.collapsed_block_ids);
        shell.set_markdown_live_preview_default(session.config.markdown_live_preview);
        let show_whats_new = updater::should_show_whats_new(
            session.config.last_seen_version.as_deref(),
            CURRENT_VERSION,
        );
        if session.config.last_seen_version.as_deref() != Some(CURRENT_VERSION) {
            session.mark_version_seen(CURRENT_VERSION);
        }
        let update_notes_lines = if show_whats_new {
            updater::format_release_notes_lines(&updater::current_version_release_notes())
        } else {
            Vec::new()
        };
        let update_status_message = if show_whats_new {
            format!("已升级至 Wisp v{CURRENT_VERSION}，以下是本版本的主要更新：")
        } else {
            String::new()
        };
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
            closing: false,
            quit_requested: false,
            start_hidden: false,
            window_visible: true,
            save_requested: false,
            shell,
            system_dark,
            window: None,
            renderer: None,
            event_proxy: None,
            hotkey_dispatch: None,
            hotkey: None,
            hotkey_display,
            hotkey_status: None,
            math_cache: HashMap::new(),
            tools: ToolsController::new(),
            last_file_drop: None,
            updater: None,
            update_state: UpdateState::Idle,
            update_modal_open: show_whats_new,
            update_modal_mode: if show_whats_new {
                UpdateModalMode::WhatsNew
            } else {
                UpdateModalMode::Updates
            },
            update_notes_lines,
            update_status_message,
            pending_restart_target: None,
            tray: None,
            font_catalog_started: false,
            modifiers: ModifiersState::empty(),
            wheel_zoom_accum: 0.0,
            tab_wheel_accum: 0.0,
            pinch_zoom_accum: 0.0,
            clipboard: None,
            clipboard_whole_line: None,
            pointer: None,
            sidebar_dragging: false,
            editor_drag: None,
            diff_drag: None,
            drag_scrolled_at: None,
            last_animation_tick: None,
            last_click: None,
            last_cursor_kind: CursorKind::Default,
            window_focused: true,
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
        tracing::error!(%error, "Fatal Wisp runtime error");
        self.fatal_error = Some(error);
        event_loop.exit();
    }

    fn can_zoom_editor_font(&self) -> bool {
        !self.shell.settings_is_open() && !self.update_modal_open
    }

    fn handle_mouse_wheel_event(&mut self, delta: MouseScrollDelta, scale: f32) -> Result<bool> {
        if self.can_zoom_editor_font() && shortcuts::primary_pressed(self.modifiers) {
            return Ok(self.handle_wheel_zoom(delta, scale));
        }
        let (logical_x, logical_y) = match delta {
            MouseScrollDelta::LineDelta(x, y) => (x * SCROLL_LINES, y * SCROLL_LINES),
            MouseScrollDelta::PixelDelta(position) => {
                (position.x as f32 / scale, position.y as f32 / scale)
            }
        };
        if self.shell.pointer_in_top_bar() {
            return self.handle_top_bar_wheel(logical_x, logical_y);
        }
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
        Ok(changed)
    }

    fn handle_pinch_gesture_event(&mut self, delta: f64, phase: TouchPhase) -> bool {
        self.can_zoom_editor_font() && self.handle_pinch_zoom(delta, phase)
    }

    fn handle_wheel_zoom(&mut self, delta: MouseScrollDelta, scale: f32) -> bool {
        let step_delta = match delta {
            MouseScrollDelta::LineDelta(_, y) => y * WHEEL_ZOOM_STEP,
            MouseScrollDelta::PixelDelta(position) => position.y as f32 / scale.max(1.0),
        };
        if step_delta.abs() <= f32::EPSILON {
            return false;
        }
        if self.wheel_zoom_accum != 0.0 && self.wheel_zoom_accum.signum() != step_delta.signum() {
            self.wheel_zoom_accum = 0.0;
        }
        self.wheel_zoom_accum += step_delta;
        let steps = (self.wheel_zoom_accum / WHEEL_ZOOM_STEP).trunc() as i32;
        if steps == 0 {
            return false;
        }
        self.wheel_zoom_accum -= steps as f32 * WHEEL_ZOOM_STEP;
        self.zoom_editor_font(steps)
    }

    fn handle_top_bar_wheel(&mut self, logical_x: f32, logical_y: f32) -> Result<bool> {
        const TAB_WHEEL_STEP: f32 = 24.0;
        let delta = if logical_x.abs() > logical_y.abs() {
            logical_x
        } else {
            logical_y
        };
        if delta.abs() <= f32::EPSILON {
            return Ok(false);
        }
        if self.tab_wheel_accum != 0.0 && self.tab_wheel_accum.signum() != delta.signum() {
            self.tab_wheel_accum = 0.0;
        }
        self.tab_wheel_accum += delta;
        if self.tab_wheel_accum.abs() < TAB_WHEEL_STEP {
            return Ok(false);
        }
        let step: isize = if self.tab_wheel_accum < 0.0 { 1 } else { -1 };
        self.tab_wheel_accum = 0.0;

        let open_ids = self.session.model.open_document_ids();
        if open_ids.len() < 2 {
            return Ok(false);
        }
        let Some(active_id) = self
            .session
            .model
            .workspace()
            .current_document()
            .map(|doc| doc.id.as_str())
        else {
            return Ok(false);
        };
        let Some(current_tab) = open_ids.iter().position(|id| id == active_id) else {
            return Ok(false);
        };
        let target_tab = current_tab
            .saturating_add_signed(step)
            .min(open_ids.len() - 1);
        if target_tab == current_tab {
            return Ok(false);
        }
        let target_id = open_ids[target_tab].clone();
        let Some(doc_index) = self
            .session
            .model
            .workspace()
            .documents
            .iter()
            .position(|doc| doc.id == target_id)
        else {
            return Ok(false);
        };
        self.apply_ui_action(wisp_ui::UiAction::SelectDocument(doc_index))?;
        Ok(true)
    }

    fn handle_pinch_zoom(&mut self, delta: f64, phase: TouchPhase) -> bool {
        match phase {
            TouchPhase::Started => {
                self.pinch_zoom_accum = 0.0;
            }
            TouchPhase::Ended | TouchPhase::Cancelled => {
                self.pinch_zoom_accum = 0.0;
                return false;
            }
            TouchPhase::Moved => {}
        }
        if delta.abs() <= f64::EPSILON {
            return false;
        }
        if self.pinch_zoom_accum != 0.0 && self.pinch_zoom_accum.signum() != delta.signum() {
            self.pinch_zoom_accum = 0.0;
        }
        self.pinch_zoom_accum += delta;
        let steps = (self.pinch_zoom_accum / PINCH_ZOOM_STEP).trunc() as i32;
        if steps == 0 {
            return false;
        }
        self.pinch_zoom_accum -= f64::from(steps) * PINCH_ZOOM_STEP;
        self.zoom_editor_font(steps)
    }

    fn redraw(&mut self) -> Result<()> {
        self.sync_math_annotations();
        let diff_left_sel = self.tools.diff.pane_selection(DiffPane::Left);
        let diff_right_sel = self.tools.diff.pane_selection(DiffPane::Right);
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
        let view = AppView::from_config(&self.session.model, &self.session.config)?
            .with_global_hotkey(&self.hotkey_display, self.hotkey_status.as_deref())
            .with_math_annotations(&self.math_cache)
            .with_diff(
                &self.tools.diff.result,
                self.tools.diff.options,
                self.tools.diff.active_hunk,
                self.tools.diff.manual_language,
                self.tools.diff.left_label.as_deref(),
                self.tools.diff.right_label.as_deref(),
                diff_left_sel,
                diff_right_sel,
            )
            .with_diff_images(
                self.tools.diff.left_image.as_ref(),
                self.tools.diff.right_image.as_ref(),
                self.tools.diff.image_diff.as_ref(),
            )
            .with_diff_folder(
                self.tools.diff.folder_diff.as_ref(),
                self.tools.diff.folder_drilldown_active,
            )
            .with_text_tool(
                self.tools.text.view(),
                &self.tools.text.input_editor,
                &self.tools.text.result.output_lines,
            )
            .with_codec_tool(
                self.tools.codec.view(),
                &self.tools.codec.input_editor,
                &self.tools.codec.result.output_lines,
            )
            .with_time_tool(
                self.tools.time.view(),
                &self.tools.time.input_editor,
                &self.tools.time.result.output_lines,
            )
            .with_jwt_tool(
                self.tools.jwt.view(),
                &self.tools.jwt.input_editor,
                &self.tools.jwt.result.output_lines,
            )
            .with_url_tool(
                self.tools.url.view(),
                &self.tools.url.input_editor,
                &self.tools.url.result.output_lines,
            )
            .with_regex_tool(
                self.tools.regex.view(),
                &self.tools.regex.input_editor,
                &self.tools.regex.result.output_lines,
            )
            .with_json_tool(
                self.tools.json.view(),
                &self.tools.json.input_editor,
                &self.tools.json.output_lines,
            )
            .with_update_view(Self::build_update_view(
                &self.update_state,
                self.session.config.skipped_update_version.as_deref(),
                self.update_modal_open,
                self.update_modal_mode,
                &self.update_status_message,
                &self.update_notes_lines,
            ));
        let drawn = self.shell.draw(renderer, &view, &status);
        if !drawn {
            self.request_redraw();
        }
        if self.shell.editor_focused
            || self.shell.search_focused
            || self.shell.language_menu_is_open()
            || self.shell.settings_search_focused()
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
    pub(in crate::app) fn handle_dropped_file(&mut self, path: &std::path::Path) {
        self.shell.diff_drop_hover = false;
        self.shell.sidebar_view = SidebarView::Tools;
        self.shell.active_tool = wisp_ui::ToolKind::Diff;
        self.shell.editor_focused = false;
        self.shell.search_focused = false;

        let now = Instant::now();
        let pane = if let Some((prev_at, prev_pane)) = self.last_file_drop {
            if now.duration_since(prev_at) <= Duration::from_millis(450) {
                match prev_pane {
                    DiffPane::Left => DiffPane::Right,
                    DiffPane::Right => DiffPane::Left,
                }
            } else {
                self.pick_drop_diff_pane()
            }
        } else {
            self.pick_drop_diff_pane()
        };
        self.last_file_drop = Some((now, pane));

        let wake: Option<Box<dyn Fn() + Send>> = self.event_proxy.clone().map(|proxy| {
            Box::new(move || {
                let _ = proxy.send_event(AppEvent::DiffBackgroundReady);
            }) as Box<dyn Fn() + Send>
        });
        match self.tools.diff.load_dropped_path(pane, path, wake) {
            Ok(_) => {
                self.shell.diff_focused_pane = pane;
                self.shell.tool_scroll_y = 0.0;
                self.shell.tool_scroll_x = 0.0;
                self.action_error = None;
                self.reset_caret();
            }
            Err(err) => {
                self.action_error = Some(err);
            }
        }
        self.request_redraw();
    }

    fn pick_drop_diff_pane(&self) -> DiffPane {
        if let Some((px, _)) = self.pointer {
            if let Some(renderer) = self.renderer.as_ref() {
                let (w, h) = renderer.logical_size();
                let layout = self.shell.layout(w, h);
                let vp = layout.editor_viewport;
                if vp.w > 0.0 && px >= vp.x {
                    let split_x = vp.x + vp.w * self.shell.diff_split_ratio.clamp(0.2, 0.8);
                    return if px < split_x {
                        DiffPane::Left
                    } else {
                        DiffPane::Right
                    };
                }
            }
        }
        if self.tools.diff.left_editor.get_content().is_empty() {
            DiffPane::Left
        } else {
            DiffPane::Right
        }
    }

    pub(super) fn maybe_auto_check_updates(&mut self) {
        if !self.session.config.auto_check_updates {
            return;
        }
        let now = updater::now_epoch_secs();
        if let Some(last) = self.session.config.last_update_check_epoch {
            if now.saturating_sub(last) < AUTO_CHECK_INTERVAL_SECS {
                return;
            }
        }
        self.session.record_update_check(now);
        self.start_update_check(false);
    }

    pub(super) fn start_update_check(&mut self, open_modal: bool) {
        if open_modal {
            self.shell.dismiss_overlays();
            self.update_modal_open = true;
            self.update_modal_mode = UpdateModalMode::Updates;
            self.shell.update_scroll_y = 0.0;
        }
        if matches!(
            self.update_state,
            UpdateState::Checking | UpdateState::Downloading { .. } | UpdateState::Verifying { .. }
        ) {
            return;
        }
        self.update_state = UpdateState::Checking;
        self.refresh_update_display();
        if let Some(worker) = &self.updater {
            worker.request_check();
        }
    }

    pub(super) fn open_whats_new_modal(&mut self) {
        self.shell.dismiss_overlays();
        self.update_modal_open = true;
        self.update_modal_mode = UpdateModalMode::WhatsNew;
        self.shell.update_scroll_y = 0.0;
        self.update_notes_lines =
            updater::format_release_notes_lines(&updater::current_version_release_notes());
        self.update_status_message = format!("当前版本 Wisp v{CURRENT_VERSION} 的更新内容：");
    }

    pub(super) fn close_update_modal(&mut self) {
        self.update_modal_open = false;
        self.shell.update_scroll_y = 0.0;
    }

    pub(super) fn apply_update_action(&mut self, action: UpdateAction) -> Result<()> {
        match action {
            UpdateAction::OpenUpdates => {
                self.shell.dismiss_overlays();
                self.update_modal_open = true;
                self.update_modal_mode = UpdateModalMode::Updates;
                self.shell.update_scroll_y = 0.0;
                if matches!(
                    self.update_state,
                    UpdateState::Idle | UpdateState::Error { .. }
                ) {
                    self.start_update_check(true);
                } else {
                    self.refresh_update_display();
                }
            }
            UpdateAction::OpenWhatsNew => {
                self.open_whats_new_modal();
            }
            UpdateAction::CloseModal => {
                self.close_update_modal();
            }
            UpdateAction::CheckNow => {
                self.start_update_check(true);
            }
            UpdateAction::DownloadAndInstall => {
                if let UpdateState::Available(release) = self.update_state.clone() {
                    let total = release.asset.as_ref().and_then(|a| a.size);
                    self.update_state = UpdateState::Downloading {
                        release: release.clone(),
                        downloaded_bytes: 0,
                        total_bytes: total,
                    };
                    self.refresh_update_display();
                    if let Some(worker) = &self.updater {
                        worker.request_download_and_install(release);
                    }
                }
            }
            UpdateAction::CancelDownload => {
                if let Some(worker) = &self.updater {
                    worker.cancel_active();
                }
                if let UpdateState::Downloading { release, .. } = self.update_state.clone() {
                    self.update_state = UpdateState::Available(release);
                    self.refresh_update_display();
                }
            }
            UpdateAction::RestartToApply => {
                if let UpdateState::ReadyToRestart { restart_target, .. } = &self.update_state {
                    self.pending_restart_target = Some(restart_target.clone());
                    self.quit_requested = true;
                }
            }
            UpdateAction::OpenReleasePage => {
                let url = match &self.update_state {
                    UpdateState::Available(r)
                    | UpdateState::Downloading { release: r, .. }
                    | UpdateState::Verifying { release: r } => r.release_url.as_str(),
                    UpdateState::ManualInstallReady { release_url, .. } => release_url.as_str(),
                    UpdateState::Error { fallback_url, .. } => fallback_url.as_str(),
                    _ => RELEASES_PAGE_URL,
                };
                if let Err(err) = updater::open_external(url) {
                    self.action_error = Some(concise_error(&err));
                }
            }
            UpdateAction::OpenDownloadedArchive => {
                if let UpdateState::ManualInstallReady { archive_path, .. } = &self.update_state {
                    let dir = archive_path
                        .parent()
                        .unwrap_or(archive_path.as_path())
                        .to_string_lossy()
                        .into_owned();
                    if let Err(err) = updater::open_external(&dir) {
                        self.action_error = Some(concise_error(&err));
                    }
                }
            }
            UpdateAction::SkipVersion => {
                if let UpdateState::Available(release) = &self.update_state {
                    let ver = release.version.clone();
                    self.session.skip_update_version(&ver);
                }
                self.close_update_modal();
            }
        }
        Ok(())
    }

    pub(super) fn drain_update_events(&mut self) {
        let Some(worker) = &self.updater else {
            return;
        };
        let events = worker.drain_events();
        if events.is_empty() {
            return;
        }
        for event in events {
            match event {
                UpdateEvent::CheckFinished(Ok(Some(release))) => {
                    self.session.record_update_check(updater::now_epoch_secs());
                    self.update_state = UpdateState::Available(release);
                }
                UpdateEvent::CheckFinished(Ok(None)) => {
                    self.session.record_update_check(updater::now_epoch_secs());
                    self.update_state = UpdateState::UpToDate;
                }
                UpdateEvent::CheckFinished(Err(msg)) => {
                    self.update_state = UpdateState::Error {
                        message: msg,
                        fallback_url: RELEASES_PAGE_URL.to_owned(),
                    };
                }
                UpdateEvent::DownloadProgress {
                    downloaded_bytes,
                    total_bytes,
                } => {
                    if let UpdateState::Downloading {
                        downloaded_bytes: ref mut d,
                        total_bytes: ref mut t,
                        ..
                    } = self.update_state
                    {
                        *d = downloaded_bytes;
                        if total_bytes.is_some() {
                            *t = total_bytes;
                        }
                    }
                }
                UpdateEvent::Verifying => {
                    if let UpdateState::Downloading { release, .. } = self.update_state.clone() {
                        self.update_state = UpdateState::Verifying { release };
                    }
                }
                UpdateEvent::InstallFinished(Ok(InstallOutcome::ReadyToRestart {
                    version,
                    restart_target,
                })) => {
                    let notes = match &self.update_state {
                        UpdateState::Downloading { release, .. }
                        | UpdateState::Verifying { release } => release.notes.clone(),
                        _ => String::new(),
                    };
                    self.update_state = UpdateState::ReadyToRestart {
                        version,
                        restart_target,
                        notes,
                    };
                }
                UpdateEvent::InstallFinished(Ok(InstallOutcome::ManualRequired {
                    archive_path,
                    reason,
                })) => {
                    let (version, release_url, notes) = match &self.update_state {
                        UpdateState::Downloading { release, .. }
                        | UpdateState::Verifying { release } => (
                            release.version.clone(),
                            release.release_url.clone(),
                            release.notes.clone(),
                        ),
                        _ => (
                            CURRENT_VERSION.to_owned(),
                            RELEASES_PAGE_URL.to_owned(),
                            String::new(),
                        ),
                    };
                    self.update_state = UpdateState::ManualInstallReady {
                        version,
                        archive_path,
                        reason,
                        release_url,
                        notes,
                    };
                }
                UpdateEvent::InstallFinished(Err(msg)) => {
                    let fallback_url = match &self.update_state {
                        UpdateState::Downloading { release, .. }
                        | UpdateState::Verifying { release } => release.release_url.clone(),
                        _ => RELEASES_PAGE_URL.to_owned(),
                    };
                    self.update_state = UpdateState::Error {
                        message: msg,
                        fallback_url,
                    };
                }
            }
        }
        self.refresh_update_display();
        self.request_redraw();
    }

    pub(super) fn refresh_update_display(&mut self) {
        if self.update_modal_mode == UpdateModalMode::WhatsNew {
            self.update_notes_lines =
                updater::format_release_notes_lines(&updater::current_version_release_notes());
            self.update_status_message = format!("当前版本 Wisp v{CURRENT_VERSION} 的更新内容：");
            return;
        }
        match &self.update_state {
            UpdateState::Idle => {
                self.update_status_message = format!("当前版本 Wisp v{CURRENT_VERSION}");
                self.update_notes_lines.clear();
            }
            UpdateState::Checking => {
                self.update_status_message = "正在连接 GitHub Releases 检查更新…".to_owned();
                self.update_notes_lines.clear();
            }
            UpdateState::UpToDate => {
                self.update_status_message = format!("当前已是最新版本（v{CURRENT_VERSION}）");
                self.update_notes_lines =
                    updater::format_release_notes_lines(&updater::current_version_release_notes());
            }
            UpdateState::Available(release) => {
                self.update_status_message = format!(
                    "发现新版本 v{}（当前 v{}）",
                    release.version, CURRENT_VERSION
                );
                self.update_notes_lines = updater::format_release_notes_lines(&release.notes);
            }
            UpdateState::Downloading {
                release,
                downloaded_bytes,
                total_bytes,
            } => {
                let progress = match total_bytes.filter(|&t| t > 0) {
                    Some(total) => {
                        let pct = ((*downloaded_bytes as f64 / total as f64) * 100.0).min(100.0);
                        format!(
                            "正在下载 v{}… {:.0}%（{:.1} / {:.1} MB）",
                            release.version,
                            pct,
                            *downloaded_bytes as f64 / (1024.0 * 1024.0),
                            total as f64 / (1024.0 * 1024.0)
                        )
                    }
                    None => format!(
                        "正在下载 v{}… {:.1} MB",
                        release.version,
                        *downloaded_bytes as f64 / (1024.0 * 1024.0)
                    ),
                };
                self.update_status_message = progress;
                self.update_notes_lines = updater::format_release_notes_lines(&release.notes);
            }
            UpdateState::Verifying { release } => {
                self.update_status_message =
                    format!("正在校验 SHA-256 并安装 v{}…", release.version);
                self.update_notes_lines = updater::format_release_notes_lines(&release.notes);
            }
            UpdateState::ReadyToRestart { version, notes, .. } => {
                self.update_status_message = format!("Wisp v{version} 已安装完成，重启即可生效");
                self.update_notes_lines = updater::format_release_notes_lines(notes);
            }
            UpdateState::ManualInstallReady {
                version,
                reason,
                notes,
                ..
            } => {
                self.update_status_message = format!("v{version}：{reason}");
                self.update_notes_lines = updater::format_release_notes_lines(notes);
            }
            UpdateState::Error { message, .. } => {
                self.update_status_message = format!("更新检查或安装失败：{message}");
            }
        }
    }

    #[cfg(test)]
    pub(super) fn update_view(&self) -> UpdateView<'_> {
        Self::build_update_view(
            &self.update_state,
            self.session.config.skipped_update_version.as_deref(),
            self.update_modal_open,
            self.update_modal_mode,
            &self.update_status_message,
            &self.update_notes_lines,
        )
    }

    fn build_update_view<'a>(
        update_state: &'a UpdateState,
        skipped_version: Option<&str>,
        modal_open: bool,
        modal_mode: UpdateModalMode,
        status_message: &'a str,
        notes_lines: &'a [String],
    ) -> UpdateView<'a> {
        let (status, latest_version, downloaded_bytes, total_bytes, can_download) =
            match update_state {
                UpdateState::Idle => (UpdateStatusKind::Idle, None, 0, None, false),
                UpdateState::Checking => (UpdateStatusKind::Checking, None, 0, None, false),
                UpdateState::UpToDate => (UpdateStatusKind::UpToDate, None, 0, None, false),
                UpdateState::Available(r) => (
                    UpdateStatusKind::Available,
                    Some(r.version.as_str()),
                    0,
                    r.asset.as_ref().and_then(|a| a.size),
                    r.asset.is_some(),
                ),
                UpdateState::Downloading {
                    release,
                    downloaded_bytes,
                    total_bytes,
                } => (
                    UpdateStatusKind::Downloading,
                    Some(release.version.as_str()),
                    *downloaded_bytes,
                    *total_bytes,
                    false,
                ),
                UpdateState::Verifying { release } => (
                    UpdateStatusKind::Verifying,
                    Some(release.version.as_str()),
                    0,
                    None,
                    false,
                ),
                UpdateState::ReadyToRestart { version, .. } => (
                    UpdateStatusKind::ReadyToRestart,
                    Some(version.as_str()),
                    0,
                    None,
                    false,
                ),
                UpdateState::ManualInstallReady { version, .. } => (
                    UpdateStatusKind::ManualInstallReady,
                    Some(version.as_str()),
                    0,
                    None,
                    false,
                ),
                UpdateState::Error { .. } => (UpdateStatusKind::Error, None, 0, None, false),
            };
        let show_status_badge = match update_state {
            UpdateState::ReadyToRestart { .. } => true,
            UpdateState::Available(r) => skipped_version != Some(r.version.as_str()),
            _ => false,
        };
        UpdateView {
            modal_open,
            modal_mode,
            current_version: CURRENT_VERSION,
            status,
            latest_version,
            status_message,
            notes_lines,
            downloaded_bytes,
            total_bytes,
            can_download,
            show_status_badge,
        }
    }
}

impl ApplicationHandler<AppEvent> for WispApp {
    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: AppEvent) {
        match event {
            AppEvent::FontsLoaded => self.request_redraw(),
            AppEvent::DiffBackgroundReady => {
                if self.tools.diff.poll_background() {
                    self.request_redraw();
                }
            }
            AppEvent::UpdateEvent => self.drain_update_events(),
            AppEvent::FormatComplete => {
                if let Err(error) = self.finish_format() {
                    tracing::error!(%error, "Background formatting failed");
                    self.active_format_request = None;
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
            AppEvent::DirectImeInsert => {
                if let Some(text) = wisp_ui::take_pending_direct_ime_insert() {
                    if let Err(error) = self.handle_ime_commit(text) {
                        tracing::error!(%error, "Direct IME insert failed");
                        self.action_error = Some(concise_error(&error));
                    }
                    self.request_redraw();
                }
            }
            AppEvent::Tray(action) => self.handle_tray_action(event_loop, action),
        }
    }

    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        wisp_ui::set_dock_icon_visible(self.session.config.show_dock_icon);
        wisp_ui::set_app_icon_style(wisp_ui::AppIconStyle::from_id(
            &self.session.config.app_icon,
        ));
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
        if let Some(proxy) = self.event_proxy.clone() {
            wisp_ui::set_direct_ime_insert_notifier(move || {
                let _ = proxy.send_event(AppEvent::DirectImeInsert);
            });
        }
        window.set_always_on_top(self.session.config.always_on_top);
        if let Some(os_theme) = window.inner().theme() {
            self.system_dark = matches!(os_theme, winit::window::Theme::Dark);
            self.apply_resolved_theme(false);
        }
        window.set_theme(self.shell.theme);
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
        if self.start_hidden {
            self.start_hidden = false;
            self.window_visible = false;
            if let Some(window) = self.window.as_ref() {
                window.set_visible(false);
            }
            tracing::info!("Wisp started silently in background (--hidden); ready for hotkey/tray");
        } else {
            self.show_window();
            tracing::info!("Native Wisp window and WinC renderer are ready");
        }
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
            WindowEvent::ThemeChanged(os_theme) => {
                self.set_system_dark(matches!(os_theme, winit::window::Theme::Dark));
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
                if !shortcuts::primary_pressed(self.modifiers) {
                    self.wheel_zoom_accum = 0.0;
                }
                Ok(())
            }
            WindowEvent::KeyboardInput { event, .. } => {
                let result = self.handle_key(event);
                self.request_redraw();
                result
            }
            WindowEvent::Ime(Ime::Preedit(text, cursor)) => {
                if !self.update_modal_open
                    && (self.shell.settings_search_focused()
                        || self.shell.language_menu_is_open()
                        || (!self.shell.settings_is_open()
                            && (self.shell.editor_focused
                                || self.shell.search_focused
                                || self.shell.is_renaming_document()
                                || self.shell.find_is_focused()
                                || self.shell.todo_input_is_active()
                                || self.shell.sidebar_view == SidebarView::Tools)))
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
                    let diff_drag_changed = self.update_diff_drag(x, y);
                    self.sync_cursor_icon(x, y);
                    match drag_result {
                        Ok(drag_changed) => {
                            if hover_changed
                                || self.sidebar_dragging
                                || drag_changed
                                || diff_drag_changed
                            {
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
                self.diff_drag = None;
                self.drag_scrolled_at = None;
                let mut result = Ok(());
                if !self.shell.settings_is_open() {
                    if let Some((x, y)) = self.pointer {
                        let in_text_diff = self.shell.sidebar_view == SidebarView::Tools
                            && self.shell.active_tool == wisp_ui::ToolKind::Diff
                            && (self.tools.diff.folder_diff.is_none()
                                || self.tools.diff.folder_drilldown_active)
                            && self.tools.diff.left_image.is_none()
                            && self.tools.diff.right_image.is_none();
                        if in_text_diff {
                            if let Some(pane) = self.shell.diff_pane_at(x, y) {
                                self.cancel_ime_composition();
                                if let Some((_, line, column)) =
                                    self.shell.diff_position_at(x, y, Some(pane))
                                {
                                    let keep_selection = self.shell.diff_focused_pane == pane
                                        && !self.tools.diff.editor(pane).selection.is_cursor();
                                    if !keep_selection {
                                        self.tools
                                            .diff
                                            .editor_mut(pane)
                                            .move_cursor_to((line, column));
                                    }
                                }
                                self.shell.open_diff_context_menu(pane, x, y);
                                self.request_redraw();
                            }
                        } else if self.session.model.has_open_documents() {
                            if let Some(document_index) = self.shell.tab_slot_document_at(x, y) {
                                self.cancel_ime_composition();
                                self.shell.open_tab_context_menu(document_index, x, y);
                                self.request_redraw();
                            } else if self.shell.sidebar_view != SidebarView::Tools
                                && self.shell.editor_viewport_rect().contains(x, y)
                            {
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
                                        result =
                                            self.session.model.select_block(block_index).and_then(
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
                        self.diff_drag = None;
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
                match self.handle_mouse_wheel_event(delta, scale) {
                    Ok(true) => {
                        self.request_redraw();
                        Ok(())
                    }
                    Ok(false) => Ok(()),
                    Err(err) => Err(err),
                }
            }
            WindowEvent::PinchGesture { delta, phase, .. } => {
                if self.handle_pinch_gesture_event(delta, phase) {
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
            WindowEvent::HoveredFile(_) => {
                if !self.shell.diff_drop_hover {
                    self.shell.diff_drop_hover = true;
                    self.request_redraw();
                }
                Ok(())
            }
            WindowEvent::HoveredFileCancelled => {
                if self.shell.diff_drop_hover {
                    self.shell.diff_drop_hover = false;
                    self.request_redraw();
                }
                Ok(())
            }
            WindowEvent::DroppedFile(path) => {
                self.handle_dropped_file(&path);
                Ok(())
            }
            _ => Ok(()),
        };

        if let Err(error) = result {
            // Stale hit regions or another recoverable controller error must not close the
            // window and discard unsaved edits. Surface it and keep the event loop alive.
            tracing::error!(%error, "Wisp interaction failed");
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
        if now >= save_due {
            self.session
                .sync_session_state(self.shell.collapsed_block_ids());
        }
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
            || (self.shell.sidebar_view == SidebarView::Tools && !self.shell.settings_is_open());
        if self.session.config.caret_blink {
            if self.window_focused && !self.occluded && caret_active && now >= self.next_caret_blink
            {
                self.shell.caret_visible = !self.shell.caret_visible;
                self.next_caret_blink = now + CARET_BLINK;
                self.request_redraw();
            }
        } else if !self.shell.caret_visible {
            self.shell.caret_visible = true;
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
        if self.diff_drag.is_some() {
            if let Some((x, y)) = self.pointer {
                if self.drag_scrolled_at.is_some() && self.update_diff_drag(x, y) {
                    self.request_redraw();
                }
            }
        }

        if self.shell.has_active_animations() {
            let dt = self
                .last_animation_tick
                .map_or(1.0 / 60.0, |prev| {
                    now.saturating_duration_since(prev).as_secs_f32()
                })
                .min(0.05);
            self.last_animation_tick = Some(now);
            if self.shell.step_animations(dt) {
                self.request_redraw();
            }
        } else {
            self.last_animation_tick = None;
        }

        if self.shell.expire_undo_banner(now) {
            self.request_redraw();
        }
        if self.shell.expire_markdown_copy_feedback(now) {
            self.request_redraw();
        }

        let mut wake_at = None;
        if let Some(deadline) = self.shell.undo_banner_deadline() {
            wake_at = Some(deadline);
        }
        if let Some(deadline) = self.shell.markdown_copy_feedback_deadline() {
            wake_at = Some(match wake_at {
                Some(current) => current.min(deadline),
                None => deadline,
            });
        }
        if self.shell.has_active_animations() {
            let deadline = now + Duration::from_millis(16);
            wake_at = Some(match wake_at {
                Some(current) => current.min(deadline),
                None => deadline,
            });
        }
        if (self.editor_drag.is_some() || self.diff_drag.is_some())
            && self.drag_scrolled_at.is_some()
        {
            let deadline = now + DRAG_SCROLL_FRAME;
            wake_at = Some(match wake_at {
                Some(current) => current.min(deadline),
                None => deadline,
            });
        }
        if self.session.needs_save() && !self.worker.is_busy() {
            let deadline = self.last_save_attempt + save_interval;
            wake_at = Some(match wake_at {
                Some(current) => current.min(deadline),
                None => deadline,
            });
        }
        if self.session.config.caret_blink && self.window_focused && !self.occluded && caret_active
        {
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

#[cfg(test)]
fn theme_from_config(theme: &str) -> ThemeMode {
    ThemeMode::from_id(theme)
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
