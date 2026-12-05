//! Layer 1 (L1): Deterministic, high-precision outer-format and signature rules.
//!
//! Rules here short-circuit before L2 heuristic scoring whenever an unambiguous
//! structural anchor or strict parser confirms the language.

use super::context::SampleContext;
use crate::Language;

/// Inspect unambiguous outer formats and strong anchors.
///
/// Returns `Some((language, confidence))` only when the match is deterministic
/// and cannot reasonably be ordinary prose.
pub(super) fn detect_deterministic(ctx: &SampleContext<'_>) -> Option<(Language, u8)> {
    let content = ctx.trimmed;
    let lower = ctx.lower.as_str();
    let bytes = content.as_bytes();

    // 1. Strict JSON object/array (reuses workspace serde_json).
    if ctx.complete
        && bytes.len() >= 5
        && matches!(bytes.first().copied(), Some(b'{') | Some(b'['))
        && matches!(bytes.last().copied(), Some(b'}') | Some(b']'))
        && serde_json::from_str::<serde_json::Value>(content).is_ok()
    {
        return Some((Language::Json, 100));
    }

    // 2. Explicit markup / PHP prologs.
    if lower.starts_with("<!doctype html") {
        return Some((Language::Html, 100));
    }
    if lower.starts_with("<?xml") {
        if lower.contains("<svg") && lower.ends_with("</svg>") {
            return Some((Language::Svg, 100));
        }
        return Some((Language::Xml, 100));
    }
    if lower.starts_with("<svg")
        && lower.ends_with("</svg>")
        && (lower.contains("xmlns")
            || lower.contains("viewbox")
            || lower.contains("<path")
            || lower.contains("<rect")
            || lower.contains("<circle"))
    {
        return Some((Language::Svg, 99));
    }
    if lower.starts_with("<?php") {
        return Some((Language::Php, 100));
    }

    // 3. Shebang interpreters on line 1.
    if let Some(language) = detect_shebang(ctx.first_line_lower()) {
        return Some((language, 100));
    }

    // 4. Unified / git diff patches.
    if is_unified_diff(ctx) {
        return Some((Language::Diff, 99));
    }

    // 5. Raw HTTP requests & responses.
    if is_http_message(ctx) {
        return Some((Language::Http, 98));
    }

    // 6. Paired Markdown fenced code blocks (outer document wins over inner code).
    if has_paired_markdown_fence(ctx) {
        return Some((Language::Markdown, 98));
    }

    // 7. Dockerfile (FROM + at least one standard Dockerfile instruction).
    if is_dockerfile(ctx) {
        return Some((Language::Dockerfile, 97));
    }

    // 8. Strict TOML with section headers + key=value validated by `toml` parser.
    if is_strict_toml(ctx) {
        return Some((Language::Toml, 98));
    }

    None
}

fn detect_shebang(first_lower: &str) -> Option<Language> {
    if !first_lower.starts_with("#!") {
        return None;
    }
    if first_lower.contains("python") {
        return Some(Language::Python);
    }
    if first_lower.contains("fish") {
        return Some(Language::Fish);
    }
    if first_lower.contains("bash")
        || first_lower.ends_with("/sh")
        || first_lower.contains("env sh")
        || first_lower.contains("zsh")
    {
        return Some(Language::Bash);
    }
    if first_lower.contains("ruby") {
        return Some(Language::Ruby);
    }
    if first_lower.contains("perl") {
        return Some(Language::Perl);
    }
    if first_lower.contains("php") {
        return Some(Language::Php);
    }
    if first_lower.contains("node") || first_lower.contains("deno") || first_lower.contains("bun") {
        return Some(Language::JavaScript);
    }
    None
}

fn is_unified_diff(ctx: &SampleContext<'_>) -> bool {
    if ctx.lines.len() < 3 {
        return false;
    }
    let has_git_header = ctx.lines.iter().any(|line| line.starts_with("diff --git "));
    let has_old = ctx.lines.iter().any(|line| line.starts_with("--- "));
    let has_new = ctx.lines.iter().any(|line| line.starts_with("+++ "));
    let has_hunk = ctx
        .lines
        .iter()
        .any(|line| line.starts_with("@@ -") && line.contains(" +") && line.contains(" @@"));

    (has_git_header && (has_hunk || (has_old && has_new))) || (has_old && has_new && has_hunk)
}

