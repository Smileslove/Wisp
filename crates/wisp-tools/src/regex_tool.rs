//! Pure-domain Regex tester, capture-group inspector, and replacement previewer.
//!
//! Backed by Rust's linear-time `regex` crate (immune to catastrophic ReDoS
//! backtracking), with match-span line/column mapping for inline UI highlighting.

use regex::RegexBuilder;
use std::fmt::Write as _;

/// Sample pattern and test text for one-click exploration.
pub const SAMPLE_PATTERN: &str = r"(?P<level>ERROR|WARN)\s+\[(?P<mod>[^\]]+)\]\s+(?P<msg>.+)";
pub const SAMPLE_INPUT: &str = "INFO  [server] listening on 127.0.0.1:8080\nWARN  [cache] hit rate dropped to 62%\nERROR [db] connection timeout after 3000ms\nERROR [auth] invalid JWT signature";

/// Regex compilation & execution flags.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RegexFlags {
    /// Case-insensitive (`(?i)`).
    pub case_insensitive: bool,
    /// Multi-line `^` and `$` (`(?m)`).
    pub multi_line: bool,
    /// Dot matches newline (`(?s)`).
    pub dot_matches_new_line: bool,
}

/// Mode of the Regex workbench.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RegexMode {
    /// Inspect all matches and capture groups.
    #[default]
    Match,
    /// Preview `replace_all` output using a replacement template (`$1`, `$name`).
    Replace,
}

/// One highlighted match span on a single logical line (0-based char columns).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RegexHighlightSpan {
    pub line: usize,
    pub start_col: usize,
    pub end_col: usize,
}

/// Output produced by one run of the Regex workbench.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RegexResult {
    pub output: String,
    pub output_lines: Vec<String>,
    pub match_count: usize,
    pub highlights: Vec<RegexHighlightSpan>,
    pub summary: String,
    pub error: Option<String>,
}

/// Execute regex matching or replacement against `input`.
pub fn run_regex_tool(
    pattern: &str,
    replacement: &str,
    input: &str,
    flags: RegexFlags,
    mode: RegexMode,
) -> RegexResult {
    if pattern.is_empty() {
        return RegexResult {
            output: String::new(),
            output_lines: vec![String::new()],
            match_count: 0,
            highlights: Vec::new(),
            summary: "等待输入正则".to_owned(),
            error: None,
        };
    }

    let regex = match RegexBuilder::new(pattern)
        .case_insensitive(flags.case_insensitive)
        .multi_line(flags.multi_line)
        .dot_matches_new_line(flags.dot_matches_new_line)
        .build()
    {
        Ok(re) => re,
        Err(base_err) => {
            return run_fancy_regex(pattern, input, replacement, mode, flags, base_err);
        }
    };

    let line_starts = compute_line_starts(input);
    let mut cursor = LineColCursor::default();
    let mut highlights = Vec::new();
    let mut match_count = 0usize;

    let capture_names: Vec<Option<&str>> = regex.capture_names().collect();

    if mode == RegexMode::Replace {
        for m in regex.find_iter(input) {
            match_count += 1;
            if highlights.len() < MAX_RENDERED_HIGHLIGHTS {
                push_match_highlights(
                    input,
                    &line_starts,
                    &mut cursor,
                    m.start(),
                    m.end(),
                    &mut highlights,
                );
            }
        }
        let normalized = normalize_numbered_capture_refs(replacement);
        let replaced = regex.replace_all(input, normalized.as_ref()).into_owned();
        let output_lines = if replaced.is_empty() {
            vec![String::new()]
        } else {
            replaced.split('\n').map(str::to_owned).collect()
        };
        return RegexResult {
            output: replaced,
            output_lines,
            match_count,
            highlights,
            summary: format!("替换 {match_count} 处匹配"),
            error: None,
        };
    }

    let mut out = String::new();
    let mut truncated = false;
    for caps in regex.captures_iter(input) {
        let Some(full) = caps.get(0) else {
            continue;
        };
        match_count += 1;
        if match_count > MAX_RENDERED_MATCHES {
            truncated = true;
            continue;
        }
        let (start_line, start_col) = cursor.line_col(input, &line_starts, full.start());
        let (end_line, end_col) = cursor.line_col(input, &line_starts, full.end());
        if highlights.len() < MAX_RENDERED_HIGHLIGHTS {
            push_match_highlights_at(
                input,
                &line_starts,
                start_line,
                start_col,
                end_line,
                end_col,
                full.start(),
                full.end(),
                &mut highlights,
            );
        }
        if match_count > 1 {
            out.push('\n');
        }
        if start_line == end_line {
            let _ = writeln!(
                out,
                "#{match_count}  第 {} 行 ({}:{})  =>  {:?}",
                start_line + 1,
                start_col + 1,
                end_col + 1,
                full.as_str()
            );
        } else {
            let _ = writeln!(
                out,
                "#{match_count}  第 {}-{} 行  =>  {:?}",
                start_line + 1,
                end_line + 1,
                full.as_str()
            );
        }

        for group_idx in 1..caps.len() {
            let name = capture_names.get(group_idx).copied().flatten();
            let label = match name {
                Some(n) => format!("${group_idx} ({n})"),
                None => format!("${group_idx}"),
            };
            match caps.get(group_idx) {
                Some(m) => {
                    let _ = writeln!(out, "    {label}: {:?}", m.as_str());
                }
                None => {
                    let _ = writeln!(out, "    {label}: <未匹配>");
                }
            }
        }
    }

    if match_count == 0 {
        out.push_str("（未找到匹配项）");
    } else if out.ends_with('\n') {
        out.pop();
    }
    if truncated {
        let _ = write!(
            out,
            "\n\n... 已省略其余 {} 处匹配（最多展示前 {MAX_RENDERED_MATCHES} 处）",
            match_count - MAX_RENDERED_MATCHES
        );
    }

    let output_lines = out.split('\n').map(str::to_owned).collect();
    let summary = if match_count == 0 {
        "0 处匹配".to_owned()
    } else {
        format!("{match_count} 处匹配")
    };
    RegexResult {
        output: out,
        output_lines,
        match_count,
        highlights,
        summary,
        error: None,
    }
}

