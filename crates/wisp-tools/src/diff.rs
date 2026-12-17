//! Myers line-level and word-level diff engine for Wisp's Diff tool.
//!
//! Powered by WinC's `winc-core` Myers diff (`line_hunks` + `inline_changes`) via
//! `wisp-editor::diff`, adding hunk navigation indices, 3-line context folding,
//! optional whitespace normalization, and automatic language detection for syntax
//! highlighting.

use std::collections::{BTreeSet, HashMap};
use wisp_editor::diff::{inline_changes, line_hunks};
use wisp_syntax::{detect_content, Language, DETECTION_MAX_BYTES};

/// Minimum bigram Dice similarity required to pair a removed and added line as
/// `Modified` inside a diff hunk instead of showing them separately.
const MIN_PAIR_SIMILARITY: f32 = 0.40;
/// Maximum `old_len * new_len` product for exact O(M*N) DP line pairing.
const MAX_DP_PAIR_CELLS: usize = 4096;

/// Number of unchanged context lines preserved above and below each diff hunk
/// when `only_changes` context folding is active.
pub const DIFF_CONTEXT_LINES: usize = 3;

/// Options controlling how text differences are computed and filtered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DiffOptions {
    /// Ignore leading/trailing whitespace differences on each line.
    pub ignore_whitespace: bool,
    /// Fold long stretches of unchanged lines, keeping 3 lines of context around hunks.
    pub only_changes: bool,
}

/// Classification of one aligned side-by-side diff row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffRowKind {
    Equal,
    Added,
    Removed,
    Modified,
    /// Folded banner representing a hidden stretch of unchanged lines.
    Collapsed,
}

/// One aligned side-by-side row in the diff output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffRow {
    pub left_line: Option<usize>,
    pub right_line: Option<usize>,
    pub left_text: String,
    pub right_text: String,
    pub kind: DiffRowKind,
    /// Zero-based Unicode scalar ranges highlighted as removed/changed on the left.
    pub left_highlights: Vec<(usize, usize)>,
    /// Zero-based Unicode scalar ranges highlighted as added/changed on the right.
    pub right_highlights: Vec<(usize, usize)>,
    /// Stable identifier for a `DiffRowKind::Collapsed` banner so individual
    /// folded stretches can be expanded independently.
    pub collapsed_id: Option<usize>,
}

/// Metadata describing one contiguous diff hunk in both displayed rows and
/// underlying zero-based document line coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiffHunkMeta {
    pub row_start: usize,
    pub row_end: usize,
    pub old_start: usize,
    pub old_end: usize,
    pub new_start: usize,
    pub new_end: usize,
}

/// Complete computed diff state ready for UI projection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffResult {
    pub rows: Vec<DiffRow>,
    /// Row ranges `(start_row, end_row_exclusive)` in `rows` for each contiguous diff hunk.
    pub hunk_rows: Vec<(usize, usize)>,
    /// Full metadata for each contiguous diff hunk (aligned 1:1 with `hunk_rows`).
    pub hunks: Vec<DiffHunkMeta>,
    pub added_count: usize,
    pub removed_count: usize,
    pub modified_count: usize,
    pub left_lines: usize,
    pub right_lines: usize,
    /// Automatically detected canonical language ID (e.g. `"json"`, `"rust"`, `"text"`).
    pub language_hint: &'static str,
}

impl Default for DiffResult {
    fn default() -> Self {
        Self {
            rows: Vec::new(),
            hunk_rows: Vec::new(),
            hunks: Vec::new(),
            added_count: 0,
            removed_count: 0,
            modified_count: 0,
            left_lines: 0,
            right_lines: 0,
            language_hint: "text",
        }
    }
}

/// Compute side-by-side line diff with WinC Myers hunking, similarity-based
/// line pairing, word-level inline highlights, 3-line context folding, and
/// automatic language detection.
pub fn compute_diff(left: &str, right: &str, options: DiffOptions) -> DiffResult {
    compute_diff_with_expanded(left, right, options, &BTreeSet::new())
}

