// SPDX-License-Identifier: MIT OR Apache-2.0

//! Offline, in-process formatters built from dprint's native Rust libraries.
//!
//! Jotray links the formatter crates directly. It does not ship the dprint CLI,
//! execute a shell, load Wasm, read project configuration, or access the network.

mod common;
mod markdown;
mod toml;
mod typescript;
mod virtual_file;

pub(crate) use markdown::MarkdownFormatter;
pub(crate) use toml::TomlFormatter;
pub(crate) use typescript::TypeScriptFormatter;
