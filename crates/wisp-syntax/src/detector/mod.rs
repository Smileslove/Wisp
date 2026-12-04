//! Bounded, deterministic three-layer language detection for Auto mode.
//!
//! Architecture:
//! - **L1 (`rules`)**: Deterministic outer-format parsers & strong anchors
//!   (JSON, TOML, HTML, XML, SVG, PHP, Shebang, Diff, HTTP, Dockerfile, Markdown fences).
//! - **L2 (`scorers`)**: Fast, modular feature scorers across 27 high-frequency
//!   languages and formats over a single pre-scanned [`SampleContext`].
//! - **L3 (this module)**: Close-cousin tie-breaking, prose/CJK abstention
//!   guardrails, and confidence/margin gating so ordinary notes stay `Text`.

#[cfg(test)]
mod benchmark_tests;
mod rules;
mod scorers;

use crate::Language;

/// Maximum UTF-8 bytes inspected by [`LanguageDetector`].
pub const DETECTION_MAX_BYTES: usize = 16 * 1024;
/// Maximum logical lines inspected by [`LanguageDetector`].
pub const DETECTION_MAX_LINES: usize = 256;

const MIN_DETECTION_SCORE: u8 = 70;
const MIN_DETECTION_MARGIN: u8 = 8;

/// A concrete language inferred from block content.
///
/// `confidence` is a deterministic score in the inclusive range `0..=100`.
/// Callers should persist the user's Auto/manual choice separately; this
/// transient result must not overwrite an explicit language selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Detection {
    /// Concrete language selected for highlighting.
    pub language: Language,
    /// Detection score in the inclusive range `0..=100`.
    pub confidence: u8,
    /// Number of source bytes inspected.
    pub sampled_bytes: usize,
}

/// Lightweight detector used to resolve Auto language selections.
///
/// Only the first [`DETECTION_MAX_BYTES`] bytes and
/// [`DETECTION_MAX_LINES`] logical lines are inspected. Weak or ambiguous
/// candidates deliberately fall back to [`Language::Text`].
#[derive(Debug, Clone, Copy, Default)]
pub struct LanguageDetector;

impl LanguageDetector {
    /// Detect a concrete language from bounded source content.
    pub fn detect(&self, content: &str) -> Detection {
        let (sample, complete) = bounded_sample(content);
        let trimmed = sample.trim();
        if trimmed.is_empty() {
            return text_detection(sample.len(), 100);
        }

        let ctx = SampleContext::new(trimmed, complete);

        // L1: Deterministic parsers and unambiguous outer anchors.
        if let Some((language, confidence)) = rules::detect_deterministic(&ctx) {
            return Detection {
                language,
                confidence,
                sampled_bytes: sample.len(),
            };
        }

        // L2: Modular heuristic scoring across 27 languages/formats.
        let candidates = scorers::score_all(&ctx);

        // L3: Pick top-2, apply prose/CJK guardrail and confidence/margin gates.
        let mut best = Candidate::new(Language::Text, 0);
        let mut second = Candidate::new(Language::Text, 0);
        for candidate in candidates {
            if candidate.score > best.score {
                second = best;
                best = candidate;
            } else if candidate.score > second.score {
                second = candidate;
            }
        }

        let short_and_weak = ctx.visible_chars < 24 && best.score < 90;
        let ambiguous = best.score.saturating_sub(second.score) < MIN_DETECTION_MARGIN;
        let cjk_prose_guard = is_likely_cjk_prose(&ctx, best);
        if best.score < MIN_DETECTION_SCORE || short_and_weak || ambiguous || cjk_prose_guard {
            let confidence = 100u8.saturating_sub(best.score / 2).max(55);
            return text_detection(sample.len(), confidence);
        }

        Detection {
            language: best.language,
            confidence: best.score,
            sampled_bytes: sample.len(),
        }
    }
}

