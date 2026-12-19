//! Edit operations (insert, delete, format, etc.)

use crate::selection::Selection;
use crate::transaction::{rounded_heap_bytes, EditBatch};

/// Represents a single edit operation
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditOperation {
    /// Insert text at position
    Insert { pos: (usize, usize), text: String },

    /// Delete text in selection range
    Delete {
        selection: Selection,
        deleted_text: String,
    },

    /// Replace text in selection
    Replace {
        selection: Selection,
        old_text: String,
        new_text: String,
    },

    /// Indent lines
    Indent {
        start_line: usize,
        end_line: usize,
        spaces: usize,
    },

    /// Dedent lines
    Dedent {
        start_line: usize,
        end_line: usize,
        spaces: usize,
    },

    /// Atomic character-offset replacement batch.
    Batch(EditBatch),
}

impl EditOperation {
    /// Get the inverse operation (for undo)
    pub fn inverse(&self) -> Self {
        match self.clone() {
            EditOperation::Insert { pos, text } => {
                let mut end = pos;
                for ch in text.chars() {
                    if ch == '\n' {
                        end = (end.0 + 1, 0);
                    } else {
                        end.1 += 1;
                    }
                }
                EditOperation::Delete {
                    selection: Selection::new(pos, end),
                    deleted_text: text,
                }
            }
            EditOperation::Delete {
                selection,
                deleted_text,
            } => EditOperation::Insert {
                pos: selection.range().0,
                text: deleted_text,
            },
            EditOperation::Replace {
                selection,
                old_text,
                new_text,
            } => {
                let start = selection.range().0;
                let lines: Vec<&str> = new_text.split('\n').collect();
                let new_end = if lines.len() == 1 {
                    (start.0, start.1 + lines[0].chars().count())
                } else {
                    (
                        start.0 + lines.len() - 1,
                        lines.last().map_or(0, |l| l.chars().count()),
                    )
                };
                EditOperation::Replace {
                    selection: Selection::new(start, new_end),
                    old_text: new_text,
                    new_text: old_text,
                }
            }
            EditOperation::Indent {
                start_line,
                end_line,
                spaces,
            } => EditOperation::Dedent {
                start_line,
                end_line,
                spaces,
            },
            EditOperation::Dedent {
                start_line,
                end_line,
                spaces,
            } => EditOperation::Indent {
                start_line,
                end_line,
                spaces,
            },
            EditOperation::Batch(batch) => EditOperation::Batch(batch.inverse()),
        }
    }

    /// Check if this operation is a no-op
    pub fn is_noop(&self) -> bool {
        match self {
            EditOperation::Insert { text, .. } => text.is_empty(),
            EditOperation::Replace {
                old_text, new_text, ..
            } => old_text == new_text,
            EditOperation::Indent {
                start_line,
                end_line,
                ..
            } => start_line > end_line,
            EditOperation::Dedent {
                start_line,
                end_line,
                ..
            } => start_line > end_line,
            EditOperation::Batch(batch) => batch.is_noop(),
            _ => false,
        }
    }

    pub(crate) fn history_bytes(&self) -> usize {
        let heap = match self {
            Self::Insert { text, .. } => rounded_heap_bytes(text),
            Self::Delete { deleted_text, .. } => rounded_heap_bytes(deleted_text),
            Self::Replace {
                old_text, new_text, ..
            } => rounded_heap_bytes(old_text) + rounded_heap_bytes(new_text),
            Self::Batch(batch) => batch.heap_bytes(),
            Self::Indent { .. } | Self::Dedent { .. } => 0,
        };
        std::mem::size_of::<Self>() + heap
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_insert_operation() {
        let op = EditOperation::Insert {
            pos: (0, 0),
            text: "hello".to_string(),
        };
        let inverse = op.inverse();
        assert!(matches!(inverse, EditOperation::Delete { .. }));
    }

    #[test]
    fn test_operation_inverse() {
        let op = EditOperation::Insert {
            pos: (1, 5),
            text: "test".to_string(),
        };
        let inv = op.inverse().inverse();
        assert_eq!(op, inv);
    }

    #[test]
    fn test_noop_detection() {
        let op = EditOperation::Insert {
            pos: (0, 0),
            text: String::new(),
        };
        assert!(op.is_noop());
    }
}