fn is_http_message(ctx: &SampleContext<'_>) -> bool {
    let first = ctx.first_line;
    let is_request = is_http_request_line(first);
    let is_response = is_http_response_line(first);
    if !is_request && !is_response {
        return false;
    }
    if ctx.lines.len() == 1 {
        return is_request && first.contains(" HTTP/");
    }
    let header_lines = ctx
        .lines
        .iter()
        .skip(1)
        .take_while(|line| !line.trim().is_empty())
        .filter(|line| is_http_header_line(line))
        .count();
    header_lines >= 1
}

fn is_http_request_line(line: &str) -> bool {
    let mut parts = line.split_whitespace();
    let Some(method) = parts.next() else {
        return false;
    };
    let Some(target) = parts.next() else {
        return false;
    };
    let Some(version) = parts.next() else {
        return false;
    };
    if parts.next().is_some() {
        return false;
    }
    matches!(
        method,
        "GET" | "POST" | "PUT" | "DELETE" | "PATCH" | "HEAD" | "OPTIONS"
    ) && (target.starts_with('/')
        || target.starts_with("http://")
        || target.starts_with("https://"))
        && (version.starts_with("HTTP/1.") || version == "HTTP/2" || version == "HTTP/3")
}

fn is_http_response_line(line: &str) -> bool {
    let mut parts = line.split_whitespace();
    let Some(version) = parts.next() else {
        return false;
    };
    let Some(status) = parts.next() else {
        return false;
    };
    (version.starts_with("HTTP/1.") || version == "HTTP/2" || version == "HTTP/3")
        && status.len() == 3
        && status.bytes().all(|b| b.is_ascii_digit())
}

fn is_http_header_line(line: &str) -> bool {
    let Some((name, value)) = line.split_once(':') else {
        return false;
    };
    !name.is_empty()
        && !value.trim().is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn has_paired_markdown_fence(ctx: &SampleContext<'_>) -> bool {
    let mut opener = None;
    for line in &ctx.trimmed_lines {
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

fn is_dockerfile(ctx: &SampleContext<'_>) -> bool {
    let mut code_lines = ctx
        .trimmed_lines
        .iter()
        .copied()
        .filter(|line| !line.is_empty() && !line.starts_with('#'));

    let Some(first) = code_lines.next() else {
        return false;
    };
    let Some(first_word) = first.split_whitespace().next() else {
        return false;
    };
    if !first_word.eq_ignore_ascii_case("FROM") || first.split_whitespace().count() < 2 {
        return false;
    }

    let mut instruction_hits = 0usize;
    for line in code_lines {
        let Some(word) = line.split_whitespace().next() else {
            continue;
        };
        if matches!(
            word.to_ascii_uppercase().as_str(),
            "RUN"
                | "COPY"
                | "ADD"
                | "WORKDIR"
                | "ENV"
                | "ARG"
                | "EXPOSE"
                | "CMD"
                | "ENTRYPOINT"
                | "LABEL"
                | "USER"
                | "VOLUME"
                | "HEALTHCHECK"
                | "FROM"
        ) {
            instruction_hits += 1;
        }
    }
    instruction_hits >= 1
}

fn is_strict_toml(ctx: &SampleContext<'_>) -> bool {
    if !ctx.complete || !ctx.has_equals || ctx.lines.len() < 2 {
        return false;
    }
    // Require at least one TOML table header (`[pkg]` / `[[bin]]`) AND at least one
    // `key = value` line so plain `name = value` fragments or Markdown never qualify.
    let mut has_table_header = false;
    let mut assignments = 0usize;
    for line in &ctx.trimmed_lines {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if is_toml_table_header(line) {
            has_table_header = true;
            continue;
        }
        if let Some((key, val)) = line.split_once('=') {
            let key = key.trim();
            let val = val.trim();
            if !key.is_empty()
                && !val.is_empty()
                && key
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b'"'))
            {
                assignments += 1;
            }
        }
    }
    if !has_table_header || assignments == 0 {
        return false;
    }
    toml::from_str::<toml::Value>(ctx.trimmed).is_ok()
}

pub(super) fn is_toml_table_header(line: &str) -> bool {
    let trimmed = line.trim();
    let inner = if let Some(s) = trimmed
        .strip_prefix("[[")
        .and_then(|s| s.strip_suffix("]]"))
    {
        s.trim()
    } else if let Some(s) = trimmed.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
        s.trim()
    } else {
        return false;
    };
    !inner.is_empty()
        && inner
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b'"' | b' '))
}
