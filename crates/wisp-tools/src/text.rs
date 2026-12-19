//! Pure-domain Text Workbench pipeline for multi-step cleaning, find & replace,
//! line filtering, case / identifier style conversion, deduplication, sorting,
//! line numbering, and live text statistics.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

/// Line deduplication mode in the Text Workbench.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextDedupeMode {
    /// Keep all lines including duplicates.
    #[default]
    None,
    /// Remove duplicate lines while preserving first-seen order.
    Unique,
    /// Keep only lines that appear more than once (each emitted once in first-seen order).
    DuplicatesOnly,
}

/// Sorting mode applied to lines in the Text Workbench.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextSortOrder {
    /// Keep original line order.
    #[default]
    None,
    /// Sort lines ascending (A -> Z).
    Asc,
    /// Sort lines descending (Z -> A).
    Desc,
    /// Sort lines in natural order (`item2` before `item10`).
    Natural,
    /// Reverse line order.
    Reverse,
}

/// Case and identifier naming conversion mode applied to lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextCaseMode {
    /// Leave character casing untouched.
    #[default]
    Original,
    /// Convert text to `UPPERCASE`.
    Upper,
    /// Convert text to `lowercase`.
    Lower,
    /// Convert line tokens to `camelCase`.
    Camel,
    /// Convert line tokens to `snake_case`.
    Snake,
    /// Convert line tokens to `PascalCase`.
    Pascal,
    /// Convert line tokens to `kebab-case`.
    Kebab,
    /// Convert line tokens to `CONSTANT_CASE`.
    Constant,
}

/// Line filtering mode (lightweight literal grep).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextFilterMode {
    /// Do not filter lines.
    #[default]
    Off,
    /// Keep only lines containing `filter_query`.
    Include,
    /// Drop lines containing `filter_query`.
    Exclude,
}

/// Composable options for the Text Workbench pipeline.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TextOptions {
    /// Strip ANSI terminal escape sequences (CSI / OSC).
    pub strip_ansi: bool,
    /// Remove the common leading indentation shared across non-empty lines.
    pub dedent: bool,
    /// Trim leading and trailing whitespace on each line.
    pub trim_lines: bool,
    /// Collapse runs of horizontal whitespace into a single ASCII space.
    pub collapse_spaces: bool,
    /// Drop empty or whitespace-only lines.
    pub remove_empty: bool,
    /// Literal substring to find and replace (inactive when empty).
    pub find_query: String,
    /// Literal replacement text used when `find_query` is non-empty.
    pub replace_with: String,
    /// Whether literal find & replace matches case-sensitively.
    pub find_case_sensitive: bool,
    /// Line filtering mode.
    pub filter_mode: TextFilterMode,
    /// Literal substring used by `filter_mode` (inactive when empty).
    pub filter_query: String,
    /// Whether line filtering matches case-sensitively.
    pub filter_case_sensitive: bool,
    /// Case / identifier naming style conversion.
    pub case: TextCaseMode,
    /// Deduplication strategy.
    pub dedupe: TextDedupeMode,
    /// Line sorting strategy.
    pub sort: TextSortOrder,
    /// Prefix each output line with an aligned 1-based line number (`1. `).
    pub add_line_numbers: bool,
}

impl TextOptions {
    /// Whether any transformation option is currently active.
    pub fn is_active(&self) -> bool {
        self.strip_ansi
            || self.dedent
            || self.trim_lines
            || self.collapse_spaces
            || self.remove_empty
            || !self.find_query.is_empty()
            || (!matches!(self.filter_mode, TextFilterMode::Off) && !self.filter_query.is_empty())
            || !matches!(self.case, TextCaseMode::Original)
            || !matches!(self.dedupe, TextDedupeMode::None)
            || !matches!(self.sort, TextSortOrder::None)
            || self.add_line_numbers
    }
}

