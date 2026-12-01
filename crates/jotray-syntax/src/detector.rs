//! Bounded, deterministic language detection for Auto mode.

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

        let lower = trimmed.to_ascii_lowercase();
        if let Some((language, confidence)) = strong_outer_language(trimmed, &lower, complete) {
            return Detection {
                language,
                confidence,
                sampled_bytes: sample.len(),
            };
        }

        let javascript_score = score_javascript(trimmed, &lower);
        let typescript_specific = score_typescript_specific(&lower);
        let typescript_score = (javascript_score / 2)
            .saturating_add(typescript_specific)
            .min(100);
        let javascript_score = if typescript_specific >= 60 {
            javascript_score.saturating_sub(20)
        } else {
            javascript_score
        };
        let candidates = [
            Candidate::new(Language::Json, score_json(trimmed, complete)),
            Candidate::new(Language::Html, score_html(&lower)),
            Candidate::new(Language::Xml, score_xml(&lower)),
            Candidate::new(Language::Markdown, score_markdown(trimmed)),
            Candidate::new(Language::Python, score_python(trimmed, &lower)),
            Candidate::new(Language::Bash, score_bash(trimmed, &lower)),
            Candidate::new(Language::Rust, score_rust(trimmed, &lower)),
            Candidate::new(Language::TypeScript, typescript_score),
            Candidate::new(Language::JavaScript, javascript_score),
            Candidate::new(Language::Sql, score_sql(trimmed, &lower)),
        ];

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

        let visible_chars = trimmed.chars().filter(|ch| !ch.is_whitespace()).count();
        let short_and_weak = visible_chars < 24 && best.score < 90;
        let ambiguous = best.score.saturating_sub(second.score) < MIN_DETECTION_MARGIN;
        if best.score < MIN_DETECTION_SCORE || short_and_weak || ambiguous {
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
struct Candidate {
    language: Language,
    score: u8,
}

impl Candidate {
    const fn new(language: Language, score: u8) -> Self {
        Self { language, score }
    }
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

fn strong_outer_language(content: &str, lower: &str, complete: bool) -> Option<(Language, u8)> {
    let bytes = content.as_bytes();
    if complete
        && bytes.len() >= 5
        && matches!(bytes.first().copied(), Some(b'{') | Some(b'['))
        && matches!(bytes.last().copied(), Some(b'}') | Some(b']'))
        && serde_json::from_str::<serde_json::Value>(content).is_ok()
    {
        return Some((Language::Json, 100));
    }
    if lower.starts_with("<!doctype html") {
        return Some((Language::Html, 100));
    }
    if lower.starts_with("<?xml") {
        return Some((Language::Xml, 100));
    }

    let first = first_line(lower);
    if first.starts_with("#!") && first.contains("python") {
        return Some((Language::Python, 100));
    }
    if first.starts_with("#!")
        && (first.contains("bash")
            || first.ends_with("/sh")
            || first.contains("env sh")
            || first.contains("zsh"))
    {
        return Some((Language::Bash, 100));
    }
    if has_paired_markdown_fence(content) {
        return Some((Language::Markdown, 98));
    }
    None
}

fn score_json(content: &str, complete: bool) -> u8 {
    let bytes = content.as_bytes();
    if bytes.len() < 5 || !matches!(bytes.first().copied(), Some(b'{') | Some(b'[')) {
        return 0;
    }
    if complete {
        if !matches!(bytes.last().copied(), Some(b'}') | Some(b']')) {
            return 0;
        }
        return if serde_json::from_str::<serde_json::Value>(content).is_ok() {
            98
        } else {
            0
        };
    }

    let colons = content.bytes().filter(|byte| *byte == b':').count();
    let quotes = content.bytes().filter(|byte| *byte == b'"').count();
    if colons >= 2 && quotes >= 4 {
        78
    } else {
        0
    }
}

fn score_html(lower: &str) -> u8 {
    if lower.starts_with("<html") && lower.ends_with("</html>") {
        return 98;
    }

    let distinct = [
        "<head", "<body", "<title", "<main", "<section", "<article", "<div", "<span", "<script",
        "<style", "<form", "<input", "<button", "<table", "<ul", "<li",
    ]
    .iter()
    .filter(|tag| lower.contains(*tag))
    .count();
    let markup_lines = lower
        .lines()
        .filter(|line| line.trim_start().starts_with('<'))
        .count();
    let has_markup_outer_shape = lower.starts_with('<') && lower.ends_with('>');
    if !has_markup_outer_shape && markup_lines < 2 {
        return 0;
    }
    match distinct {
        0 | 1 => 0,
        2 => 74,
        _ => 92,
    }
}

fn score_xml(lower: &str) -> u8 {
    if lower.starts_with("<?xml") {
        return 100;
    }
    if !lower.starts_with('<') || !lower.ends_with('>') || !lower.contains("</") {
        return 0;
    }

    let mut score = 45u8;
    if lower.contains("xmlns") {
        score = score.saturating_add(30);
    }
    if lower.matches("</").count() >= 2 {
        score = score.saturating_add(25);
    }
    score.min(95)
}

fn score_markdown(content: &str) -> u8 {
    let mut headings = 0usize;
    let mut fences = 0usize;
    let mut lists = 0usize;
    let mut quotes = 0usize;
    let mut links = 0usize;
    let mut nonempty_lines = 0usize;

    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        nonempty_lines += 1;
        if markdown_heading_prefix(trimmed).is_some() {
            headings += 1;
        }
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            fences += 1;
        }
        if is_markdown_list_item(trimmed) {
            lists += 1;
        }
        if trimmed.starts_with("> ") {
            quotes += 1;
        }
        if trimmed.contains("](") && trimmed.contains('[') {
            links += 1;
        }
    }

    let mut score = 0u8;
    if headings > 0 {
        score = score.saturating_add(55);
        if nonempty_lines > 1 {
            score = score.saturating_add(15);
        }
    }
    if fences >= 2 {
        score = score.saturating_add(80);
    } else if fences == 1 {
        score = score.saturating_add(45);
    }
    score = score.saturating_add((lists.min(3) * 12) as u8);
    score = score.saturating_add((quotes.min(2) * 10) as u8);
    score = score.saturating_add((links.min(2) * 20) as u8);

    let feature_kinds = usize::from(headings > 0)
        + usize::from(fences > 0)
        + usize::from(lists > 0)
        + usize::from(quotes > 0)
        + usize::from(links > 0);
    if feature_kinds >= 2 {
        score = score.saturating_add(15);
    }
    score.min(100)
}

