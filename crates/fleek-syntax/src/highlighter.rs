//! Syntax highlighting engine using tree-sitter (when available)

use crate::languages::Language;
use crate::theme::Theme;
use regex::Regex;
use std::sync::OnceLock;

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

    /// Regex-based highlighting (fallback and primary implementation)
    fn _extract_highlights(&self, content: &str) -> Vec<Highlight> {
        let mut highlights = Vec::new();

        match self.language {
            Language::JavaScript | Language::TypeScript => {
                highlights.extend(self._find_js_highlights(content));
            }
            Language::Python => {
                highlights.extend(self._find_python_highlights(content));
            }
            Language::Rust => {
                highlights.extend(self._find_rust_highlights(content));
            }
            Language::Json => {
                highlights.extend(self._find_json_highlights(content));
            }
            Language::Bash | Language::Sql => {
                highlights.extend(self._find_bash_sql_highlights(content));
            }
            _ => {
                // Generic highlighting for other languages
                highlights.extend(self._find_generic_highlights(content));
            }
        }

        highlights.sort_by_key(|h| h.start);
        highlights
    }

    fn _find_js_highlights(&self, content: &str) -> Vec<Highlight> {
        let mut highlights = Vec::new();

        // Keywords
        static JS_KEYWORDS: OnceLock<Regex> = OnceLock::new();
        let re = JS_KEYWORDS.get_or_init(|| {
            Regex::new(r"\b(function|const|let|var|if|else|for|while|return|async|await|class|import|export|from)\b")
                .unwrap()
        });
        for cap in re.captures_iter(content) {
            if let Some(m) = cap.get(0) {
                highlights.push(Highlight {
                    start: m.start(),
                    end: m.end(),
                    kind: HighlightKind::Keyword,
                });
            }
        }

        // Strings
        static STRING_RE: OnceLock<Regex> = OnceLock::new();
        let re = STRING_RE.get_or_init(|| Regex::new(r#"["'`].*?["'`]"#).unwrap());
        for cap in re.captures_iter(content) {
            if let Some(m) = cap.get(0) {
                highlights.push(Highlight {
                    start: m.start(),
                    end: m.end(),
                    kind: HighlightKind::String,
                });
            }
        }

        // Comments
        static COMMENT_RE: OnceLock<Regex> = OnceLock::new();
        let re = COMMENT_RE.get_or_init(|| Regex::new(r"//.*|/\*.*?\*/").unwrap());
        for cap in re.captures_iter(content) {
            if let Some(m) = cap.get(0) {
                highlights.push(Highlight {
                    start: m.start(),
                    end: m.end(),
                    kind: HighlightKind::Comment,
                });
            }
        }

        highlights
    }

    fn _find_python_highlights(&self, content: &str) -> Vec<Highlight> {
        let mut highlights = Vec::new();

        static PY_KEYWORDS: OnceLock<Regex> = OnceLock::new();
        let re = PY_KEYWORDS.get_or_init(|| {
            Regex::new(r"\b(def|class|if|else|elif|for|while|return|import|from|as|with|try|except|finally|pass|lambda)\b")
                .unwrap()
        });
        for cap in re.captures_iter(content) {
            if let Some(m) = cap.get(0) {
                highlights.push(Highlight {
                    start: m.start(),
                    end: m.end(),
                    kind: HighlightKind::Keyword,
                });
            }
        }

        static PY_COMMENT_RE: OnceLock<Regex> = OnceLock::new();
        let re = PY_COMMENT_RE.get_or_init(|| Regex::new(r"#.*").unwrap());
        for cap in re.captures_iter(content) {
            if let Some(m) = cap.get(0) {
                highlights.push(Highlight {
                    start: m.start(),
                    end: m.end(),
                    kind: HighlightKind::Comment,
                });
            }
        }

        highlights
    }

    fn _find_rust_highlights(&self, content: &str) -> Vec<Highlight> {
        let mut highlights = Vec::new();

        static RUST_KEYWORDS: OnceLock<Regex> = OnceLock::new();
        let re = RUST_KEYWORDS.get_or_init(|| {
            Regex::new(r"\b(fn|let|mut|const|struct|enum|impl|trait|pub|unsafe|async|await|match|if|else|for|while|loop|return)\b")
                .unwrap()
        });
        for cap in re.captures_iter(content) {
            if let Some(m) = cap.get(0) {
                highlights.push(Highlight {
                    start: m.start(),
                    end: m.end(),
                    kind: HighlightKind::Keyword,
                });
            }
        }

        static RUST_COMMENT_RE: OnceLock<Regex> = OnceLock::new();
        let re = RUST_COMMENT_RE.get_or_init(|| Regex::new(r"//.*").unwrap());
        for cap in re.captures_iter(content) {
            if let Some(m) = cap.get(0) {
                highlights.push(Highlight {
                    start: m.start(),
                    end: m.end(),
                    kind: HighlightKind::Comment,
                });
            }
        }

        highlights
    }

    fn _find_json_highlights(&self, content: &str) -> Vec<Highlight> {
        let mut highlights = Vec::new();

        // JSON keys and values
        static JSON_KEY_RE: OnceLock<Regex> = OnceLock::new();
        let re = JSON_KEY_RE.get_or_init(|| Regex::new(r#""[^"]*""#).unwrap());
        for cap in re.captures_iter(content) {
            if let Some(m) = cap.get(0) {
                highlights.push(Highlight {
                    start: m.start(),
                    end: m.end(),
                    kind: HighlightKind::String,
                });
            }
        }

        // Numbers
        static NUMBER_RE: OnceLock<Regex> = OnceLock::new();
        let re = NUMBER_RE.get_or_init(|| Regex::new(r"\b\d+\.?\d*\b").unwrap());
        for cap in re.captures_iter(content) {
            if let Some(m) = cap.get(0) {
                highlights.push(Highlight {
                    start: m.start(),
                    end: m.end(),
                    kind: HighlightKind::Number,
                });
            }
        }

        highlights
    }

    fn _find_bash_sql_highlights(&self, content: &str) -> Vec<Highlight> {
        let mut highlights = Vec::new();

        static CMD_KEYWORDS: OnceLock<Regex> = OnceLock::new();
        let re = CMD_KEYWORDS.get_or_init(|| {
            if self.language == Language::Bash {
                Regex::new(r"\b(if|then|else|fi|for|do|done|while|case|esac|function|select)\b").unwrap()
            } else {
                Regex::new(r"\b(SELECT|FROM|WHERE|JOIN|INSERT|UPDATE|DELETE|CREATE|DROP|ALTER|PRIMARY|KEY)\b")
                    .unwrap()
            }
        });
        for cap in re.captures_iter(content) {
            if let Some(m) = cap.get(0) {
                highlights.push(Highlight {
                    start: m.start(),
                    end: m.end(),
                    kind: HighlightKind::Keyword,
                });
            }
        }

        highlights
    }

    fn _find_generic_highlights(&self, content: &str) -> Vec<Highlight> {
        let mut highlights = Vec::new();

        // Generic strings (quoted text)
        static GENERIC_STRING: OnceLock<Regex> = OnceLock::new();
        let re = GENERIC_STRING.get_or_init(|| Regex::new(r#"".*?"|'.*?'"#).unwrap());
        for cap in re.captures_iter(content) {
            if let Some(m) = cap.get(0) {
                highlights.push(Highlight {
                    start: m.start(),
                    end: m.end(),
                    kind: HighlightKind::String,
                });
            }
        }

        // Generic numbers
        static GENERIC_NUMBER: OnceLock<Regex> = OnceLock::new();
        let re = GENERIC_NUMBER.get_or_init(|| Regex::new(r"\b\d+\.?\d*\b").unwrap());
        for cap in re.captures_iter(content) {
            if let Some(m) = cap.get(0) {
                highlights.push(Highlight {
                    start: m.start(),
                    end: m.end(),
                    kind: HighlightKind::Number,
                });
            }
        }

        highlights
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