/// Computed output and statistics from one Text Workbench run.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TextResult {
    /// Full transformed text output.
    pub output: String,
    /// Output split into logical lines for rendering.
    pub output_lines: Vec<String>,
    /// Logical line count of raw input.
    pub input_line_count: usize,
    /// Whitespace-separated word count of raw input.
    pub input_word_count: usize,
    /// Unicode scalar character count of raw input.
    pub input_char_count: usize,
    /// UTF-8 byte length of raw input.
    pub input_byte_count: usize,
    /// Logical line count of processed output.
    pub output_line_count: usize,
    /// Whitespace-separated word count of processed output.
    pub output_word_count: usize,
    /// Unicode scalar character count of processed output.
    pub output_char_count: usize,
    /// UTF-8 byte length of processed output.
    pub output_byte_count: usize,
    /// Number of duplicate lines removed when `TextDedupeMode::Unique` is active.
    pub removed_duplicates: usize,
    /// Number of lines removed by line filtering.
    pub filtered_out_lines: usize,
    /// Number of literal occurrences replaced by find & replace.
    pub replace_count: usize,
}

/// Execute the Text Workbench pipeline on `input` with `options`.
pub fn process_text(input: &str, options: &TextOptions) -> TextResult {
    let input_char_count = input.chars().count();
    let input_byte_count = input.len();
    let input_word_count = input.split_whitespace().count();

    if input.is_empty() {
        return TextResult {
            output: String::new(),
            output_lines: vec![String::new()],
            input_line_count: 0,
            input_word_count: 0,
            input_char_count: 0,
            input_byte_count: 0,
            output_line_count: 0,
            output_word_count: 0,
            output_char_count: 0,
            output_byte_count: 0,
            removed_duplicates: 0,
            filtered_out_lines: 0,
            replace_count: 0,
        };
    }

    let raw_lines: Vec<&str> = input
        .split('\n')
        .map(|l| l.trim_end_matches('\r'))
        .collect();
    let input_line_count = raw_lines.len();

    // 1. Strip ANSI escape sequences
    let mut lines: Vec<String> = if options.strip_ansi {
        raw_lines.into_iter().map(strip_ansi_codes).collect()
    } else {
        raw_lines.into_iter().map(str::to_owned).collect()
    };

    // 2. Dedent common leading indentation across non-empty lines
    if options.dedent {
        dedent_lines(&mut lines);
    }

    // 3. Per-line whitespace cleanup
    if options.trim_lines || options.collapse_spaces {
        for line in &mut lines {
            if options.trim_lines {
                let trimmed = line.trim().to_owned();
                *line = trimmed;
            }
            if options.collapse_spaces {
                *line = collapse_horizontal_spaces(line);
            }
        }
    }

    // 4. Remove empty / whitespace-only lines
    if options.remove_empty {
        lines.retain(|line| !line.trim().is_empty());
    }

    // 5. Line Filter (lightweight literal grep) — filter before find & replace so
    // replacing the matched keyword never unexpectedly hides the filtered lines.
    let mut filtered_out_lines = 0usize;
    if !matches!(options.filter_mode, TextFilterMode::Off) && !options.filter_query.is_empty() {
        let needle_lower = if options.filter_case_sensitive {
            String::new()
        } else {
            options.filter_query.to_lowercase()
        };
        let before = lines.len();
        lines.retain(|line| {
            let matched = if options.filter_case_sensitive {
                line.contains(&options.filter_query)
            } else {
                line.to_lowercase().contains(&needle_lower)
            };
            match options.filter_mode {
                TextFilterMode::Include => matched,
                TextFilterMode::Exclude => !matched,
                TextFilterMode::Off => true,
            }
        });
        filtered_out_lines = before.saturating_sub(lines.len());
    }

    // 6. Literal Find & Replace
    let mut replace_count = 0usize;
    if !options.find_query.is_empty() {
        for line in &mut lines {
            let (replaced, count) = replace_literal(
                line,
                &options.find_query,
                &options.replace_with,
                options.find_case_sensitive,
            );
            if count > 0 {
                *line = replaced;
                replace_count += count;
            }
        }
    }

    // 7. Case & identifier style conversion
    if !matches!(options.case, TextCaseMode::Original) {
        for line in &mut lines {
            *line = convert_case(line, options.case);
        }
    }

    // 8. Deduplication
    let mut removed_duplicates = 0usize;
    match options.dedupe {
        TextDedupeMode::None => {}
        TextDedupeMode::Unique => {
            let mut seen = HashSet::with_capacity(lines.len());
            let mut unique = Vec::with_capacity(lines.len());
            for line in lines {
                if seen.insert(line.clone()) {
                    unique.push(line);
                } else {
                    removed_duplicates += 1;
                }
            }
            lines = unique;
        }
        TextDedupeMode::DuplicatesOnly => {
            let mut counts: HashMap<String, usize> = HashMap::with_capacity(lines.len());
            for line in &lines {
                *counts.entry(line.clone()).or_insert(0) += 1;
            }
            let mut emitted = HashSet::new();
            let mut dups = Vec::new();
            for line in lines {
                if counts.get(&line).copied().unwrap_or(0) > 1 && emitted.insert(line.clone()) {
                    dups.push(line);
                }
            }
            lines = dups;
        }
    }

    // 9. Sorting
    match options.sort {
        TextSortOrder::None => {}
        TextSortOrder::Asc => lines.sort(),
        TextSortOrder::Desc => {
            lines.sort();
            lines.reverse();
        }
        TextSortOrder::Natural => lines.sort_by(|a, b| natural_cmp(a, b)),
        TextSortOrder::Reverse => lines.reverse(),
    }

    // 10. Optional aligned line numbers
    if options.add_line_numbers && !lines.is_empty() {
        let width = lines.len().to_string().len();
        for (idx, line) in lines.iter_mut().enumerate() {
            *line = format!("{:>width$}. {}", idx + 1, line, width = width);
        }
    }

    let output = lines.join("\n");
    let output_char_count = output.chars().count();
    let output_byte_count = output.len();
    let output_word_count = output.split_whitespace().count();
    let output_lines: Vec<String> = if output.is_empty() {
        vec![String::new()]
    } else {
        output.split('\n').map(str::to_owned).collect()
    };
    let output_line_count = if lines.is_empty() || (output.is_empty() && lines.len() <= 1) {
        0
    } else {
        output_lines.len()
    };

    TextResult {
        output,
        output_lines,
        input_line_count,
        input_word_count,
        input_char_count,
        input_byte_count,
        output_line_count,
        output_word_count,
        output_char_count,
        output_byte_count,
        removed_duplicates,
        filtered_out_lines,
        replace_count,
    }
}

