//! Layer 2 (L2): Modular feature scorers for 27 high-frequency languages and formats.
//!
//! Each scorer inspects the pre-scanned [`SampleContext`] and returns a bounded
//! score in `0..=100`. Cheap structural guards short-circuit early so total
//! latency across all scorers stays well under 0.5 ms on 16 KiB samples.

use super::rules::is_toml_table_header;
use super::{
    contains_word, starts_with_word, Candidate, SampleContext, KW_CONST, KW_DO, KW_DONE, KW_ELIF,
    KW_ESAC, KW_FI, KW_FUNCTION, KW_LAMBDA, KW_RETURN, KW_THEN,
};
use crate::Language;

/// Score all L2 candidates for the current sample (zero heap allocations).
pub(super) fn score_all(ctx: &SampleContext<'_>) -> [Candidate; 27] {
    let js_raw = score_javascript(ctx);
    let ts_specific = score_typescript_specific(ctx);
    let ts_score = (js_raw / 2).saturating_add(ts_specific).min(100);
    let js_score = if ts_specific >= 60 {
        js_raw.saturating_sub(20)
    } else {
        js_raw
    };

    let css_raw = score_css(ctx);
    let scss_specific = score_scss_specific(ctx);
    let scss_score = if scss_specific > 0 && (css_raw >= 30 || scss_specific >= 70) {
        (css_raw / 2).saturating_add(scss_specific).min(100)
    } else {
        0
    };
    let css_score = if scss_specific >= 40 {
        css_raw.saturating_sub(20)
    } else {
        css_raw
    };

    [
        Candidate::new(Language::Json, score_json(ctx)),
        Candidate::new(Language::Html, score_html(ctx)),
        Candidate::new(Language::Xml, score_xml(ctx)),
        Candidate::new(Language::Markdown, score_markdown(ctx)),
        Candidate::new(Language::Yaml, score_yaml(ctx)),
        Candidate::new(Language::Toml, score_toml_truncated(ctx)),
        Candidate::new(Language::Ini, score_ini(ctx)),
        Candidate::new(Language::Graphql, score_graphql(ctx)),
        Candidate::new(Language::Css, css_score),
        Candidate::new(Language::Scss, scss_score),
        Candidate::new(Language::Python, score_python(ctx)),
        Candidate::new(Language::Bash, score_bash(ctx)),
        Candidate::new(Language::Makefile, score_makefile(ctx)),
        Candidate::new(Language::Log, score_log(ctx)),
        Candidate::new(Language::Rust, score_rust(ctx)),
        Candidate::new(Language::TypeScript, ts_score),
        Candidate::new(Language::JavaScript, js_score),
        Candidate::new(Language::Sql, score_sql(ctx)),
        Candidate::new(Language::Go, score_go(ctx)),
        Candidate::new(Language::Java, score_java(ctx)),
        Candidate::new(Language::C, score_c(ctx)),
        Candidate::new(Language::Cpp, score_cpp(ctx)),
        Candidate::new(Language::CSharp, score_csharp(ctx)),
        Candidate::new(Language::Swift, score_swift(ctx)),
        Candidate::new(Language::Kotlin, score_kotlin(ctx)),
        Candidate::new(Language::Php, score_php(ctx)),
        Candidate::new(Language::Ruby, score_ruby(ctx)),
    ]
}

fn score_json(ctx: &SampleContext<'_>) -> u8 {
    let bytes = ctx.trimmed.as_bytes();
    if bytes.len() < 5 || !matches!(bytes.first().copied(), Some(b'{') | Some(b'[')) {
        return 0;
    }
    if ctx.complete {
        if !matches!(bytes.last().copied(), Some(b'}') | Some(b']')) {
            return 0;
        }
        return if serde_json::from_str::<serde_json::Value>(ctx.trimmed).is_ok() {
            98
        } else {
            0
        };
    }

    let colons = ctx.trimmed.bytes().filter(|byte| *byte == b':').count();
    let quotes = ctx.trimmed.bytes().filter(|byte| *byte == b'"').count();
    if colons >= 2 && quotes >= 4 {
        78
    } else {
        0
    }
}