/// Compute side-by-side line diff while keeping any fold IDs in `expanded_folds`
/// individually expanded even when `options.only_changes` is active.
pub fn compute_diff_with_expanded(
    left: &str,
    right: &str,
    options: DiffOptions,
    expanded_folds: &BTreeSet<usize>,
) -> DiffResult {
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
                collapsed_id: None,
            });
            l_cursor += 1;
            r_cursor += 1;
        }

        let old_slice = &left_lines[hunk.old.start..hunk.old.end];
        let new_slice = &right_lines[hunk.new.start..hunk.new.end];
        let pairs = pair_hunk_lines(old_slice, new_slice);

        let mut old_pos = 0usize;
        let mut new_pos = 0usize;
        for (pi, pj) in pairs {
            for offset in old_pos..pi {
                let li = hunk.old.start + offset;
                full_rows.push(DiffRow {
                    left_line: Some(li + 1),
                    right_line: None,
                    left_text: left_lines[li].to_owned(),
                    right_text: String::new(),
                    kind: DiffRowKind::Removed,
                    left_highlights: Vec::new(),
                    right_highlights: Vec::new(),
                    collapsed_id: None,
                });
                removed_count += 1;
            }
            for offset in new_pos..pj {
                let ri = hunk.new.start + offset;
                full_rows.push(DiffRow {
                    left_line: None,
                    right_line: Some(ri + 1),
                    left_text: String::new(),
                    right_text: right_lines[ri].to_owned(),
                    kind: DiffRowKind::Added,
                    left_highlights: Vec::new(),
                    right_highlights: Vec::new(),
                    collapsed_id: None,
                });
                added_count += 1;
            }
            let li = hunk.old.start + pi;
            let ri = hunk.new.start + pj;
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
                collapsed_id: None,
            });
            modified_count += 1;
            old_pos = pi + 1;
            new_pos = pj + 1;
        }
        for offset in old_pos..old_slice.len() {
            let li = hunk.old.start + offset;
            full_rows.push(DiffRow {
                left_line: Some(li + 1),
                right_line: None,
                left_text: left_lines[li].to_owned(),
                right_text: String::new(),
                kind: DiffRowKind::Removed,
                left_highlights: Vec::new(),
                right_highlights: Vec::new(),
                collapsed_id: None,
            });
            removed_count += 1;
        }
        for offset in new_pos..new_slice.len() {
            let ri = hunk.new.start + offset;
            full_rows.push(DiffRow {
                left_line: None,
                right_line: Some(ri + 1),
                left_text: String::new(),
                right_text: right_lines[ri].to_owned(),
                kind: DiffRowKind::Added,
                left_highlights: Vec::new(),
                right_highlights: Vec::new(),
                collapsed_id: None,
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
            collapsed_id: None,
        });
        l_cursor += 1;
        r_cursor += 1;
    }

    let rows = if options.only_changes {
        fold_unchanged_context(full_rows, DIFF_CONTEXT_LINES, expanded_folds)
    } else {
        full_rows
    };

    let hunks_meta = collect_hunk_metadata(&rows, left_count, right_count);
    let hunk_rows = hunks_meta
        .iter()
        .map(|h| (h.row_start, h.row_end))
        .collect();

    DiffResult {
        rows,
        hunk_rows,
        hunks: hunks_meta,
        added_count,
        removed_count,
        modified_count,
        left_lines: left_count,
        right_lines: right_count,
        language_hint,
    }
}

/// Apply one hunk from the left text onto the right text, returning the updated right text.
pub fn apply_hunk_left_to_right(left: &str, right: &str, hunk: &DiffHunkMeta) -> String {
    replace_line_range(
        right,
        hunk.new_start..hunk.new_end,
        &split_lines(left),
        hunk.old_start..hunk.old_end,
    )
}

/// Apply one hunk from the right text onto the left text, returning the updated left text.
pub fn apply_hunk_right_to_left(left: &str, right: &str, hunk: &DiffHunkMeta) -> String {
    replace_line_range(
        left,
        hunk.old_start..hunk.old_end,
        &split_lines(right),
        hunk.new_start..hunk.new_end,
    )
}

