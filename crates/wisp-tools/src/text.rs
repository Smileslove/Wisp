//! Pure-domain Text Workbench pipeline for multi-step line cleaning,
//! deduplication, sorting, case conversion, and developer-friendly joining.

use std::collections::HashSet;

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
    /// Reverse line order.
    Reverse,
}

/// Case normalization applied to lines in the Text Workbench.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextCaseMode {
    /// Leave character casing untouched.
    #[default]
    Original,
    /// Convert text to UPPERCASE.
    Upper,
    /// Convert text to lowercase.
    Lower,
}

/// Output formatting / joining mode in the Text Workbench.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextJoinMode {
    /// One item per line (`\n`).
    #[default]
    Lines,
    /// Single-line comma-separated list (`a, b, c`).
    Comma,
    /// SQL `IN (...)` single-quoted list (`'a', 'b', 'c'`).
    SqlSingleQuote,
    /// Compact JSON string array (`["a","b","c"]`).
    JsonArray,
}

/// Composable options for the Text Workbench pipeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TextOptions {
    pub trim_lines: bool,
    pub remove_empty: bool,
    pub dedupe: bool,
    pub sort: TextSortOrder,
    pub case: TextCaseMode,
    pub join: TextJoinMode,
}

impl TextOptions {
    /// Whether any transformation option is currently active.
    pub const fn is_active(self) -> bool {
        self.trim_lines
            || self.remove_empty
            || self.dedupe
            || !matches!(self.sort, TextSortOrder::None)
            || !matches!(self.case, TextCaseMode::Original)
            || !matches!(self.join, TextJoinMode::Lines)
    }
}

/// Computed output and statistics from one Text Workbench run.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TextResult {
    pub output: String,
    pub output_lines: Vec<String>,
    pub input_line_count: usize,
    pub input_char_count: usize,
    pub output_line_count: usize,
    pub output_char_count: usize,
    pub removed_duplicates: usize,
}

/// Execute the Text Workbench pipeline on `input` with `options`.
pub fn process_text(input: &str, options: TextOptions) -> TextResult {
    let input_char_count = input.chars().count();
    if input.is_empty() {
        return TextResult {
            output: String::new(),
            output_lines: vec![String::new()],
            input_line_count: 0,
            input_char_count: 0,
            output_line_count: 0,
            output_char_count: 0,
            removed_duplicates: 0,
        };
    }

    let raw_lines: Vec<&str> = input
        .split('\n')
        .map(|l| l.trim_end_matches('\r'))
        .collect();
    let input_line_count = raw_lines.len();

    let mut lines: Vec<String> = raw_lines
        .into_iter()
        .map(|line| {
            let trimmed = if options.trim_lines {
                line.trim()
            } else {
                line
            };
            match options.case {
                TextCaseMode::Original => trimmed.to_owned(),
                TextCaseMode::Upper => trimmed.to_uppercase(),
                TextCaseMode::Lower => trimmed.to_lowercase(),
            }
        })
        .collect();

    if options.remove_empty {
        lines.retain(|line| !line.trim().is_empty());
    }

    let mut removed_duplicates = 0usize;
    if options.dedupe {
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

    match options.sort {
        TextSortOrder::None => {}
        TextSortOrder::Asc => lines.sort(),
        TextSortOrder::Desc => {
            lines.sort();
            lines.reverse();
        }
        TextSortOrder::Reverse => lines.reverse(),
    }

    let output = match options.join {
        TextJoinMode::Lines => lines.join("\n"),
        TextJoinMode::Comma => lines.join(", "),
        TextJoinMode::SqlSingleQuote => lines
            .iter()
            .map(|item| format!("'{}'", item.replace('\'', "''")))
            .collect::<Vec<_>>()
            .join(", "),
        TextJoinMode::JsonArray => {
            serde_json::to_string(&lines).unwrap_or_else(|_| "[]".to_owned())
        }
    };

    let output_char_count = output.chars().count();
    let output_lines: Vec<String> = if output.is_empty() {
        vec![String::new()]
    } else {
        output.split('\n').map(str::to_owned).collect()
    };
    let output_line_count = if output.is_empty() {
        0
    } else {
        output_lines.len()
    };

    TextResult {
        output,
        output_lines,
        input_line_count,
        input_char_count,
        output_line_count,
        output_char_count,
        removed_duplicates,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pipeline_trims_removes_empty_dedupes_sorts_and_joins_sql() {
        let input = "  user_2 \n\nuser_1\n  user_2\nuser_3\n   \n";
        let result = process_text(
            input,
            TextOptions {
                trim_lines: true,
                remove_empty: true,
                dedupe: true,
                sort: TextSortOrder::Asc,
                case: TextCaseMode::Original,
                join: TextJoinMode::SqlSingleQuote,
            },
        );
        assert_eq!(result.output, "'user_1', 'user_2', 'user_3'");
        assert_eq!(result.removed_duplicates, 1);
        assert_eq!(result.output_line_count, 1);
    }

    #[test]
    fn json_array_and_case_conversion_work_together() {
        let input = "Apple\nbanana\nAPPLE";
        let result = process_text(
            input,
            TextOptions {
                dedupe: true,
                case: TextCaseMode::Lower,
                join: TextJoinMode::JsonArray,
                ..TextOptions::default()
            },
        );
        assert_eq!(result.output, r#"["apple","banana"]"#);
        assert_eq!(result.removed_duplicates, 1);
    }

    #[test]
    fn reverse_and_descending_sort_preserve_lines() {
        let input = "b\na\nc";
        let rev = process_text(
            input,
            TextOptions {
                sort: TextSortOrder::Reverse,
                ..TextOptions::default()
            },
        );
        assert_eq!(rev.output, "c\na\nb");

        let desc = process_text(
            input,
            TextOptions {
                sort: TextSortOrder::Desc,
                ..TextOptions::default()
            },
        );
        assert_eq!(desc.output, "c\nb\na");
    }
}
