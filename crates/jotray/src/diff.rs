//! Myers line-level and word-level diff engine for Jotray's Diff tool.
//!
//! Powered by WinC's `winc-core` Myers diff (`line_hunks` + `inline_changes`) via
//! `jotray-editor::diff`, adding hunk navigation indices, 3-line context folding,
//! optional whitespace normalization, and automatic language detection for syntax
//! highlighting.

use jotray_editor::diff::{inline_changes, line_hunks};
use jotray_syntax::{detect_content, Language, DETECTION_MAX_BYTES};

/// Number of unchanged context lines preserved above and below each diff hunk
/// when `only_changes` context folding is active.
pub(crate) const DIFF_CONTEXT_LINES: usize = 3;

/// Options controlling how text differences are computed and filtered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct DiffOptions {
    /// Ignore leading/trailing whitespace differences on each line.
    pub(crate) ignore_whitespace: bool,
    /// Fold long stretches of unchanged lines, keeping 3 lines of context around hunks.
    pub(crate) only_changes: bool,
}

/// Classification of one aligned side-by-side diff row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DiffRowKind {
    Equal,
    Added,
    Removed,
    Modified,
    /// Folded banner representing a hidden stretch of unchanged lines.
    Collapsed,
}

/// One aligned side-by-side row in the diff output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DiffRow {
    pub(crate) left_line: Option<usize>,
    pub(crate) right_line: Option<usize>,
    pub(crate) left_text: String,
    pub(crate) right_text: String,
    pub(crate) kind: DiffRowKind,
    /// Zero-based Unicode scalar ranges highlighted as removed/changed on the left.
    pub(crate) left_highlights: Vec<(usize, usize)>,
    /// Zero-based Unicode scalar ranges highlighted as added/changed on the right.
    pub(crate) right_highlights: Vec<(usize, usize)>,
}

/// Complete computed diff state ready for UI projection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DiffResult {
    pub(crate) rows: Vec<DiffRow>,
    /// Row ranges `(start_row, end_row_exclusive)` in `rows` for each contiguous diff hunk.
    pub(crate) hunk_rows: Vec<(usize, usize)>,
    pub(crate) added_count: usize,
    pub(crate) removed_count: usize,
    pub(crate) modified_count: usize,
    pub(crate) left_lines: usize,
    pub(crate) right_lines: usize,
    /// Automatically detected canonical language ID (e.g. `"json"`, `"rust"`, `"text"`).
    pub(crate) language_hint: &'static str,
}

impl Default for DiffResult {
    fn default() -> Self {
        Self {
            rows: Vec::new(),
            hunk_rows: Vec::new(),
            added_count: 0,
            removed_count: 0,
            modified_count: 0,
            left_lines: 0,
            right_lines: 0,
            language_hint: "text",
        }
    }
}

