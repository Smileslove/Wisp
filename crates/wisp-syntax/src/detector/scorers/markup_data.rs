//! L2 scorers for markup, stylesheets, configuration, and structured data formats.

use super::super::context::{SampleContext, KW_CONST, KW_FUNCTION, KW_RETURN};
use super::super::rules::is_toml_table_header;

pub(super) fn score_json(ctx: &SampleContext<'_>) -> u8 {
    let bytes = ctx.trimmed.as_bytes();
    if bytes.len() < 5 || !matches!(bytes.first().copied(), Some(b'{') | Some(b'[')) {
        return 0;
    }
    if ctx.complete
        && matches!(bytes.last().copied(), Some(b'}') | Some(b']'))
        && serde_json::from_str::<serde_json::Value>(ctx.trimmed).is_ok()
    {
        return 98;
    }

    // Relaxed / JSON5 / JSONC / truncated JSON fallback:
    // Reject obvious code blocks (`{ fn ... }`, `{ const ... }`, `{ return ...; }`).
    if ctx.has_semicolon && (ctx.has_kw(KW_CONST | KW_FUNCTION | KW_RETURN)) {
        return 0;
    }

    let quoted_key_pairs = count_json_quoted_keys(ctx.trimmed);
    let closed_outer = (bytes.first() == Some(&b'{') && bytes.last() == Some(&b'}'))
        || (bytes.first() == Some(&b'[') && bytes.last() == Some(&b']'));

    if quoted_key_pairs >= 2 {
        return if closed_outer { 90 } else { 84 };
    }
    if quoted_key_pairs == 1 && closed_outer {
        return 84;
    }

    // Relaxed JSON array of quoted strings / numbers (e.g. `["a", "b",]`).
    if bytes.first() == Some(&b'[') && closed_outer {
        let quotes = ctx.trimmed.bytes().filter(|b| *b == b'"').count();
        let commas = ctx.trimmed.bytes().filter(|b| *b == b',').count();
        if quotes >= 4 && commas >= 1 {
            return 82;
        }
    }

    0
}

fn count_json_quoted_keys(input: &str) -> usize {
    let bytes = input.as_bytes();
    let mut i = 0usize;
    let mut pairs = 0usize;
    while i < bytes.len() {
        let quote = bytes[i];
        if quote == b'"' || quote == b'\'' {
            i += 1;
            let start = i;
            let mut closed = false;
            while i < bytes.len() {
                if bytes[i] == b'\\' {
                    i += 2;
                    continue;
                }
                if bytes[i] == quote {
                    closed = true;
                    break;
                }
                if bytes[i] == b'\n' {
                    break;
                }
                i += 1;
            }
            if closed && i > start {
                let mut j = i + 1;
                while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                    j += 1;
                }
                if j < bytes.len() && bytes[j] == b':' {
                    pairs += 1;
                    i = j + 1;
                    continue;
                }
            }
        }
        i += 1;
    }
    pairs
}

