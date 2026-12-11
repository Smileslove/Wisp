//! Pure-domain developer tool algorithms for Wisp.
//!
//! This crate intentionally has zero UI and zero OS/windowing dependencies so
//! tools (Diff, Math Block, text transforms, and future workbench tools) can
//! be developed, tested, and reused independently of the desktop shell.

pub mod codec;
pub mod diff;
pub mod json_tool;
pub mod jwt;
pub mod math;
pub mod regex_tool;
pub mod text;
pub mod time;
pub mod transforms;
pub mod url_tool;