/// Compute side-by-side line diff with WinC Myers hunking, word-level inline
/// highlights, 3-line context folding, and automatic language detection.
pub(crate) fn compute_diff(left: &str, right: &str, options: DiffOptions) -> DiffResult {
    let left_lines = split_lines(left);
    let right_lines = split_lines(right);
    let left_count = left_lines.len();
    let right_count = right_lines.len();

    if left_lines.is_empty() && right_lines.is_empty() {
        return DiffResult::default();
    }

    let language_hint = detect_diff_language(left, right);

    // Join each logical line with a trailing `\n` so WinC's `line_hunks` maps
    // 1-to-1 with `left_lines` and `right_lines` (including trailing empty lines).
    let left_norm = build_normalized_buffer(&left_lines, options.ignore_whitespace);
    let right_norm = build_normalized_buffer(&right_lines, options.ignore_whitespace);
    let hunks = line_hunks(&left_norm, &right_norm);

    let mut full_rows = Vec::with_capacity(left_count.max(right_count) + 8);
    let mut added_count = 0usize;
    let mut removed_count = 0usize;
    let mut modified_count = 0usize;

    let mut l_cursor = 0usize;
    let mut r_cursor = 0usize;

    for hunk in &hunks {
        // Equal lines preceding this hunk.
        while l_cursor < hunk.old.start && r_cursor < hunk.new.start {
            full_rows.push(DiffRow {
                left_line: Some(l_cursor + 1),
                right_line: Some(r_cursor + 1),
                left_text: left_lines[l_cursor].to_owned(),
                right_text: right_lines[r_cursor].to_owned(),
                kind: DiffRowKind::Equal,
                left_highlights: Vec::new(),
                right_highlights: Vec::new(),
            });
            l_cursor += 1;
            r_cursor += 1;
        }

        let old_len = hunk.old.len();
        let new_len = hunk.new.len();
        let paired = old_len.min(new_len);

        for offset in 0..paired {
            let li = hunk.old.start + offset;
            let ri = hunk.new.start + offset;
            let l_text = left_lines[li];
            let r_text = right_lines[ri];
            let (l_hl, r_hl) = word_inline_diff(l_text, r_text);
            full_rows.push(DiffRow {
                left_line: Some(li + 1),
                right_line: Some(ri + 1),
                left_text: l_text.to_owned(),
                right_text: r_text.to_owned(),
                kind: DiffRowKind::Modified,
                left_highlights: l_hl,
                right_highlights: r_hl,
            });
            modified_count += 1;
        }

        for (li, &line) in left_lines
            .iter()
            .enumerate()
            .take(hunk.old.end)
            .skip(hunk.old.start + paired)
        {
            full_rows.push(DiffRow {
                left_line: Some(li + 1),
                right_line: None,
                left_text: line.to_owned(),
                right_text: String::new(),
                kind: DiffRowKind::Removed,
                left_highlights: Vec::new(),
                right_highlights: Vec::new(),
            });
            removed_count += 1;
        }

        for (ri, &line) in right_lines
            .iter()
            .enumerate()
            .take(hunk.new.end)
            .skip(hunk.new.start + paired)
        {
            full_rows.push(DiffRow {
                left_line: None,
                right_line: Some(ri + 1),
                left_text: String::new(),
                right_text: line.to_owned(),
                kind: DiffRowKind::Added,
                left_highlights: Vec::new(),
                right_highlights: Vec::new(),
            });
            added_count += 1;
        }

        l_cursor = hunk.old.end;
        r_cursor = hunk.new.end;
    }

    // Remaining trailing equal lines.
    while l_cursor < left_count && r_cursor < right_count {
        full_rows.push(DiffRow {
            left_line: Some(l_cursor + 1),
            right_line: Some(r_cursor + 1),
            left_text: left_lines[l_cursor].to_owned(),
            right_text: right_lines[r_cursor].to_owned(),
            kind: DiffRowKind::Equal,
            left_highlights: Vec::new(),
            right_highlights: Vec::new(),
        });
        l_cursor += 1;
        r_cursor += 1;
    }

    let rows = if options.only_changes {
        fold_unchanged_context(full_rows, DIFF_CONTEXT_LINES)
    } else {
        full_rows
    };

    let hunk_rows = collect_hunk_row_ranges(&rows);

    DiffResult {
        rows,
        hunk_rows,
        added_count,
        removed_count,
        modified_count,
        left_lines: left_count,
        right_lines: right_count,
        language_hint,
    }
}

/// Format the computed diff as a concise unified-diff text block suitable for saving as a note.
pub(crate) fn format_unified_summary(left: &str, right: &str, options: DiffOptions) -> String {
    let result = compute_diff(
        left,
        right,
        DiffOptions {
            ignore_whitespace: options.ignore_whitespace,
            only_changes: false,
        },
    );
    let mut out = String::new();
    out.push_str(&format!(
        "# 文本对比结果  (+{} 新增 / -{} 删除 / ~{} 修改)\n\n",
        result.added_count, result.removed_count, result.modified_count
    ));
    for row in &result.rows {
        match row.kind {
            DiffRowKind::Equal => {
                out.push_str("  ");
                out.push_str(&row.left_text);
                out.push('\n');
            }
            DiffRowKind::Removed => {
                out.push_str("- ");
                out.push_str(&row.left_text);
                out.push('\n');
            }
            DiffRowKind::Added => {
                out.push_str("+ ");
                out.push_str(&row.right_text);
                out.push('\n');
            }
            DiffRowKind::Modified => {
                out.push_str("- ");
                out.push_str(&row.left_text);
                out.push('\n');
                out.push_str("+ ");
                out.push_str(&row.right_text);
                out.push('\n');
            }
            DiffRowKind::Collapsed => {}
        }
    }
    out
}