fn score_html(ctx: &SampleContext<'_>) -> u8 {
    if !ctx.has_angle {
        return 0;
    }
    let lower = ctx.lower.as_str();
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
    let markup_lines = ctx
        .trimmed_lines
        .iter()
        .filter(|line| line.starts_with('<'))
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

fn score_xml(ctx: &SampleContext<'_>) -> u8 {
    if !ctx.has_angle {
        return 0;
    }
    let lower = ctx.lower.as_str();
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

fn score_markdown(ctx: &SampleContext<'_>) -> u8 {
    let mut headings = 0usize;
    let mut fences = 0usize;
    let mut lists = 0usize;
    let mut quotes = 0usize;
    let mut links = 0usize;
    let mut nonempty_lines = 0usize;

    for &line in &ctx.trimmed_lines {
        let trimmed = line.trim_end();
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

fn score_yaml(ctx: &SampleContext<'_>) -> u8 {
    if !ctx.has_colon || ctx.lines.len() < 2 {
        return 0;
    }
    if matches!(
        ctx.trimmed.as_bytes().first().copied(),
        Some(b'{') | Some(b'[')
    ) {
        return 0;
    }
    // Code blocks with semicolons or braces are rarely YAML.
    if ctx.has_semicolon && ctx.has_braces {
        return 0;
    }

    let mut has_doc_start = false;
    let mut kv_lines = 0usize;
    let mut nested_kv_lines = 0usize;
    let mut list_items = 0usize;
    let mut nonempty_code_lines = 0usize;
    let mut invalid_lines = 0usize;

    for &raw in &ctx.lines {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if trimmed == "---" || trimmed == "..." {
            has_doc_start = true;
            continue;
        }
        nonempty_code_lines += 1;

        let indent = raw.len() - raw.trim_start_matches(' ').len();
        if let Some(rest) = trimmed.strip_prefix("- ") {
            list_items += 1;
            if is_yaml_key_value(rest) {
                kv_lines += 1;
                if indent >= 2 {
                    nested_kv_lines += 1;
                }
            }
            continue;
        }
        if is_yaml_key_value(trimmed) {
            kv_lines += 1;
            if indent >= 2 {
                nested_kv_lines += 1;
            }
        } else {
            invalid_lines += 1;
        }
    }

    if kv_lines < 2 || nonempty_code_lines < 2 {
        return 0;
    }
    // Reject prose paragraphs with a couple of colons.
    if invalid_lines * 3 > nonempty_code_lines {
        return 0;
    }

    let mut score = 0u8;
    if has_doc_start {
        score = score.saturating_add(25);
    }
    score = score.saturating_add((kv_lines.min(5) * 14) as u8);
    if nested_kv_lines >= 1 {
        score = score.saturating_add(22);
    }
    if list_items >= 1 {
        score = score.saturating_add(12);
    }
    score.min(94)
}

fn is_yaml_key_value(line: &str) -> bool {
    let Some((key, rest)) = line.split_once(':') else {
        return false;
    };
    let key = key.trim();
    if key.is_empty() || key.len() > 48 {
        return false;
    }
    // Rest must be empty (nested mapping) or start with whitespace (avoid URLs / timestamps like 10:30).
    if !rest.is_empty() && !rest.starts_with(' ') && !rest.starts_with('\t') {
        return false;
    }
    key.bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
        && key
            .as_bytes()
            .first()
            .is_some_and(|b| b.is_ascii_alphabetic() || *b == b'_')
}

fn score_toml_truncated(ctx: &SampleContext<'_>) -> u8 {
    if ctx.complete || !ctx.has_equals || ctx.lines.len() < 2 {
        return 0;
    }
    let mut headers = 0usize;
    let mut typed_assignments = 0usize;
    for &line in &ctx.trimmed_lines {
        if is_toml_table_header(line) {
            headers += 1;
        } else if let Some((k, v)) = line.split_once('=') {
            let k = k.trim();
            let v = v.trim();
            if !k.is_empty()
                && k.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
                && (v.starts_with('"')
                    || v.starts_with('\'')
                    || v.starts_with('[')
                    || v.starts_with('{')
                    || v == "true"
                    || v == "false"
                    || v.bytes().all(|b| b.is_ascii_digit() || b == b'.'))
            {
                typed_assignments += 1;
            }
        }
    }
    if headers >= 1 && typed_assignments >= 2 {
        86
    } else {
        0
    }
}

fn score_ini(ctx: &SampleContext<'_>) -> u8 {
    if !ctx.has_equals || ctx.lines.len() < 2 {
        return 0;
    }
    let mut sections = 0usize;
    let mut assignments = 0usize;
    let mut unquoted_or_semicolon_comments = 0usize;
    let mut invalid_lines = 0usize;

    for &line in &ctx.trimmed_lines {
        if line.is_empty() {
            continue;
        }
        if line.starts_with(';') {
            unquoted_or_semicolon_comments += 1;
            continue;
        }
        if line.starts_with('#') {
            continue;
        }
        if is_toml_table_header(line) && !line.starts_with("[[") {
            sections += 1;
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            let k = k.trim();
            let v = v.trim();
            if !k.is_empty()
                && !v.is_empty()
                && k.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
            {
                assignments += 1;
                if !v.starts_with('"')
                    && !v.starts_with('\'')
                    && !v.starts_with('[')
                    && !v.starts_with('{')
                    && v != "true"
                    && v != "false"
                    && !v.bytes().all(|b| b.is_ascii_digit() || b == b'.')
                {
                    unquoted_or_semicolon_comments += 1;
                }
            } else {
                invalid_lines += 1;
            }
        } else {
            invalid_lines += 1;
        }
    }

    if sections == 0 || assignments < 2 || invalid_lines > 1 {
        return 0;
    }
    let mut score = 68u8;
    if unquoted_or_semicolon_comments > 0 {
        score = score.saturating_add(18);
    }
    if sections >= 2 {
        score = score.saturating_add(8);
    }
    score.min(92)
}

fn score_graphql(ctx: &SampleContext<'_>) -> u8 {
    if !ctx.has_braces {
        return 0;
    }
    let mut score = 0u8;
    for &line in &ctx.trimmed_lines {
        if (line.starts_with("query ")
            || line.starts_with("mutation ")
            || line.starts_with("subscription ")
            || line.starts_with("fragment "))
            && line.contains('{')
        {
            score = score.saturating_add(55);
        }
        if (line.starts_with("type ")
            || line.starts_with("input ")
            || line.starts_with("interface ")
            || line.starts_with("schema "))
            && line.ends_with('{')
            && !line.contains('=')
        {
            score = score.saturating_add(45);
        }
    }
    if ctx.trimmed.contains(": ID!")
        || ctx.trimmed.contains(": String!")
        || ctx.trimmed.contains(": Int!")
        || ctx.trimmed.contains(": Boolean!")
        || ctx.trimmed.contains(": Float!")
    {
        score = score.saturating_add(40);
    }
    if ctx.trimmed.contains("... on ") || ctx.trimmed.contains("($") {
        score = score.saturating_add(30);
    }
    // GraphQL does not use semicolons or JS arrows.
    if ctx.has_semicolon || ctx.trimmed.contains("=>") {
        score = score.saturating_sub(45);
    }
    score.min(96)
}

fn score_css(ctx: &SampleContext<'_>) -> u8 {
    if !ctx.has_braces || !ctx.has_colon {
        return 0;
    }
    let lower = ctx.lower.as_str();
    let prop_hits = [
        "display:",
        "color:",
        "background:",
        "background-color:",
        "margin:",
        "padding:",
        "font-size:",
        "font-family:",
        "width:",
        "height:",
        "position:",
        "border:",
        "border-radius:",
        "flex-direction:",
        "justify-content:",
        "align-items:",
        "grid-template-",
        "z-index:",
        "opacity:",
        "box-shadow:",
    ]
    .iter()
    .filter(|prop| lower.contains(*prop))
    .count();

    let mut score = 0u8;
    if prop_hits >= 2 {
        score = score.saturating_add(58);
        score = score.saturating_add(((prop_hits - 2).min(3) * 10) as u8);
    } else if prop_hits == 1 && ctx.has_semicolon {
        score = score.saturating_add(32);
    }
    if lower.contains("@media ") || lower.contains("@keyframes ") || lower.contains(":root") {
        score = score.saturating_add(28);
    }
    if lower.contains("px;") || lower.contains("rem;") || lower.contains("vh;") {
        score = score.saturating_add(16);
    }
    // Penalize JS/TS/Rust/Go/Java code that happens to have `color:` in an object literal.
    if ctx.has_kw(KW_FUNCTION | KW_RETURN | KW_CONST) || lower.contains("=>") {
        score = score.saturating_sub(40);
    }
    score.min(96)
}

fn score_scss_specific(ctx: &SampleContext<'_>) -> u8 {
    if !ctx.has_colon {
        return 0;
    }
    let lower = ctx.lower.as_str();
    let mut score = 0u8;
    if lower.contains("@mixin ") || lower.contains("@include ") {
        score = score.saturating_add(55);
    }
    if lower.contains("@use ") || lower.contains("@extend ") {
        score = score.saturating_add(30);
    }
    if ctx
        .trimmed_lines
        .iter()
        .any(|line| line.starts_with('$') && line.contains(':') && line.ends_with(';'))
    {
        score = score.saturating_add(45);
    }
    if ctx.trimmed_lines.iter().any(|line| {
        (line.starts_with("&:") || line.starts_with("&.") || line.starts_with("&-"))
            && line.contains('{')
    }) {
        score = score.saturating_add(35);
    }
    score.min(100)
}

fn score_python(ctx: &SampleContext<'_>) -> u8 {
    let lower = ctx.lower.as_str();
    let mut score = 0u8;
    for &line in &ctx.trimmed_lines {
        if (line.starts_with("def ") && line.contains('(') && line.contains(':'))
            || (line.starts_with("async def ") && line.contains('(') && line.contains(':'))
            || (line.starts_with("class ") && line.contains(':'))
        {
            score = score.saturating_add(48);
        }
        if line.starts_with("from ") && line.contains(" import ") {
            score = score.saturating_add(30);
        } else if line.starts_with("import ") && !line.contains(';') && !line.contains(" from ") {
            score = score.saturating_add(16);
        }
        if line.starts_with('@') && !line.starts_with("@media") && !line.starts_with("@Override") {
            score = score.saturating_add(12);
        }
    }
    if lower.contains("if __name__") && lower.contains("__main__") {
        score = score.saturating_add(55);
    }
    if ctx.has_kw(KW_ELIF | KW_LAMBDA) {
        score = score.saturating_add(22);
    }
    if lower.contains("print(") || lower.contains("self.") {
        score = score.saturating_add(16);
    }
    if ctx.lines.iter().any(|line| line.starts_with("    "))
        && ctx.lines.iter().any(|line| line.trim_end().ends_with(':'))
    {
        score = score.saturating_add(18);
    }
    score.min(100)
}

fn score_bash(ctx: &SampleContext<'_>) -> u8 {
    let mut score = 0u8;
    if ctx.trimmed.contains("$(") {
        score = score.saturating_add(30);
    }
    if ctx.trimmed.contains("${") {
        score = score.saturating_add(25);
    }
    if ctx.trimmed.contains("&&") || ctx.trimmed.contains("||") {
        score = score.saturating_add(12);
    }
    if ctx.trimmed.contains(" | ") {
        score = score.saturating_add(10);
    }
    if (ctx.kw_flags & (KW_THEN | KW_FI | KW_DO | KW_DONE | KW_ESAC)).count_ones() >= 2 {
        score = score.saturating_add(45);
    }
    for &line in &ctx.trimmed_lines {
        if line.starts_with("export ")
            && !line.starts_with("export const ")
            && !line.starts_with("export default ")
            && !line.starts_with("export function ")
        {
            score = score.saturating_add(18);
        }
        if line.starts_with("set -") {
            score = score.saturating_add(24);
        }
        if looks_like_shell_assignment(line) {
            score = score.saturating_add(15);
        }
    }
    score.min(100)
}

fn score_makefile(ctx: &SampleContext<'_>) -> u8 {
    let mut score = 0u8;
    let mut has_phony = false;
    let mut has_target_rule = false;
    let mut has_tab_recipe = false;

    for (idx, &raw) in ctx.lines.iter().enumerate() {
        let trimmed = raw.trim();
        if trimmed.starts_with(".PHONY:") {
            has_phony = true;
            score = score.saturating_add(50);
        }
        if is_makefile_target(raw) {
            has_target_rule = true;
            if ctx
                .lines
                .get(idx + 1)
                .is_some_and(|next| next.starts_with('\t'))
            {
                has_tab_recipe = true;
            }
        }
        if raw.starts_with('\t') && !trimmed.is_empty() {
            has_tab_recipe = true;
        }
    }
    if has_target_rule && has_tab_recipe {
        score = score.saturating_add(55);
    }
    if ctx.trimmed.contains("$(") && (has_phony || has_target_rule) {
        score = score.saturating_add(20);
    }
    if ctx.trimmed.contains("?=") || (has_target_rule && ctx.trimmed.contains(":=")) {
        score = score.saturating_add(15);
    }
    score.min(96)
}

fn is_makefile_target(raw: &str) -> bool {
    if raw.starts_with(' ') || raw.starts_with('\t') || raw.starts_with('#') {
        return false;
    }
    let Some((target, rest)) = raw.split_once(':') else {
        return false;
    };
    if rest.starts_with('=') || rest.starts_with(':') {
        return false;
    }
    !target.is_empty()
        && !target.contains(' ')
        && target
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b'/' | b'%'))
}

fn score_log(ctx: &SampleContext<'_>) -> u8 {
    if ctx.lines.len() < 2 {
        return 0;
    }
    let mut timestamp_lines = 0usize;
    let mut level_lines = 0usize;
    let mut combined_lines = 0usize;

    for &line in &ctx.trimmed_lines {
        if line.is_empty() {
            continue;
        }
        let has_ts = starts_with_log_timestamp(line);
        let has_lvl = has_log_level(line);
        if has_ts {
            timestamp_lines += 1;
        }
        if has_lvl {
            level_lines += 1;
        }
        if has_ts && has_lvl {
            combined_lines += 1;
        }
    }

    if combined_lines >= 2 {
        return (76u8.saturating_add((combined_lines.min(5) * 4) as u8)).min(95);
    }
    if timestamp_lines >= 3 && level_lines >= 1 {
        return 82;
    }
    0
}

fn starts_with_log_timestamp(line: &str) -> bool {
    let bytes = line.as_bytes();
    // Match `YYYY-MM-DD HH:MM:SS` or `YYYY-MM-DDTHH:MM:SS` (optionally wrapped in `[`).
    let slice = if bytes.first() == Some(&b'[') {
        &bytes[1..]
    } else {
        bytes
    };
    if slice.len() < 19 {
        return false;
    }
    slice[0..4].iter().all(u8::is_ascii_digit)
        && (slice[4] == b'-' || slice[4] == b'/')
        && slice[5..7].iter().all(u8::is_ascii_digit)
        && (slice[7] == b'-' || slice[7] == b'/')
        && slice[8..10].iter().all(u8::is_ascii_digit)
        && (slice[10] == b' ' || slice[10] == b'T')
        && slice[11..13].iter().all(u8::is_ascii_digit)
        && slice[13] == b':'
        && slice[14..16].iter().all(u8::is_ascii_digit)
        && slice[16] == b':'
        && slice[17..19].iter().all(u8::is_ascii_digit)
}

fn has_log_level(line: &str) -> bool {
    [
        " INFO ",
        " WARN ",
        " WARNING ",
        " ERROR ",
        " DEBUG ",
        " TRACE ",
        " FATAL ",
        "[INFO]",
        "[WARN]",
        "[ERROR]",
        "[DEBUG]",
        "[TRACE]",
        "[FATAL]",
        " INFO:",
        " WARN:",
        " ERROR:",
        " DEBUG:",
    ]
    .iter()
    .any(|marker| line.contains(marker))
}

fn score_rust(ctx: &SampleContext<'_>) -> u8 {
    let lower = ctx.lower.as_str();
    if lower.lines().any(is_rust_main_line) {
        return 96;
    }

    let mut score = 0u8;
    if ctx.trimmed_lines.iter().any(|line| {
        line.starts_with("fn ") || line.starts_with("pub fn ") || line.starts_with("async fn ")
    }) {
        score = score.saturating_add(40);
    }
    if lower.contains("let mut ") {
        score = score.saturating_add(28);
    }
    if lower.contains("impl ") || lower.contains("trait ") {
        score = score.saturating_add(30);
    }
    if lower.contains("use std::") || lower.contains("use crate::") {
        score = score.saturating_add(34);
    }
    if ctx.trimmed.contains("::") {
        score = score.saturating_add(14);
    }
    if lower.contains("println!(") || lower.contains("vec![") || lower.contains("derive(") {
        score = score.saturating_add(30);
    }
    if ctx.trimmed.contains("#[") {
        score = score.saturating_add(20);
    }
    if ctx.trimmed.contains("&mut ") || ctx.trimmed.contains("->") {
        score = score.saturating_add(12);
    }
    score.min(100)
}

fn score_javascript(ctx: &SampleContext<'_>) -> u8 {
    let lower = ctx.lower.as_str();
    let mut score = 0u8;
    for line in lower.lines().map(str::trim_start) {
        if line.starts_with("function ") || line.starts_with("async function ") {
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
        if line.starts_with("export default ")
            || line.starts_with("export const ")
            || line.starts_with("export function ")
            || line.starts_with("export async ")
        {
            score = score.saturating_add(22);
        }
    }
    if ctx.trimmed.contains("=>") {
        score = score.saturating_add(35);
    }
    if lower.contains("console.") || lower.contains("document.") || lower.contains("require(") {
        score = score.saturating_add(26);
    }
    if ctx.has_braces && ctx.has_semicolon {
        score = score.saturating_add(12);
    }
    score.min(100)
}

fn score_typescript_specific(ctx: &SampleContext<'_>) -> u8 {
    let lower = ctx.lower.as_str();
    let mut score = 0u8;
    for line in lower.lines().map(str::trim_start) {
        if (line.starts_with("interface ") || line.starts_with("export interface "))
            && line.contains('{')
        {
            score = score.saturating_add(75);
        }
        if (line.starts_with("type ") || line.starts_with("export type ")) && line.contains('=') {
            score = score.saturating_add(75);
        }
        if line.starts_with("enum ")
            || line.starts_with("export enum ")
            || line.contains(" implements ")
        {
            score = score.saturating_add(45);
        }
    }
    if [
        ": string",
        ": number",
        ": boolean",
        ": unknown",
        ": never",
        ": void",
        ": record<",
        ": promise<",
    ]
    .iter()
    .any(|marker| lower.contains(marker))
    {
        score = score.saturating_add(40);
    }
    if lower.contains(" as const") || lower.contains(" as unknown") || lower.contains("readonly ") {
        score = score.saturating_add(30);
    }
    score.min(100)
}

fn score_sql(ctx: &SampleContext<'_>) -> u8 {
    let lower = ctx.lower.as_str();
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
    if ctx.trimmed.contains('*') || ctx.has_equals || ctx.has_semicolon {
        score = score.saturating_add(18);
    }
    let extra_keywords = [
        "where", "join", "values", "group", "order", "limit", "primary",
    ]
    .iter()
    .filter(|word| contains_word(lower, word))
    .count();
    score = score.saturating_add((extra_keywords.min(3) * 10) as u8);
    if ctx.lines.len() > 1 {
        score = score.saturating_add(8);
    }
    score.min(100)
}

fn score_go(ctx: &SampleContext<'_>) -> u8 {
    let mut score = 0u8;
    for &line in &ctx.trimmed_lines {
        if line.starts_with("package ")
            && !line.ends_with(';')
            && line.split_whitespace().count() == 2
        {
            score = score.saturating_add(48);
        }
        if line.starts_with("func ") && line.contains('(') {
            score = score.saturating_add(42);
        }
        if line.starts_with("import (") || (line.starts_with("import \"") && !line.ends_with(';')) {
            score = score.saturating_add(28);
        }
        if line.starts_with("type ")
            && (line.contains(" struct {") || line.contains(" interface {"))
        {
            score = score.saturating_add(45);
        }
    }
    if ctx.trimmed.contains(":=") {
        score = score.saturating_add(24);
    }
    if ctx.trimmed.contains("fmt.") || ctx.trimmed.contains("err != nil") {
        score = score.saturating_add(32);
    }
    if ctx.trimmed.contains("defer ")
        || ctx.trimmed.contains("chan ")
        || ctx.trimmed.contains("go func(")
    {
        score = score.saturating_add(25);
    }
    score.min(100)
}

fn score_java(ctx: &SampleContext<'_>) -> u8 {
    if !ctx.has_braces && !ctx.has_semicolon {
        return 0;
    }
    let mut score = 0u8;
    for &line in &ctx.trimmed_lines {
        if line.starts_with("package ") && line.ends_with(';') {
            score = score.saturating_add(38);
        }
        if line.starts_with("import java.")
            || line.starts_with("import javax.")
            || line.starts_with("import org.")
        {
            score = score.saturating_add(45);
        }
        if (line.starts_with("public class ")
            || line.starts_with("public final class ")
            || line.starts_with("public interface ")
            || line.starts_with("public record "))
            && line.contains('{')
        {
            score = score.saturating_add(40);
        }
        if line == "@Override" {
            score = score.saturating_add(30);
        }
    }
    if ctx.trimmed.contains("public static void main(") {
        score = score.saturating_add(65);
    }
    if ctx.trimmed.contains("System.out.println") || ctx.trimmed.contains("System.err.") {
        score = score.saturating_add(45);
    }
    if ctx.trimmed.contains("private final ") || ctx.trimmed.contains(" throws ") {
        score = score.saturating_add(22);
    }
    if ctx.trimmed.contains(" extends ") || ctx.trimmed.contains(" implements ") {
        score = score.saturating_add(16);
    }
    score.min(100)
}

fn score_c(ctx: &SampleContext<'_>) -> u8 {
    let mut score = 0u8;
    for &line in &ctx.trimmed_lines {
        if line.starts_with("#include <") && line.ends_with(".h>") {
            score = score.saturating_add(55);
        } else if line.starts_with("#include \"") {
            score = score.saturating_add(25);
        }
        if line.starts_with("#define ") {
            score = score.saturating_add(22);
        }
        if line.starts_with("typedef struct") {
            score = score.saturating_add(42);
        }
    }
    if ctx.trimmed.contains("int main(") {
        score = score.saturating_add(38);
    }
    if ctx.trimmed.contains("printf(")
        || ctx.trimmed.contains("fprintf(")
        || ctx.trimmed.contains("scanf(")
    {
        score = score.saturating_add(35);
    }
    if ctx.trimmed.contains("malloc(")
        || ctx.trimmed.contains("sizeof(")
        || ctx.trimmed.contains("NULL")
    {
        score = score.saturating_add(20);
    }
    // C++ markers suppress C score.
    if ctx.trimmed.contains("std::")
        || ctx.trimmed.contains("cout <<")
        || ctx.trimmed.contains("nullptr")
        || ctx.trimmed.contains("template<")
        || ctx.trimmed.contains("template <")
        || ctx.trimmed.contains("#include <iostream>")
        || ctx.trimmed.contains("#include <vector>")
        || ctx.trimmed.contains("#include <string>")
    {
        score = score.saturating_sub(45);
    }
    score.min(100)
}

fn score_cpp(ctx: &SampleContext<'_>) -> u8 {
    let mut score = 0u8;
    for &line in &ctx.trimmed_lines {
        if [
            "#include <iostream>",
            "#include <vector>",
            "#include <string>",
            "#include <memory>",
            "#include <algorithm>",
            "#include <unordered_map>",
            "#include <map>",
            "#include <optional>",
        ]
        .iter()
        .any(|inc| line.starts_with(inc))
        {
            score = score.saturating_add(60);
        }
        if line.starts_with("using namespace ") {
            score = score.saturating_add(50);
        }
        if line.starts_with("template<") || line.starts_with("template <") {
            score = score.saturating_add(45);
        }
        if line.starts_with("namespace ") && line.contains('{') {
            score = score.saturating_add(25);
        }
    }
    if ctx.trimmed.contains("std::") {
        score = score.saturating_add(48);
    }
    if ctx.trimmed.contains("cout <<")
        || ctx.trimmed.contains("cerr <<")
        || ctx.trimmed.contains("std::endl")
    {
        score = score.saturating_add(40);
    }
    if ctx.trimmed.contains("nullptr")
        || ctx.trimmed.contains("constexpr ")
        || ctx.trimmed.contains("auto ") && ctx.trimmed.contains("::")
    {
        score = score.saturating_add(28);
    }
    if ctx.trimmed.contains("int main(") && score >= 25 {
        score = score.saturating_add(18);
    }
    score.min(100)
}

fn score_csharp(ctx: &SampleContext<'_>) -> u8 {
    if !ctx.has_braces && !ctx.has_semicolon {
        return 0;
    }
    let mut score = 0u8;
    for &line in &ctx.trimmed_lines {
        if line.starts_with("using System") && line.ends_with(';') {
            score = score.saturating_add(55);
        }
        if line.starts_with("namespace ") && (line.ends_with(';') || line.contains('{')) {
            score = score.saturating_add(24);
        }
        if line.starts_with("[Http")
            || line.starts_with("[ApiController]")
            || line.starts_with("[Serializable]")
        {
            score = score.saturating_add(38);
        }
    }
    if ctx.trimmed.contains("Console.WriteLine") || ctx.trimmed.contains("Console.Write(") {
        score = score.saturating_add(50);
    }
    if ctx.trimmed.contains("async Task") || ctx.trimmed.contains("Task<") {
        score = score.saturating_add(42);
    }
    if ctx.trimmed.contains("{ get; set; }") || ctx.trimmed.contains("{ get; init; }") {
        score = score.saturating_add(45);
    }
    if ctx.trimmed.contains("public record ") && ctx.trimmed.contains(';') {
        score = score.saturating_add(25);
    }
    score.min(100)
}

fn score_swift(ctx: &SampleContext<'_>) -> u8 {
    let mut score = 0u8;
    for &line in &ctx.trimmed_lines {
        if line == "import Foundation"
            || line == "import SwiftUI"
            || line == "import UIKit"
            || line == "import Combine"
        {
            score = score.saturating_add(62);
        }
        if line.starts_with("guard let ") || line.starts_with("guard ") && line.contains(" else {")
        {
            score = score.saturating_add(52);
        }
        if line.starts_with("func ") && line.contains("->") && !ctx.trimmed.contains(":=") {
            score = score.saturating_add(38);
        }
        if line.starts_with("struct ") && line.contains(": View") {
            score = score.saturating_add(55);
        }
        if line.starts_with("@State ")
            || line.starts_with("@Published ")
            || line.starts_with("@MainActor")
        {
            score = score.saturating_add(45);
        }
    }
    if ctx.trimmed.contains("var body: some View") {
        score = score.saturating_add(60);
    }
    if ctx.trimmed.contains("if let ") && ctx.has_braces && !ctx.trimmed.contains("fn ") {
        score = score.saturating_add(28);
    }
    score.min(100)
}

fn score_kotlin(ctx: &SampleContext<'_>) -> u8 {
    let mut score = 0u8;
    for &line in &ctx.trimmed_lines {
        if line.starts_with("fun ")
            || line.starts_with("suspend fun ")
            || line.starts_with("override fun ")
        {
            score = score.saturating_add(48);
        }
        if line.starts_with("data class ")
            || line.starts_with("sealed class ")
            || line.starts_with("sealed interface ")
        {
            score = score.saturating_add(58);
        }
        if line.starts_with("val ") || line.starts_with("private val ") {
            score = score.saturating_add(22);
        }
        if line.starts_with("companion object") {
            score = score.saturating_add(48);
        }
    }
    if ctx.trimmed.contains("println(")
        && !ctx.trimmed.contains("println!(")
        && !ctx.trimmed.contains("System.out.")
    {
        score = score.saturating_add(24);
    }
    if ctx.trimmed.contains("?.let {") || ctx.trimmed.contains("when (") {
        score = score.saturating_add(28);
    }
    score.min(100)
}

fn score_php(ctx: &SampleContext<'_>) -> u8 {
    let lower = ctx.lower.as_str();
    let mut score = 0u8;
    if lower.contains("<?php") {
        return 100;
    }
    if ctx.trimmed.contains("$this->") {
        score = score.saturating_add(55);
    }
    if ctx.trimmed.contains("$_GET")
        || ctx.trimmed.contains("$_POST")
        || ctx.trimmed.contains("$_SERVER")
        || ctx.trimmed.contains("$_SESSION")
    {
        score = score.saturating_add(55);
    }
    if ctx
        .trimmed_lines
        .iter()
        .any(|line| line.starts_with("echo ") && line.ends_with(';'))
    {
        score = score.saturating_add(30);
    }
    if ctx.trimmed.contains("function ") && ctx.trimmed.contains("($") {
        score = score.saturating_add(45);
    }
    if ctx.trimmed.contains("->") && ctx.trimmed.contains('$') && ctx.has_semicolon {
        score = score.saturating_add(25);
    }
    score.min(100)
}

fn score_ruby(ctx: &SampleContext<'_>) -> u8 {
    let mut score = 0u8;
    let mut has_def = false;
    let mut has_end = false;

    for &line in &ctx.trimmed_lines {
        if line.starts_with("def ") && !line.ends_with(':') {
            has_def = true;
            score = score.saturating_add(36);
        }
        if line == "end" {
            has_end = true;
        }
        if line.starts_with("require '")
            || line.starts_with("require \"")
            || line.starts_with("require_relative ")
        {
            score = score.saturating_add(38);
        }
        if line.starts_with("attr_accessor ")
            || line.starts_with("attr_reader ")
            || line.starts_with("attr_writer ")
        {
            score = score.saturating_add(55);
        }
        if line.starts_with("puts ") {
            score = score.saturating_add(26);
        }
        if line.starts_with("class ") && line.contains(" < ") && !line.contains('{') {
            score = score.saturating_add(35);
        }
        if line.starts_with("module ") && !line.contains('{') && !line.ends_with(';') {
            score = score.saturating_add(25);
        }
    }
    if has_def && has_end {
        score = score.saturating_add(35);
    }
    if ctx.trimmed.contains(".each do |") || ctx.trimmed.contains(".map do |") {
        score = score.saturating_add(42);
    }
    if ctx.trimmed.contains("#{") && has_end {
        score = score.saturating_add(18);
    }
    score.min(100)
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