fn run_fancy_regex(
    pattern: &str,
    input: &str,
    replacement: &str,
    mode: RegexMode,
    flags: RegexFlags,
    base_err: regex::Error,
) -> RegexResult {
    let mut prefix = String::new();
    if flags.case_insensitive || flags.multi_line || flags.dot_matches_new_line {
        prefix.push_str("(?");
        if flags.case_insensitive {
            prefix.push('i');
        }
        if flags.multi_line {
            prefix.push('m');
        }
        if flags.dot_matches_new_line {
            prefix.push('s');
        }
        prefix.push(')');
    }
    let full_pattern = if prefix.is_empty() {
        std::borrow::Cow::Borrowed(pattern)
    } else {
        std::borrow::Cow::Owned(format!("{prefix}{pattern}"))
    };

    let regex = match fancy_regex::RegexBuilder::new(&full_pattern)
        .backtrack_limit(200_000)
        .build()
    {
        Ok(re) => re,
        Err(err) => {
            return RegexResult {
                output: String::new(),
                output_lines: vec![String::new()],
                match_count: 0,
                highlights: Vec::new(),
                summary: "正则语法错误".to_owned(),
                error: Some(format!("正则表达式无效: {base_err} ({err})")),
            };
        }
    };

    let line_starts = compute_line_starts(input);
    let mut cursor = LineColCursor::default();
    let mut highlights = Vec::new();
    let mut match_count = 0usize;
    let capture_names: Vec<Option<&str>> = regex.capture_names().collect();

    if mode == RegexMode::Replace {
        for m in regex.find_iter(input) {
            let Ok(m) = m else {
                return RegexResult {
                    output: String::new(),
                    output_lines: vec![String::new()],
                    match_count: 0,
                    highlights: Vec::new(),
                    summary: "匹配超限".to_owned(),
                    error: Some("正则回溯步数超出安全上限".to_owned()),
                };
            };
            match_count += 1;
            if highlights.len() < MAX_RENDERED_HIGHLIGHTS {
                push_match_highlights(
                    input,
                    &line_starts,
                    &mut cursor,
                    m.start(),
                    m.end(),
                    &mut highlights,
                );
            }
        }
        let normalized = normalize_numbered_capture_refs(replacement);
        let replaced = regex.replace_all(input, normalized.as_ref()).into_owned();
        let output_lines = if replaced.is_empty() {
            vec![String::new()]
        } else {
            replaced.split('\n').map(str::to_owned).collect()
        };
        return RegexResult {
            output: replaced,
            output_lines,
            match_count,
            highlights,
            summary: format!("替换 {match_count} 处匹配"),
            error: None,
        };
    }

    let mut out = String::new();
    let mut truncated = false;
    for caps in regex.captures_iter(input) {
        let Ok(caps) = caps else {
            return RegexResult {
                output: String::new(),
                output_lines: vec![String::new()],
                match_count: 0,
                highlights: Vec::new(),
                summary: "匹配超限".to_owned(),
                error: Some("正则回溯步数超出安全上限".to_owned()),
            };
        };
        let Some(full) = caps.get(0) else {
            continue;
        };
        match_count += 1;
        if match_count > MAX_RENDERED_MATCHES {
            truncated = true;
            continue;
        }
        let (start_line, start_col) = cursor.line_col(input, &line_starts, full.start());
        let (end_line, end_col) = cursor.line_col(input, &line_starts, full.end());
        if highlights.len() < MAX_RENDERED_HIGHLIGHTS {
            push_match_highlights_at(
                input,
                &line_starts,
                start_line,
                start_col,
                end_line,
                end_col,
                full.start(),
                full.end(),
                &mut highlights,
            );
        }
        if match_count > 1 {
            out.push('\n');
        }
        if start_line == end_line {
            let _ = writeln!(
                out,
                "#{match_count}  第 {} 行 ({}:{})  =>  {:?}",
                start_line + 1,
                start_col + 1,
                end_col + 1,
                full.as_str()
            );
        } else {
            let _ = writeln!(
                out,
                "#{match_count}  第 {}-{} 行  =>  {:?}",
                start_line + 1,
                end_line + 1,
                full.as_str()
            );
        }

        for group_idx in 1..caps.len() {
            let name = capture_names.get(group_idx).copied().flatten();
            let label = match name {
                Some(n) => format!("${group_idx} ({n})"),
                None => format!("${group_idx}"),
            };
            match caps.get(group_idx) {
                Some(m) => {
                    let _ = writeln!(out, "    {label}: {:?}", m.as_str());
                }
                None => {
                    let _ = writeln!(out, "    {label}: <未匹配>");
                }
            }
        }
    }

    if match_count == 0 {
        out.push_str("（未找到匹配项）");
    } else if out.ends_with('\n') {
        out.pop();
    }
    if truncated {
        let _ = write!(
            out,
            "\n\n... 已省略其余 {} 处匹配（最多展示前 {MAX_RENDERED_MATCHES} 处）",
            match_count - MAX_RENDERED_MATCHES
        );
    }

    let output_lines = out.split('\n').map(str::to_owned).collect();
    let summary = if match_count == 0 {
        "0 处匹配".to_owned()
    } else {
        format!("{match_count} 处匹配")
    };
    RegexResult {
        output: out,
        output_lines,
        match_count,
        highlights,
        summary,
        error: None,
    }
}

