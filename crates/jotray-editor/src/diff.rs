//! Narrow adapter wrapping WinC's Myers line and word-level diff engine
//! behind Jotray's own domain types.

use std::ops::Range;

/// One contiguous changed hunk mapping an `old` 0-based line range to a `new` 0-based line range.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineHunk {
    /// Zero-based half-open line range in the old text.
    pub old: Range<usize>,
    /// Zero-based half-open line range in the new text.
    pub new: Range<usize>,
}

/// Compute contiguous line-level hunks from `old` to `new` using Myers diff.
pub fn line_hunks(old: &str, new: &str) -> Vec<LineHunk> {
    winc_core::diff::line_hunks(old, new)
        .into_iter()
        .map(|hunk| LineHunk {
            old: hunk.old,
            new: hunk.new,
        })
        .collect()
}

/// Compute word-level inline change spans (0-based Unicode scalar ranges) for a modified pair.
pub fn inline_changes(old: &str, new: &str) -> (Vec<Range<usize>>, Vec<Range<usize>>) {
    winc_core::diff::inline_changes(old, new)
}
