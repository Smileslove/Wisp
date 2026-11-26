//! UI Layout component structure

pub struct Layout {
    pub sidebar_width: u32,
    pub editor_width: u32,
    pub editor_height: u32,
    pub statusbar_height: u32,
}

impl Layout {
    pub fn new(total_width: u32, total_height: u32) -> Self {
        let sidebar_width = 200;
        let editor_width = total_width.saturating_sub(sidebar_width);
        let statusbar_height = 30;
        let editor_height = total_height.saturating_sub(statusbar_height + 40); // +40 for toolbar

        Self {
            sidebar_width,
            editor_width,
            editor_height,
            statusbar_height,
        }
    }

    /// Update layout dimensions
    pub fn resize(&mut self, total_width: u32, total_height: u32) {
        self.editor_width = total_width.saturating_sub(self.sidebar_width);
        self.editor_height = total_height.saturating_sub(self.statusbar_height + 40);
    }

    /// Get sidebar bounds (x, y, width, height)
    pub fn sidebar_bounds(&self) -> (u32, u32, u32, u32) {
        (0, 40, self.sidebar_width, self.editor_height)
    }

    /// Get editor bounds
    pub fn editor_bounds(&self) -> (u32, u32, u32, u32) {
        (
            self.sidebar_width,
            40,
            self.editor_width,
            self.editor_height,
        )
    }

    /// Get status bar bounds
    pub fn statusbar_bounds(&self) -> (u32, u32, u32, u32) {
        (
            0,
            40 + self.editor_height,
            self.sidebar_width + self.editor_width,
            self.statusbar_height,
        )
    }
}

impl Default for Layout {
    fn default() -> Self {
        Self::new(900, 700)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_layout_creation() {
        let layout = Layout::new(800, 600);
        assert!(layout.sidebar_width > 0);
        assert!(layout.editor_width > 0);
    }

    #[test]
    fn test_layout_resize() {
        let mut layout = Layout::new(800, 600);
        let old_editor_width = layout.editor_width;
        layout.resize(1000, 600);
        assert!(layout.editor_width > old_editor_width);
    }
}
