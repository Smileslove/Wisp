//! Persistent configuration, storage, and background atomic save coordination.

use super::{AppModel, IndentStyle, DEFAULT_WINDOW_SIZE};
use crate::save::{PendingSave, SaveCompletion, SaveToken};
use anyhow::{Context, Result};
use std::path::{Path, PathBuf};
use std::time::Duration;
use wisp_core::{Config, Error as CoreError, Storage};

/// Persistent configuration, storage, and application model.
pub struct PersistentSession {
    storage: Storage,
    config_path: PathBuf,
    /// User configuration loaded from the selected data directory.
    pub config: Config,
    /// In-memory workspace and per-block editor states.
    pub model: AppModel,
    config_revision: u64,
    saved_config_revision: u64,
}

impl PersistentSession {
    /// Load from an explicit directory, or Wisp's default directory when `None`.
    ///
    /// A missing config is a first run. Any other config or workspace error is returned;
    /// the caller must not replace unreadable user data with a fresh workspace.
    pub fn load(data_dir: Option<&Path>) -> Result<Self> {
        let storage = match data_dir {
            Some(path) => Storage::new(path).context("failed to initialize the data directory")?,
            None => {
                Storage::default().context("failed to initialize the default data directory")?
            }
        };
        let config_path = storage.base_path().join("config.toml");
        let (mut config, config_missing) = match Config::load_from_file(&config_path) {
            Ok(config) => (config, false),
            Err(CoreError::Io(error)) if error.kind() == std::io::ErrorKind::NotFound => {
                let mut config = Config::default();
                config.set_window_size(DEFAULT_WINDOW_SIZE.0, DEFAULT_WINDOW_SIZE.1);
                (config, true)
            }
            Err(error) => {
                return Err(error).with_context(|| {
                    format!("failed to load configuration at {}", config_path.display())
                });
            }
        };

        let (mut model, new_workspace) = match config.last_workspace_id.as_deref() {
            Some(id) => {
                let workspace = storage.load_workspace(id).with_context(|| {
                    format!(
                        "failed to load configured workspace {id}; existing data was not changed"
                    )
                })?;
                (AppModel::from_workspace(workspace)?, false)
            }
            None => (AppModel::empty()?, true),
        };
        if !new_workspace {
            model.restore_open_document_ids(&config.open_tab_ids);
            model.restore_cursor_position(config.last_cursor_line, config.last_cursor_column);
        }

        // Do not persist here. Merely diagnosing bad data must be non-destructive.
        let invalid_indent = ![0, 2, 4, 8].contains(&config.indent_spaces);
        if invalid_indent {
            config.indent_spaces = 4;
        }
        if config.window_width == 0 || config.window_height == 0 {
            config.set_window_size(DEFAULT_WINDOW_SIZE.0, DEFAULT_WINDOW_SIZE.1);
        }
        Ok(Self {
            storage,
            config_path,
            config,
            model,
            config_revision: u64::from(config_missing || new_workspace || invalid_indent),
            saved_config_revision: 0,
        })
    }

    /// The selected data directory.
    pub fn base_path(&self) -> &Path {
        self.storage.base_path()
    }

    /// Whether a successful save is still required.
    pub fn needs_save(&self) -> bool {
        self.config_revision != self.saved_config_revision || self.model.is_dirty()
    }

    /// Capture only changed block bodies and small metadata for a background save.
    /// The returned token is acknowledged only after every requested file succeeds.
    pub fn prepare_save(&mut self) -> Result<Option<PendingSave>> {
        self.model.sync_active_block()?;
        if !self.needs_save() {
            return Ok(None);
        }
        if self.config.last_workspace_id.as_deref() != Some(&self.model.workspace.id) {
            self.config
                .set_last_workspace(self.model.workspace.id.clone());
            self.config_revision += 1;
        }
        let workspace = if self.model.is_dirty() {
            let ids = self.model.dirty_blocks.keys().cloned().collect();
            Some(
                self.storage
                    .prepare_save_with_removals(
                        &self.model.workspace,
                        &ids,
                        &self.model.removed_block_ids,
                    )
                    .context("failed to prepare workspace save")?,
            )
        } else {
            None
        };
        let config = (self.config_revision != self.saved_config_revision)
            .then(|| (self.config.clone(), self.config_path.clone()));
        Ok(Some(PendingSave {
            storage: self.storage.clone(),
            workspace,
            config,
            token: SaveToken {
                model_revision: self.model.revision,
                config_revision: self.config_revision,
                block_revisions: self.model.dirty_blocks.clone(),
                document_revisions: self.model.dirty_documents.clone(),
                removed_block_ids: self.model.removed_block_ids.clone(),
            },
        }))
    }

    /// Accept completion without clearing edits made after the snapshot was captured.
    pub fn complete_save(&mut self, completion: &SaveCompletion) -> Result<()> {
        match &completion.result {
            Ok(_) => {
                self.model.acknowledge_save(&completion.token);
                self.saved_config_revision = self
                    .saved_config_revision
                    .max(completion.token.config_revision);
                Ok(())
            }
            Err(error) => anyhow::bail!("{error}"),
        }
    }

