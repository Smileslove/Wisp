//! Stable Wisp language identities backed by WinC's pinned rule catalog.
//!
//! The public enum is intentionally small (`Copy`) and contains no upstream
//! references, which makes it suitable for retained UI and syntax caches. The
//! 71 entries in [`Language::SUPPORTED`] follow `winc-syntax`'s order exactly.

macro_rules! language_catalog {
    ($($variant:ident => $id:literal),+ $(,)?) => {
        /// A stable language identity used by persistence, hint parsing, and UI caches.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum Language {
            $(
                #[doc = concat!("WinC language rule `", $id, "`.")]
                $variant,
            )+
            /// Explicit plain-text mode. This is not one of WinC's 71 highlighted rules.
            Text,
            /// An unrecognized persisted hint. It is rendered as plain text.
            Unknown,
        }

        impl Language {
            /// All 71 highlighted languages, in the pinned WinC catalog order.
            pub const SUPPORTED: &'static [Self] = &[$(Self::$variant),+];

            /// Stable lowercase identifier used by persistence and UI actions.
            pub const fn canonical_id(self) -> &'static str {
                match self {
                    $(Self::$variant => $id,)+
                    Self::Text => "text",
                    Self::Unknown => "unknown",
                }
            }

            pub(crate) fn from_winc_id(id: &str) -> Option<Self> {
                match id {
                    $($id => Some(Self::$variant),)+
                    _ => None,
                }
            }
        }
    };
}

language_catalog! {
    Python => "python",
    Rust => "rust",
    TypeScript => "typescript",
    JavaScript => "javascript",
    ArkTs => "arkts",
    Wxs => "wxs",
    Go => "go",
    C => "c",
    Cpp => "cpp",
    ObjectiveC => "objective-c",
    ObjectiveCpp => "objective-cpp",
    Java => "java",
    Kotlin => "kotlin",
    Swift => "swift",
    Scala => "scala",
    Groovy => "groovy",
    CSharp => "csharp",
    Php => "php",
    Ruby => "ruby",
    Lua => "lua",
    Perl => "perl",
    R => "r",
    Dart => "dart",
    Zig => "zig",
    Haskell => "haskell",
    Elixir => "elixir",
    Erlang => "erlang",
    Julia => "julia",
    Clojure => "clojure",
    Ocaml => "ocaml",
    FSharp => "fsharp",
    Bash => "shell",
    Fish => "fish",
    PowerShell => "powershell",
    Batch => "batch",
    Dockerfile => "dockerfile",
    Makefile => "makefile",
    CMake => "cmake",
    Hcl => "hcl",
    Protobuf => "protobuf",
    Graphql => "graphql",
    Nix => "nix",
    Toml => "toml",
    Yaml => "yaml",
    Ini => "ini",
    Properties => "properties",
    Dotenv => "dotenv",
    Ignore => "ignore",
    Json => "json",
    Http => "http",
    Html => "html",
    Xml => "xml",
    Svg => "svg",
    Vue => "vue",
    Svelte => "svelte",
    Astro => "astro",
    Liquid => "liquid",
    Nunjucks => "nunjucks",
    Wxml => "wxml",
    Css => "css",
    Scss => "scss",
    Sass => "sass",
    Less => "less",
    Wxss => "wxss",
    Sql => "sql",
    Markdown => "markdown",
    Latex => "latex",
    Diff => "diff",
    Log => "log",
    Csv => "csv",
    Tsv => "tsv",
    Nginx => "nginx",
    Caddy => "caddy",
    Prisma => "prisma",
    Just => "just",
    Cue => "cue",
    Jq => "jq",
    Kdl => "kdl",
    Solidity => "solidity",
    GitAttributes => "gitattributes",
    Codeowners => "codeowners",
    Cangjie => "cangjie",
    Glsl => "glsl",
    Jsonc => "jsonc",
    AutoHotkey => "autohotkey",
}