/// Strip ANSI escape sequences (CSI `\x1b[...`, OSC `\x1b]...`, and 2-byte ESC codes).
fn strip_ansi_codes(input: &str) -> String {
    if !input.contains('\x1b') {
        return input.to_owned();
    }
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == 0x1b {
            if i + 1 < bytes.len() && bytes[i + 1] == b'[' {
                // CSI sequence: ESC [ <params/intermediates> <final 0x40..=0x7E>
                i += 2;
                while i < bytes.len() {
                    let b = bytes[i];
                    i += 1;
                    if (0x40..=0x7E).contains(&b) {
                        break;
                    }
                }
                continue;
            }
            if i + 1 < bytes.len() && bytes[i + 1] == b']' {
                // OSC sequence: ESC ] ... (BEL or ESC \)
                i += 2;
                while i < bytes.len() {
                    if bytes[i] == 0x07 {
                        i += 1;
                        break;
                    }
                    if bytes[i] == 0x1b && i + 1 < bytes.len() && bytes[i + 1] == b'\\' {
                        i += 2;
                        break;
                    }
                    i += 1;
                }
                continue;
            }
            // Single-character ESC sequence (e.g. ESC ( B or ESC M).
            // Never advance blindly by 2 bytes, which could land mid-codepoint on multi-byte UTF-8.
            i += 1;
            if i < bytes.len() && (0x20..=0x7e).contains(&bytes[i]) {
                i += 1;
            }
            continue;
        }
        // Copy next full UTF-8 char
        if let Some(ch) = input[i..].chars().next() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    out
}

