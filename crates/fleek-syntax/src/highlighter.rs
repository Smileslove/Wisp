//! Syntax highlighting engine using tree-sitter (when available)

use crate::languages::Language;
use crate::theme::Theme;

/// Represents a highlight span in text
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Highlight {
    /// Start byte offset
    pub start: usize,
    /// End byte offset
    pub end: usize,
    /// Highlight type (keyword, string, comment, etc.)
    pub kind: HighlightKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HighlightKind {
    Keyword,
    String,
    Comment,
    Function,
    Number,
    Operator,
    Type,
    Variable,
    Unknown,
}

/// A line with highlight information
#[derive(Debug, Clone)]
pub struct HighlightLine {
    pub line_number: usize,
    pub content: String,
    pub highlights: Vec<Highlight>,
}

/// Main syntax highlighting engine
pub struct Highlighter {
    language: Language,
    theme: Theme,
}

impl Highlighter {
    /// Create a new highlighter for a language
    pub fn new(language: Language, theme: Theme) -> Self {
        Self { language, theme }
    }

    /// Highlight a single line
    pub fn highlight_line(&self, line_number: usize, content: &str) -> HighlightLine {
        let highlights = self._extract_highlights(content);
        HighlightLine {
            line_number,
            content: content.to_string(),
            highlights,
        }
    }

    /// Highlight multiple lines
    pub fn highlight_lines(&self, content: &str) -> Vec<HighlightLine> {
        content
            .lines()
            .enumerate()
            .map(|(idx, line)| self.highlight_line(idx + 1, line))
            .collect()
    }

    /// Set the language for this highlighter
    pub fn set_language(&mut self, language: Language) {
        self.language = language;
    }

    /// Set the theme for this highlighter
    pub fn set_theme(&mut self, theme: Theme) {
        self.theme = theme;
    }

    /// Get the current language
    pub fn language(&self) -> Language {
        self.language
    }

    /// Get the current theme
    pub fn theme(&self) -> &Theme {
        &self.theme
    }

    /// Simple regex-based highlighting (fallback when tree-sitter unavailable)
    fn _extract_highlights(&self, _content: &str) -> Vec<Highlight> {
        // TODO: Implement basic regex-based highlighting as fallback
        // For now, return empty - will be enhanced with tree-sitter integration
        Vec::new()
    }
}

impl Default for Highlighter {
    fn default() -> Self {
        Self {
            language: Language::Text,
            theme: Theme::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_highlighter_creation() {
        let highlighter =
            Highlighter::new(Language::JavaScript, Theme::dark());
        assert_eq!(highlighter.language(), Language::JavaScript);
    }

    #[test]
    fn test_highlight_line() {
        let highlighter = Highlighter::new(Language::Text, Theme::dark());
        let line = highlighter.highlight_line(1, "hello world");
        assert_eq!(line.line_number, 1);
        assert_eq!(line.content, "hello world");
    }

    #[test]
    fn test_highlight_lines() {
        let highlighter = Highlighter::new(Language::Text, Theme::dark());
        let lines = highlighter.highlight_lines("line1\nline2\nline3");
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0].line_number, 1);
        assert_eq!(lines[1].line_number, 2);
    }
}