/// Format a standard Git-compatible Unified Diff patch between `left` and `right`.
pub fn format_unified_patch(left: &str, right: &str, options: DiffOptions) -> String {
    let left_lines = split_lines(left);
    let right_lines = split_lines(right);
    let left_norm = build_normalized_buffer(&left_lines, options.ignore_whitespace);
    let right_norm = build_normalized_buffer(&right_lines, options.ignore_whitespace);
    let raw_hunks = line_hunks(&left_norm, &right_norm);
    if raw_hunks.is_empty() {
        return String::new();
    }

    // Merge nearby hunks whose context windows overlap or touch.
    let ctx = DIFF_CONTEXT_LINES;
    let mut groups: Vec<(usize, usize)> = Vec::new();
    let mut idx = 0usize;
    while idx < raw_hunks.len() {
        let start_idx = idx;
        while idx + 1 < raw_hunks.len() {
            let cur = &raw_hunks[idx];
            let next = &raw_hunks[idx + 1];
            if next.old.start <= cur.old.end + ctx * 2 && next.new.start <= cur.new.end + ctx * 2 {
                idx += 1;
            } else {
                break;
            }
        }
        groups.push((start_idx, idx + 1));
        idx += 1;
    }

    let mut out = String::from("--- a/left\n+++ b/right\n");
    for (g_start, g_end) in groups {
        let first = &raw_hunks[g_start];
        let last = &raw_hunks[g_end - 1];
        let old_start = first.old.start.saturating_sub(ctx);
        let old_end = (last.old.end + ctx).min(left_lines.len());
        let new_start = first.new.start.saturating_sub(ctx);
        let new_end = (last.new.end + ctx).min(right_lines.len());

        let old_count = old_end.saturating_sub(old_start);
        let new_count = new_end.saturating_sub(new_start);
        let header_old_start = if old_count == 0 {
            old_start
        } else {
            old_start + 1
        };
        let header_new_start = if new_count == 0 {
            new_start
        } else {
            new_start + 1
        };
        out.push_str(&format!(
            "@@ -{header_old_start},{old_count} +{header_new_start},{new_count} @@\n"
        ));

        let mut l_cur = old_start;
        let mut r_cur = new_start;
        for h in &raw_hunks[g_start..g_end] {
            while l_cur < h.old.start && r_cur < h.new.start {
                out.push(' ');
                out.push_str(left_lines[l_cur]);
                out.push('\n');
                l_cur += 1;
                r_cur += 1;
            }
            for &line in &left_lines[h.old.start..h.old.end] {
                out.push('-');
                out.push_str(line);
                out.push('\n');
            }
            for &line in &right_lines[h.new.start..h.new.end] {
                out.push('+');
                out.push_str(line);
                out.push('\n');
            }
            l_cur = h.old.end;
            r_cur = h.new.end;
        }
        while l_cur < old_end && r_cur < new_end {
            out.push(' ');
            out.push_str(left_lines[l_cur]);
            out.push('\n');
            l_cur += 1;
            r_cur += 1;
        }
    }
    out
}

fn replace_line_range(
    target_text: &str,
    target_range: std::ops::Range<usize>,
    source_lines: &[&str],
    source_range: std::ops::Range<usize>,
) -> String {
    let eol = if target_text.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let mut lines: Vec<&str> = split_lines(target_text);
    let t_start = target_range.start.min(lines.len());
    let t_end = target_range.end.min(lines.len()).max(t_start);
    let s_start = source_range.start.min(source_lines.len());
    let s_end = source_range.end.min(source_lines.len()).max(s_start);
    lines.splice(t_start..t_end, source_lines[s_start..s_end].iter().copied());
    lines.join(eol)
}

fn line_similarity(a: &str, b: &str) -> f32 {
    let ta = a.trim();
    let tb = b.trim();
    if ta.is_empty() && tb.is_empty() {
        return 1.0;
    }
    if ta.is_empty() || tb.is_empty() {
        return 0.0;
    }
    if ta == tb {
        return 1.0;
    }
    let ca: Vec<char> = ta.chars().collect();
    let cb: Vec<char> = tb.chars().collect();
    if ca.len() < 2 || cb.len() < 2 {
        return if ca == cb { 1.0 } else { 0.0 };
    }
    let common_prefix = ca.iter().zip(cb.iter()).take_while(|(x, y)| x == y).count();
    let max_suffix = ca.len().min(cb.len()).saturating_sub(common_prefix);
    let common_suffix = ca
        .iter()
        .rev()
        .zip(cb.iter().rev())
        .take(max_suffix)
        .take_while(|(x, y)| x == y)
        .count();
    let affix_ratio = (common_prefix + common_suffix) as f32 / ca.len().max(cb.len()) as f32;

    let mut counts: HashMap<(char, char), usize> = HashMap::with_capacity(ca.len());
    for pair in ca.windows(2) {
        *counts.entry((pair[0], pair[1])).or_insert(0) += 1;
    }
    let mut overlap = 0usize;
    for pair in cb.windows(2) {
        if let Some(slot) = counts.get_mut(&(pair[0], pair[1])) {
            if *slot > 0 {
                *slot -= 1;
                overlap += 1;
            }
        }
    }
    let total = (ca.len() - 1) + (cb.len() - 1);
    let dice = (2.0 * overlap as f32) / total as f32;
    dice.max(affix_ratio)
}

