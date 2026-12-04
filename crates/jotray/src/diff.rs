//! Pure-Rust line-level and inline character-level diff engine for Jotray's Diff tool.
//!
//! Uses O(N) common prefix/suffix trimming plus LCS dynamic programming on the changed
//! middle region (with a safe linear fallback for very large inputs) and pairs adjacent
//! removals/additions into side-by-side modified rows with inline character highlights.

const MAX_LCS_CELLS: usize = 1_200_000;

/// Options controlling how text differences are computed and filtered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct DiffOptions {
    /// Ignore leading/trailing whitespace differences on each line.
    pub(crate) ignore_whitespace: bool,
    /// Show only changed rows instead of all rows.
    pub(crate) only_changes: bool,
}

/// Classification of one aligned side-by-side diff row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DiffRowKind {
    Equal,
    Added,
    Removed,
    Modified,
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
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct DiffResult {
    pub(crate) rows: Vec<DiffRow>,
    pub(crate) added_count: usize,
    pub(crate) removed_count: usize,
    pub(crate) modified_count: usize,
    pub(crate) left_lines: usize,
    pub(crate) right_lines: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RawOp {
    Equal(usize, usize),
    Removed(usize),
    Added(usize),
}

/// Compute side-by-side line diff with inline character highlights for modified pairs.
pub(crate) fn compute_diff(left: &str, right: &str, options: DiffOptions) -> DiffResult {
    let left_lines = split_lines(left);
    let right_lines = split_lines(right);
    let left_count = left_lines.len();
    let right_count = right_lines.len();

    if left_lines.is_empty() && right_lines.is_empty() {
        return DiffResult::default();
    }

    let left_keys: Vec<&str> = left_lines
        .iter()
        .map(|line| normalize_key(line, options.ignore_whitespace))
        .collect();
    let right_keys: Vec<&str> = right_lines
        .iter()
        .map(|line| normalize_key(line, options.ignore_whitespace))
        .collect();

    let ops = diff_keys(&left_keys, &right_keys);
    let mut rows = Vec::with_capacity(ops.len());
    let mut added_count = 0_usize;
    let mut removed_count = 0_usize;
    let mut modified_count = 0_usize;

    let mut i = 0;
    while i < ops.len() {
        match ops[i] {
            RawOp::Equal(li, ri) => {
                if !options.only_changes {
                    rows.push(DiffRow {
                        left_line: Some(li + 1),
                        right_line: Some(ri + 1),
                        left_text: left_lines[li].to_owned(),
                        right_text: right_lines[ri].to_owned(),
                        kind: DiffRowKind::Equal,
                        left_highlights: Vec::new(),
                        right_highlights: Vec::new(),
                    });
                }
                i += 1;
            }
            RawOp::Removed(_) | RawOp::Added(_) => {
                // Collect contiguous change hunk to pair Removed + Added into Modified rows.
                let mut rem = Vec::new();
                let mut add = Vec::new();
                while i < ops.len() {
                    match ops[i] {
                        RawOp::Removed(li) => {
                            rem.push(li);
                            i += 1;
                        }
                        RawOp::Added(ri) => {
                            add.push(ri);
                            i += 1;
                        }
                        RawOp::Equal(_, _) => break,
                    }
                }
                let paired = rem.len().min(add.len());
                for p in 0..paired {
                    let li = rem[p];
                    let ri = add[p];
                    let l_text = left_lines[li];
                    let r_text = right_lines[ri];
                    let (l_hl, r_hl) = inline_char_diff(l_text, r_text);
                    modified_count += 1;
                    rows.push(DiffRow {
                        left_line: Some(li + 1),
                        right_line: Some(ri + 1),
                        left_text: l_text.to_owned(),
                        right_text: r_text.to_owned(),
                        kind: DiffRowKind::Modified,
                        left_highlights: l_hl,
                        right_highlights: r_hl,
                    });
                }
                for &li in &rem[paired..] {
                    removed_count += 1;
                    rows.push(DiffRow {
                        left_line: Some(li + 1),
                        right_line: None,
                        left_text: left_lines[li].to_owned(),
                        right_text: String::new(),
                        kind: DiffRowKind::Removed,
                        left_highlights: Vec::new(),
                        right_highlights: Vec::new(),
                    });
                }
                for &ri in &add[paired..] {
                    added_count += 1;
                    rows.push(DiffRow {
                        left_line: None,
                        right_line: Some(ri + 1),
                        left_text: String::new(),
                        right_text: right_lines[ri].to_owned(),
                        kind: DiffRowKind::Added,
                        left_highlights: Vec::new(),
                        right_highlights: Vec::new(),
                    });
                }
            }
        }
    }

    DiffResult {
        rows,
        added_count,
        removed_count,
        modified_count,
        left_lines: left_count,
        right_lines: right_count,
    }
}

/// Format a clean unified-style diff summary suitable for saving into a Jotray note.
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
        "# 文本对比结果 (+{} 新增 / -{} 删除 / ~{} 修改)\n\n",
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

fn normalize_key(line: &str, ignore_whitespace: bool) -> &str {
    if ignore_whitespace {
        line.trim()
    } else {
        line
    }
}

fn diff_keys(left: &[&str], right: &[&str]) -> Vec<RawOp> {
    let n = left.len();
    let m = right.len();

    // 1. Common prefix
    let mut prefix = 0;
    while prefix < n && prefix < m && left[prefix] == right[prefix] {
        prefix += 1;
    }

    // 2. Common suffix
    let mut suffix = 0;
    while suffix < (n - prefix)
        && suffix < (m - prefix)
        && left[n - 1 - suffix] == right[m - 1 - suffix]
    {
        suffix += 1;
    }

    let mut ops = Vec::with_capacity(n.max(m) + 8);
    for idx in 0..prefix {
        ops.push(RawOp::Equal(idx, idx));
    }

    let mid_left = &left[prefix..n - suffix];
    let mid_right = &right[prefix..m - suffix];
    let ln = mid_left.len();
    let rn = mid_right.len();

    if ln == 0 {
        for r in 0..rn {
            ops.push(RawOp::Added(prefix + r));
        }
    } else if rn == 0 {
        for l in 0..ln {
            ops.push(RawOp::Removed(prefix + l));
        }
    } else if ln.saturating_mul(rn) <= MAX_LCS_CELLS {
        // Standard DP LCS on the changed middle region
        let cols = rn + 1;
        let mut dp = vec![0_u32; (ln + 1) * cols];
        for i in (0..ln).rev() {
            let row_off = i * cols;
            let next_off = (i + 1) * cols;
            for j in (0..rn).rev() {
                dp[row_off + j] = if mid_left[i] == mid_right[j] {
                    dp[next_off + j + 1] + 1
                } else {
                    dp[next_off + j].max(dp[row_off + j + 1])
                };
            }
        }
        let mut i = 0;
        let mut j = 0;
        while i < ln && j < rn {
            if mid_left[i] == mid_right[j] {
                ops.push(RawOp::Equal(prefix + i, prefix + j));
                i += 1;
                j += 1;
            } else if dp[(i + 1) * cols + j] >= dp[i * cols + j + 1] {
                ops.push(RawOp::Removed(prefix + i));
                i += 1;
            } else {
                ops.push(RawOp::Added(prefix + j));
                j += 1;
            }
        }
        while i < ln {
            ops.push(RawOp::Removed(prefix + i));
            i += 1;
        }
        while j < rn {
            ops.push(RawOp::Added(prefix + j));
            j += 1;
        }
    } else {
        // Safe linear fallback for huge diffs so UI never stalls
        for l in 0..ln {
            ops.push(RawOp::Removed(prefix + l));
        }
        for r in 0..rn {
            ops.push(RawOp::Added(prefix + r));
        }
    }

    for s in 0..suffix {
        ops.push(RawOp::Equal(n - suffix + s, m - suffix + s));
    }

    ops
}

type HighlightSpans = Vec<(usize, usize)>;

/// Compute character-index highlight spans for a modified `(left, right)` line pair
/// by trimming their common Unicode-scalar prefix and suffix.
fn inline_char_diff(left: &str, right: &str) -> (HighlightSpans, HighlightSpans) {
    let l_chars: Vec<char> = left.chars().collect();
    let r_chars: Vec<char> = right.chars().collect();
    let ln = l_chars.len();
    let rn = r_chars.len();

    let mut prefix = 0;
    while prefix < ln && prefix < rn && l_chars[prefix] == r_chars[prefix] {
        prefix += 1;
    }

    let mut suffix = 0;
    while suffix < (ln - prefix)
        && suffix < (rn - prefix)
        && l_chars[ln - 1 - suffix] == r_chars[rn - 1 - suffix]
    {
        suffix += 1;
    }

    let mut l_spans = Vec::new();
    let mut r_spans = Vec::new();
    let l_end = ln - suffix;
    let r_end = rn - suffix;
    if prefix < l_end {
        l_spans.push((prefix, l_end));
    }
    if prefix < r_end {
        r_spans.push((prefix, r_end));
    }
    (l_spans, r_spans)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computes_side_by_side_diff_with_inline_char_highlights() {
        let left = "const port = 3000;\nconst host = \"localhost\";\nold_line();\n";
        let right =
            "const port = 8080;\nconst host = \"localhost\";\nnew_line_1();\nnew_line_2();\n";
        let res = compute_diff(left, right, DiffOptions::default());

        assert_eq!(res.modified_count, 2);
        assert_eq!(res.added_count, 1);
        assert_eq!(res.removed_count, 0);

        // Row 0: port 3000 -> 8080 (common trailing `0;` is preserved, highlighting `300` vs `808`)
        assert_eq!(res.rows[0].kind, DiffRowKind::Modified);
        assert_eq!(res.rows[0].left_highlights, vec![(13, 16)]);
        assert_eq!(res.rows[0].right_highlights, vec![(13, 16)]);

        // Row 1: unchanged host line
        assert_eq!(res.rows[1].kind, DiffRowKind::Equal);
    }

    #[test]
    fn respects_ignore_whitespace_and_only_changes_flags() {
        let left = "  hello  \nworld\n";
        let right = "hello\nworld!\n";

        let ignored = compute_diff(
            left,
            right,
            DiffOptions {
                ignore_whitespace: true,
                only_changes: true,
            },
        );
        assert_eq!(ignored.rows.len(), 1);
        assert_eq!(ignored.rows[0].kind, DiffRowKind::Modified);
        assert_eq!(ignored.rows[0].left_text, "world");
        assert_eq!(ignored.rows[0].right_text, "world!");
    }

    #[test]
    fn handles_unicode_inline_diff_safely() {
        let res = compute_diff("你好世界！", "你好 Jotray！", DiffOptions::default());
        assert_eq!(res.rows.len(), 1);
        assert_eq!(res.rows[0].kind, DiffRowKind::Modified);
        assert_eq!(res.rows[0].left_highlights, vec![(2, 4)]);
        assert_eq!(res.rows[0].right_highlights, vec![(2, 9)]);
    }
}