fn score_python(content: &str, lower: &str) -> u8 {
    if first_line(lower).starts_with("#!") && first_line(lower).contains("python") {
        return 100;
    }

    let mut score = 0u8;
    for line in content.lines().map(str::trim_start) {
        if (line.starts_with("def ") && line.contains('(') && line.contains(':'))
            || (line.starts_with("class ") && line.contains(':'))
        {
            score = score.saturating_add(48);
        }
        if line.starts_with("from ") && line.contains(" import ") {
            score = score.saturating_add(28);
        } else if line.starts_with("import ") {
            score = score.saturating_add(18);
        }
        if line.starts_with('@') {
            score = score.saturating_add(12);
        }
    }
    if lower.contains("if __name__") && lower.contains("__main__") {
        score = score.saturating_add(55);
    }
    if contains_word(lower, "elif") || contains_word(lower, "lambda") {
        score = score.saturating_add(20);
    }
    if lower.contains("print(") || lower.contains("self.") {
        score = score.saturating_add(15);
    }
    if content.lines().any(|line| line.starts_with("    "))
        && content.lines().any(|line| line.trim_end().ends_with(':'))
    {
        score = score.saturating_add(18);
    }
    score.min(100)
}

fn score_bash(content: &str, lower: &str) -> u8 {
    let shebang = first_line(lower);
    if shebang.starts_with("#!")
        && (shebang.contains("bash")
            || shebang.ends_with("/sh")
            || shebang.contains("env sh")
            || shebang.contains("zsh"))
    {
        return 100;
    }

    let mut score = 0u8;
    if content.contains("$(") {
        score = score.saturating_add(30);
    }
    if content.contains("${") {
        score = score.saturating_add(25);
    }
    if content.contains("&&") || content.contains("||") {
        score = score.saturating_add(12);
    }
    if content.contains(" | ") {
        score = score.saturating_add(10);
    }
    if ["then", "fi", "do", "done", "esac"]
        .iter()
        .filter(|word| contains_word(lower, word))
        .count()
        >= 2
    {
        score = score.saturating_add(45);
    }
    for line in content.lines().map(str::trim_start) {
        if line.starts_with("export ") || line.starts_with("set -") {
            score = score.saturating_add(18);
        }
        if looks_like_shell_assignment(line) {
            score = score.saturating_add(15);
        }
    }
    score.min(100)
}