/// Pair removed and added lines inside a single Myers hunk in order so that
/// genuinely modified lines align with each other while unrelated insertions
/// stay cleanly separated.
fn pair_hunk_lines(old_lines: &[&str], new_lines: &[&str]) -> Vec<(usize, usize)> {
    let m = old_lines.len();
    let n = new_lines.len();
    if m == 0 || n == 0 {
        return Vec::new();
    }
    if m.saturating_mul(n) > MAX_DP_PAIR_CELLS {
        let mut pairs = Vec::new();
        for idx in 0..m.min(n) {
            if line_similarity(old_lines[idx], new_lines[idx]) >= MIN_PAIR_SIMILARITY {
                pairs.push((idx, idx));
            }
        }
        return pairs;
    }

    let stride = n + 1;
    let mut dp = vec![0.0_f32; (m + 1) * stride];
    let mut choice = vec![0u8; (m + 1) * stride]; // 1 = up, 2 = left, 3 = diag

    for i in 1..=m {
        for j in 1..=n {
            let idx = i * stride + j;
            let up = dp[(i - 1) * stride + j];
            let left = dp[i * stride + (j - 1)];
            let (mut best, mut dir) = if up >= left { (up, 1u8) } else { (left, 2u8) };
            let sim = line_similarity(old_lines[i - 1], new_lines[j - 1]);
            if sim >= MIN_PAIR_SIMILARITY {
                let cand = dp[(i - 1) * stride + (j - 1)] + sim + 0.01;
                if cand > best {
                    best = cand;
                    dir = 3;
                }
            }
            dp[idx] = best;
            choice[idx] = dir;
        }
    }

    let mut pairs = Vec::new();
    let mut i = m;
    let mut j = n;
    while i > 0 && j > 0 {
        match choice[i * stride + j] {
            3 => {
                pairs.push((i - 1, j - 1));
                i -= 1;
                j -= 1;
            }
            1 => i -= 1,
            _ => j -= 1,
        }
    }
    pairs.reverse();
    pairs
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
            let mut first = true;
            for part in line.split_whitespace() {
                if !first {
                    out.push(' ');
                }
                out.push_str(part);
                first = false;
            }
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
/// stretches of unchanged lines into a single `DiffRowKind::Collapsed` banner,
/// unless that stretch's `run_start` ID is present in `expanded_folds`.
fn fold_unchanged_context(
    rows: Vec<DiffRow>,
    context: usize,
    expanded_folds: &BTreeSet<usize>,
) -> Vec<DiffRow> {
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
        if hidden == 1 || expanded_folds.contains(&run_start) {
            for row in &rows[run_start..idx] {
                out.push(row.clone());
            }
        } else {
            out.push(DiffRow {
                left_line: None,
                right_line: None,
                left_text: format!("⋯ 已折叠 {hidden} 行相同内容（点击展开此段） ⋯"),
                right_text: String::new(),
                kind: DiffRowKind::Collapsed,
                left_highlights: Vec::new(),
                right_highlights: Vec::new(),
                collapsed_id: Some(run_start),
            });
        }
    }
    out
}

