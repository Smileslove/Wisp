// SPDX-License-Identifier: MIT OR Apache-2.0

//! Indentation-aware output builder shared by built-in formatters.

use crate::{FormatError, IndentStyle, MAX_FORMAT_OUTPUT_BYTES};

/// Bounded, indentation-aware text builder that prevents trailing spaces,
/// duplicate spaces, and runs of more than one consecutive blank line.
pub(crate) struct FormatWriter {
    buf: String,
    indent_unit: String,
    indent_level: usize,
    pending_newlines: usize,
    pending_space: bool,
}

impl FormatWriter {
    pub(crate) fn new(indent: IndentStyle, capacity: usize) -> Self {
        Self {
            buf: String::with_capacity(capacity),
            indent_unit: indent.unit(),
            indent_level: 0,
            pending_newlines: 0,
            pending_space: false,
        }
    }

    #[inline]
    pub(crate) fn is_empty(&self) -> bool {
        self.buf.is_empty()
    }

    #[inline]
    pub(crate) fn at_line_start(&self) -> bool {
        self.buf.is_empty() || self.pending_newlines > 0
    }

    #[inline]
    pub(crate) fn indent(&mut self) {
        self.indent_level = self.indent_level.saturating_add(1);
    }

    #[inline]
    pub(crate) fn dedent(&mut self) {
        self.indent_level = self.indent_level.saturating_sub(1);
    }

    /// Request a single space before the next emitted token on the same line.
    #[inline]
    pub(crate) fn space(&mut self) {
        if !self.at_line_start() {
            self.pending_space = true;
        }
    }

    /// Request a line break (at least 1 newline). Never emits leading blank lines.
    #[inline]
    pub(crate) fn newline(&mut self) {
        if !self.buf.is_empty() {
            self.pending_newlines = self.pending_newlines.max(1);
        }
        self.pending_space = false;
    }

    /// Request a single blank line (2 newlines), collapsing additional blank lines.
    #[inline]
    pub(crate) fn blank_line(&mut self) {
        if !self.buf.is_empty() {
            self.pending_newlines = 2;
        }
        self.pending_space = false;
    }

    /// Emit text with normal indentation and pending spacing.
    pub(crate) fn push_str(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        self.flush_prefix(true);
        self.buf.push_str(text);
    }

    /// Emit a single character with normal indentation and pending spacing.
    pub(crate) fn push_char(&mut self, ch: char) {
        self.flush_prefix(true);
        self.buf.push(ch);
    }

    /// Emit a raw line at column 0 (e.g., C/C++ preprocessor directives).
    pub(crate) fn push_column_zero(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        self.flush_prefix(false);
        self.buf.push_str(text);
    }

    /// Emit a multi-line token (such as a block comment or raw string) preserving
    /// its internal line breaks while keeping the starting line indented.
    pub(crate) fn push_multiline_literal(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        self.flush_prefix(true);
        self.buf.push_str(text);
    }

    /// Emit a multi-line block comment, trimming trailing spaces on each line and
    /// aligning continuation lines cleanly under the current indent level.
    pub(crate) fn push_block_comment(&mut self, text: &str) {
        if !text.contains('\n') {
            self.push_str(text);
            return;
        }
        self.flush_prefix(true);
        let mut lines = text.split('\n');
        if let Some(first) = lines.next() {
            self.buf.push_str(first.trim_end_matches([' ', '\t']));
        }
        for line in lines {
            self.buf.push('\n');
            let trimmed_end = line.trim_end_matches([' ', '\t']);
            if trimmed_end.is_empty() {
                continue;
            }
            let trimmed = trimmed_end.trim_start_matches([' ', '\t']);
            for _ in 0..self.indent_level {
                self.buf.push_str(&self.indent_unit);
            }
            if trimmed.starts_with('*') {
                self.buf.push(' ');
            }
            self.buf.push_str(trimmed);
        }
    }

    pub(crate) fn check_budget(&self) -> Result<(), FormatError> {
        if self.buf.len() > MAX_FORMAT_OUTPUT_BYTES {
            return Err(FormatError::OutputTooLarge {
                actual_bytes: self.buf.len(),
                limit_bytes: MAX_FORMAT_OUTPUT_BYTES,
            });
        }
        Ok(())
    }

    pub(crate) fn finish(mut self) -> String {
        while self.buf.ends_with([' ', '\t', '\n']) {
            self.buf.pop();
        }
        self.buf
    }

    fn flush_prefix(&mut self, with_indent: bool) {
        if self.pending_newlines > 0 {
            while self.buf.ends_with([' ', '\t']) {
                self.buf.pop();
            }
            for _ in 0..self.pending_newlines {
                self.buf.push('\n');
            }
            if with_indent {
                for _ in 0..self.indent_level {
                    self.buf.push_str(&self.indent_unit);
                }
            }
            self.pending_newlines = 0;
            self.pending_space = false;
        } else if self.buf.is_empty() {
            if with_indent {
                for _ in 0..self.indent_level {
                    self.buf.push_str(&self.indent_unit);
                }
            }
            self.pending_space = false;
        } else if self.pending_space {
            if !self.buf.ends_with([' ', '\t', '\n']) {
                self.buf.push(' ');
            }
            self.pending_space = false;
        }
    }
}
