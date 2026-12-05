// SPDX-License-Identifier: MIT OR Apache-2.0

//! UTF-8 safe character scanner with periodic cancellation checks.

use crate::{CancellationToken, FormatError};

/// Lightweight byte-indexed UTF-8 scanner for built-in lexers.
pub(crate) struct Scanner<'a> {
    source: &'a str,
    pos: usize,
    steps: usize,
}

impl<'a> Scanner<'a> {
    pub(crate) fn new(source: &'a str) -> Self {
        Self {
            source,
            pos: 0,
            steps: 0,
        }
    }

    #[inline]
    pub(crate) fn pos(&self) -> usize {
        self.pos
    }

    #[inline]
    pub(crate) fn is_eof(&self) -> bool {
        self.pos >= self.source.len()
    }

    #[inline]
    pub(crate) fn remaining(&self) -> &'a str {
        &self.source[self.pos..]
    }

    #[inline]
    pub(crate) fn peek(&self) -> Option<char> {
        self.remaining().chars().next()
    }

    #[inline]
    pub(crate) fn peek_second(&self) -> Option<char> {
        let mut chars = self.remaining().chars();
        chars.next()?;
        chars.next()
    }

    #[inline]
    pub(crate) fn starts_with(&self, prefix: &str) -> bool {
        self.remaining().starts_with(prefix)
    }

    #[inline]
    pub(crate) fn bump(&mut self) -> Option<char> {
        let ch = self.peek()?;
        self.pos += ch.len_utf8();
        Some(ch)
    }

    #[inline]
    pub(crate) fn advance_bytes(&mut self, count: usize) {
        self.pos = (self.pos + count).min(self.source.len());
    }

    pub(crate) fn eat_while(&mut self, mut predicate: impl FnMut(char) -> bool) -> &'a str {
        let start = self.pos;
        while let Some(ch) = self.peek() {
            if !predicate(ch) {
                break;
            }
            self.pos += ch.len_utf8();
        }
        &self.source[start..self.pos]
    }

    #[inline]
    pub(crate) fn slice_from(&self, start: usize) -> &'a str {
        &self.source[start..self.pos]
    }

    /// Cooperative cancellation checkpoint called inside lexer loops.
    #[inline]
    pub(crate) fn tick(&mut self, cancel: &CancellationToken) -> Result<(), FormatError> {
        self.steps += 1;
        if self.steps.is_multiple_of(128) {
            cancel.check()?;
        }
        Ok(())
    }
}
