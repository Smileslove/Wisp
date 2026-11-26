//! Text rendering engine using Swash

pub struct Renderer {
    font_size: u32,
    line_height: u32,
}

impl Renderer {
    pub fn new(font_size: u32) -> Self {
        Self {
            font_size,
            line_height: (font_size as f32 * 1.5) as u32,
        }
    }

    /// Set font size
    pub fn set_font_size(&mut self, size: u32) {
        self.font_size = size.clamp(10, 32);
        self.line_height = (self.font_size as f32 * 1.5) as u32;
    }

    /// Get font size
    pub fn font_size(&self) -> u32 {
        self.font_size
    }

    /// Get line height
    pub fn line_height(&self) -> u32 {
        self.line_height
    }

    /// Calculate text dimensions
    pub fn measure_text(&self, text: &str) -> (u32, u32) {
        let width = (text.len() as u32) * (self.font_size as u32 / 2);
        let height = self.line_height;
        (width, height)
    }

    /// Calculate lines needed for text
    pub fn line_count(&self, _text: &str) -> u32 {
        // Simplified - in real implementation would use Swash metrics
        1
    }
}

impl Default for Renderer {
    fn default() -> Self {
        Self::new(13)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_renderer_creation() {
        let renderer = Renderer::new(14);
        assert_eq!(renderer.font_size(), 14);
    }

    #[test]
    fn test_font_size_clamping() {
        let mut renderer = Renderer::new(13);
        renderer.set_font_size(100);
        assert_eq!(renderer.font_size(), 32);
    }
}