fn compute_line_starts(text: &str) -> Vec<usize> {
    let mut starts = vec![0usize];
    for (idx, byte) in text.bytes().enumerate() {
        if byte == b'\n' {
            starts.push(idx + 1);
        }
    }
    starts
}

const MAX_RENDERED_MATCHES: usize = 5_000;
const MAX_RENDERED_HIGHLIGHTS: usize = 5_000;

/// Monotonic cursor turning sequential byte offsets into `(line, char_col)` in O(N) total time
/// instead of rescanning from line start on every match.
#[derive(Default)]
struct LineColCursor {
    line: usize,
    byte: usize,
    col: usize,
}

impl LineColCursor {
    fn line_col(
        &mut self,
        text: &str,
        line_starts: &[usize],
        byte_offset: usize,
    ) -> (usize, usize) {
        let line = match line_starts.binary_search(&byte_offset) {
            Ok(idx) => idx,
            Err(idx) => idx.saturating_sub(1),
        };
        if line == self.line && byte_offset >= self.byte {
            self.col += text[self.byte..byte_offset].chars().count();
            self.byte = byte_offset;
        } else {
            let line_start = line_starts[line];
            self.line = line;
            self.byte = byte_offset;
            self.col = text[line_start..byte_offset].chars().count();
        }
        (self.line, self.col)
    }
}

fn push_match_highlights(
    text: &str,
    line_starts: &[usize],
    cursor: &mut LineColCursor,
    start_byte: usize,
    end_byte: usize,
    out: &mut Vec<RegexHighlightSpan>,
) {
    if start_byte >= end_byte {
        return;
    }
    let (start_line, start_col) = cursor.line_col(text, line_starts, start_byte);
    let (end_line, end_col) = cursor.line_col(text, line_starts, end_byte);
    push_match_highlights_at(
        text,
        line_starts,
        start_line,
        start_col,
        end_line,
        end_col,
        start_byte,
        end_byte,
        out,
    );
}

#[allow(clippy::too_many_arguments)]
fn push_match_highlights_at(
    text: &str,
    line_starts: &[usize],
    start_line: usize,
    start_col: usize,
    end_line: usize,
    end_col: usize,
    start_byte: usize,
    end_byte: usize,
    out: &mut Vec<RegexHighlightSpan>,
) {
    if start_byte >= end_byte {
        return;
    }
    if start_line == end_line {
        if end_col > start_col {
            out.push(RegexHighlightSpan {
                line: start_line,
                start_col,
                end_col,
            });
        }
        return;
    }
    for line in start_line..=end_line {
        let line_start = line_starts[line];
        let line_end = line_starts
            .get(line + 1)
            .map_or(text.len(), |&next| next.saturating_sub(1));
        let line_text = text[line_start..line_end].trim_end_matches('\r');
        let sc = if line == start_line { start_col } else { 0 };
        let ec = if line == end_line {
            end_col
        } else {
            line_text.chars().count()
        };
        if ec > sc {
            out.push(RegexHighlightSpan {
                line,
                start_col: sc,
                end_col: ec,
            });
        }
    }
}

