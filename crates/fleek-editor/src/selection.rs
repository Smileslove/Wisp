//! Selection and cursor management for the editor

/// Represents a text selection (from start to end position)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Selection {
    /// Start position (line, column)
    pub start: (usize, usize),
    /// End position (line, column)
    pub end: (usize, usize),
}

impl Selection {
    /// Create a new selection
    pub fn new(start: (usize, usize), end: (usize, usize)) -> Self {
        Self { start, end }
    }

    /// Create a cursor (zero-width selection)
    pub fn cursor(pos: (usize, usize)) -> Self {
        Self {
            start: pos,
            end: pos,
        }
    }

    /// Check if this is a zero-width selection (cursor)
    pub fn is_cursor(&self) -> bool {
        self.start == self.end
    }

    /// Get the selected text range
    pub fn range(&self) -> ((usize, usize), (usize, usize)) {
        if self.start <= self.end {
            (self.start, self.end)
        } else {
            (self.end, self.start)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_selection_creation() {
        let sel = Selection::new((0, 0), (1, 5));
        assert_eq!(sel.start, (0, 0));
        assert_eq!(sel.end, (1, 5));
    }

    #[test]
    fn test_cursor() {
        let sel = Selection::cursor((2, 3));
        assert!(sel.is_cursor());
        assert_eq!(sel.start, sel.end);
    }
}
