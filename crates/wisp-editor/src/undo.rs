//! Undo/Redo stack management

use std::time::{Duration, Instant};

use crate::operations::EditOperation;
use crate::selection::Selection;
use crate::transaction::EditBatch;

/// Default memory budget for undoable edits (64 MiB).
pub const DEFAULT_HISTORY_BYTE_BUDGET: usize = 64 << 20;

/// Maximum time gap between consecutive single-step deletes to coalesce into one undo step.
const DELETE_COALESCE_WINDOW: Duration = Duration::from_millis(800);
/// Maximum coalesced deleted text length (in bytes) per merged undo step.
const MAX_COALESCED_DELETE_BYTES: usize = 4096;

/// Manages undo and redo stacks under a byte budget.
#[derive(Debug)]
pub struct UndoStack {
    undo_stack: Vec<EditOperation>,
    redo_stack: Vec<EditOperation>,
    undo_bytes: usize,
    byte_budget: usize,
    last_push_at: Option<Instant>,
}

impl UndoStack {
    /// Create a new undo stack with the default 64 MiB byte budget.
    pub fn new() -> Self {
        Self::with_byte_budget(DEFAULT_HISTORY_BYTE_BUDGET)
    }

    /// Create an undo stack with a custom byte budget.
    ///
    /// Whole transactions are discarded from oldest to newest when the budget
    /// is exceeded. The newest transaction is always retained so one edit can
    /// still be undone even when that transaction alone exceeds the budget.
    pub fn with_byte_budget(byte_budget: usize) -> Self {
        Self {
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            undo_bytes: 0,
            byte_budget,
            last_push_at: None,
        }
    }

    /// Create a default-budget stack with space reserved for `history_capacity` entries.
    ///
    /// This constructor is retained for source compatibility. Capacity is only
    /// an allocation hint now; retained history is limited by bytes rather than
    /// by an entry count. Use [`Self::with_byte_budget`] to customize the limit.
    pub fn with_capacity(history_capacity: usize) -> Self {
        Self {
            undo_stack: Vec::with_capacity(history_capacity),
            redo_stack: Vec::with_capacity(history_capacity),
            undo_bytes: 0,
            byte_budget: DEFAULT_HISTORY_BYTE_BUDGET,
            last_push_at: None,
        }
    }

    /// Push an operation onto the undo stack, coalescing rapid consecutive deletes
    /// into a single undoable step.
    pub fn push(&mut self, op: EditOperation) {
        if op.is_noop() {
            return;
        }
        let now = Instant::now();
        let within_window = self
            .last_push_at
            .is_some_and(|prev| now.saturating_duration_since(prev) <= DELETE_COALESCE_WINDOW);
        if within_window {
            if let Some(last) = self.undo_stack.last_mut() {
                let prev_bytes = last.history_bytes();
                if try_coalesce_delete(last, &op) {
                    let next_bytes = last.history_bytes();
                    self.undo_bytes = self
                        .undo_bytes
                        .saturating_sub(prev_bytes)
                        .saturating_add(next_bytes);
                    self.redo_stack.clear();
                    self.last_push_at = Some(now);
                    self.trim_to_budget();
                    return;
                }
            }
        }
        self.undo_bytes = self.undo_bytes.saturating_add(op.history_bytes());
        self.undo_stack.push(op);
        self.redo_stack.clear();
        self.last_push_at = Some(now);
        self.trim_to_budget();
    }

    /// Undo the last operation
    pub fn undo(&mut self) -> Option<EditOperation> {
        self.last_push_at = None;
        self.undo_stack.pop().map(|op| {
            self.undo_bytes = self.undo_bytes.saturating_sub(op.history_bytes());
            let inverse = op.inverse();
            self.redo_stack.push(op);
            inverse
        })
    }

    /// Redo the last undone operation
    pub fn redo(&mut self) -> Option<EditOperation> {
        self.last_push_at = None;
        self.redo_stack.pop().map(|op| {
            self.undo_bytes = self.undo_bytes.saturating_add(op.history_bytes());
            let operation_to_apply = op.clone();
            self.undo_stack.push(op);
            operation_to_apply
        })
    }

    /// Check if undo is available
    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    /// Check if redo is available
    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    /// Get the number of undo steps available
    pub fn undo_count(&self) -> usize {
        self.undo_stack.len()
    }

    /// Get the number of redo steps available
    pub fn redo_count(&self) -> usize {
        self.redo_stack.len()
    }

    /// Estimated bytes retained by the undo stack.
    pub fn undo_bytes(&self) -> usize {
        self.undo_bytes
    }

    /// Configured undo byte budget.
    pub fn byte_budget(&self) -> usize {
        self.byte_budget
    }

    /// Clear all undo/redo history
    pub fn clear(&mut self) {
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.undo_bytes = 0;
        self.last_push_at = None;
    }

    fn trim_to_budget(&mut self) {
        let mut drop_count = 0;
        while self.undo_bytes > self.byte_budget && drop_count + 1 < self.undo_stack.len() {
            self.undo_bytes = self
                .undo_bytes
                .saturating_sub(self.undo_stack[drop_count].history_bytes());
            drop_count += 1;
        }
        if drop_count > 0 {
            self.undo_stack.drain(..drop_count);
        }
    }
}