/// Detect a concrete language using the default bounded detector.
pub fn detect_content(content: &str) -> Detection {
    LanguageDetector.detect(content)
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Candidate {
    pub(super) language: Language,
    pub(super) score: u8,
}

impl Candidate {
    pub(super) const fn new(language: Language, score: u8) -> Self {
        Self { language, score }
    }
}

/// Pre-scanned ASCII word flags used across multiple L2 scorers in O(1).
pub(super) const KW_THEN: u32 = 1 << 0;
pub(super) const KW_FI: u32 = 1 << 1;
pub(super) const KW_DO: u32 = 1 << 2;
pub(super) const KW_DONE: u32 = 1 << 3;
pub(super) const KW_ESAC: u32 = 1 << 4;
pub(super) const KW_ELIF: u32 = 1 << 5;
pub(super) const KW_LAMBDA: u32 = 1 << 6;
pub(super) const KW_FUNCTION: u32 = 1 << 7;
pub(super) const KW_RETURN: u32 = 1 << 8;
pub(super) const KW_CONST: u32 = 1 << 9;

/// Single-pass pre-scanned view of a bounded sample shared by L1/L2/L3.
pub(super) struct SampleContext<'a> {
    pub(super) trimmed: &'a str,
    pub(super) lower: String,
    pub(super) lines: Vec<&'a str>,
    pub(super) trimmed_lines: Vec<&'a str>,
    pub(super) first_line: &'a str,
    pub(super) complete: bool,
    pub(super) visible_chars: usize,
    pub(super) cjk_chars: usize,
    pub(super) has_braces: bool,
    pub(super) has_semicolon: bool,
    pub(super) has_angle: bool,
    pub(super) has_colon: bool,
    pub(super) has_equals: bool,
    pub(super) kw_flags: u32,
}

impl<'a> SampleContext<'a> {
    fn new(trimmed: &'a str, complete: bool) -> Self {
        let lower = trimmed.to_ascii_lowercase();
        let lines: Vec<&'a str> = trimmed.lines().collect();
        let trimmed_lines: Vec<&'a str> = lines.iter().map(|line| line.trim_start()).collect();
        let first_line = lines.first().copied().unwrap_or("").trim();

        let mut visible_chars = 0usize;
        let mut cjk_chars = 0usize;
        let mut has_braces = false;
        let mut has_semicolon = false;
        let mut has_angle = false;
        let mut has_colon = false;
        let mut has_equals = false;

        for ch in trimmed.chars() {
            if !ch.is_whitespace() {
                visible_chars += 1;
                if is_cjk_char(ch) {
                    cjk_chars += 1;
                }
            }
            match ch {
                '{' | '}' => has_braces = true,
                ';' => has_semicolon = true,
                '<' | '>' => has_angle = true,
                ':' => has_colon = true,
                '=' => has_equals = true,
                _ => {}
            }
        }

        let mut kw_flags = 0u32;
        for word in lower.split(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '_')) {
            match word {
                "then" => kw_flags |= KW_THEN,
                "fi" => kw_flags |= KW_FI,
                "do" => kw_flags |= KW_DO,
                "done" => kw_flags |= KW_DONE,
                "esac" => kw_flags |= KW_ESAC,
                "elif" => kw_flags |= KW_ELIF,
                "lambda" => kw_flags |= KW_LAMBDA,
                "function" => kw_flags |= KW_FUNCTION,
                "return" => kw_flags |= KW_RETURN,
                "const" => kw_flags |= KW_CONST,
                _ => {}
            }
        }

        Self {
            trimmed,
            lower,
            lines,
            trimmed_lines,
            first_line,
            complete,
            visible_chars,
            cjk_chars,
            has_braces,
            has_semicolon,
            has_angle,
            has_colon,
            has_equals,
            kw_flags,
        }
    }

    #[inline]
    pub(super) fn has_kw(&self, flag: u32) -> bool {
        (self.kw_flags & flag) != 0
    }

    pub(super) fn first_line_lower(&self) -> &str {
        self.lower.lines().next().unwrap_or("").trim()
    }
}