    /// Synchronously save when no background writer is active (CLI/tests/final shutdown).
    pub fn save(&mut self) -> Result<bool> {
        let Some(pending) = self.prepare_save()? else {
            return Ok(false);
        };
        let completion = pending.write();
        self.complete_save(&completion)?;
        Ok(true)
    }

    /// Persist the application-wide insertion/display indentation preference.
    pub fn set_indent(&mut self, indent: IndentStyle) {
        let spaces = match indent {
            IndentStyle::Tabs => 0,
            IndentStyle::Spaces(width) => {
                if [2, 4, 8].contains(&width) {
                    width
                } else {
                    4
                }
            }
        };
        if self.config.indent_spaces != spaces {
            self.config.indent_spaces = spaces;
            self.config_revision += 1;
        }
    }

    /// Store the active theme name for the next launch.
    pub fn set_theme(&mut self, theme: &str) {
        if self.config.theme != theme {
            self.config.set_theme(theme);
            self.config_revision += 1;
        }
    }

    /// Store the appearance mode and preferred/effective theme ids for the next launch.
    pub fn set_appearance(
        &mut self,
        mode: &str,
        light_theme: &str,
        dark_theme: &str,
        effective_theme: &str,
    ) {
        let mut changed = false;
        if self.config.appearance_mode != mode {
            self.config.set_appearance_mode(mode);
            changed = true;
        }
        if self.config.light_theme != light_theme {
            self.config.set_light_theme(light_theme);
            changed = true;
        }
        if self.config.dark_theme != dark_theme {
            self.config.set_dark_theme(dark_theme);
            changed = true;
        }
        if self.config.theme != effective_theme {
            self.config.set_theme(effective_theme);
            changed = true;
        }
        if changed {
            self.config_revision += 1;
        }
    }

    /// Store the editor font size for the next launch.
    pub fn set_editor_font_size(&mut self, size: u32) {
        let previous = self.config.font_size;
        self.config.set_font_size(size);
        if self.config.font_size != previous {
            self.config_revision += 1;
        }
    }

    /// Store the editor line-height multiplier in percent for the next launch.
    pub fn set_editor_line_height_percent(&mut self, percent: u32) {
        let previous = self.config.line_height_percent;
        self.config.set_line_height_percent(percent);
        if self.config.line_height_percent != previous {
            self.config_revision += 1;
        }
    }

    /// Store the editor family; an empty family restores the default.
    pub fn set_editor_font_family(&mut self, family: &str) {
        let family = family.trim();
        if self.config.editor_font_family != family {
            self.config.editor_font_family = family.to_owned();
            self.config_revision += 1;
        }
    }

    /// Store the interface family independently from the editor.
    pub fn set_ui_font_family(&mut self, family: &str) {
        let family = family.trim();
        if self.config.ui_font_family != family {
            self.config.ui_font_family = family.to_owned();
            self.config_revision += 1;
        }
    }

    /// Store the interface text size and matching shell geometry.
    pub fn set_ui_font_size(&mut self, size: u32) {
        let previous = self.config.ui_font_size;
        self.config.set_ui_font_size(size);
        if self.config.ui_font_size != previous {
            self.config_revision += 1;
        }
    }

    /// Store whether editor line numbers are shown.
    pub fn set_line_numbers(&mut self, visible: bool) {
        if self.config.show_line_numbers != visible {
            self.config.show_line_numbers = visible;
            self.config_revision += 1;
        }
    }

    /// Store whether the editor soft-wraps long lines.
    pub fn set_word_wrap(&mut self, enabled: bool) {
        if self.config.word_wrap != enabled {
            self.config.word_wrap = enabled;
            self.config_revision += 1;
        }
    }

    /// Store whether color literals show inline color swatches.
    pub fn set_color_swatches(&mut self, enabled: bool) {
        if self.config.show_color_swatches != enabled {
            self.config.show_color_swatches = enabled;
            self.config_revision += 1;
        }
    }

    /// Store whether Markdown blocks default to live preview editing mode.
    pub fn set_markdown_live_preview(&mut self, enabled: bool) {
        if self.config.markdown_live_preview != enabled {
            self.config.markdown_live_preview = enabled;
            self.config_revision += 1;
        }
    }

    /// Store whether leading and trailing whitespace markers are shown.
    pub fn set_boundary_whitespace(&mut self, enabled: bool) {
        if self.config.show_boundary_whitespace != enabled {
            self.config.show_boundary_whitespace = enabled;
            self.config_revision += 1;
        }
    }

    /// Store whether invisible control character badges are shown.
    pub fn set_control_characters(&mut self, enabled: bool) {
        if self.config.show_control_characters != enabled {
            self.config.show_control_characters = enabled;
            self.config_revision += 1;
        }
    }

    /// Store whether rainbow bracket pair colorization is enabled.
    pub fn set_rainbow_brackets(&mut self, enabled: bool) {
        if self.config.rainbow_brackets != enabled {
            self.config.rainbow_brackets = enabled;
            self.config_revision += 1;
        }
    }

