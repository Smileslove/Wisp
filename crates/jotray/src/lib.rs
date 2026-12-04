//! Jotray desktop integration: persistence, native lifecycle, and offscreen QA.

mod autostart;
pub mod cli;
mod diff;
mod format_worker;
mod hotkey;
mod math;
pub mod model;
pub mod preview;
mod runtime;
pub mod save;
mod shortcuts;
mod single_instance;
mod transforms;
mod tray;
pub mod ui_bridge;

use anyhow::Result;
use cli::{CliOptions, USAGE};
use std::ffi::OsString;

pub use preview::render_preview;

/// Parse process arguments and run a preview or the native application.
pub fn run_with_args(args: impl IntoIterator<Item = OsString>) -> Result<()> {
    let options = CliOptions::parse_from(args)?;
    if options.help {
        print!("{USAGE}");
        return Ok(());
    }
    if let Some(preview) = options.preview {
        return preview::render_preview(&preview);
    }

    let _ = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::INFO)
        .try_init();
    tracing::info!("Starting Jotray with the native WinC shell");
    runtime::run_desktop(options.data_dir)
}

/// Run using the current process arguments.
pub fn run_from_env() -> Result<()> {
    run_with_args(std::env::args_os())
}
