//! Language definitions and detection

/// Supported programming languages
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Language {
    JavaScript,
    TypeScript,
    Python,
    Java,
    Go,
    Rust,
    C,
    Cpp,
    Json,
    Yaml,
    Toml,
    Xml,
    Html,
    Css,
    Bash,
    Sql,
    Text,
    Unknown,
}

impl Language {
    /// Detect language from file extension or language hint
    pub fn detect(hint: &str) -> Self {
        match hint.to_lowercase().as_str() {
            "js" | "javascript" | "mjs" => Language::JavaScript,
            "ts" | "typescript" | "tsx" => Language::TypeScript,
            "py" | "python" => Language::Python,
            "java" => Language::Java,
            "go" | "golang" => Language::Go,
            "rs" | "rust" => Language::Rust,
            "c" | "h" => Language::C,
            "cpp" | "cc" | "cxx" | "c++" => Language::Cpp,
            "json" | "jsonl" => Language::Json,
            "yaml" | "yml" => Language::Yaml,
            "toml" => Language::Toml,
            "xml" => Language::Xml,
            "html" | "htm" => Language::Html,
            "css" | "scss" | "sass" => Language::Css,
            "bash" | "sh" | "shell" => Language::Bash,
            "sql" | "sqlite" | "postgres" | "mysql" => Language::Sql,
            "txt" | "text" => Language::Text,
            _ => Language::Unknown,
        }
    }

    /// Get display name for the language
    pub fn display_name(&self) -> &'static str {
        match self {
            Language::JavaScript => "JavaScript",
            Language::TypeScript => "TypeScript",
            Language::Python => "Python",
            Language::Java => "Java",
            Language::Go => "Go",
            Language::Rust => "Rust",
            Language::C => "C",
            Language::Cpp => "C++",
            Language::Json => "JSON",
            Language::Yaml => "YAML",
            Language::Toml => "TOML",
            Language::Xml => "XML",
            Language::Html => "HTML",
            Language::Css => "CSS",
            Language::Bash => "Bash",
            Language::Sql => "SQL",
            Language::Text => "Text",
            Language::Unknown => "Unknown",
        }
    }

    /// Get file extensions for the language
    pub fn extensions(&self) -> Vec<&'static str> {
        match self {
            Language::JavaScript => vec!["js", "mjs", "jsx"],
            Language::TypeScript => vec!["ts", "tsx"],
            Language::Python => vec!["py"],
            Language::Java => vec!["java"],
            Language::Go => vec!["go"],
            Language::Rust => vec!["rs"],
            Language::C => vec!["c", "h"],
            Language::Cpp => vec!["cpp", "cc", "cxx", "h"],
            Language::Json => vec!["json"],
            Language::Yaml => vec!["yaml", "yml"],
            Language::Toml => vec!["toml"],
            Language::Xml => vec!["xml"],
            Language::Html => vec!["html", "htm"],
            Language::Css => vec!["css"],
            Language::Bash => vec!["sh", "bash"],
            Language::Sql => vec!["sql"],
            Language::Text => vec!["txt"],
            Language::Unknown => vec![],
        }
    }
}

impl Default for Language {
    fn default() -> Self {
        Language::Text
    }
}

impl std::fmt::Display for Language {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.display_name())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_language_detection() {
        assert_eq!(Language::detect("javascript"), Language::JavaScript);
        assert_eq!(Language::detect("python"), Language::Python);
        assert_eq!(Language::detect("json"), Language::Json);
    }

    #[test]
    fn test_language_display() {
        assert_eq!(Language::Rust.display_name(), "Rust");
        assert_eq!(Language::Cpp.display_name(), "C++");
    }
}