/// Published Wisp compatibility hints grouped by their target language.
///
/// These strings are persisted/manual language hints, not filename extensions.
/// Keep this as the single source used by both [`Language::from_hint`] and
/// [`Language::hint_aliases`].
const HINT_ALIASES: &[(Language, &[&str])] = &[
    (Language::JavaScript, &["js", "mjs"]),
    (Language::TypeScript, &["ts", "tsx"]),
    (Language::Python, &["py"]),
    (Language::Go, &["golang"]),
    (Language::Rust, &["rs"]),
    (Language::C, &["h"]),
    (Language::Cpp, &["cc", "cxx"]),
    (Language::Json, &["jsonl"]),
    (Language::Yaml, &["yml"]),
    (Language::Html, &["htm"]),
    (Language::Bash, &["bash", "sh"]),
    (Language::Sql, &["sqlite", "postgres", "mysql"]),
    (Language::Markdown, &["md"]),
    (Language::Caddy, &["caddyfile"]),
    (Language::Just, &["justfile"]),
    (Language::Solidity, &["sol"]),
    (Language::Cangjie, &["cj"]),
    (Language::AutoHotkey, &["ahk"]),
    (Language::Text, &["txt"]),
];

impl Default for Language {
    fn default() -> Self {
        Self::Text
    }
}

impl Language {
    /// Parses a persisted/manual language hint after trimming surrounding whitespace.
    ///
    /// Accepted values are `Text`, a WinC canonical id or display name, and the
    /// published compatibility spellings returned by [`Self::hint_aliases`].
    /// Compatibility hints are not filename extensions: this method never parses
    /// paths or filenames and never performs file/content detection.
    pub fn from_hint(hint: &str) -> Self {
        let hint = hint.trim();
        if hint.eq_ignore_ascii_case(Self::Text.canonical_id()) {
            return Self::Text;
        }

        if let Some(language) = winc_syntax::find(hint).and_then(|rule| Self::from_winc_id(rule.id))
        {
            return language;
        }

        if let Some(&language) = Self::SUPPORTED.iter().find(|language| {
            language.canonical_id().eq_ignore_ascii_case(hint)
                || language.display_name().eq_ignore_ascii_case(hint)
        }) {
            return language;
        }

        HINT_ALIASES
            .iter()
            .find_map(|(language, aliases)| {
                aliases
                    .iter()
                    .any(|alias| alias.eq_ignore_ascii_case(hint))
                    .then_some(*language)
            })
            .unwrap_or(Self::Unknown)
    }