/// Remove the longest common leading whitespace prefix shared by all non-empty lines.
fn dedent_lines(lines: &mut [String]) {
    let mut common: Option<&str> = None;
    for line in lines.iter() {
        if line.trim().is_empty() {
            continue;
        }
        let ws_len = line
            .bytes()
            .take_while(|b| *b == b' ' || *b == b'\t')
            .count();
        let ws = &line[..ws_len];
        common = Some(match common {
            None => ws,
            Some(prev) => {
                let shared = prev
                    .bytes()
                    .zip(ws.bytes())
                    .take_while(|(a, b)| a == b)
                    .count();
                &prev[..shared]
            }
        });
    }

    let Some(prefix) = common.map(str::to_owned) else {
        return;
    };
    if prefix.is_empty() {
        return;
    }
    let prefix_len = prefix.len();
    for line in lines.iter_mut() {
        if line.starts_with(&prefix) {
            line.drain(..prefix_len);
        } else if line.trim().is_empty() {
            line.clear();
        }
    }
}

/// Collapse runs of horizontal whitespace into a single ASCII space.
fn collapse_horizontal_spaces(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut in_space = false;
    for ch in line.chars() {
        if ch.is_whitespace() {
            if !in_space {
                out.push(' ');
                in_space = true;
            }
        } else {
            out.push(ch);
            in_space = false;
        }
    }
    out
}

/// Literal substring replacement with optional case-insensitive matching.
fn replace_literal(
    haystack: &str,
    needle: &str,
    replacement: &str,
    case_sensitive: bool,
) -> (String, usize) {
    if needle.is_empty() {
        return (haystack.to_owned(), 0);
    }
    if case_sensitive {
        let count = haystack.matches(needle).count();
        if count == 0 {
            return (haystack.to_owned(), 0);
        }
        return (haystack.replace(needle, replacement), count);
    }

    let hay_chars: Vec<char> = haystack.chars().collect();
    let hay_lower: Vec<char> = hay_chars
        .iter()
        .map(|c| c.to_lowercase().next().unwrap_or(*c))
        .collect();
    let needle_lower: Vec<char> = needle
        .chars()
        .map(|c| c.to_lowercase().next().unwrap_or(c))
        .collect();
    let n_len = needle_lower.len();
    if n_len == 0 || n_len > hay_lower.len() {
        return (haystack.to_owned(), 0);
    }

    let mut out = String::with_capacity(haystack.len());
    let mut i = 0usize;
    let mut count = 0usize;
    while i < hay_chars.len() {
        if i + n_len <= hay_lower.len() && hay_lower[i..i + n_len] == needle_lower[..] {
            out.push_str(replacement);
            i += n_len;
            count += 1;
        } else {
            out.push(hay_chars[i]);
            i += 1;
        }
    }
    (out, count)
}

/// Convert a line according to `TextCaseMode`.
fn convert_case(line: &str, mode: TextCaseMode) -> String {
    match mode {
        TextCaseMode::Original => line.to_owned(),
        TextCaseMode::Upper => line.to_uppercase(),
        TextCaseMode::Lower => line.to_lowercase(),
        TextCaseMode::Camel
        | TextCaseMode::Snake
        | TextCaseMode::Pascal
        | TextCaseMode::Kebab
        | TextCaseMode::Constant => {
            let words = split_identifier_words(line);
            if words.is_empty() {
                return line.to_owned();
            }
            match mode {
                TextCaseMode::Camel => {
                    let mut out = String::new();
                    for (idx, word) in words.iter().enumerate() {
                        if idx == 0 {
                            out.push_str(&word.to_lowercase());
                        } else {
                            push_capitalized(&mut out, word);
                        }
                    }
                    out
                }
                TextCaseMode::Pascal => {
                    let mut out = String::new();
                    for word in &words {
                        push_capitalized(&mut out, word);
                    }
                    out
                }
                TextCaseMode::Snake => words
                    .iter()
                    .map(|w| w.to_lowercase())
                    .collect::<Vec<_>>()
                    .join("_"),
                TextCaseMode::Kebab => words
                    .iter()
                    .map(|w| w.to_lowercase())
                    .collect::<Vec<_>>()
                    .join("-"),
                TextCaseMode::Constant => words
                    .iter()
                    .map(|w| w.to_uppercase())
                    .collect::<Vec<_>>()
                    .join("_"),
                TextCaseMode::Original | TextCaseMode::Upper | TextCaseMode::Lower => {
                    unreachable!()
                }
            }
        }
    }
}

