//! Lightweight regular-expression syntax highlighting engine.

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
            Language::JavaScript => {
                highlights.extend(self._find_js_highlights(content));
            }
            Language::TypeScript => {
                highlights.extend(self._find_js_highlights(content));
                highlights.extend(self._find_typescript_highlights(content));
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
            Language::Markdown => {
                highlights.extend(self._find_markdown_highlights(content));
            }
            Language::Html | Language::Xml => {
                highlights.extend(self._find_markup_highlights(content));
            }
            Language::Bash | Language::Sql => {
                highlights.extend(self._find_bash_sql_highlights(content));
            }
            Language::Text | Language::Unknown => {}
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

    fn _find_markdown_highlights(&self, content: &str) -> Vec<Highlight> {
        let mut highlights = Vec::new();
        let trimmed = content.trim_start();
        let leading = content.len().saturating_sub(trimmed.len());

        if let Some(hashes) = markdown_heading_prefix(trimmed) {
            highlights.push(Highlight {
                start: leading,
                end: leading + hashes,
                kind: HighlightKind::Keyword,
            });
            let text_start = leading + hashes + 1;
            if text_start < content.len() {
                highlights.push(Highlight {
                    start: text_start,
                    end: content.len(),
                    kind: HighlightKind::Type,
                });
            }
            return highlights;
        }

        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            highlights.push(Highlight {
                start: leading,
                end: content.len(),
                kind: HighlightKind::String,
            });
            return highlights;
        }

        if let Some(marker_len) = markdown_marker_len(trimmed) {
            highlights.push(Highlight {
                start: leading,
                end: leading + marker_len,
                kind: HighlightKind::Operator,
            });
        }

        highlights.extend(markdown_inline_code(content));
        highlights.extend(markdown_links(content));
        highlights
    }

    fn _find_typescript_highlights(&self, content: &str) -> Vec<Highlight> {
        let mut highlights = Vec::new();
        static TS_KEYWORDS: OnceLock<Option<Regex>> = OnceLock::new();
        static TS_TYPES: OnceLock<Option<Regex>> = OnceLock::new();

        if let Some(re) = TS_KEYWORDS.get_or_init(|| {
            Regex::new(
                r"\b(interface|type|enum|implements|namespace|declare|public|private|protected|readonly|abstract)\b",
            )
            .ok()
        }) {
            for matched in re.find_iter(content) {
                highlights.push(Highlight {
                    start: matched.start(),
                    end: matched.end(),
                    kind: HighlightKind::Keyword,
                });
            }
        }

        if let Some(re) = TS_TYPES.get_or_init(|| {
            Regex::new(r"\b(string|number|boolean|unknown|any|void|never|object)\b").ok()
        }) {
            for matched in re.find_iter(content) {
                highlights.push(Highlight {
                    start: matched.start(),
                    end: matched.end(),
                    kind: HighlightKind::Type,
                });
            }
        }
        highlights
    }

    fn _find_markup_highlights(&self, content: &str) -> Vec<Highlight> {
        let mut highlights = Vec::new();
        static TAGS: OnceLock<Option<Regex>> = OnceLock::new();
        static ATTRIBUTES: OnceLock<Option<Regex>> = OnceLock::new();

        if let Some(re) = TAGS.get_or_init(|| Regex::new(r"<[!/?]?([A-Za-z][A-Za-z0-9:_-]*)").ok())
        {
            for captures in re.captures_iter(content) {
                if let Some(matched) = captures.get(1) {
                    highlights.push(Highlight {
                        start: matched.start(),
                        end: matched.end(),
                        kind: HighlightKind::Type,
                    });
                }
            }
        }

        if let Some(re) = ATTRIBUTES.get_or_init(|| {
            Regex::new(r#"([A-Za-z_:][A-Za-z0-9:._-]*)\s*=\s*("[^"]*"|'[^']*')"#).ok()
        }) {
            for captures in re.captures_iter(content) {
                if let Some(name) = captures.get(1) {
                    highlights.push(Highlight {
                        start: name.start(),
                        end: name.end(),
                        kind: HighlightKind::Variable,
                    });
                }
                if let Some(value) = captures.get(2) {
                    highlights.push(Highlight {
                        start: value.start(),
                        end: value.end(),
                        kind: HighlightKind::String,
                    });
                }
            }
        }
        highlights
    }

    fn _find_bash_sql_highlights(&self, content: &str) -> Vec<Highlight> {
        let mut highlights = Vec::new();

        static BASH_KEYWORDS: OnceLock<Option<Regex>> = OnceLock::new();
        static SQL_KEYWORDS: OnceLock<Option<Regex>> = OnceLock::new();
        let re = if self.language == Language::Bash {
            BASH_KEYWORDS.get_or_init(|| {
                Regex::new(r"\b(if|then|else|fi|for|do|done|while|case|esac|function|select)\b")
                    .ok()
            })
        } else {
            SQL_KEYWORDS.get_or_init(|| {
                Regex::new(
                    r"(?i)\b(SELECT|FROM|WHERE|JOIN|INSERT|INTO|UPDATE|DELETE|CREATE|DROP|ALTER|PRIMARY|KEY|ORDER|GROUP|BY|VALUES|LIMIT)\b",
                )
                .ok()
            })
        };
        let Some(re) = re else {
            return highlights;
        };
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

fn markdown_heading_prefix(content: &str) -> Option<usize> {
    let hashes = content.bytes().take_while(|byte| *byte == b'#').count();
    (1..=6)
        .contains(&hashes)
        .then(|| content.as_bytes().get(hashes))
        .flatten()
        .filter(|byte| **byte == b' ')
        .map(|_| hashes)
}

fn markdown_marker_len(content: &str) -> Option<usize> {
    if content.starts_with("> ")
        || content.starts_with("- ")
        || content.starts_with("* ")
        || content.starts_with("+ ")
    {
        return Some(1);
    }
    let digits = content
        .bytes()
        .take_while(|byte| byte.is_ascii_digit())
        .count();
    (digits > 0 && content.as_bytes().get(digits..digits + 2) == Some(b". ")).then_some(digits + 1)
}

fn markdown_inline_code(content: &str) -> Vec<Highlight> {
    let mut highlights = Vec::new();
    let mut cursor = 0usize;
    while let Some(relative_start) = content[cursor..].find('`') {
        let start = cursor + relative_start;
        let body_start = start + 1;
        let Some(relative_end) = content[body_start..].find('`') else {
            break;
        };
        let end = body_start + relative_end + 1;
        highlights.push(Highlight {
            start,
            end,
            kind: HighlightKind::String,
        });
        cursor = end;
    }
    highlights
}

fn markdown_links(content: &str) -> Vec<Highlight> {
    let mut highlights = Vec::new();
    let mut cursor = 0usize;
    while let Some(relative_start) = content[cursor..].find('[') {
        let start = cursor + relative_start;
        let label_start = start + 1;
        let Some(relative_middle) = content[label_start..].find("](") else {
            break;
        };
        let middle = label_start + relative_middle;
        let url_start = middle + 2;
        let Some(relative_end) = content[url_start..].find(')') else {
            break;
        };
        let end = url_start + relative_end + 1;
        if label_start < middle {
            highlights.push(Highlight {
                start: label_start,
                end: middle,
                kind: HighlightKind::Function,
            });
        }
        if url_start + 1 < end {
            highlights.push(Highlight {
                start: url_start,
                end: end - 1,
                kind: HighlightKind::String,
            });
        }
        cursor = end;
    }
    highlights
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
        let highlighter = Highlighter::new(Language::JavaScript, Theme::dark());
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

    #[test]
    fn text_and_unknown_do_not_produce_syntax_spans() {
        for language in [Language::Text, Language::Unknown] {
            let line = Highlighter::new(language, Theme::dark())
                .highlight_line(1, "Meeting at 10:30 with \"Alice\"");
            assert!(line.highlights.is_empty());
        }
    }

    #[test]
    fn markdown_highlights_headings_inline_code_and_links() {
        let highlighter = Highlighter::new(Language::Markdown, Theme::dark());
        let heading = highlighter.highlight_line(1, "## Release notes");
        assert!(heading
            .highlights
            .iter()
            .any(|highlight| highlight.kind == HighlightKind::Keyword));
        assert!(heading
            .highlights
            .iter()
            .any(|highlight| highlight.kind == HighlightKind::Type));

        let body = highlighter.highlight_line(2, "Use `cargo test` and read [docs](guide.md)");
        assert!(body
            .highlights
            .iter()
            .any(|highlight| highlight.kind == HighlightKind::String));
        assert!(body
            .highlights
            .iter()
            .any(|highlight| highlight.kind == HighlightKind::Function));
    }

    #[test]
    fn bash_and_sql_keyword_regexes_are_independent_and_sql_is_case_insensitive() {
        let bash = Highlighter::new(Language::Bash, Theme::dark())
            .highlight_line(1, "if ready; then echo ok; fi");
        assert!(bash
            .highlights
            .iter()
            .any(|highlight| highlight.kind == HighlightKind::Keyword));

        let sql = Highlighter::new(Language::Sql, Theme::dark())
            .highlight_line(1, "select title from notes where archived = false");
        assert!(sql.highlights.iter().any(|highlight| {
            highlight.kind == HighlightKind::Keyword
                && &sql.content[highlight.start..highlight.end] == "select"
        }));
        assert!(sql.highlights.iter().any(|highlight| {
            highlight.kind == HighlightKind::Keyword
                && &sql.content[highlight.start..highlight.end] == "from"
        }));
    }

    #[test]
    fn typescript_and_markup_have_representative_visible_spans() {
        let typescript = Highlighter::new(Language::TypeScript, Theme::dark())
            .highlight_line(1, "interface User { name: string; active: boolean }");
        assert!(typescript
            .highlights
            .iter()
            .any(|highlight| highlight.kind == HighlightKind::Keyword));
        assert!(typescript
            .highlights
            .iter()
            .any(|highlight| highlight.kind == HighlightKind::Type));

        for (language, line) in [
            (Language::Html, "<section class=\"note\">Hello</section>"),
            (Language::Xml, "<note id=\"1\"><body>Hello</body></note>"),
        ] {
            let highlighted = Highlighter::new(language, Theme::dark()).highlight_line(1, line);
            assert!(highlighted
                .highlights
                .iter()
                .any(|highlight| highlight.kind == HighlightKind::Type));
            assert!(highlighted
                .highlights
                .iter()
                .any(|highlight| highlight.kind == HighlightKind::Variable));
            assert!(highlighted
                .highlights
                .iter()
                .any(|highlight| highlight.kind == HighlightKind::String));
        }
    }

    #[test]
    fn detected_language_drives_matching_highlight_rules() {
        let cases = [
            (
                r#"{"snippet":"fn main() { println!(\"hello\"); }"}"#,
                Language::Json,
                HighlightKind::String,
            ),
            (
                "<!doctype html><html lang=\"en\"><body>Hello</body></html>",
                Language::Html,
                HighlightKind::Type,
            ),
            (
                "<?xml version=\"1.0\"?><note id=\"1\"><body>Hello</body></note>",
                Language::Xml,
                HighlightKind::Variable,
            ),
            (
                "interface User { name: string }\nexport const user: User = { name: \"A\" };",
                Language::TypeScript,
                HighlightKind::Type,
            ),
            (
                "const greet = (name) => { console.log(name); };",
                Language::JavaScript,
                HighlightKind::Keyword,
            ),
        ];

        for (content, expected_language, expected_kind) in cases {
            let detection = crate::detect_content(content);
            assert_eq!(detection.language, expected_language, "{content:?}");
            let highlighted = Highlighter::new(detection.language, Theme::dark())
                .highlight_lines(content)
                .into_iter()
                .flat_map(|line| line.highlights)
                .collect::<Vec<_>>();
            assert!(
                highlighted
                    .iter()
                    .any(|highlight| highlight.kind == expected_kind),
                "{expected_language:?} produced no {expected_kind:?} span"
            );
        }

        let prose = "今天要讨论 fn main() 的命名，以及 TypeScript interface 的教学顺序。";
        let detection = crate::detect_content(prose);
        assert_eq!(detection.language, Language::Text);
        assert!(Highlighter::new(detection.language, Theme::dark())
            .highlight_lines(prose)
            .iter()
            .all(|line| line.highlights.is_empty()));
    }
}
