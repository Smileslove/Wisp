//! Pure-domain developer tool algorithms for Wisp.
//!
//! This crate intentionally has zero UI and zero OS/windowing dependencies so
//! tools (Diff, Math Block, Command Palette transforms, and future tools) can
//! be developed, tested, and reused independently of the desktop shell.

pub mod diff;
pub mod math;
pub mod transforms;