    /// Published compatibility hints accepted for this language.
    ///
    /// The returned static slice is read-only. Its entries are persisted/manual
    /// compatibility spellings for UI search, not filename extensions and not a
    /// request to infer a language from a path.
    pub fn hint_aliases(self) -> &'static [&'static str] {
        HINT_ALIASES
            .iter()
            .find_map(|(language, aliases)| (*language == self).then_some(*aliases))
            .unwrap_or(&[])
    }

    /// The 71 highlighted languages in the pinned upstream order.
    pub const fn supported() -> &'static [Self] {
        Self::SUPPORTED
    }

    /// Display name from the pinned WinC rule table or Wisp's extended catalog.
    pub fn display_name(self) -> &'static str {
        match self {
            // Preserve the existing UI/persistence label; plain text is outside
            // highlighted rules and therefore has no catalog identity.
            Self::Text => "Text",
            Self::Unknown => "Unknown",
            Self::Nginx => "Nginx",
            Self::Caddy => "Caddyfile",
            Self::Prisma => "Prisma",
            Self::Just => "Justfile",
            Self::Cue => "CUE",
            Self::Jq => "jq",
            Self::Kdl => "KDL",
            Self::Solidity => "Solidity",
            Self::GitAttributes => "Git Attributes",
            Self::Codeowners => "CODEOWNERS",
            Self::Cangjie => "Cangjie",
            Self::Glsl => "GLSL",
            _ => self
                .rule()
                .map_or(self.canonical_id(), |language| language.name),
        }
    }

    pub(crate) fn rule(self) -> Option<&'static winc_syntax::Language> {
        match self {
            Self::Text | Self::Unknown => None,
            _ => winc_syntax::find(self.canonical_id()),
        }
    }

    /// Returns the preferred line and/or block comment delimiters for this language.
    ///
    /// Line comments include a trailing space where conventional (`"// "`, `"# "`, `"-- "`).
    /// Plain text and unknown languages return empty delimiters so comment toggling is a no-op.
    pub fn comment_syntax(self) -> CommentSyntax {
        if let Some(rule) = self.rule() {
            return CommentSyntax {
                line: rule.comment_prefix(),
                block: rule.block_comments.first().copied(),
            };
        }
        match self {
            Self::Nginx
            | Self::Caddy
            | Self::Just
            | Self::Jq
            | Self::GitAttributes
            | Self::Codeowners => CommentSyntax {
                line: Some("# "),
                block: None,
            },
            Self::Prisma | Self::Cue => CommentSyntax {
                line: Some("// "),
                block: None,
            },
            Self::Kdl | Self::Solidity | Self::Cangjie | Self::Glsl => CommentSyntax {
                line: Some("// "),
                block: Some(("/*", "*/")),
            },
            _ => CommentSyntax::NONE,
        }
    }

    /// Returns the language-specific auto-indentation rules used by smart newline and Tab.
    ///
    /// Plain text, Markdown, and other prose/data formats return empty `indent_after` so
    /// punctuation such as `:` or unclosed brackets never trigger code-style indentation.
    pub fn indent_syntax(self) -> IndentSyntax {
        if let Some(rule) = self.rule() {
            return IndentSyntax {
                indent_after: rule.indent_after,
                tag_indent: rule.tag_indent,
                line_comment: rule.comment_prefix(),
                single_quote_string: rule.single_quote_string,
            };
        }
        match self {
            Self::Nginx
            | Self::Caddy
            | Self::Prisma
            | Self::Cue
            | Self::Jq
            | Self::Kdl
            | Self::Solidity
            | Self::Cangjie
            | Self::Glsl => IndentSyntax {
                indent_after: &['{', '(', '['],
                tag_indent: false,
                line_comment: self.comment_syntax().line,
                single_quote_string: false,
            },
            Self::Just => IndentSyntax {
                indent_after: &[':'],
                tag_indent: false,
                line_comment: Some("# "),
                single_quote_string: false,
            },
            _ => IndentSyntax::NONE,
        }
    }
}

/// Language-specific indentation triggers used by smart newline and contextual Tab.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct IndentSyntax {
    /// Characters immediately before the caret that open an indented block on Enter.
    /// Empty for plain text and Markdown so prose punctuation never auto-indents.
    pub indent_after: &'static [char],
    /// Whether an unclosed HTML/XML opening tag opens an indented block on Enter.
    pub tag_indent: bool,
    /// Line comment prefix so unclosed brackets inside comments are ignored.
    pub line_comment: Option<&'static str>,
    /// Whether single quotes delimit strings when scanning for unclosed brackets.
    pub single_quote_string: bool,
}

impl IndentSyntax {
    /// Empty indentation rules (plain text / prose): preserve existing indent only.
    pub const NONE: Self = Self {
        indent_after: &[],
        tag_indent: false,
        line_comment: None,
        single_quote_string: false,
    };
}

/// Resolve indentation rules for a persisted or effective block language hint.
pub fn indent_syntax_for_hint(hint: &str) -> IndentSyntax {
    let trimmed = hint.trim();
    if trimmed.eq_ignore_ascii_case("math") {
        return IndentSyntax::NONE;
    }
    Language::from_hint(trimmed).indent_syntax()
}

/// Comment delimiters used by editor comment-toggling commands.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CommentSyntax {
    /// Preferred line comment prefix (typically including a trailing space, e.g. `"// "`, `"# "`, `"-- "`).
    pub line: Option<&'static str>,
    /// Fallback block comment `(open, close)` delimiters (e.g. `("<!--", "-->")`, `("/*", "*/")`).
    pub block: Option<(&'static str, &'static str)>,
}

impl CommentSyntax {
    /// Empty comment syntax for languages without comments (such as plain text).
    pub const NONE: Self = Self {
        line: None,
        block: None,
    };

