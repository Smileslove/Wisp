//! Wisp desktop integration: persistence, native lifecycle, and offscreen QA.

mod app;
pub mod cli;
pub mod crash;
mod format_worker;
pub mod markdown_paste;
pub mod model;
mod platform;
pub mod preview;
pub mod save;
mod shortcuts;
pub mod ui_bridge;
mod updater;

use anyhow::Result;
use cli::{CliOptions, USAGE};
use std::ffi::OsString;

pub use preview::render_preview;

/// Parse process arguments and run a preview or the native application.
pub fn run_with_args(args: impl IntoIterator<Item = OsString>) -> Result<()> {
    crash::install_panic_hook();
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
    tracing::info!("Starting Wisp with the native WinC shell");
    app::run_desktop(options.data_dir, options.hidden)
}

/// Run using the current process arguments.
pub fn run_from_env() -> Result<()> {
    run_with_args(std::env::args_os())
}
