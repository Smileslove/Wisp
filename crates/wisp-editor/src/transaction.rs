//! Atomic, character-offset text edits.

use std::fmt;
use std::ops::Range;

/// A direction-preserving selection expressed in Unicode scalar-value offsets.
///
/// `anchor` is where the selection began and `head` is its active end. Keeping
/// those values distinct allows undo and redo to restore backward selections.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CharSelection {
    /// Fixed end of the selection, as a character offset.
    pub anchor: usize,
    /// Active end of the selection, as a character offset.
    pub head: usize,
}

impl CharSelection {
    /// Create a direction-preserving selection.
    pub const fn new(anchor: usize, head: usize) -> Self {
        Self { anchor, head }
    }

    /// Create a zero-width selection at `offset`.
    pub const fn cursor(offset: usize) -> Self {
        Self::new(offset, offset)
    }

    /// Return whether this selection is a cursor.
    pub const fn is_cursor(self) -> bool {
        self.anchor == self.head
    }

    /// Return the ordered half-open range covered by this selection.
    pub fn range(self) -> Range<usize> {
        self.anchor.min(self.head)..self.anchor.max(self.head)
    }

    pub(crate) const fn is_within(self, len_chars: usize) -> bool {
        self.anchor <= len_chars && self.head <= len_chars
    }
}

/// One replacement expressed in character offsets into the pre-edit document.
///
/// `removed` is deliberately included: applying a stale formatter result then
/// fails validation instead of silently replacing unrelated text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextEdit {
    /// First character offset replaced by this edit.
    pub start: usize,
    /// Exclusive character offset replaced by this edit.
    pub end: usize,
    /// Exact text expected in `start..end` before the batch is applied.
    pub removed: String,
    /// Replacement text inserted at `start`.
    pub inserted: String,
}

impl TextEdit {
    /// Create a character-offset replacement.
    pub fn new(
        range: Range<usize>,
        removed: impl Into<String>,
        inserted: impl Into<String>,
    ) -> Self {
        Self {
            start: range.start,
            end: range.end,
            removed: removed.into(),
            inserted: inserted.into(),
        }
    }

    pub(crate) fn inserted_chars(&self) -> usize {
        self.inserted.chars().count()
    }

    pub(crate) fn heap_bytes(&self) -> usize {
        rounded_heap_bytes(&self.removed) + rounded_heap_bytes(&self.inserted)
    }
}

/// A set of non-overlapping edits applied as one undoable transaction.
///
/// Every edit is positioned in the same pre-edit document. The batch may be
/// supplied in any order; edits at the same insertion point retain their input
/// order. `before` and `after` preserve selection direction across history.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditBatch {
    /// Replacements to apply atomically.
    pub edits: Vec<TextEdit>,
    /// Selection that must be current before applying the batch.
    pub before: CharSelection,
    /// Selection to restore after applying the batch.
    pub after: CharSelection,
}

impl EditBatch {
    /// Create an atomic edit batch.
    pub fn new(edits: Vec<TextEdit>, before: CharSelection, after: CharSelection) -> Self {
        Self {
            edits,
            before,
            after,
        }
    }

    pub(crate) fn is_noop(&self) -> bool {
        self.before == self.after && self.edits.iter().all(|edit| edit.removed == edit.inserted)
    }

    pub(crate) fn canonical_order(&self) -> Vec<usize> {
        let mut order: Vec<_> = (0..self.edits.len()).collect();
        order.sort_by_key(|&index| {
            let edit = &self.edits[index];
            // Insertions at the start of a replacement are applied after that
            // replacement, so their text is not accidentally removed.
            (edit.start, usize::from(edit.start != edit.end), index)
        });
        order
    }

    pub(crate) fn inverse(&self) -> Self {
        let mut removed_before = 0usize;
        let mut inserted_before = 0usize;
        let mut edits = Vec::with_capacity(self.edits.len());

        for index in self.canonical_order() {
            let edit = &self.edits[index];
            let start = edit.start - removed_before + inserted_before;
            let end = start + edit.inserted_chars();
            edits.push(TextEdit::new(
                start..end,
                edit.inserted.clone(),
                edit.removed.clone(),
            ));
            removed_before += edit.end - edit.start;
            inserted_before += edit.inserted_chars();
        }

        Self::new(edits, self.after, self.before)
    }