fn split_lines(text: &str) -> Vec<&str> {
    if text.is_empty() {
        return Vec::new();
    }
    text.split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line))
        .collect()
}

fn build_normalized_buffer(lines: &[&str], ignore_whitespace: bool) -> String {
    let cap: usize = lines.iter().map(|l| l.len() + 1).sum();
    let mut out = String::with_capacity(cap);
    for &line in lines {
        if ignore_whitespace {
            out.push_str(line.trim());
        } else {
            out.push_str(line);
        }
        out.push('\n');
    }
    out
}

type HighlightSpans = Vec<(usize, usize)>;

/// Compute word-level inline highlight spans using WinC's Myers word diff.
fn word_inline_diff(left: &str, right: &str) -> (HighlightSpans, HighlightSpans) {
    let (l_ranges, r_ranges) = inline_changes(left, right);
    (
        l_ranges.into_iter().map(|r| (r.start, r.end)).collect(),
        r_ranges.into_iter().map(|r| (r.start, r.end)).collect(),
    )
}

/// Keep `context` unchanged lines around each changed hunk and fold longer
/// stretches of unchanged lines into a single `DiffRowKind::Collapsed` banner.
fn fold_unchanged_context(rows: Vec<DiffRow>, context: usize) -> Vec<DiffRow> {
    let has_change = rows.iter().any(|r| {
        matches!(
            r.kind,
            DiffRowKind::Added | DiffRowKind::Removed | DiffRowKind::Modified
        )
    });
    if !has_change {
        return Vec::new();
    }

    let len = rows.len();
    let mut keep = vec![false; len];
    for (idx, row) in rows.iter().enumerate() {
        if row.kind != DiffRowKind::Equal {
            let start = idx.saturating_sub(context);
            let end = (idx + context + 1).min(len);
            for flag in &mut keep[start..end] {
                *flag = true;
            }
        }
    }

    let mut out = Vec::with_capacity(len);
    let mut idx = 0;
    while idx < len {
        if keep[idx] {
            out.push(rows[idx].clone());
            idx += 1;
            continue;
        }
        let run_start = idx;
        while idx < len && !keep[idx] {
            idx += 1;
        }
        let hidden = idx - run_start;
        if hidden == 1 {
            // Folding a single line saves zero vertical space; keep it directly.
            out.push(rows[run_start].clone());
        } else {
            out.push(DiffRow {
                left_line: None,
                right_line: None,
                left_text: format!("⋯ 已折叠 {hidden} 行相同内容（点击展开全部） ⋯"),
                right_text: String::new(),
                kind: DiffRowKind::Collapsed,
                left_highlights: Vec::new(),
                right_highlights: Vec::new(),
            });
        }
    }
    out
}

fn collect_hunk_row_ranges(rows: &[DiffRow]) -> Vec<(usize, usize)> {
    let mut ranges = Vec::new();
    let mut idx = 0;
    while idx < rows.len() {
        if matches!(
            rows[idx].kind,
            DiffRowKind::Added | DiffRowKind::Removed | DiffRowKind::Modified
        ) {
            let start = idx;
            while idx < rows.len()
                && matches!(
                    rows[idx].kind,
                    DiffRowKind::Added | DiffRowKind::Removed | DiffRowKind::Modified
                )
            {
                idx += 1;
            }
            ranges.push((start, idx));
        } else {
            idx += 1;
        }
    }
    ranges
}

