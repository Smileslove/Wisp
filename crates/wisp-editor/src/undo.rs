//! Undo/Redo stack management

use crate::operations::EditOperation;

/// Default memory budget for undoable edits (64 MiB).
pub const DEFAULT_HISTORY_BYTE_BUDGET: usize = 64 << 20;

/// Manages undo and redo stacks under a byte budget.
#[derive(Debug)]
pub struct UndoStack {
    undo_stack: Vec<EditOperation>,
    redo_stack: Vec<EditOperation>,
    undo_bytes: usize,
    byte_budget: usize,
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
        }
    }

    /// Push an operation onto the undo stack.
    pub fn push(&mut self, op: EditOperation) {
        if !op.is_noop() {
            self.undo_bytes = self.undo_bytes.saturating_add(op.history_bytes());
            self.undo_stack.push(op);
            self.redo_stack.clear();
            self.trim_to_budget();
        }
    }

    /// Undo the last operation
    pub fn undo(&mut self) -> Option<EditOperation> {
        self.undo_stack.pop().map(|op| {
            self.undo_bytes = self.undo_bytes.saturating_sub(op.history_bytes());
            let inverse = op.inverse();
            self.redo_stack.push(op);
            inverse
        })
    }

    /// Redo the last undone operation
    pub fn redo(&mut self) -> Option<EditOperation> {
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