fn push_capitalized(out: &mut String, word: &str) {
    let mut chars = word.chars();
    if let Some(first) = chars.next() {
        for c in first.to_uppercase() {
            out.push(c);
        }
        for c in chars {
            for lc in c.to_lowercase() {
                out.push(lc);
            }
        }
    }
}

/// Split a string into identifier words across delimiters and camelCase / ACRONYM boundaries.
fn split_identifier_words(input: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut segment = Vec::new();

    for ch in input.chars() {
        if ch.is_alphanumeric() {
            segment.push(ch);
        } else if !segment.is_empty() {
            push_camel_segments(&segment, &mut words);
            segment.clear();
        }
    }
    if !segment.is_empty() {
        push_camel_segments(&segment, &mut words);
    }
    words
}

fn push_camel_segments(chars: &[char], out: &mut Vec<String>) {
    let mut current = String::new();
    for i in 0..chars.len() {
        let ch = chars[i];
        let prev = i.checked_sub(1).map(|idx| chars[idx]);
        let next = chars.get(i + 1).copied();

        let boundary = if let Some(p) = prev {
            // fooBar / v2Api -> break before Upper after lower/digit
            (ch.is_uppercase() && (p.is_lowercase() || p.is_ascii_digit()))
                // XMLHttp -> break before H (Upper followed by lower, preceded by Upper)
                || (ch.is_uppercase()
                    && p.is_uppercase()
                    && next.is_some_and(char::is_lowercase))
        } else {
            false
        };

        if boundary && !current.is_empty() {
            out.push(std::mem::take(&mut current));
        }
        current.push(ch);
    }
    if !current.is_empty() {
        out.push(current);
    }
}