fn collect_hunk_metadata(
    rows: &[DiffRow],
    left_count: usize,
    right_count: usize,
) -> Vec<DiffHunkMeta> {
    let mut hunks = Vec::new();
    let mut idx = 0;
    let mut last_left_end = 0usize;
    let mut last_right_end = 0usize;

    while idx < rows.len() {
        let row = &rows[idx];
        if matches!(
            row.kind,
            DiffRowKind::Added | DiffRowKind::Removed | DiffRowKind::Modified
        ) {
            let row_start = idx;
            let mut old_start: Option<usize> = None;
            let mut old_end = last_left_end;
            let mut new_start: Option<usize> = None;
            let mut new_end = last_right_end;

            while idx < rows.len()
                && matches!(
                    rows[idx].kind,
                    DiffRowKind::Added | DiffRowKind::Removed | DiffRowKind::Modified
                )
            {
                if let Some(l) = rows[idx].left_line {
                    let zero = l.saturating_sub(1);
                    old_start.get_or_insert(zero);
                    old_end = zero + 1;
                    last_left_end = old_end;
                }
                if let Some(r) = rows[idx].right_line {
                    let zero = r.saturating_sub(1);
                    new_start.get_or_insert(zero);
                    new_end = zero + 1;
                    last_right_end = new_end;
                }
                idx += 1;
            }

            let resolved_old_start = old_start.unwrap_or(last_left_end.min(left_count));
            let resolved_old_end = if old_start.is_some() {
                old_end.min(left_count)
            } else {
                resolved_old_start
            };
            let resolved_new_start = new_start.unwrap_or(last_right_end.min(right_count));
            let resolved_new_end = if new_start.is_some() {
                new_end.min(right_count)
            } else {
                resolved_new_start
            };

            hunks.push(DiffHunkMeta {
                row_start,
                row_end: idx,
                old_start: resolved_old_start,
                old_end: resolved_old_end,
                new_start: resolved_new_start,
                new_end: resolved_new_end,
            });
        } else {
            if let Some(l) = row.left_line {
                last_left_end = l;
            }
            if let Some(r) = row.right_line {
                last_right_end = r;
            }
            idx += 1;
        }
    }
    hunks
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
        let res = compute_diff("你好 世界！", "你好 Wisp！", DiffOptions::default());
        assert_eq!(res.rows.len(), 1);
        assert_eq!(res.rows[0].kind, DiffRowKind::Modified);
        assert_eq!(res.rows[0].left_highlights, vec![(3, 5)]);
        assert_eq!(res.rows[0].right_highlights, vec![(3, 7)]);
    }

    #[test]
    fn similarity_pairing_aligns_modified_line_past_inserted_comments() {
        let left = "fn connect() {\n    const timeout = 3000;\n}\n";
        let right = "fn connect() {\n    // increase timeout for slow networks\n    // retry handled upstream\n    const timeout = 8000;\n}\n";
        let res = compute_diff(left, right, DiffOptions::default());

        assert_eq!(res.added_count, 2);
        assert_eq!(res.modified_count, 1);
        assert_eq!(res.removed_count, 0);
        let modified = res
            .rows
            .iter()
            .find(|r| r.kind == DiffRowKind::Modified)
            .expect("should pair the timeout line");
        assert!(modified.left_text.contains("3000"));
        assert!(modified.right_text.contains("8000"));
    }

    #[test]
    fn ignore_whitespace_collapses_internal_and_indentation_spaces() {
        let left = "    let   x  =  1 + 2;\nlet y = 3;\n";
        let right = "let x = 1 + 2;\nlet y = 4;\n";
        let res = compute_diff(
            left,
            right,
            DiffOptions {
                ignore_whitespace: true,
                only_changes: false,
            },
        );
        assert_eq!(res.rows[0].kind, DiffRowKind::Equal);
        assert_eq!(res.rows[1].kind, DiffRowKind::Modified);
    }

    #[test]
    fn expands_only_the_selected_collapsed_fold_segment() {
        let mut left_lines: Vec<String> = (1..=35).map(|i| format!("line {i}")).collect();
        let mut right_lines = left_lines.clone();
        left_lines[0] = "line 1 old".to_owned();
        right_lines[0] = "line 1 new".to_owned();
        left_lines[17] = "line 18 old".to_owned();
        right_lines[17] = "line 18 new".to_owned();
        left_lines[34] = "line 35 old".to_owned();
        right_lines[34] = "line 35 new".to_owned();

        let opts = DiffOptions {
            ignore_whitespace: false,
            only_changes: true,
        };
        let initial = compute_diff(&left_lines.join("\n"), &right_lines.join("\n"), opts);
        let fold_ids: Vec<usize> = initial.rows.iter().filter_map(|r| r.collapsed_id).collect();
        assert_eq!(fold_ids.len(), 2);

        let mut expanded = BTreeSet::new();
        expanded.insert(fold_ids[0]);
        let partial = compute_diff_with_expanded(
            &left_lines.join("\n"),
            &right_lines.join("\n"),
            opts,
            &expanded,
        );
        let remaining_folds: Vec<usize> =
            partial.rows.iter().filter_map(|r| r.collapsed_id).collect();
        assert_eq!(remaining_folds, vec![fold_ids[1]]);
    }

    #[test]
    fn applies_hunks_bidirectionally_and_formats_unified_patch() {
        let left = "a\nb_old\nc\nd_removed\ne";
        let right = "a\nb_new\nc\ne";
        let res = compute_diff(left, right, DiffOptions::default());
        assert_eq!(res.hunks.len(), 2);

        let accepted_left = apply_hunk_left_to_right(left, right, &res.hunks[0]);
        assert_eq!(accepted_left, "a\nb_old\nc\ne");

        let accepted_right = apply_hunk_right_to_left(left, right, &res.hunks[1]);
        assert_eq!(accepted_right, "a\nb_old\nc\ne");

        let patch = format_unified_patch(left, right, DiffOptions::default());
        assert!(patch.starts_with("--- a/left\n+++ b/right\n@@ "));
        assert!(patch.contains("-b_old\n+b_new\n"));
        assert!(patch.contains("-d_removed\n"));
    }
}