    pub(crate) fn heap_bytes(&self) -> usize {
        self.edits.capacity() * std::mem::size_of::<TextEdit>()
            + self.edits.iter().map(TextEdit::heap_bytes).sum::<usize>()
    }
}

/// Why an [`EditBatch`] could not be applied.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditError {
    /// A selection supplied to [`crate::Editor::set_selection_offsets`] is outside the document.
    SelectionOutOfBounds {
        /// Invalid selection.
        selection: CharSelection,
        /// Current document length in characters.
        len_chars: usize,
    },
    /// The batch's pre-edit selection is outside the current document.
    BeforeSelectionOutOfBounds {
        /// Invalid selection.
        selection: CharSelection,
        /// Current document length in characters.
        len_chars: usize,
    },
    /// The document selection changed after the batch was prepared.
    BeforeSelectionMismatch {
        /// Current editor selection.
        current: CharSelection,
        /// Selection captured by the batch.
        batch: CharSelection,
    },
    /// An edit range is reversed or extends beyond the current document.
    InvalidRange {
        /// Index in [`EditBatch::edits`].
        edit_index: usize,
        /// Invalid start offset.
        start: usize,
        /// Invalid exclusive end offset.
        end: usize,
        /// Current document length in characters.
        len_chars: usize,
    },
    /// Two edit ranges overlap in the pre-edit document.
    OverlappingEdits {
        /// Earlier edit index in [`EditBatch::edits`].
        first: usize,
        /// Later edit index in [`EditBatch::edits`].
        second: usize,
    },
    /// An edit's `removed` text no longer matches the document.
    RemovedTextMismatch {
        /// Index in [`EditBatch::edits`].
        edit_index: usize,
    },
    /// The resulting document length cannot be represented by `usize`.
    LengthOverflow,
    /// The post-edit selection is outside the resulting document.
    AfterSelectionOutOfBounds {
        /// Invalid selection.
        selection: CharSelection,
        /// Resulting document length in characters.
        len_chars: usize,
    },
}

impl fmt::Display for EditError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SelectionOutOfBounds {
                selection,
                len_chars,
            } => write!(
                formatter,
                "selection {selection:?} exceeds document length {len_chars}"
            ),
            Self::BeforeSelectionOutOfBounds {
                selection,
                len_chars,
            } => write!(
                formatter,
                "pre-edit selection {selection:?} exceeds document length {len_chars}"
            ),
            Self::BeforeSelectionMismatch { current, batch } => write!(
                formatter,
                "batch selection {batch:?} does not match current selection {current:?}"
            ),
            Self::InvalidRange {
                edit_index,
                start,
                end,
                len_chars,
            } => write!(
                formatter,
                "edit {edit_index} range {start}..{end} is invalid for document length {len_chars}"
            ),
            Self::OverlappingEdits { first, second } => {
                write!(formatter, "edits {first} and {second} overlap")
            }
            Self::RemovedTextMismatch { edit_index } => {
                write!(formatter, "edit {edit_index} removed text is stale")
            }
            Self::LengthOverflow => {
                formatter.write_str("resulting document length overflows usize")
            }
            Self::AfterSelectionOutOfBounds {
                selection,
                len_chars,
            } => write!(
                formatter,
                "post-edit selection {selection:?} exceeds resulting document length {len_chars}"
            ),
        }
    }
}

impl std::error::Error for EditError {}

pub(crate) fn rounded_heap_bytes(text: &String) -> usize {
    text.capacity().next_multiple_of(16)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inverse_rebases_multiple_edits_into_post_edit_offsets() {
        let batch = EditBatch::new(
            vec![
                TextEdit::new(5..6, "f", "XYZ"),
                TextEdit::new(1..3, "bc", "q"),
            ],
            CharSelection::new(6, 0),
            CharSelection::new(7, 1),
        );

        assert_eq!(
            batch.inverse(),
            EditBatch::new(
                vec![
                    TextEdit::new(1..2, "q", "bc"),
                    TextEdit::new(4..7, "XYZ", "f"),
                ],
                CharSelection::new(7, 1),
                CharSelection::new(6, 0),
            )
        );
    }

    #[test]
    fn selection_range_keeps_direction_out_of_normalized_bounds() {
        let selection = CharSelection::new(9, 2);
        assert_eq!(selection.range(), 2..9);
        assert_eq!(selection, CharSelection::new(9, 2));
    }
}