    /// Store whether the editor caret blinks while focused.
    pub fn set_caret_blink(&mut self, enabled: bool) {
        if self.config.caret_blink != enabled {
            self.config.caret_blink = enabled;
            self.config_revision += 1;
        }
    }

    /// Store whether the sidebar is visible.
    pub fn set_sidebar_visible(&mut self, visible: bool) {
        if self.config.sidebar_visible != visible {
            self.config.sidebar_visible = visible;
            self.config_revision += 1;
        }
    }

    /// Store a logical window size for the next launch.
    pub fn set_window_size(&mut self, width: u32, height: u32) {
        let next = (width.max(400), height.max(300));
        if (self.config.window_width, self.config.window_height) != next {
            self.config.set_window_size(next.0, next.1);
            self.config_revision += 1;
        }
    }

    /// Store the physical outer window position for the next launch.
    pub fn set_window_position(&mut self, x: i32, y: i32) {
        if !self.config.remember_window_position {
            return;
        }
        if (self.config.window_x, self.config.window_y) != (Some(x), Some(y)) {
            self.config.set_window_position(x, y);
            self.config_revision += 1;
        }
    }

    /// Store the customized global toggle hotkey string (empty disables it).
    pub fn set_hotkey_toggle(&mut self, hotkey: impl Into<String>) {
        let next = hotkey.into();
        if self.config.hotkey_toggle != next {
            self.config.hotkey_toggle = next;
            self.config_revision += 1;
        }
    }

    /// Store whether the window stays floating above other applications.
    pub fn set_always_on_top(&mut self, always_on_top: bool) {
        if self.config.always_on_top != always_on_top {
            self.config.always_on_top = always_on_top;
            self.config_revision += 1;
        }
    }

    /// Store whether showing the window follows the display containing the mouse cursor.
    pub fn set_follow_cursor_screen(&mut self, follow: bool) {
        if self.config.follow_cursor_screen != follow {
            self.config.follow_cursor_screen = follow;
            self.config_revision += 1;
        }
    }

    /// Persist whether Wisp launches automatically at OS login.
    pub fn set_launch_at_login(&mut self, enabled: bool) {
        if self.config.launch_at_login != enabled {
            self.config.launch_at_login = enabled;
            self.config_revision += 1;
        }
    }

    /// Persist whether Wisp displays an application icon in the macOS Dock.
    pub fn set_show_dock_icon(&mut self, visible: bool) {
        if self.config.show_dock_icon != visible {
            self.config.show_dock_icon = visible;
            self.config_revision += 1;
        }
    }

    /// Persist the selected runtime application icon style identifier.
    pub fn set_app_icon(&mut self, style_id: &str) {
        if self.config.app_icon != style_id {
            self.config.app_icon = style_id.to_owned();
            self.config_revision += 1;
        }
    }

    /// Persist whether Wisp checks GitHub Releases automatically in the background.
    pub fn set_auto_check_updates(&mut self, enabled: bool) {
        if self.config.auto_check_updates != enabled {
            self.config.auto_check_updates = enabled;
            self.config_revision += 1;
        }
    }

    /// Persist the Unix timestamp (seconds) of the latest automatic update check.
    pub fn record_update_check(&mut self, epoch_secs: u64) {
        if self.config.last_update_check_epoch != Some(epoch_secs) {
            self.config.last_update_check_epoch = Some(epoch_secs);
            self.config_revision += 1;
        }
    }

    /// Persist the latest app version whose What's New notes were acknowledged.
    pub fn mark_version_seen(&mut self, version: &str) {
        if self.config.last_seen_version.as_deref() != Some(version) {
            self.config.last_seen_version = Some(version.to_owned());
            self.config_revision += 1;
        }
    }

    /// Persist a skipped update version so the status-bar badge stays hidden for it.
    pub fn skip_update_version(&mut self, version: &str) {
        if self.config.skipped_update_version.as_deref() != Some(version) {
            self.config.skipped_update_version = Some(version.to_owned());
            self.config_revision += 1;
        }
    }

    /// Snapshot open tab order, active cursor position, and collapsed block IDs into config.
    pub fn sync_session_state(&mut self, collapsed_block_ids: Vec<String>) {
        let open_tabs = self.model.open_document_ids().to_vec();
        let (cursor_line, cursor_column) = self.model.active_cursor_position();
        if self.config.open_tab_ids != open_tabs
            || self.config.last_cursor_line != cursor_line
            || self.config.last_cursor_column != cursor_column
            || self.config.collapsed_block_ids != collapsed_block_ids
        {
            self.config.open_tab_ids = open_tabs;
            self.config.last_cursor_line = cursor_line;
            self.config.last_cursor_column = cursor_column;
            self.config.collapsed_block_ids = collapsed_block_ids;
            self.config_revision += 1;
        }
    }

    /// Configured autosave interval with a nonzero lower bound.
    pub fn auto_save_interval(&self) -> Duration {
        Duration::from_millis(u64::from(self.config.auto_save_ms.max(1)))
    }
}