    /// Returns `true` when neither line nor block comments are defined.
    pub const fn is_empty(self) -> bool {
        self.line.is_none() && self.block.is_none()
    }
}

/// Resolve comment delimiters for a persisted or effective block language hint.
///
/// Handles Wisp's built-in `"math"` block mode (`"# "`) in addition to all WinC catalog
/// languages and compatibility aliases.
pub fn comment_syntax_for_hint(hint: &str) -> CommentSyntax {
    let trimmed = hint.trim();
    if trimmed.eq_ignore_ascii_case("math") {
        return CommentSyntax {
            line: Some("# "),
            block: None,
        };
    }
    Language::from_hint(trimmed).comment_syntax()
}

/// Returns `(auto_pair_single_quote, auto_pair_backtick)` for a language hint.
///
/// Languages where `'` is commonly used for lifetimes (Rust) or English apostrophes (Markdown,
/// plain text) disable single-quote auto-pairing while still allowing selection wrapping.
pub fn auto_pair_rules_for_hint(hint: &str) -> (bool, bool) {
    let language = Language::from_hint(hint);
    if let Some(rule) = language.rule() {
        return (rule.auto_pair_single_quote(), rule.auto_pair_backtick());
    }
    match language {
        Language::Text | Language::Unknown => (false, true),
        _ => (true, true),
    }
}

