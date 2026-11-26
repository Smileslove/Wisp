//! # Fleek - A lightweight, keyboard-first floating notepad for developers
//!
//! Fleek is a local-first scratch notepad designed for developers who need quick,
//! accessible temporary storage for code snippets, notes, and ideas.
//!
//! Features:
//! - Open with a global hotkey (Cmd+Shift+D)
//! - Block-based organization with language syntax highlighting
//! - Multiple workspaces for different projects
//! - Auto-save with local file storage
//! - Minimal, beautiful UI inspired by Winc

use anyhow::Result;
use fleek_core::{Config, Storage, Workspace};
use tracing_subscriber;

fn main() -> Result<()> {
    // Initialize logging
    tracing_subscriber::fmt()
        .with_max_level(tracing::Level::INFO)
        .init();

    tracing::info!("Starting Fleek...");

    // Initialize storage
    let storage = Storage::default()?;
    tracing::debug!("Storage initialized at {:?}", storage.base_path());

    // Load or create default config
    let config = match Config::load_from_file(storage.base_path().join("config.toml")) {
        Ok(cfg) => cfg,
        Err(_) => {
            tracing::info!("Creating default configuration");
            Config::default()
        }
    };

    // Load or create default workspace
    let workspace = if let Some(ws_id) = &config.last_workspace_id {
        match storage.load_workspace(ws_id) {
            Ok(ws) => ws,
            Err(_) => {
                tracing::info!("Creating new workspace");
                Workspace::new("Default Workspace")
            }
        }
    } else {
        Workspace::new("Default Workspace")
    };

    tracing::info!("Loaded workspace: {} with {} blocks",
        workspace.name,
        workspace.total_block_count()
    );

    // TODO: Initialize UI and start event loop

    Ok(())
}
