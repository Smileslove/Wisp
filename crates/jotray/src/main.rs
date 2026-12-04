//! Wisp desktop process entry point.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() -> anyhow::Result<()> {
    jotray::run_from_env()
}