fn score_rust(content: &str, lower: &str) -> u8 {
    if lower.lines().any(is_rust_main_line) {
        return 96;
    }

    let mut score = 0u8;
    if lower
        .lines()
        .any(|line| line.trim_start().starts_with("fn "))
    {
        score = score.saturating_add(38);
    }
    if lower.contains("let mut ") {
        score = score.saturating_add(25);
    }
    if lower.contains("impl ") || lower.contains("trait ") {
        score = score.saturating_add(30);
    }
    if lower.contains("use std::") || lower.contains("use crate::") {
        score = score.saturating_add(32);
    }
    if content.contains("::") {
        score = score.saturating_add(15);
    }
    if lower.contains("println!(") || lower.contains("vec![") || lower.contains("derive(") {
        score = score.saturating_add(28);
    }
    if content.contains("#[") {
        score = score.saturating_add(18);
    }
    if content.contains("&mut ") || content.contains("->") {
        score = score.saturating_add(12);
    }
    score.min(100)
}

fn score_javascript(content: &str, lower: &str) -> u8 {
    let mut score = 0u8;
    for line in lower.lines().map(str::trim_start) {
        if line.starts_with("function ") {
            score = score.saturating_add(40);
        }
        if ["const ", "let ", "var "]
            .iter()
            .any(|prefix| line.starts_with(prefix) && line.contains('='))
        {
            score = score.saturating_add(28);
        }
        if line.starts_with("import ") && line.contains(" from ") {
            score = score.saturating_add(28);
        }
        if line.starts_with("export ") {
            score = score.saturating_add(18);
        }
    }
    if content.contains("=>") {
        score = score.saturating_add(35);
    }
    if lower.contains("console.") || lower.contains("document.") || lower.contains("require(") {
        score = score.saturating_add(25);
    }
    if content.contains('{') && content.contains('}') && content.contains(';') {
        score = score.saturating_add(12);
    }
    score.min(100)
}

fn score_typescript_specific(lower: &str) -> u8 {
    let mut score = 0u8;
    for line in lower.lines().map(str::trim_start) {
        if line.starts_with("interface ") && line.contains('{') {
            score = score.saturating_add(75);
        }
        if line.starts_with("type ") && line.contains('=') {
            score = score.saturating_add(75);
        }
        if line.starts_with("enum ") || line.contains(" implements ") {
            score = score.saturating_add(48);
        }
    }
    if [
        ": string",
        ": number",
        ": boolean",
        ": unknown",
        ": never",
        ": void",
    ]
    .iter()
    .any(|marker| lower.contains(marker))
    {
        score = score.saturating_add(38);
    }
    if lower.contains(" as const") || lower.contains(" as unknown") {
        score = score.saturating_add(30);
    }
    score.min(100)
}