pub(super) fn score_html(ctx: &SampleContext<'_>) -> u8 {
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

pub(super) fn score_xml(ctx: &SampleContext<'_>) -> u8 {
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

pub(super) fn score_markdown(ctx: &SampleContext<'_>) -> u8 {
    let mut headings = 0usize;
    let mut fences = 0usize;
    let mut lists = 0usize;
    let mut ordered_lists = 0usize;
    let mut task_items = 0usize;
    let mut quotes = 0usize;
    let mut links = 0usize;
    let mut bold_lines = 0usize;
    let mut inline_code_lines = 0usize;
    let mut adjacent_tables = 0usize;
    let mut prev_had_pipe = false;
    let mut nonempty_lines = 0usize;

    for &line in &ctx.trimmed_lines {
        let trimmed = line.trim_end();
        if trimmed.is_empty() {
            prev_had_pipe = false;
            continue;
        }
        nonempty_lines += 1;
        if markdown_heading_prefix(trimmed).is_some() {
            headings += 1;
        }
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            fences += 1;
        }
        if is_markdown_bullet_item(trimmed) {
            lists += 1;
            if is_markdown_task_item(trimmed) {
                task_items += 1;
            }
        } else if is_markdown_ordered_item(trimmed) {
            ordered_lists += 1;
        }
        if trimmed.starts_with("> ") {
            quotes += 1;
        }
        if trimmed.contains("](") && trimmed.contains('[') {
            links += 1;
        }
        if has_markdown_bold(trimmed) {
            bold_lines += 1;
        }
        if !trimmed.starts_with("```") && has_markdown_inline_code(trimmed) {
            inline_code_lines += 1;
        }
        if prev_had_pipe && is_markdown_table_delimiter(trimmed) {
            adjacent_tables += 1;
            prev_had_pipe = false;
        } else {
            prev_had_pipe = trimmed.contains('|');
        }
    }

    let mut score = 0u8;
    if headings > 0 {
        score = score.saturating_add(55);
        if nonempty_lines > 1 {
            score = score.saturating_add(18);
        }
    }
    if fences >= 2 {
        score = score.saturating_add(80);
    } else if fences == 1 {
        score = score.saturating_add(45);
    }
    if adjacent_tables > 0 {
        score = score.saturating_add(75);
    }
    if task_items >= 2 {
        score = score.saturating_add(72);
    } else if task_items == 1 {
        score = score.saturating_add(40);
    }
    if lists >= 3 {
        score = score.saturating_add(80);
    } else {
        score = score.saturating_add((lists.min(2) * 14) as u8);
    }
    if ordered_lists >= 2 {
        score = score.saturating_add(28);
    }
    score = score.saturating_add((quotes.min(2) * 12) as u8);
    score = score.saturating_add((links.min(2) * 22) as u8);
    if bold_lines >= 2 {
        score = score.saturating_add(36);
    } else if bold_lines == 1 {
        score = score.saturating_add(18);
    }
    if inline_code_lines >= 2 {
        score = score.saturating_add(32);
    } else if inline_code_lines == 1 {
        score = score.saturating_add(16);
    }

    let feature_kinds = usize::from(headings > 0)
        + usize::from(fences > 0)
        + usize::from(lists > 0 || ordered_lists >= 2)
        + usize::from(quotes > 0)
        + usize::from(links > 0)
        + usize::from(bold_lines > 0)
        + usize::from(inline_code_lines > 0)
        + usize::from(adjacent_tables > 0);
    if feature_kinds >= 2 {
        score = score.saturating_add(16);
    }
    score.min(100)
}

fn is_markdown_ordered_item(trimmed: &str) -> bool {
    let digits = trimmed.bytes().take_while(u8::is_ascii_digit).count();
    if digits == 0 || digits > 3 {
        return false;
    }
    trimmed[digits..].starts_with(". ") && trimmed.len() > digits + 2
}

fn has_markdown_bold(line: &str) -> bool {
    let Some(start) = line.find("**") else {
        return false;
    };
    let rest = &line[start + 2..];
    if rest.starts_with(char::is_whitespace) || rest.starts_with('*') {
        return false;
    }
    rest.find("**").is_some_and(|end| end > 0)
}

fn has_markdown_inline_code(line: &str) -> bool {
    let Some(start) = line.find('`') else {
        return false;
    };
    let rest = &line[start + 1..];
    if rest.starts_with('`') {
        return false;
    }
    rest.find('`').is_some_and(|end| end > 0)
}

fn is_markdown_task_item(trimmed: &str) -> bool {
    let rest = trimmed
        .strip_prefix("- ")
        .or_else(|| trimmed.strip_prefix("* "))
        .or_else(|| trimmed.strip_prefix("+ "));
    rest.is_some_and(|after| {
        after.starts_with("[ ] ") || after.starts_with("[x] ") || after.starts_with("[X] ")
    })
}

fn is_markdown_table_delimiter(trimmed: &str) -> bool {
    if !trimmed.contains('|') || !trimmed.contains('-') {
        return false;
    }
    let has_lead = trimmed.starts_with('|');
    let has_trail = trimmed.ends_with('|');
    let inner = trimmed.strip_prefix('|').unwrap_or(trimmed);
    let inner = inner.strip_suffix('|').unwrap_or(inner);
    let mut cells = 0usize;
    for part in inner.split('|') {
        let tok = part.trim();
        let tok = tok.strip_prefix(':').unwrap_or(tok);
        let tok = tok.strip_suffix(':').unwrap_or(tok);
        if tok.is_empty() || !tok.bytes().all(|b| b == b'-') {
            return false;
        }
        cells += 1;
    }
    cells >= 2 || (cells == 1 && has_lead && has_trail)
}

pub(super) fn score_yaml(ctx: &SampleContext<'_>) -> u8 {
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

pub(super) fn score_toml_truncated(ctx: &SampleContext<'_>) -> u8 {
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

pub(super) fn score_ini(ctx: &SampleContext<'_>) -> u8 {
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

pub(super) fn score_graphql(ctx: &SampleContext<'_>) -> u8 {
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

pub(super) fn score_css(ctx: &SampleContext<'_>) -> u8 {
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

pub(super) fn score_scss_specific(ctx: &SampleContext<'_>) -> u8 {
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

fn markdown_heading_prefix(content: &str) -> Option<usize> {
    let hashes = content.bytes().take_while(|byte| *byte == b'#').count();
    (1..=6)
        .contains(&hashes)
        .then(|| content.as_bytes().get(hashes))
        .flatten()
        .filter(|byte| **byte == b' ')
        .map(|_| hashes)
}

fn is_markdown_bullet_item(content: &str) -> bool {
    ["- ", "* ", "+ "]
        .iter()
        .any(|prefix| content.starts_with(prefix))
}
