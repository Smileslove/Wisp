// SPDX-License-Identifier: MIT OR Apache-2.0

//! Shared formatting infrastructure used by built-in providers.
//!
//! Centralizes scope slicing, selection base-indent preservation, line-ending
//! normalization, UTF-8 safe scanning, and bounded indentation-aware writing so
//! each language family focuses purely on syntax rules.

pub(crate) mod output;
pub(crate) mod scanner;
pub(crate) mod scope;
pub(crate) mod writer;

pub(crate) use output::outcome_from_output;
pub(crate) use scanner::Scanner;
pub(crate) use scope::run_text_formatter;
pub(crate) use writer::FormatWriter;