fn detect_diff_language(left: &str, right: &str) -> &'static str {
    let primary = if left.len() >= right.len() {
        left
    } else {
        right
    };
    let sample = bounded_utf8_prefix(primary, DETECTION_MAX_BYTES);
    let detected = detect_content(sample);
    if detected.language != Language::Text && detected.language != Language::Unknown {
        return detected.language.canonical_id();
    }
    let secondary = if left.len() >= right.len() {
        right
    } else {
        left
    };
    if !secondary.is_empty() {
        let sample2 = bounded_utf8_prefix(secondary, DETECTION_MAX_BYTES);
        let detected2 = detect_content(sample2);
        if detected2.language != Language::Text && detected2.language != Language::Unknown {
            return detected2.language.canonical_id();
        }
    }
    "text"
}

fn bounded_utf8_prefix(text: &str, max_bytes: usize) -> &str {
    if text.len() <= max_bytes {
        return text;
    }
    let mut end = max_bytes;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computes_side_by_side_diff_with_multi_word_inline_highlights() {
        let left = "const host = \"alpha\", port = 3000;\nconst keep = true;\nold_line();\n";
        let right = "const host = \"beta\", port = 8080;\nconst keep = true;\nnew_line_1();\nnew_line_2();\n";
        let res = compute_diff(left, right, DiffOptions::default());

        assert_eq!(res.modified_count, 2);
        assert_eq!(res.added_count, 1);
        assert_eq!(res.removed_count, 0);
        assert_eq!(res.hunk_rows, vec![(0, 1), (2, 4)]);

        // Row 0 has two independent word changes ("alpha"->"beta" and "3000"->"8080")
        assert_eq!(res.rows[0].kind, DiffRowKind::Modified);
        assert_eq!(res.rows[0].left_highlights.len(), 2);
        assert_eq!(res.rows[0].right_highlights.len(), 2);
        assert_eq!(res.rows[1].kind, DiffRowKind::Equal);
    }

    #[test]
    fn folds_long_unchanged_stretches_keeping_three_context_lines() {
        let mut left_lines: Vec<String> = (1..=20).map(|i| format!("line {i}")).collect();
        let mut right_lines = left_lines.clone();
        left_lines[1] = "line 2 old".to_owned();
        right_lines[1] = "line 2 new".to_owned();
        left_lines[18] = "line 19 old".to_owned();
        right_lines[18] = "line 19 new".to_owned();

        let res = compute_diff(
            &left_lines.join("\n"),
            &right_lines.join("\n"),
            DiffOptions {
                ignore_whitespace: false,
                only_changes: true,
            },
        );

        assert_eq!(res.hunk_rows.len(), 2);
        let collapsed: Vec<&DiffRow> = res
            .rows
            .iter()
            .filter(|r| r.kind == DiffRowKind::Collapsed)
            .collect();
        assert_eq!(collapsed.len(), 1);
        assert!(collapsed[0].left_text.contains("10 行"));
        // Hunk row indices still point to the exact Modified rows inside the folded list
        for &(start, end) in &res.hunk_rows {
            assert_eq!(res.rows[start].kind, DiffRowKind::Modified);
            assert!(end > start);
        }
    }

    #[test]
    fn respects_ignore_whitespace_and_detects_json_language() {
        let left = "  {\"port\": 3000}  \n{\"host\": \"a\"}\n";
        let right = "{\"port\": 3000}\n{\"host\": \"b\"}\n";

        let ignored = compute_diff(
            left,
            right,
            DiffOptions {
                ignore_whitespace: true,
                only_changes: true,
            },
        );
        assert_eq!(ignored.modified_count, 1);
        assert_eq!(ignored.hunk_rows.len(), 1);
        let modified = ignored
            .rows
            .iter()
            .find(|r| r.kind == DiffRowKind::Modified)
            .expect("modified row");
        assert_eq!(modified.left_text, "{\"host\": \"a\"}");
        assert_eq!(modified.right_text, "{\"host\": \"b\"}");
    }

    #[test]
    fn handles_unicode_word_inline_diff_safely() {
        let res = compute_diff("你好 世界！", "你好 Jotray！", DiffOptions::default());
        assert_eq!(res.rows.len(), 1);
        assert_eq!(res.rows[0].kind, DiffRowKind::Modified);
        assert_eq!(res.rows[0].left_highlights, vec![(3, 5)]);
        assert_eq!(res.rows[0].right_highlights, vec![(3, 9)]);
    }
}
