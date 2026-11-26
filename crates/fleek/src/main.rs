//! # Fleek - A lightweight, keyboard-first floating notepad for developers
//!
//! Fleek is a local-first scratch notepad designed for developers who need quick,
//! accessible temporary storage for code snippets, notes, and ideas.

use anyhow::{bail, Context, Result};
use fleek_core::{Block, Config, Document, Error as CoreError, Storage, Workspace};
use fleek_editor::Editor;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::event::{ElementState, Ime, KeyEvent, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, KeyCode, ModifiersState, NamedKey, PhysicalKey};
use winit::window::WindowId;

struct FleekApp {
    storage: Storage,
    config: Config,
    config_path: PathBuf,
    workspace: Workspace,
    editor: Editor,
    window: Option<fleek_ui::Window>,
    modifiers: ModifiersState,
    last_saved: Instant,
    startup_error: Option<String>,
}

impl FleekApp {
    fn save(&mut self) -> Result<()> {
        let content = self.editor.get_content();
        let block = self
            .workspace
            .current_document_mut()
            .and_then(Document::current_block_mut)
            .context("there is no active block to save")?;
        block.set_content(content);

        self.config.set_last_workspace(self.workspace.id.clone());
        self.storage
            .save_workspace(&self.workspace)
            .context("failed to save workspace")?;
        self.config
            .save_to_file(&self.config_path)
            .context("failed to save configuration")?;
        self.last_saved = Instant::now();
        Ok(())
    }

    fn handle_key(&mut self, event: KeyEvent) {
        if event.state != ElementState::Pressed {
            return;
        }

        let command = if cfg!(target_os = "macos") {
            self.modifiers.super_key()
        } else {
            self.modifiers.control_key()
        };
        let shift = self.modifiers.shift_key();

        if command {
            if let PhysicalKey::Code(code) = event.physical_key {
                match code {
                    KeyCode::KeyZ if shift => {
                        self.editor.redo();
                        return;
                    }
                    KeyCode::KeyZ => {
                        self.editor.undo();
                        return;
                    }
                    KeyCode::KeyY => {
                        self.editor.redo();
                        return;
                    }
                    KeyCode::KeyS => {
                        if let Err(error) = self.save() {
                            tracing::error!(%error, "Save shortcut failed");
                        }
                        return;
                    }
                    _ => {}
                }
            }
            return;
        }

        match event.logical_key {
            Key::Named(NamedKey::Backspace) => {
                self.editor.backspace();
            }
            Key::Named(NamedKey::Delete) => {
                self.editor.delete();
            }
            Key::Named(NamedKey::Enter) => self.editor.insert("\n"),
            Key::Named(NamedKey::Tab) => self.editor.insert("\t"),
            Key::Named(NamedKey::ArrowLeft) => self.editor.move_left(),
            Key::Named(NamedKey::ArrowRight) => self.editor.move_right(),
            Key::Named(NamedKey::ArrowUp) => self.editor.move_up(),
            Key::Named(NamedKey::ArrowDown) => self.editor.move_down(),
            Key::Named(NamedKey::Home) => self.editor.move_home(),
            Key::Named(NamedKey::End) => self.editor.move_end(),
            _ if !self.modifiers.alt_key() => {
                if let Some(text) = event.text {
                    if !text.is_empty() {
                        self.editor.insert(text.to_string());
                    }
                }
            }
            _ => {}
        }
    }

    fn auto_save_interval(&self) -> Duration {
        Duration::from_millis(u64::from(self.config.auto_save_ms.max(1)))
    }
}

impl ApplicationHandler for FleekApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }

        match fleek_ui::Window::new(
            event_loop,
            self.config.window_width,
            self.config.window_height,
        ) {
            Ok(window) => {
                window.inner().set_ime_allowed(true);
                self.window = Some(window);
                tracing::info!("Fleek window created");
            }
            Err(error) => {
                self.startup_error = Some(error);
                event_loop.exit();
            }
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

        match event {
            WindowEvent::CloseRequested => {
                if let Err(error) = self.save() {
                    tracing::error!(%error, "Failed to save before exit; keeping the window open");
                    return;
                }
                event_loop.exit();
            }
            WindowEvent::ModifiersChanged(modifiers) => {
                self.modifiers = modifiers.state();
            }
            WindowEvent::KeyboardInput { event, .. } => self.handle_key(event),
            WindowEvent::Ime(Ime::Commit(text)) => self.editor.insert(text),
            WindowEvent::Focused(focused) => {
                tracing::debug!(focused, "Window focus changed");
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let interval = self.auto_save_interval();
        let next_save = self.last_saved + interval;
        if Instant::now() >= next_save {
            if let Err(error) = self.save() {
                tracing::error!(%error, "Auto-save failed");
                self.last_saved = Instant::now();
            }
        }
        event_loop.set_control_flow(ControlFlow::WaitUntil(self.last_saved + interval));
    }
}

fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_max_level(tracing::Level::INFO)
        .try_init()
        .map_err(|error| anyhow::anyhow!("failed to initialize logging: {error}"))?;

    tracing::info!("Starting Fleek");

    let storage = Storage::default().context("failed to initialize storage")?;
    let config_path = storage.base_path().join("config.toml");
    let config = match Config::load_from_file(&config_path) {
        Ok(config) => config,
        Err(CoreError::Io(error)) if error.kind() == std::io::ErrorKind::NotFound => {
            tracing::info!("Creating default configuration");
            Config::default()
        }
        Err(error) => return Err(error).context("failed to load configuration"),
    };

    let mut workspace = if let Some(workspace_id) = &config.last_workspace_id {
        match storage.load_workspace(workspace_id) {
            Ok(workspace) => workspace,
            Err(CoreError::WorkspaceNotFound(_)) => {
                tracing::info!("Last workspace was not found; creating a new workspace");
                Workspace::new("Default Workspace")
            }
            Err(error) => return Err(error).context("failed to load workspace"),
        }
    } else {
        Workspace::new("Default Workspace")
    };

    if workspace.documents.is_empty() {
        workspace.add_document(Document::new("Default Document"));
    }
    if workspace
        .current_document()
        .and_then(Document::current_block)
        .is_none()
    {
        let document = workspace
            .current_document_mut()
            .context("workspace has no active document")?;
        document.add_block(Block::new("text"));
    }

    let block = workspace
        .current_document()
        .and_then(Document::current_block)
        .context("workspace has no active block")?;
    let editor = Editor::from_block(block);
    let event_loop = EventLoop::new().context("failed to create event loop")?;
    let mut app = FleekApp {
        storage,
        config,
        config_path,
        workspace,
        editor,
        window: None,
        modifiers: ModifiersState::empty(),
        last_saved: Instant::now(),
        startup_error: None,
    };

    if let Err(error) = event_loop.run_app(&mut app) {
        if let Err(save_error) = app.save() {
            tracing::error!(%save_error, "Failed to save after event loop error");
        }
        return Err(error).context("event loop failed");
    }
    if let Some(error) = app.startup_error {
        bail!("failed to create Fleek window: {error}");
    }
    Ok(())
}