impl Default for UndoStack {
    fn default() -> Self {
        Self::new()
    }
}

fn try_coalesce_delete(prev: &mut EditOperation, next: &EditOperation) -> bool {
    match (prev, next) {
        (EditOperation::Batch(prev_batch), EditOperation::Batch(next_batch)) => {
            try_coalesce_delete_batch(prev_batch, next_batch)
        }
        (
            EditOperation::Delete {
                selection: prev_sel,
                deleted_text: prev_text,
            },
            EditOperation::Delete {
                selection: next_sel,
                deleted_text: next_text,
            },
        ) => {
            if prev_text.is_empty()
                || next_text.is_empty()
                || prev_text.len() + next_text.len() > MAX_COALESCED_DELETE_BYTES
                || prev_text.contains('\n')
                || next_text.contains('\n')
            {
                return false;
            }
            let (p_start, p_end) = prev_sel.range();
            let (n_start, n_end) = next_sel.range();
            // Consecutive forward delete on the same line at the same start position.
            if p_start == n_start && p_start.0 == p_end.0 && n_start.0 == n_end.0 {
                let added_cols = n_end.1.saturating_sub(n_start.1);
                prev_text.push_str(next_text);
                *prev_sel = Selection::new(p_start, (p_end.0, p_end.1 + added_cols));
                return true;
            }
            // Consecutive backward delete (backspace) on the same line.
            if n_end == p_start && p_start.0 == p_end.0 && n_start.0 == n_end.0 {
                let mut combined = String::with_capacity(next_text.len() + prev_text.len());
                combined.push_str(next_text);
                combined.push_str(prev_text);
                *prev_text = combined;
                *prev_sel = Selection::new(n_start, p_end);
                return true;
            }
            false
        }
        _ => false,
    }
}

fn try_coalesce_delete_batch(prev: &mut EditBatch, next: &EditBatch) -> bool {
    if prev.edits.len() != 1 || next.edits.len() != 1 {
        return false;
    }
    if prev.after != next.before || !prev.before.is_cursor() || !next.before.is_cursor() {
        return false;
    }
    let prev_edit = &mut prev.edits[0];
    let next_edit = &next.edits[0];
    if !prev_edit.inserted.is_empty()
        || !next_edit.inserted.is_empty()
        || prev_edit.removed.is_empty()
        || next_edit.removed.is_empty()
        || prev_edit.removed.len() + next_edit.removed.len() > MAX_COALESCED_DELETE_BYTES
        || prev_edit.removed.contains('\n')
        || next_edit.removed.contains('\n')
    {
        return false;
    }
    // Consecutive Backspace: next deletes immediately before prev's start.
    if next_edit.end == prev_edit.start {
        let mut combined = String::with_capacity(next_edit.removed.len() + prev_edit.removed.len());
        combined.push_str(&next_edit.removed);
        combined.push_str(&prev_edit.removed);
        prev_edit.start = next_edit.start;
        prev_edit.removed = combined;
        prev.after = next.after;
        return true;
    }
    // Consecutive Forward Delete: next deletes at prev's start.
    if next_edit.start == prev_edit.start {
        let next_len = next_edit.end.saturating_sub(next_edit.start);
        prev_edit.end += next_len;
        prev_edit.removed.push_str(&next_edit.removed);
        prev.after = next.after;
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_undo_redo() {
        let mut stack = UndoStack::new();

        let op1 = EditOperation::Insert {
            pos: (0, 0),
            text: "hello".to_string(),
        };
        stack.push(op1.clone());

        assert!(stack.can_undo());
        assert!(!stack.can_redo());

        let retained_bytes = stack.undo_bytes();
        let undo_op = stack.undo().unwrap();
        assert!(matches!(undo_op, EditOperation::Delete { .. }));
        assert_eq!(stack.undo_bytes(), 0);

        assert!(!stack.can_undo());
        assert!(stack.can_redo());

        stack.redo();
        assert!(stack.can_undo());
        assert_eq!(stack.undo_bytes(), retained_bytes);

        stack.undo();
        assert_eq!(stack.undo_bytes(), 0);
    }

    #[test]
    fn byte_budget_discards_whole_oldest_operations() {
        let operation = EditOperation::Insert {
            pos: (0, 0),
            text: "a".to_owned(),
        };
        let bytes = operation.history_bytes();
        let mut stack = UndoStack::with_byte_budget(bytes * 2);

        stack.push(operation.clone());
        stack.push(operation.clone());
        stack.push(operation);

        assert_eq!(stack.undo_count(), 2);
        assert_eq!(stack.undo_bytes(), bytes * 2);
    }

    #[test]
    fn newest_operation_survives_when_it_exceeds_budget() {
        let mut stack = UndoStack::with_byte_budget(1);
        stack.push(EditOperation::Insert {
            pos: (0, 0),
            text: "a large allocation".to_owned(),
        });

        assert_eq!(stack.undo_count(), 1);
        assert!(stack.undo_bytes() > stack.byte_budget());
        assert!(stack.undo().is_some());
        assert_eq!(stack.undo_bytes(), 0);
    }
}