fn is_cjk_char(ch: char) -> bool {
    matches!(
        ch as u32,
        0x4E00..=0x9FFF | 0x3400..=0x4DBF | 0x3000..=0x303F | 0xFF00..=0xFFEF
    )
}

/// Guardrail against misclassifying CJK notes that casually mention a few code
/// tokens (e.g. "今天讨论 fn main() 和 console.log 的用法").
fn is_likely_cjk_prose(ctx: &SampleContext<'_>, best: Candidate) -> bool {
    if ctx.visible_chars == 0 || ctx.cjk_chars == 0 {
        return false;
    }
    // Markdown, HTML, XML, JSON, YAML, Log can legitimately carry heavy CJK prose.
    if matches!(
        best.language,
        Language::Markdown
            | Language::Html
            | Language::Xml
            | Language::Json
            | Language::Yaml
            | Language::Log
    ) {
        return false;
    }
    // If at least half of visible characters are CJK and the score is not an
    // overwhelming structural code match, keep it as plain text.
    ctx.cjk_chars * 2 >= ctx.visible_chars && best.score < 92
}

fn text_detection(sampled_bytes: usize, confidence: u8) -> Detection {
    Detection {
        language: Language::Text,
        confidence,
        sampled_bytes,
    }
}

fn bounded_sample(content: &str) -> (&str, bool) {
    let mut end = content.len().min(DETECTION_MAX_BYTES);
    while end > 0 && !content.is_char_boundary(end) {
        end -= 1;
    }

    let mut lines = 1usize;
    for (index, byte) in content.as_bytes()[..end].iter().enumerate() {
        if *byte == b'\n' {
            if lines >= DETECTION_MAX_LINES {
                end = index;
                break;
            }
            lines += 1;
        }
    }
    (&content[..end], end == content.len())
}

pub(super) fn contains_word(content: &str, word: &str) -> bool {
    content
        .split(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '_'))
        .any(|candidate| candidate == word)
}