fn score_sql(content: &str, lower: &str) -> u8 {
    if ![
        "select", "insert", "update", "delete", "create", "alter", "drop", "with",
    ]
    .iter()
    .any(|keyword| starts_with_word(lower, keyword))
    {
        return 0;
    }

    let structural_pair = (contains_word(lower, "select") && contains_word(lower, "from"))
        || (contains_word(lower, "insert") && contains_word(lower, "into"))
        || (contains_word(lower, "update") && contains_word(lower, "set"))
        || (contains_word(lower, "delete") && contains_word(lower, "from"))
        || (contains_word(lower, "create") && contains_word(lower, "table"));
    if !structural_pair {
        return 0;
    }

    let mut score = 58u8;
    if content.contains('*') || content.contains('=') || content.contains(';') {
        score = score.saturating_add(18);
    }
    let extra_keywords = [
        "where", "join", "values", "group", "order", "limit", "primary",
    ]
    .iter()
    .filter(|word| contains_word(lower, word))
    .count();
    score = score.saturating_add((extra_keywords.min(3) * 10) as u8);
    if content.lines().count() > 1 {
        score = score.saturating_add(8);
    }
    score.min(100)
}

fn first_line(content: &str) -> &str {
    content.lines().next().unwrap_or("").trim()
}

fn has_paired_markdown_fence(content: &str) -> bool {
    let mut opener = None;
    for line in content.lines().map(str::trim_start) {
        let Some((marker, closing)) = markdown_fence(line) else {
            continue;
        };
        match opener {
            Some(open) if open == marker && closing => return true,
            None => opener = Some(marker),
            _ => {}
        }
    }
    false
}

fn markdown_fence(line: &str) -> Option<(u8, bool)> {
    let line = line.trim();
    let marker = match line.as_bytes().first().copied() {
        Some(b'`') => b'`',
        Some(b'~') => b'~',
        _ => return None,
    };
    let marker_len = line.bytes().take_while(|byte| *byte == marker).count();
    if marker_len < 3 {
        return None;
    }
    Some((marker, line[marker_len..].trim().is_empty()))
}

fn is_rust_main_line(line: &str) -> bool {
    let mut code = line.trim_start();
    if let Some(rest) = code.strip_prefix("pub ") {
        code = rest;
    }
    if let Some(rest) = code.strip_prefix("async ") {
        code = rest;
    }
    let Some(signature) = code.strip_prefix("fn main(") else {
        return false;
    };
    signature
        .find(')')
        .is_some_and(|close| signature[close + 1..].trim_start().starts_with('{'))
}

fn contains_word(content: &str, word: &str) -> bool {
    content
        .split(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '_'))
        .any(|candidate| candidate == word)
}

fn starts_with_word(content: &str, word: &str) -> bool {
    let content = content.trim_start();
    content.strip_prefix(word).is_some_and(|rest| {
        rest.chars()
            .next()
            .is_none_or(|ch| !(ch.is_ascii_alphanumeric() || ch == '_'))
    })
}

fn looks_like_shell_assignment(line: &str) -> bool {
    let Some((name, _)) = line.split_once('=') else {
        return false;
    };
    !name.is_empty()
        && name
            .chars()
            .all(|ch| ch.is_ascii_uppercase() || ch.is_ascii_digit() || ch == '_')
        && name
            .chars()
            .next()
            .is_some_and(|ch| ch.is_ascii_uppercase() || ch == '_')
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

fn is_markdown_list_item(content: &str) -> bool {
    if ["- ", "* ", "+ "]
        .iter()
        .any(|prefix| content.starts_with(prefix))
    {
        return true;
    }
    let digits = content
        .bytes()
        .take_while(|byte| byte.is_ascii_digit())
        .count();
    digits > 0 && content.as_bytes().get(digits..digits + 2) == Some(b". ")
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
            detected(r#"{"name":"Jotray","enabled":true}"#),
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