impl std::fmt::Display for Language {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.display_name())
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{HashMap, HashSet};

    use super::*;

    #[test]
    fn catalog_matches_all_winc_rules_and_extended_languages() {
        let host_ids = Language::supported()
            .iter()
            .map(|language| language.canonical_id())
            .collect::<Vec<_>>();
        let upstream_ids = winc_syntax::languages()
            .iter()
            .map(|language| language.id)
            .collect::<Vec<_>>();

        assert!(upstream_ids.len() >= 71);
        assert_eq!(host_ids.len(), 85);
        assert_eq!(host_ids.iter().copied().collect::<HashSet<_>>().len(), 85);
        let upstream_set: HashSet<&str> = upstream_ids.into_iter().collect();
        for &id in &host_ids[..71] {
            assert!(
                upstream_set.contains(id),
                "wisp catalog language {id} missing from upstream winc-syntax"
            );
        }
        for &lang in &Language::supported()[71..] {
            assert!(
                crate::supports_document_highlight(lang),
                "extended language {} should be backed by document highlighting",
                lang.canonical_id()
            );
        }
    }

    #[test]
    fn all_catalog_ids_and_display_names_round_trip() {
        for &language in Language::supported() {
            assert_eq!(
                Language::from_hint(language.canonical_id()),
                language,
                "canonical id {}",
                language.canonical_id()
            );
            assert_eq!(
                Language::from_hint(language.display_name()),
                language,
                "display name {}",
                language.display_name()
            );
        }

        assert_eq!(Language::from_hint(" Text "), Language::Text);
    }

    #[test]
    fn published_compatibility_hints_resolve() {
        for (hint, expected) in [
            ("js", Language::JavaScript),
            ("mjs", Language::JavaScript),
            ("ts", Language::TypeScript),
            ("tsx", Language::TypeScript),
            ("py", Language::Python),
            ("golang", Language::Go),
            ("rs", Language::Rust),
            ("h", Language::C),
            ("cc", Language::Cpp),
            ("cxx", Language::Cpp),
            ("jsonl", Language::Json),
            ("yml", Language::Yaml),
            ("htm", Language::Html),
            ("bash", Language::Bash),
            ("sh", Language::Bash),
            ("sqlite", Language::Sql),
            ("postgres", Language::Sql),
            ("mysql", Language::Sql),
            ("md", Language::Markdown),
            ("txt", Language::Text),
        ] {
            assert_eq!(Language::from_hint(hint), expected, "{hint}");
        }
        assert_eq!(Language::Bash.canonical_id(), "shell");
    }

    #[test]
    fn catalog_names_remain_distinct_from_compatibility_hints() {
        assert_eq!(Language::from_hint("scss"), Language::Scss);
        assert_eq!(Language::from_hint("sass"), Language::Sass);
        assert_eq!(Language::from_hint("C++"), Language::Cpp);
        assert_eq!(Language::Cpp.display_name(), "C++");
    }

    #[test]
    fn exact_catalog_language_names_are_valid_hints() {
        assert_eq!(Language::from_hint("Dockerfile"), Language::Dockerfile);
        assert_eq!(Language::from_hint("Makefile"), Language::Makefile);
    }

    #[test]
    fn filenames_paths_and_unpublished_aliases_are_unknown() {
        for hint in [
            "Dockerfile.py",
            ".env.json",
            "README.md",
            ".rs",
            "CMakeLists.txt",
            "path/main.py",
            "jsx",
            "ndjson",
            "postgresql",
            "sqlite3",
            "plain",
            "plaintext",
            "made-up",
        ] {
            assert_eq!(Language::from_hint(hint), Language::Unknown, "{hint}");
        }
    }

    #[test]
    fn compatibility_aliases_are_unique_and_do_not_conflict() {
        let mut aliases = HashMap::new();
        let languages = Language::supported()
            .iter()
            .copied()
            .chain([Language::Text, Language::Unknown]);

        for language in languages {
            for &alias in language.hint_aliases() {
                let normalized = alias.to_ascii_lowercase();
                assert!(
                    aliases.insert(normalized, language).is_none(),
                    "duplicate compatibility alias {alias}"
                );
                assert_eq!(Language::from_hint(alias), language, "{alias}");

                if let Some(mapped) =
                    winc_syntax::find(alias).and_then(|rule| Language::from_winc_id(rule.id))
                {
                    assert_eq!(mapped, language, "alias {alias} conflicts with {mapped:?}");
                }
            }
        }
    }

    #[test]
    fn comment_syntax_matches_common_languages_and_math_blocks() {
        assert_eq!(Language::Rust.comment_syntax().line, Some("// "));
        assert_eq!(Language::JavaScript.comment_syntax().line, Some("// "));
        assert_eq!(Language::Python.comment_syntax().line, Some("# "));
        assert_eq!(Language::Bash.comment_syntax().line, Some("# "));
        assert_eq!(Language::Yaml.comment_syntax().line, Some("# "));
        assert_eq!(Language::Sql.comment_syntax().line, Some("-- "));
        assert_eq!(Language::Html.comment_syntax().line, None);
        assert_eq!(Language::Html.comment_syntax().block, Some(("<!--", "-->")));
        assert_eq!(Language::Css.comment_syntax().line, None);
        assert_eq!(Language::Css.comment_syntax().block, Some(("/*", "*/")));
        assert_eq!(
            Language::Markdown.comment_syntax().block,
            Some(("<!--", "-->"))
        );
        assert!(Language::Text.comment_syntax().is_empty());
        assert!(Language::Unknown.comment_syntax().is_empty());
        assert_eq!(comment_syntax_for_hint("math").line, Some("# "));
        assert_eq!(comment_syntax_for_hint("py").line, Some("# "));
        assert_eq!(comment_syntax_for_hint("sql").line, Some("-- "));
    }

    #[test]
    fn indent_syntax_disables_block_triggers_for_prose_and_keeps_code_rules() {
        assert_eq!(indent_syntax_for_hint("text"), IndentSyntax::NONE);
        assert_eq!(indent_syntax_for_hint("unknown"), IndentSyntax::NONE);
        assert_eq!(indent_syntax_for_hint("markdown").indent_after, &[]);
        assert_eq!(indent_syntax_for_hint("math"), IndentSyntax::NONE);

        assert!(indent_syntax_for_hint("python").indent_after.contains(&':'));
        assert!(indent_syntax_for_hint("yaml").indent_after.contains(&':'));
        assert!(indent_syntax_for_hint("rust").indent_after.contains(&'{'));
        assert!(!indent_syntax_for_hint("rust").indent_after.contains(&':'));
        assert!(indent_syntax_for_hint("html").tag_indent);
    }
}
