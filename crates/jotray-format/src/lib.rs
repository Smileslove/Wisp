// SPDX-License-Identifier: MIT OR Apache-2.0

//! Formatting contracts and provider registry for Jotray blocks.
//!
//! WinC types remain private to the provider implementation. Public edits use
//! Unicode-scalar offsets so the application can translate them into its own
//! editor transactions without coupling the editor or UI to the vendored API.

#[cfg(unix)]
mod process;
mod registry;
mod types;

mod providers;

pub use registry::map_selection;
pub use registry::FormatterRegistry;
pub use types::{
    CancellationToken, CharSelection, FormatEdit, FormatError, FormatOutcome, FormatRequest,
    FormatScope, FormatStyle, FormatterDescriptor, FormatterId, FormatterProvider, IndentStyle,
    LanguageOrigin, LineEnding, MAX_FORMAT_INPUT_BYTES, MAX_FORMAT_OUTPUT_BYTES,
};