/// Natural sort comparator: compares digit runs numerically without integer overflow.
fn natural_cmp(a: &str, b: &str) -> Ordering {
    let mut a_chars = a.chars().peekable();
    let mut b_chars = b.chars().peekable();

    loop {
        match (a_chars.peek(), b_chars.peek()) {
            (None, None) => return a.cmp(b),
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(&ac), Some(&bc)) if ac.is_ascii_digit() && bc.is_ascii_digit() => {
                let mut a_num = String::new();
                while let Some(&c) = a_chars.peek() {
                    if c.is_ascii_digit() {
                        a_num.push(c);
                        a_chars.next();
                    } else {
                        break;
                    }
                }
                let mut b_num = String::new();
                while let Some(&c) = b_chars.peek() {
                    if c.is_ascii_digit() {
                        b_num.push(c);
                        b_chars.next();
                    } else {
                        break;
                    }
                }
                let a_trimmed = a_num.trim_start_matches('0');
                let b_trimmed = b_num.trim_start_matches('0');
                let cmp = a_trimmed
                    .len()
                    .cmp(&b_trimmed.len())
                    .then_with(|| a_trimmed.cmp(b_trimmed))
                    .then_with(|| a_num.len().cmp(&b_num.len()));
                if cmp != Ordering::Equal {
                    return cmp;
                }
            }
            (Some(_), Some(_)) => {
                let ac = a_chars.next().unwrap_or('\0');
                let bc = b_chars.next().unwrap_or('\0');
                let al = ac.to_lowercase().next().unwrap_or(ac);
                let bl = bc.to_lowercase().next().unwrap_or(bc);
                let cmp = al.cmp(&bl);
                if cmp != Ordering::Equal {
                    return cmp;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_ansi_dedent_collapse_and_line_numbers() {
        let input = "    \x1b[31mhello   world\x1b[0m\n      foo\t\tbar\n\n";
        let result = process_text(
            input,
            &TextOptions {
                strip_ansi: true,
                dedent: true,
                collapse_spaces: true,
                remove_empty: true,
                add_line_numbers: true,
                ..TextOptions::default()
            },
        );
        assert_eq!(result.output, "1. hello world\n2.  foo bar");
        assert_eq!(result.output_line_count, 2);
        assert!(result.input_byte_count > result.output_byte_count);
    }

    #[test]
    fn dedent_preserves_relative_indentation() {
        let input = "    fn main() {\n        println!(\"hi\");\n    }";
        let result = process_text(
            input,
            &TextOptions {
                dedent: true,
                ..TextOptions::default()
            },
        );
        assert_eq!(result.output, "fn main() {\n    println!(\"hi\");\n}");
    }

    #[test]
    fn find_replace_and_line_filter_work_together() {
        let input = "INFO user_login\nERROR db_timeout\nWARN retry_db\nerror cache_miss";
        let result = process_text(
            input,
            &TextOptions {
                find_query: "db".to_owned(),
                replace_with: "postgres".to_owned(),
                find_case_sensitive: false,
                filter_mode: TextFilterMode::Include,
                filter_query: "error".to_owned(),
                filter_case_sensitive: false,
                ..TextOptions::default()
            },
        );
        assert_eq!(result.output, "ERROR postgres_timeout\nerror cache_miss");
        assert_eq!(result.replace_count, 1);
        assert_eq!(result.filtered_out_lines, 2);
    }

    #[test]
    fn identifier_case_conversions_handle_mixed_styles() {
        let input = "user_id\nXMLHttpRequest\nfirst-name\nhello world";
        let camel = process_text(
            input,
            &TextOptions {
                case: TextCaseMode::Camel,
                ..TextOptions::default()
            },
        );
        assert_eq!(
            camel.output,
            "userId\nxmlHttpRequest\nfirstName\nhelloWorld"
        );

        let snake = process_text(
            input,
            &TextOptions {
                case: TextCaseMode::Snake,
                ..TextOptions::default()
            },
        );
        assert_eq!(
            snake.output,
            "user_id\nxml_http_request\nfirst_name\nhello_world"
        );

        let pascal = process_text(
            input,
            &TextOptions {
                case: TextCaseMode::Pascal,
                ..TextOptions::default()
            },
        );
        assert_eq!(
            pascal.output,
            "UserId\nXmlHttpRequest\nFirstName\nHelloWorld"
        );

        let kebab = process_text(
            input,
            &TextOptions {
                case: TextCaseMode::Kebab,
                ..TextOptions::default()
            },
        );
        assert_eq!(
            kebab.output,
            "user-id\nxml-http-request\nfirst-name\nhello-world"
        );

        let constant = process_text(
            input,
            &TextOptions {
                case: TextCaseMode::Constant,
                ..TextOptions::default()
            },
        );
        assert_eq!(
            constant.output,
            "USER_ID\nXML_HTTP_REQUEST\nFIRST_NAME\nHELLO_WORLD"
        );
    }

    #[test]
    fn dedupe_modes_and_natural_sort() {
        let input = "item10\nitem2\nitem1\nitem2\nitem10";
        let unique_nat = process_text(
            input,
            &TextOptions {
                dedupe: TextDedupeMode::Unique,
                sort: TextSortOrder::Natural,
                ..TextOptions::default()
            },
        );
        assert_eq!(unique_nat.output, "item1\nitem2\nitem10");
        assert_eq!(unique_nat.removed_duplicates, 2);

        let dups_only = process_text(
            input,
            &TextOptions {
                dedupe: TextDedupeMode::DuplicatesOnly,
                sort: TextSortOrder::Natural,
                ..TextOptions::default()
            },
        );
        assert_eq!(dups_only.output, "item2\nitem10");
    }
}