/// Rewrites numbered capture references followed immediately by identifier characters
/// (such as `$1px` or `$2_foo`) into braced form (`${1}px`, `${2}_foo`) so Rust's
/// `regex`/`fancy-regex` expander does not misread `1px` as a missing named group.
fn normalize_numbered_capture_refs(replacement: &str) -> std::borrow::Cow<'_, str> {
    let bytes = replacement.as_bytes();
    let mut i = 0usize;
    let mut out: Option<String> = None;
    let mut last_copied = 0usize;

    while i < bytes.len() {
        if bytes[i] != b'$' {
            i += 1;
            continue;
        }
        if i + 1 < bytes.len() && bytes[i + 1] == b'$' {
            i += 2;
            continue;
        }
        let digit_start = i + 1;
        let mut digit_end = digit_start;
        while digit_end < bytes.len() && bytes[digit_end].is_ascii_digit() {
            digit_end += 1;
        }
        if digit_end > digit_start
            && digit_end < bytes.len()
            && (bytes[digit_end].is_ascii_alphabetic() || bytes[digit_end] == b'_')
        {
            let buf = out.get_or_insert_with(|| String::with_capacity(replacement.len() + 8));
            buf.push_str(&replacement[last_copied..i]);
            buf.push_str("${");
            buf.push_str(&replacement[digit_start..digit_end]);
            buf.push('}');
            last_copied = digit_end;
            i = digit_end;
        } else {
            i = digit_end.max(i + 1);
        }
    }

    match out {
        Some(mut buf) => {
            buf.push_str(&replacement[last_copied..]);
            std::borrow::Cow::Owned(buf)
        }
        None => std::borrow::Cow::Borrowed(replacement),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_named_captures_and_records_highlights() {
        let res = run_regex_tool(
            SAMPLE_PATTERN,
            "",
            SAMPLE_INPUT,
            RegexFlags::default(),
            RegexMode::Match,
        );
        assert!(res.error.is_none());
        assert_eq!(res.match_count, 3);
        assert_eq!(res.highlights.len(), 3);
        assert!(res.output.contains("$1 (level): \"WARN\""));
        assert!(res.output.contains("$2 (mod): \"db\""));
    }

    #[test]
    fn replaces_with_capture_groups_and_flags() {
        let res = run_regex_tool(
            r"hello (\w+)",
            "hi $1!",
            "HELLO world\nhello rust",
            RegexFlags {
                case_insensitive: true,
                ..RegexFlags::default()
            },
            RegexMode::Replace,
        );
        assert!(res.error.is_none());
        assert_eq!(res.match_count, 2);
        assert_eq!(res.output, "hi world!\nhi rust!");
    }

    #[test]
    fn supports_lookaround_and_backreferences_via_fancy_regex() {
        let lookbehind = run_regex_tool(
            r"(?<=\$)\d+",
            "",
            "price: $42, eur: 99, tip: $7",
            RegexFlags::default(),
            RegexMode::Match,
        );
        assert!(lookbehind.error.is_none());
        assert_eq!(lookbehind.match_count, 2);
        assert!(lookbehind.output.contains("\"42\""));
        assert!(lookbehind.output.contains("\"7\""));

        let backref = run_regex_tool(
            r"\b(\w+)\s+\1\b",
            "$1",
            "hello hello world rust rust",
            RegexFlags::default(),
            RegexMode::Replace,
        );
        assert!(backref.error.is_none());
        assert_eq!(backref.match_count, 2);
        assert_eq!(backref.output, "hello world rust");
    }

    #[test]
    fn preserves_numbered_capture_ref_followed_by_letters() {
        let res = run_regex_tool(
            r"(\d+)",
            "$1px / $$1px / ${1}em",
            "12 24",
            RegexFlags::default(),
            RegexMode::Replace,
        );
        assert!(res.error.is_none());
        assert_eq!(res.output, "12px / $1px / 12em 24px / $1px / 24em");

        let fancy = run_regex_tool(
            r"(?<=#)(\d+)",
            "$1_ok",
            "#7 #8",
            RegexFlags::default(),
            RegexMode::Replace,
        );
        assert!(fancy.error.is_none());
        assert_eq!(fancy.output, "#7_ok #8_ok");
    }

    #[test]
    fn reports_invalid_pattern() {
        let res = run_regex_tool(
            "[unclosed",
            "",
            "abc",
            RegexFlags::default(),
            RegexMode::Match,
        );
        assert!(res.error.is_some());
    }
}
