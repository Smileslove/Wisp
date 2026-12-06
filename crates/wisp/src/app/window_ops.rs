//! Window lifecycle, focus/blur hiding, tray/hotkey wiring, persistence flushing,
//! and shell-level toggles.

use super::{
    concise_error, AppEvent, WispApp, BLUR_HIDE_GRACE, CARET_BLINK, LANGUAGE_DETECT_DELAY,
};
use crate::platform::hotkey;
use crate::platform::tray::TrayAction;
use anyhow::{Context, Result};
use arboard::Clipboard;
use std::time::Instant;
use winit::event_loop::ActiveEventLoop;
use wisp_ui::{AppearanceMode, ThemeMode, UiAction};

impl WispApp {
    pub(super) fn request_redraw(&self) {
        if let Some(window) = &self.window {
            window.inner().request_redraw();
        }
    }

    pub(super) fn set_hotkey_suspended(&self, suspended: bool) {
        if let Some(controller) = &self.hotkey {
            controller.set_suspended(suspended);
        } else if let Some(dispatch) = &self.hotkey_dispatch {
            dispatch.set_suspended(suspended);
        }
    }

    pub(super) fn update_global_hotkey(&mut self, spec: &str) -> bool {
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

    pub(super) fn show_window(&mut self) {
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

    pub(super) fn hide_window(&mut self) {
        self.hide_window_inner(true);
    }

    pub(super) fn hide_window_on_blur(&mut self) {
        self.hide_window_inner(false);
    }

    pub(super) fn hide_window_inner(&mut self, deactivate_app: bool) {
        self.cancel_ime_composition();
        self.sidebar_dragging = false;
        self.editor_drag = None;
        self.drag_scrolled_at = None;
        if let Err(error) = self.save_now() {
            tracing::error!(%error, "Background save failed while hiding Wisp");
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

    pub(super) fn handle_window_focus_change(&mut self, focused: bool) {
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

    pub(super) fn toggle_window(&mut self) {
        if self.window_visible && self.window_focused {
            self.hide_window();
        } else {
            self.show_window();
        }
    }

    pub(super) fn begin_quit(&mut self, event_loop: &ActiveEventLoop) {
        self.closing = true;
        self.format_worker.cancel();
        self.active_format_request = None;
        match self.save_now() {
            Ok(()) => {
                if !self.worker.is_busy() && !self.session.needs_save() {
                    event_loop.exit();
                }
            }
            Err(error) => {
                self.closing = false;
                // A failed save deliberately prevents exit and retains dirty state.
                tracing::error!(%error, "Could not save notes; keeping Wisp open");
                self.request_redraw();
            }
        }
    }

    pub(super) fn handle_tray_action(&mut self, event_loop: &ActiveEventLoop, action: TrayAction) {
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

    pub(super) fn prepare_font_catalog(&mut self) -> Result<()> {
        if self.font_catalog_started || wisp_ui::font_catalog().is_some() {
            return Ok(());
        }
        let Some(proxy) = self.event_proxy.clone() else {
            // Offscreen callers can load the catalog explicitly without an event loop.
            return Ok(());
        };
        std::thread::Builder::new()
            .name("wisp-font-catalog".to_owned())
            .spawn(move || {
                wisp_ui::load_font_catalog();
                let _ = proxy.send_event(AppEvent::FontsLoaded);
            })
            .context("failed to start the system font catalog reader")?;
        self.font_catalog_started = true;
        Ok(())
    }

    pub(super) fn reset_caret(&mut self) {
        self.shell.caret_visible = true;
        if self.shell.editor_focused && !self.shell.settings_is_open() {
            self.shell.request_reveal_caret();
        }
        self.next_caret_blink = Instant::now() + CARET_BLINK;
    }

    pub(super) fn cancel_ime_composition(&mut self) {
        self.shell.clear_preedit();
        if let Some(window) = &self.window {
            // Reset the platform IME so a composition started in one block cannot be
            // committed into a newly selected block.
            window.inner().set_ime_allowed(false);
            window.inner().set_ime_allowed(true);
        }
    }

    pub(super) fn save_now(&mut self) -> Result<()> {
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

    pub(super) fn finish_save(&mut self, event_loop: &ActiveEventLoop) -> Result<()> {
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

    pub(super) fn toggle_sidebar(&mut self) {
        if self.shell.sidebar_visible && self.shell.search_focused {
            self.cancel_ime_composition();
            self.shell.search_focused = false;
            self.shell.editor_focused = self.session.model.has_open_documents();
        }
        self.shell.sidebar_visible = !self.shell.sidebar_visible;
        self.session.set_sidebar_visible(self.shell.sidebar_visible);
    }

    pub(super) fn toggle_theme(&mut self) {
        self.shell.appearance_mode = if self.shell.theme.is_dark() {
            AppearanceMode::Light
        } else {
            AppearanceMode::Dark
        };
        self.apply_resolved_theme(true);
    }

    pub(super) fn set_appearance_mode(&mut self, mode: AppearanceMode) {
        self.shell.appearance_mode = mode;
        self.apply_resolved_theme(true);
    }

    pub(super) fn set_theme(&mut self, theme: ThemeMode) {
        if theme.is_dark() {
            self.shell.dark_theme = theme;
            if !self.shell.theme.is_dark() {
                self.shell.appearance_mode = AppearanceMode::Dark;
            }
        } else {
            self.shell.light_theme = theme;
            if self.shell.theme.is_dark() {
                self.shell.appearance_mode = AppearanceMode::Light;
            }
        }
        self.apply_resolved_theme(true);
    }

    pub(super) fn set_system_dark(&mut self, system_dark: bool) {
        if self.system_dark == system_dark {
            return;
        }
        self.system_dark = system_dark;
        if self.shell.appearance_mode == AppearanceMode::System {
            self.apply_resolved_theme(false);
            self.request_redraw();
        }
    }

    pub(super) fn apply_resolved_theme(&mut self, persist: bool) {
        let resolved = self.shell.appearance_mode.resolve(
            self.system_dark,
            self.shell.light_theme,
            self.shell.dark_theme,
        );
        self.shell.theme = resolved;
        if persist {
            self.session.set_appearance(
                self.shell.appearance_mode.id(),
                self.shell.light_theme.id(),
                self.shell.dark_theme.id(),
                resolved.id(),
            );
        }
        if let Some(renderer) = self.renderer.as_mut() {
            renderer.set_theme(self.shell.theme);
        }
    }

    pub(super) fn normalize_restored_focus(&mut self) {
        if !self.shell.settings_is_open() {
            if !self.shell.sidebar_visible && self.shell.search_focused {
                self.shell.search_focused = false;
                self.shell.editor_focused = self.session.model.has_open_documents();
            }
            self.shell.editor_focused &= self.session.model.has_open_documents();
        }
    }

    pub(super) fn update_language_detection_schedule(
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

    pub(super) fn clipboard_mut(&mut self) -> Result<&mut Clipboard> {
        if self.clipboard.is_none() {
            self.clipboard = Some(Clipboard::new().context("clipboard is unavailable")?);
        }
        self.clipboard
            .as_mut()
            .context("clipboard initialization did not produce a handle")
    }
}
