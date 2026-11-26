//! Undo/Redo stack management

use crate::operations::EditOperation;

/// Manages undo and redo stacks
pub struct UndoStack {
    undo_stack: Vec<EditOperation>,
    redo_stack: Vec<EditOperation>,
    max_history: usize,
}

impl UndoStack {
    /// Create a new undo stack with default history limit
    pub fn new() -> Self {
        Self::with_capacity(100)
    }

    /// Create with custom history limit
    pub fn with_capacity(max_history: usize) -> Self {
        Self {
            undo_stack: Vec::with_capacity(max_history),
            redo_stack: Vec::with_capacity(max_history),
            max_history,
        }
    }

    /// Push an operation onto the undo stack
    pub fn push(&mut self, op: EditOperation) {
        if !op.is_noop() {
            self.undo_stack.push(op);
            self.redo_stack.clear(); // Clear redo when new operation occurs

            // Trim history if exceeds max
            if self.undo_stack.len() > self.max_history {
                self.undo_stack.remove(0);
            }
        }
    }

    /// Undo the last operation
    pub fn undo(&mut self) -> Option<EditOperation> {
        self.undo_stack.pop().map(|op| {
            let inverse = op.inverse();
            self.redo_stack.push(op);
            inverse
        })
    }

    /// Redo the last undone operation
    pub fn redo(&mut self) -> Option<EditOperation> {
        self.redo_stack.pop().map(|op| {
            let _inverse = op.inverse();
            self.undo_stack.push(op.clone());
            op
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

    /// Clear all undo/redo history
    pub fn clear(&mut self) {
        self.undo_stack.clear();
        self.redo_stack.clear();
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
    use crate::selection::Selection;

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

        let undo_op = stack.undo().unwrap();
        assert!(matches!(undo_op, EditOperation::Delete { .. }));

        assert!(!stack.can_undo());
        assert!(stack.can_redo());

        stack.redo();
        assert!(stack.can_undo());
    }

    #[test]
    fn test_history_limit() {
        let mut stack = UndoStack::with_capacity(3);

        for i in 0..5 {
            let op = EditOperation::Insert {
                pos: (0, 0),
                text: format!("text{}", i),
            };
            stack.push(op);
        }

        assert_eq!(stack.undo_count(), 3); // Limited to max capacity
    }
}