pub(super) fn starts_with_word(content: &str, word: &str) -> bool {
    let content = content.trim_start();
    content.strip_prefix(word).is_some_and(|rest| {
        rest.chars()
            .next()
            .is_none_or(|ch| !(ch.is_ascii_alphanumeric() || ch == '_'))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn detected(content: &str) -> Language {
        detect_content(content).language
    }

    #[test]
    fn detects_markup_and_structured_data() {
        assert_eq!(
            detected(r#"{"name":"Wisp","enabled":true}"#),
            Language::Json
        );
        assert_eq!(
            detected("<!doctype html><html><body><main>Notes</main></body></html>"),
            Language::Html
        );
        assert_eq!(
            detected("<?xml version=\"1.0\"?><note><body>Hello</body></note>"),
            Language::Xml
        );
        assert_eq!(
            detected(
                "# Release notes\n\n- Add detection\n- Keep prose safe\n\n[Guide](https://example.com)"
            ),
            Language::Markdown
        );
    }

    #[test]
    fn detects_script_and_programming_languages() {
        assert_eq!(
            detected("def greet(name):\n    print(f\"Hello {name}\")\n\ngreet(\"world\")"),
            Language::Python
        );
        assert_eq!(
            detected("#!/usr/bin/env bash\nfor file in *.rs; do\n  echo \"$file\"\ndone"),
            Language::Bash
        );
        assert_eq!(
            detected("fn main() { println!(\"hello\"); }"),
            Language::Rust
        );
        assert_eq!(
            detected("const greet = (name) => { console.log(`Hello ${name}`); };"),
            Language::JavaScript
        );
        assert_eq!(
            detected(
                "interface User { name: string; active: boolean }\nconst user: User = { name: \"A\", active: true };"
            ),
            Language::TypeScript
        );
        assert_eq!(
            detected(
                "select title, updated_at\nfrom notes\nwhere archived = false\norder by updated_at;"
            ),
            Language::Sql
        );
    }

    #[test]
    fn conservatively_keeps_short_unicode_and_prose_as_text() {
        for content in [
            "hello",
            "这是一段普通中文笔记，不是程序代码。",
            "Select an item from the list and continue reading.",
            "Meeting at 10:30 with Alice; bring the design notes.",
            "# maybe a tag",
            "{}",
        ] {
            assert_eq!(detected(content), Language::Text, "{content:?}");
        }
    }

    #[test]
    fn strong_signatures_can_identify_short_code() {
        assert_eq!(detected("fn main() {}"), Language::Rust);
        assert_eq!(detected(r#"{"a":1}"#), Language::Json);
        assert_eq!(detected("#!/bin/sh\necho ok"), Language::Bash);
    }

    #[test]
    fn weak_or_ambiguous_fragments_fall_back_to_text() {
        for content in [
            "const value",
            "select name from people",
            "<note>hello</note>",
            "name = value",
            "- one item",
        ] {
            assert_eq!(detected(content), Language::Text, "{content:?}");
        }
    }

    #[test]
    fn detection_is_bounded_and_deterministic() {
        let mut content = "普通文本\n".repeat(DETECTION_MAX_LINES + 20);
        content.push_str("fn main() { println!(\"outside sample\"); }");
        let first = detect_content(&content);
        let second = detect_content(&content);
        assert_eq!(first, second);
        assert_eq!(first.language, Language::Text);
        assert!(first.sampled_bytes <= DETECTION_MAX_BYTES);
        assert!(first.sampled_bytes < content.len());
    }

    #[test]
    fn strong_outer_signatures_win_over_embedded_code_text() {
        assert_eq!(
            detected(r#"{"snippet":"fn main() { println!(\"hello\"); }"}"#),
            Language::Json
        );
        assert_eq!(
            detected(
                "<!doctype html><html><body><script>const run = () => console.log('ok');</script></body></html>"
            ),
            Language::Html
        );
        assert_eq!(
            detected(
                "<?xml version=\"1.0\"?><note><code>fn main() {}</code><body>Text</body></note>"
            ),
            Language::Xml
        );
        assert_eq!(
            detected("# Example\n\n```typescript\ninterface User { name: string }\n```"),
            Language::Markdown
        );
    }

    #[test]
    fn typescript_specific_structure_beats_saturated_javascript_score() {
        let content = "interface User { name: string; active: boolean }\n\
                       export const load = async (user: User) => { console.log(user.name); return user; };";
        assert_eq!(detected(content), Language::TypeScript);
    }

    #[test]
    fn technical_prose_mentioning_rust_entry_point_stays_text() {
        assert_eq!(
            detected("今天要讨论 fn main() 的命名，以及它在教程里的展示方式。"),
            Language::Text
        );
    }

    #[test]
    fn prose_mentioning_html_markers_stays_text() {
        for content in [
            "请解释为什么 HTML 文件要写 <!DOCTYPE html>。",
            "教程会展示 <html><body>示例</body></html>，随后说明每个标签。",
        ] {
            assert_eq!(detected(content), Language::Text, "{content:?}");
        }
    }

    #[test]
    fn byte_limit_preserves_utf8_boundaries() {
        let content = "界".repeat(DETECTION_MAX_BYTES);
        let result = detect_content(&content);
        assert_eq!(result.language, Language::Text);
        assert!(result.sampled_bytes <= DETECTION_MAX_BYTES);
        assert_eq!(result.sampled_bytes % "界".len(), 0);
    }

    #[test]
    fn truncated_sample_can_still_identify_large_json() {
        let entries = (0..2_000)
            .map(|index| format!(r#""key-{index}":{index}"#))
            .collect::<Vec<_>>()
            .join(",");
        let content = format!("{{{entries}}}");
        let result = detect_content(&content);
        assert_eq!(result.language, Language::Json);
        assert_eq!(result.sampled_bytes, DETECTION_MAX_BYTES);
    }
}
