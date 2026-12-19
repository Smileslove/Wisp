//! Pure-domain JSON Workbench engine: validation, tolerant repair, formatting,
//! key sorting, escape/unescape & deep nested JSON expansion, JSONPath queries,
//! and typed model code generation (TypeScript, Rust, Go, Java, Python).

use std::collections::{BTreeMap, HashSet};

use serde_json::{Map, Value};

/// Primary mode of the JSON workbench.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum JsonToolMode {
    /// Validate, format, minify, sort keys, and optionally repair relaxed JSON.
    #[default]
    Format,
    /// Escape to JSON string literal, unescape, or deeply expand nested JSON strings.
    Escape,
    /// Evaluate JSONPath queries against the parsed document.
    Query,
    /// Infer and generate typed data structures for a target language.
    Codegen,
}

/// Indentation / layout style in `JsonToolMode::Format`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum JsonFormatStyle {
    #[default]
    Pretty2,
    Pretty4,
    PrettyTab,
    Compact,
}

/// Operation in `JsonToolMode::Escape`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum JsonEscapeOp {
    #[default]
    DeepUnescape,
    Unescape,
    Escape,
}

/// Target language for `JsonToolMode::Codegen`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum JsonCodegenLang {
    #[default]
    TypeScript,
    Rust,
    Go,
    Java,
    Python,
}

/// Structural metadata computed for a parsed JSON document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JsonStats {
    pub root_type: &'static str,
    pub key_count: usize,
    pub element_count: usize,
    pub max_depth: usize,
    pub byte_len: usize,
}

/// Configuration for running the JSON workbench pipeline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JsonToolOptions {
    pub mode: JsonToolMode,
    pub format_style: JsonFormatStyle,
    pub sort_keys: bool,
    pub tolerant_repair: bool,
    pub escape_op: JsonEscapeOp,
    pub query: String,
    pub codegen_lang: JsonCodegenLang,
    pub root_name: String,
}

impl Default for JsonToolOptions {
    fn default() -> Self {
        Self {
            mode: JsonToolMode::Format,
            format_style: JsonFormatStyle::Pretty2,
            sort_keys: false,
            tolerant_repair: false,
            escape_op: JsonEscapeOp::DeepUnescape,
            query: "$.items[*].name".to_owned(),
            codegen_lang: JsonCodegenLang::TypeScript,
            root_name: "Root".to_owned(),
        }
    }
}

/// Evaluated output of the JSON workbench.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct JsonToolResult {
    pub output: String,
    pub error: Option<String>,
    pub stats: Option<JsonStats>,
    pub summary: String,
    pub match_count: Option<usize>,
}

/// Sample JSON payload demonstrating nested escaped JSON, arrays, and types.
pub const SAMPLE_JSON: &str = r#"{
  "service": "wisp-api",
  "version": 2,
  "active": true,
  "meta": {
    "region": "ap-east-1",
    "payload": "{\"trace_id\":\"tr-9042\",\"retries\":3,\"ok\":true}"
  },
  "items": [
    { "id": 101, "name": "alpha", "price": 19.5, "tags": ["fast", "rust"] },
    { "id": 102, "name": "beta", "price": 42.0, "tags": ["native"], "note": "featured" }
  ]
}"#;

/// Run the JSON workbench pipeline over `input` with the given `options`.
pub fn evaluate(input: &str, options: &JsonToolOptions) -> JsonToolResult {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return JsonToolResult {
            output: String::new(),
            error: None,
            stats: None,
            summary: "等待输入 JSON".to_owned(),
            match_count: None,
        };
    }

    match options.mode {
        JsonToolMode::Format => evaluate_format(trimmed, options),
        JsonToolMode::Escape => evaluate_escape(trimmed, options),
        JsonToolMode::Query => evaluate_query(trimmed, options),
        JsonToolMode::Codegen => evaluate_codegen(trimmed, options),
    }
}

fn parse_input(input: &str, tolerant: bool) -> Result<(Value, bool), String> {
    match serde_json::from_str::<Value>(input) {
        Ok(value) => Ok((value, false)),
        Err(err) => {
            if tolerant {
                let repaired = repair_json(input);
                match serde_json::from_str::<Value>(&repaired) {
                    Ok(value) => return Ok((value, true)),
                    Err(repair_err) => {
                        return Err(format!(
                            "第 {} 行 第 {} 列：{}（宽容修复后仍无法解析）",
                            repair_err.line(),
                            repair_err.column(),
                            repair_err
                        ));
                    }
                }
            }
            Err(format!(
                "第 {} 行 第 {} 列：{}（可开启「宽容修复」尝试自动修正）",
                err.line(),
                err.column(),
                err
            ))
        }
    }
}

fn evaluate_format(input: &str, options: &JsonToolOptions) -> JsonToolResult {
    let (mut value, repaired) = match parse_input(input, options.tolerant_repair) {
        Ok(parsed) => parsed,
        Err(err) => {
            return JsonToolResult {
                output: String::new(),
                error: Some(err.clone()),
                stats: None,
                summary: err,
                match_count: None,
            };
        }
    };
    if options.sort_keys {
        sort_value_keys(&mut value);
    }
    let output = format_value(&value, options.format_style);
    let stats = compute_stats(&value, output.len());
    let summary = format_stats_summary(&stats, repaired);
    JsonToolResult {
        output,
        error: None,
        stats: Some(stats),
        summary,
        match_count: None,
    }
}

fn evaluate_escape(input: &str, options: &JsonToolOptions) -> JsonToolResult {
    match options.escape_op {
        JsonEscapeOp::Escape => {
            let escaped = serde_json::to_string(input).unwrap_or_default();
            let summary = format!("已转义为字符串 · {} 字节", escaped.len());
            JsonToolResult {
                output: escaped,
                error: None,
                stats: None,
                summary,
                match_count: None,
            }
        }
        JsonEscapeOp::Unescape => match unescape_string_literal(input) {
            Ok(unescaped) => {
                if let Ok(mut value) = serde_json::from_str::<Value>(&unescaped) {
                    if options.sort_keys {
                        sort_value_keys(&mut value);
                    }
                    let output = format_value(&value, options.format_style);
                    let stats = compute_stats(&value, output.len());
                    let summary =
                        format!("已反转义并格式化 · {}", format_stats_summary(&stats, false));
                    JsonToolResult {
                        output,
                        error: None,
                        stats: Some(stats),
                        summary,
                        match_count: None,
                    }
                } else {
                    let summary = format!("已反转义 · {} 字节", unescaped.len());
                    JsonToolResult {
                        output: unescaped,
                        error: None,
                        stats: None,
                        summary,
                        match_count: None,
                    }
                }
            }
            Err(err) => JsonToolResult {
                output: String::new(),
                error: Some(err.clone()),
                stats: None,
                summary: err,
                match_count: None,
            },
        },
        JsonEscapeOp::DeepUnescape => {
            let initial = match parse_input(input, options.tolerant_repair) {
                Ok((value, _)) => Ok(value),
                Err(first_err) => match unescape_string_literal(input) {
                    Ok(unescaped) => parse_input(&unescaped, options.tolerant_repair)
                        .map(|(value, _)| value)
                        .map_err(|_| first_err),
                    Err(_) => Err(first_err),
                },
            };
            match initial {
                Ok(mut value) => {
                    let expanded = deep_expand_nested_json(&mut value, 0, options.tolerant_repair);
                    if options.sort_keys {
                        sort_value_keys(&mut value);
                    }
                    let output = format_value(&value, options.format_style);
                    let stats = compute_stats(&value, output.len());
                    let summary = format!(
                        "深度展开 {expanded} 处嵌套 JSON · {}",
                        format_stats_summary(&stats, false)
                    );
                    JsonToolResult {
                        output,
                        error: None,
                        stats: Some(stats),
                        summary,
                        match_count: None,
                    }
                }
                Err(err) => JsonToolResult {
                    output: String::new(),
                    error: Some(err.clone()),
                    stats: None,
                    summary: err,
                    match_count: None,
                },
            }
        }
    }
}

fn evaluate_query(input: &str, options: &JsonToolOptions) -> JsonToolResult {
    let (value, _) = match parse_input(input, options.tolerant_repair) {
        Ok(parsed) => parsed,
        Err(err) => {
            return JsonToolResult {
                output: String::new(),
                error: Some(err.clone()),
                stats: None,
                summary: err,
                match_count: None,
            };
        }
    };
    let stats = compute_stats(&value, input.len());
    let query = options.query.trim();
    if query.is_empty() {
        let output = format_value(&value, options.format_style);
        return JsonToolResult {
            output,
            error: None,
            stats: Some(stats),
            summary: "输入 JSONPath（如 $.items[*].name 或 $..id）".to_owned(),
            match_count: None,
        };
    }
    match eval_jsonpath(&value, query) {
        Ok(matches) => {
            let count = matches.len();
            let projected = match count {
                0 => Value::Array(Vec::new()),
                1 => matches[0].clone(),
                _ => Value::Array(matches.into_iter().cloned().collect()),
            };
            let output = format_value(&projected, options.format_style);
            JsonToolResult {
                output,
                error: None,
                stats: Some(stats),
                summary: format!("JSONPath 匹配 {count} 项"),
                match_count: Some(count),
            }
        }
        Err(err) => JsonToolResult {
            output: String::new(),
            error: Some(err.clone()),
            stats: Some(stats),
            summary: err,
            match_count: None,
        },
    }
}

fn evaluate_codegen(input: &str, options: &JsonToolOptions) -> JsonToolResult {
    let (value, _) = match parse_input(input, options.tolerant_repair) {
        Ok(parsed) => parsed,
        Err(err) => {
            return JsonToolResult {
                output: String::new(),
                error: Some(err.clone()),
                stats: None,
                summary: err,
                match_count: None,
            };
        }
    };
    let stats = compute_stats(&value, input.len());
    let root_name = if options.root_name.trim().is_empty() {
        "Root"
    } else {
        options.root_name.trim()
    };
    let output = generate_types(&value, options.codegen_lang, root_name);
    let lang_label = match options.codegen_lang {
        JsonCodegenLang::TypeScript => "TypeScript",
        JsonCodegenLang::Rust => "Rust",
        JsonCodegenLang::Go => "Go",
        JsonCodegenLang::Java => "Java",
        JsonCodegenLang::Python => "Python",
    };
    let summary = format!(
        "已生成 {lang_label} 类型定义 · {} 行",
        output.lines().count()
    );
    JsonToolResult {
        output,
        error: None,
        stats: Some(stats),
        summary,
        match_count: None,
    }
}

/// Format a `serde_json::Value` according to `JsonFormatStyle`.
pub fn format_value(value: &Value, style: JsonFormatStyle) -> String {
    match style {
        JsonFormatStyle::Compact => serde_json::to_string(value).unwrap_or_default(),
        JsonFormatStyle::Pretty2 => serde_json::to_string_pretty(value).unwrap_or_default(),
        JsonFormatStyle::Pretty4 => serialize_with_indent(value, "    "),
        JsonFormatStyle::PrettyTab => serialize_with_indent(value, "\t"),
    }
}

fn serialize_with_indent(value: &Value, indent: &str) -> String {
    let mut out = String::new();
    write_pretty(value, indent, 0, &mut out);
    out
}

fn write_pretty(value: &Value, indent: &str, depth: usize, out: &mut String) {
    match value {
        Value::Array(items) => {
            if items.is_empty() {
                out.push_str("[]");
                return;
            }
            out.push_str("[\n");
            for (idx, item) in items.iter().enumerate() {
                for _ in 0..=depth {
                    out.push_str(indent);
                }
                write_pretty(item, indent, depth + 1, out);
                if idx + 1 < items.len() {
                    out.push(',');
                }
                out.push('\n');
            }
            for _ in 0..depth {
                out.push_str(indent);
            }
            out.push(']');
        }
        Value::Object(map) => {
            if map.is_empty() {
                out.push_str("{}");
                return;
            }
            out.push_str("{\n");
            let len = map.len();
            for (idx, (k, v)) in map.iter().enumerate() {
                for _ in 0..=depth {
                    out.push_str(indent);
                }
                out.push_str(&serde_json::to_string(k).unwrap_or_default());
                out.push_str(": ");
                write_pretty(v, indent, depth + 1, out);
                if idx + 1 < len {
                    out.push(',');
                }
                out.push('\n');
            }
            for _ in 0..depth {
                out.push_str(indent);
            }
            out.push('}');
        }
        _ => out.push_str(&serde_json::to_string(value).unwrap_or_default()),
    }
}

/// Recursively sort all object keys alphabetically.
pub fn sort_value_keys(value: &mut Value) {
    match value {
        Value::Object(map) => {
            let mut entries: Vec<(String, Value)> = std::mem::take(map).into_iter().collect();
            entries.sort_by(|(a, _), (b, _)| a.cmp(b));
            let mut sorted = Map::with_capacity(entries.len());
            for (k, mut v) in entries {
                sort_value_keys(&mut v);
                sorted.insert(k, v);
            }
            *map = sorted;
        }
        Value::Array(items) => {
            for item in items {
                sort_value_keys(item);
            }
        }
        _ => {}
    }
}

/// Compute structural metadata for a parsed JSON value.
pub fn compute_stats(value: &Value, byte_len: usize) -> JsonStats {
    let root_type = match value {
        Value::Null => "Null",
        Value::Bool(_) => "Boolean",
        Value::Number(_) => "Number",
        Value::String(_) => "String",
        Value::Array(_) => "Array",
        Value::Object(_) => "Object",
    };
    let mut key_count = 0usize;
    let mut element_count = 0usize;
    let max_depth = walk_stats(value, 1, &mut key_count, &mut element_count);
    JsonStats {
        root_type,
        key_count,
        element_count,
        max_depth,
        byte_len,
    }
}

fn walk_stats(value: &Value, depth: usize, keys: &mut usize, elements: &mut usize) -> usize {
    match value {
        Value::Object(map) => {
            *keys += map.len();
            map.values()
                .map(|v| walk_stats(v, depth + 1, keys, elements))
                .max()
                .unwrap_or(depth)
        }
        Value::Array(arr) => {
            *elements += arr.len();
            arr.iter()
                .map(|v| walk_stats(v, depth + 1, keys, elements))
                .max()
                .unwrap_or(depth)
        }
        _ => depth,
    }
}

fn format_stats_summary(stats: &JsonStats, repaired: bool) -> String {
    let prefix = if repaired { "已宽容修复 · " } else { "" };
    format!(
        "{prefix}{} · {} 键 · {} 项 · 深度 {} · {} B",
        stats.root_type, stats.key_count, stats.element_count, stats.max_depth, stats.byte_len
    )
}

fn unescape_string_literal(input: &str) -> Result<String, String> {
    let trimmed = input.trim();
    if trimmed.starts_with('"') && trimmed.ends_with('"') && trimmed.len() >= 2 {
        if let Ok(decoded) = serde_json::from_str::<String>(trimmed) {
            return Ok(decoded);
        }
    }
    let wrapped = format!("\"{trimmed}\"");
    serde_json::from_str::<String>(&wrapped).map_err(|err| format!("反转义失败：{err}"))
}

fn deep_expand_nested_json(value: &mut Value, depth: usize, tolerant: bool) -> usize {
    const MAX_EXPAND_DEPTH: usize = 16;
    if depth >= MAX_EXPAND_DEPTH {
        return 0;
    }
    match value {
        Value::String(s) => {
            let trimmed = s.trim();
            let try_parse = |candidate: &str| -> Option<Value> {
                let ct = candidate.trim();
                if !((ct.starts_with('{') && ct.ends_with('}'))
                    || (ct.starts_with('[') && ct.ends_with(']')))
                {
                    return None;
                }
                serde_json::from_str::<Value>(ct).ok().or_else(|| {
                    tolerant
                        .then(|| repair_json(ct))
                        .and_then(|r| serde_json::from_str(&r).ok())
                })
            };
            let parsed = try_parse(trimmed).or_else(|| {
                (trimmed.starts_with("\\\"") || trimmed.contains("\\\""))
                    .then(|| unescape_string_literal(trimmed).ok())
                    .flatten()
                    .and_then(|u| try_parse(&u))
            });
            if let Some(mut inner) = parsed {
                let nested = deep_expand_nested_json(&mut inner, depth + 1, tolerant);
                *value = inner;
                1 + nested
            } else {
                0
            }
        }
        Value::Array(items) => items
            .iter_mut()
            .map(|item| deep_expand_nested_json(item, depth + 1, tolerant))
            .sum(),
        Value::Object(map) => map
            .values_mut()
            .map(|v| deep_expand_nested_json(v, depth + 1, tolerant))
            .sum(),
        _ => 0,
    }
}

/// Relaxed JSON repair: strips `//` and `/* */` comments, converts single-quoted
/// strings to double-quoted, quotes unquoted object keys, converts Python
/// `True`/`False`/`None`, and removes trailing commas before `}` / `]`.
pub fn repair_json(input: &str) -> String {
    let chars: Vec<char> = input.chars().collect();
    let len = chars.len();
    let mut out = String::with_capacity(input.len() + 16);
    let mut i = 0;

    while i < len {
        let c = chars[i];
        // Line comment
        if c == '/' && i + 1 < len && chars[i + 1] == '/' {
            i += 2;
            while i < len && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }
        // Block comment
        if c == '/' && i + 1 < len && chars[i + 1] == '*' {
            i += 2;
            while i + 1 < len && !(chars[i] == '*' && chars[i + 1] == '/') {
                i += 1;
            }
            i = (i + 2).min(len);
            continue;
        }
        // Double-quoted string: copy verbatim
        if c == '"' {
            out.push('"');
            i += 1;
            while i < len {
                let sc = chars[i];
                out.push(sc);
                i += 1;
                if sc == '\\' && i < len {
                    out.push(chars[i]);
                    i += 1;
                } else if sc == '"' {
                    break;
                }
            }
            continue;
        }
        // Single-quoted string -> double-quoted string
        if c == '\'' {
            out.push('"');
            i += 1;
            while i < len {
                let sc = chars[i];
                i += 1;
                if sc == '\\' && i < len {
                    let next = chars[i];
                    i += 1;
                    if next == '\'' {
                        out.push('\'');
                    } else {
                        out.push('\\');
                        out.push(next);
                    }
                } else if sc == '"' {
                    out.push('\\');
                    out.push('"');
                } else if sc == '\'' {
                    break;
                } else {
                    out.push(sc);
                }
            }
            out.push('"');
            continue;
        }
        // Trailing comma before } or ]
        if c == ',' {
            let mut look = i + 1;
            while look < len {
                let lc = chars[look];
                if lc.is_whitespace() {
                    look += 1;
                } else if lc == '/' && look + 1 < len && chars[look + 1] == '/' {
                    look += 2;
                    while look < len && chars[look] != '\n' {
                        look += 1;
                    }
                } else if lc == '/' && look + 1 < len && chars[look + 1] == '*' {
                    look += 2;
                    while look + 1 < len && !(chars[look] == '*' && chars[look + 1] == '/') {
                        look += 1;
                    }
                    look = (look + 2).min(len);
                } else {
                    break;
                }
            }
            if look < len && (chars[look] == '}' || chars[look] == ']') {
                i += 1;
                continue;
            }
            out.push(',');
            i += 1;
            continue;
        }
        // Identifier: unquoted object key or Python boolean/None
        if c.is_ascii_alphabetic() || c == '_' || c == '$' {
            let start = i;
            i += 1;
            while i < len
                && (chars[i].is_ascii_alphanumeric() || chars[i] == '_' || chars[i] == '$')
            {
                i += 1;
            }
            let ident: String = chars[start..i].iter().collect();
            let mut look = i;
            while look < len && chars[look].is_whitespace() {
                look += 1;
            }
            if look < len && chars[look] == ':' {
                out.push('"');
                out.push_str(&ident);
                out.push('"');
            } else {
                match ident.as_str() {
                    "True" => out.push_str("true"),
                    "False" => out.push_str("false"),
                    "None" => out.push_str("null"),
                    _ => out.push_str(&ident),
                }
            }
            continue;
        }
        out.push(c);
        i += 1;
    }

    out
}

// ---------------------------------------------------------------------------
// JSONPath Query Engine
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
enum PathSegment {
    Child(String),
    Wildcard,
    Recursive(Option<String>),
    Index(isize),
    MultiIndex(Vec<isize>),
    Slice {
        start: Option<isize>,
        end: Option<isize>,
    },
    Filter(FilterExpr),
}

#[derive(Debug, Clone)]
enum FilterExpr {
    Exists(Vec<String>),
    Compare {
        path: Vec<String>,
        op: FilterOp,
        rhs: FilterLiteral,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FilterOp {
    Eq,
    Ne,
    Gt,
    Ge,
    Lt,
    Le,
}

#[derive(Debug, Clone)]
enum FilterLiteral {
    String(String),
    Number(f64),
    Bool(bool),
    Null,
}

const MAX_JSONPATH_NODES: usize = 50_000;

/// Evaluate a JSONPath expression against `root`.
pub fn eval_jsonpath<'a>(root: &'a Value, expr: &str) -> Result<Vec<&'a Value>, String> {
    let segments = parse_jsonpath(expr)?;
    let mut current = vec![root];
    for seg in segments {
        let mut next = Vec::new();
        for node in current {
            apply_segment(node, &seg, &mut next);
            if next.len() > MAX_JSONPATH_NODES {
                return Err(format!(
                    "JSONPath 匹配节点数超过上限（{MAX_JSONPATH_NODES}），请收窄查询条件"
                ));
            }
        }
        current = next;
    }
    Ok(current)
}

fn apply_segment<'a>(node: &'a Value, seg: &PathSegment, out: &mut Vec<&'a Value>) {
    match seg {
        PathSegment::Child(key) => {
            if let Value::Object(map) = node {
                if let Some(v) = map.get(key) {
                    out.push(v);
                }
            }
        }
        PathSegment::Wildcard => match node {
            Value::Object(map) => out.extend(map.values()),
            Value::Array(arr) => out.extend(arr.iter()),
            _ => {}
        },
        PathSegment::Recursive(key) => {
            collect_recursive(node, key.as_deref(), out);
        }
        PathSegment::Index(idx) => {
            if let Value::Array(arr) = node {
                if let Some(pos) = resolve_index(*idx, arr.len()) {
                    out.push(&arr[pos]);
                }
            }
        }
        PathSegment::MultiIndex(indices) => {
            if let Value::Array(arr) = node {
                for &idx in indices {
                    if let Some(pos) = resolve_index(idx, arr.len()) {
                        out.push(&arr[pos]);
                    }
                }
            }
        }
        PathSegment::Slice { start, end } => {
            if let Value::Array(arr) = node {
                let len = arr.len() as isize;
                let s = start
                    .map(|v| if v < 0 { (len + v).max(0) } else { v.min(len) })
                    .unwrap_or(0) as usize;
                let e = end
                    .map(|v| if v < 0 { (len + v).max(0) } else { v.min(len) })
                    .unwrap_or(len) as usize;
                if s < e {
                    out.extend(&arr[s..e]);
                }
            }
        }
        PathSegment::Filter(expr) => {
            if let Value::Array(arr) = node {
                for item in arr {
                    if eval_filter(item, expr) {
                        out.push(item);
                    }
                }
            } else if let Value::Object(map) = node {
                for item in map.values() {
                    if eval_filter(item, expr) {
                        out.push(item);
                    }
                }
            }
        }
    }
}

fn collect_recursive<'a>(node: &'a Value, key: Option<&str>, out: &mut Vec<&'a Value>) {
    match node {
        Value::Object(map) => {
            if let Some(target) = key {
                if let Some(v) = map.get(target) {
                    out.push(v);
                }
            } else {
                out.extend(map.values());
            }
            for v in map.values() {
                collect_recursive(v, key, out);
            }
        }
        Value::Array(arr) => {
            if key.is_none() {
                out.extend(arr.iter());
            }
            for item in arr {
                collect_recursive(item, key, out);
            }
        }
        _ => {}
    }
}

fn resolve_index(idx: isize, len: usize) -> Option<usize> {
    let resolved = if idx < 0 { len as isize + idx } else { idx };
    if resolved >= 0 && (resolved as usize) < len {
        Some(resolved as usize)
    } else {
        None
    }
}

fn eval_filter(item: &Value, expr: &FilterExpr) -> bool {
    match expr {
        FilterExpr::Exists(path) => resolve_rel_path(item, path)
            .is_some_and(|v| !matches!(v, Value::Null | Value::Bool(false))),
        FilterExpr::Compare { path, op, rhs } => {
            let Some(lhs) = resolve_rel_path(item, path) else {
                return false;
            };
            compare_value(lhs, *op, rhs)
        }
    }
}

fn resolve_rel_path<'a>(mut node: &'a Value, path: &[String]) -> Option<&'a Value> {
    for part in path {
        node = node.as_object()?.get(part)?;
    }
    Some(node)
}

fn compare_value(lhs: &Value, op: FilterOp, rhs: &FilterLiteral) -> bool {
    match (lhs, rhs) {
        (Value::Number(n), FilterLiteral::Number(r)) => {
            let Some(l) = n.as_f64() else {
                return false;
            };
            match op {
                FilterOp::Eq => (l - r).abs() < f64::EPSILON,
                FilterOp::Ne => (l - r).abs() >= f64::EPSILON,
                FilterOp::Gt => l > *r,
                FilterOp::Ge => l >= *r,
                FilterOp::Lt => l < *r,
                FilterOp::Le => l <= *r,
            }
        }
        (Value::String(l), FilterLiteral::String(r)) => match op {
            FilterOp::Eq => l == r,
            FilterOp::Ne => l != r,
            FilterOp::Gt => l.as_str() > r.as_str(),
            FilterOp::Ge => l.as_str() >= r.as_str(),
            FilterOp::Lt => l.as_str() < r.as_str(),
            FilterOp::Le => l.as_str() <= r.as_str(),
        },
        (Value::Bool(l), FilterLiteral::Bool(r)) => match op {
            FilterOp::Eq => l == r,
            FilterOp::Ne => l != r,
            _ => false,
        },
        (Value::Null, FilterLiteral::Null) => matches!(op, FilterOp::Eq),
        (_, FilterLiteral::Null) => matches!(op, FilterOp::Ne),
        _ => matches!(op, FilterOp::Ne),
    }
}

fn parse_jsonpath(expr: &str) -> Result<Vec<PathSegment>, String> {
    let trimmed = expr.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    let normalized = if trimmed.starts_with('$') {
        trimmed.to_owned()
    } else if trimmed.starts_with('.') || trimmed.starts_with('[') {
        format!("${trimmed}")
    } else {
        format!("$.{trimmed}")
    };

    let chars: Vec<char> = normalized.chars().collect();
    let len = chars.len();
    let mut i = 1; // skip '$'
    let mut segments = Vec::new();

    while i < len {
        match chars[i] {
            '.' => {
                if i + 1 < len && chars[i + 1] == '.' {
                    i += 2;
                    if i < len && chars[i] == '*' {
                        i += 1;
                        segments.push(PathSegment::Recursive(None));
                    } else {
                        let key = parse_ident(&chars, &mut i)?;
                        segments.push(PathSegment::Recursive(Some(key)));
                    }
                } else {
                    i += 1;
                    if i < len && chars[i] == '*' {
                        i += 1;
                        segments.push(PathSegment::Wildcard);
                    } else {
                        let key = parse_ident(&chars, &mut i)?;
                        segments.push(PathSegment::Child(key));
                    }
                }
            }
            '[' => {
                i += 1;
                skip_ws(&chars, &mut i);
                if i >= len {
                    return Err("JSONPath 语法错误：缺少闭合的 `]`".to_owned());
                }
                if chars[i] == '*' {
                    i += 1;
                    skip_ws(&chars, &mut i);
                    expect_char(&chars, &mut i, ']')?;
                    segments.push(PathSegment::Wildcard);
                } else if chars[i] == '\'' || chars[i] == '"' {
                    let key = parse_quoted(&chars, &mut i)?;
                    skip_ws(&chars, &mut i);
                    expect_char(&chars, &mut i, ']')?;
                    segments.push(PathSegment::Child(key));
                } else if chars[i] == '?' {
                    i += 1;
                    let filter = parse_filter(&chars, &mut i)?;
                    skip_ws(&chars, &mut i);
                    expect_char(&chars, &mut i, ']')?;
                    segments.push(PathSegment::Filter(filter));
                } else {
                    let start = i;
                    while i < len && chars[i] != ']' {
                        i += 1;
                    }
                    if i >= len {
                        return Err("JSONPath 语法错误：缺少闭合的 `]`".to_owned());
                    }
                    let inner: String = chars[start..i].iter().collect();
                    i += 1; // consume ']'
                    segments.push(parse_bracket_index(inner.trim())?);
                }
            }
            other => {
                return Err(format!("JSONPath 语法错误：意外字符 `{other}`"));
            }
        }
    }

    Ok(segments)
}

fn parse_ident(chars: &[char], i: &mut usize) -> Result<String, String> {
    let start = *i;
    while *i < chars.len() && !matches!(chars[*i], '.' | '[' | ']' | ' ' | '\t') {
        *i += 1;
    }
    if *i == start {
        return Err("JSONPath 语法错误：`.` 后面缺少属性名".to_owned());
    }
    Ok(chars[start..*i].iter().collect())
}

fn parse_quoted(chars: &[char], i: &mut usize) -> Result<String, String> {
    let quote = chars[*i];
    *i += 1;
    let mut s = String::new();
    while *i < chars.len() {
        let c = chars[*i];
        *i += 1;
        if c == '\\' && *i < chars.len() {
            s.push(chars[*i]);
            *i += 1;
        } else if c == quote {
            return Ok(s);
        } else {
            s.push(c);
        }
    }
    Err("JSONPath 语法错误：字符串未闭合".to_owned())
}

fn parse_bracket_index(inner: &str) -> Result<PathSegment, String> {
    if inner.contains(':') {
        let parts: Vec<&str> = inner.split(':').collect();
        if parts.len() != 2 {
            return Err(format!("JSONPath 切片语法错误：`[{inner}]`"));
        }
        let start = if parts[0].trim().is_empty() {
            None
        } else {
            Some(
                parts[0]
                    .trim()
                    .parse::<isize>()
                    .map_err(|_| format!("JSONPath 切片起始索引无效：`{}`", parts[0]))?,
            )
        };
        let end = if parts[1].trim().is_empty() {
            None
        } else {
            Some(
                parts[1]
                    .trim()
                    .parse::<isize>()
                    .map_err(|_| format!("JSONPath 切片结束索引无效：`{}`", parts[1]))?,
            )
        };
        Ok(PathSegment::Slice { start, end })
    } else if inner.contains(',') {
        let mut indices = Vec::new();
        for part in inner.split(',') {
            let idx = part
                .trim()
                .parse::<isize>()
                .map_err(|_| format!("JSONPath 索引无效：`{part}`"))?;
            indices.push(idx);
        }
        Ok(PathSegment::MultiIndex(indices))
    } else {
        let idx = inner
            .parse::<isize>()
            .map_err(|_| format!("JSONPath 索引无效：`{inner}`"))?;
        Ok(PathSegment::Index(idx))
    }
}

fn parse_filter(chars: &[char], i: &mut usize) -> Result<FilterExpr, String> {
    skip_ws(chars, i);
    let has_paren = *i < chars.len() && chars[*i] == '(';
    if has_paren {
        *i += 1;
    }
    skip_ws(chars, i);
    expect_char(chars, i, '@')?;
    let mut path = Vec::new();
    while *i < chars.len() && chars[*i] == '.' {
        *i += 1;
        let start = *i;
        while *i < chars.len()
            && (chars[*i].is_alphanumeric() || chars[*i] == '_' || chars[*i] == '-')
        {
            *i += 1;
        }
        if *i == start {
            return Err("JSONPath 过滤表达式缺少字段名".to_owned());
        }
        path.push(chars[start..*i].iter().collect());
    }
    skip_ws(chars, i);

    let op = if *i + 1 < chars.len() && chars[*i] == '=' && chars[*i + 1] == '=' {
        *i += 2;
        Some(FilterOp::Eq)
    } else if *i + 1 < chars.len() && chars[*i] == '!' && chars[*i + 1] == '=' {
        *i += 2;
        Some(FilterOp::Ne)
    } else if *i + 1 < chars.len() && chars[*i] == '>' && chars[*i + 1] == '=' {
        *i += 2;
        Some(FilterOp::Ge)
    } else if *i + 1 < chars.len() && chars[*i] == '<' && chars[*i + 1] == '=' {
        *i += 2;
        Some(FilterOp::Le)
    } else if *i < chars.len() && chars[*i] == '>' {
        *i += 1;
        Some(FilterOp::Gt)
    } else if *i < chars.len() && chars[*i] == '<' {
        *i += 1;
        Some(FilterOp::Lt)
    } else {
        None
    };

    let expr = if let Some(op) = op {
        skip_ws(chars, i);
        let rhs = if *i < chars.len() && (chars[*i] == '"' || chars[*i] == '\'') {
            FilterLiteral::String(parse_quoted(chars, i)?)
        } else {
            let start = *i;
            while *i < chars.len() && !matches!(chars[*i], ')' | ']' | ' ' | '\t') {
                *i += 1;
            }
            let raw: String = chars[start..*i].iter().collect();
            match raw.as_str() {
                "true" => FilterLiteral::Bool(true),
                "false" => FilterLiteral::Bool(false),
                "null" => FilterLiteral::Null,
                _ => FilterLiteral::Number(
                    raw.parse::<f64>()
                        .map_err(|_| format!("JSONPath 过滤比较值无效：`{raw}`"))?,
                ),
            }
        };
        FilterExpr::Compare { path, op, rhs }
    } else {
        FilterExpr::Exists(path)
    };

    skip_ws(chars, i);
    if has_paren {
        expect_char(chars, i, ')')?;
    }
    Ok(expr)
}

fn skip_ws(chars: &[char], i: &mut usize) {
    while *i < chars.len() && chars[*i].is_whitespace() {
        *i += 1;
    }
}

fn expect_char(chars: &[char], i: &mut usize, expected: char) -> Result<(), String> {
    if *i < chars.len() && chars[*i] == expected {
        *i += 1;
        Ok(())
    } else {
        Err(format!("JSONPath 语法错误：期望 `{expected}`"))
    }
}

// ---------------------------------------------------------------------------
// Typed Model Code Generator (TS / Rust / Go / Java / Python)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
enum InferredType {
    Null,
    Bool,
    Int,
    Float,
    String,
    Array(Box<InferredType>),
    Object(BTreeMap<String, FieldSpec>),
    Any,
}

#[derive(Debug, Clone)]
struct FieldSpec {
    ty: InferredType,
    optional: bool,
}

fn infer_type(value: &Value) -> InferredType {
    match value {
        Value::Null => InferredType::Null,
        Value::Bool(_) => InferredType::Bool,
        Value::Number(n) => {
            if n.is_i64() || n.is_u64() {
                InferredType::Int
            } else {
                InferredType::Float
            }
        }
        Value::String(_) => InferredType::String,
        Value::Array(items) => {
            let mut merged: Option<InferredType> = None;
            for item in items {
                let item_ty = infer_type(item);
                merged = Some(match merged {
                    None => item_ty,
                    Some(prev) => merge_types(prev, item_ty),
                });
            }
            InferredType::Array(Box::new(merged.unwrap_or(InferredType::Any)))
        }
        Value::Object(map) => {
            let mut fields = BTreeMap::new();
            for (k, v) in map {
                let ty = infer_type(v);
                let optional = matches!(ty, InferredType::Null);
                fields.insert(k.clone(), FieldSpec { ty, optional });
            }
            InferredType::Object(fields)
        }
    }
}

fn merge_types(a: InferredType, b: InferredType) -> InferredType {
    use InferredType::*;
    match (a, b) {
        (Null, other) | (other, Null) => other,
        (Bool, Bool) => Bool,
        (Int, Int) => Int,
        (Int, Float) | (Float, Int) | (Float, Float) => Float,
        (String, String) => String,
        (Array(x), Array(y)) => Array(Box::new(merge_types(*x, *y))),
        (Object(mut left), Object(right)) => {
            for (k, spec) in &mut left {
                if !right.contains_key(k) {
                    spec.optional = true;
                }
            }
            for (k, r_spec) in right {
                if let Some(l_spec) = left.get_mut(&k) {
                    let optional = l_spec.optional
                        || r_spec.optional
                        || matches!(l_spec.ty, Null)
                        || matches!(r_spec.ty, Null);
                    let merged = merge_types(l_spec.ty.clone(), r_spec.ty);
                    l_spec.ty = merged;
                    l_spec.optional = optional;
                } else {
                    left.insert(
                        k,
                        FieldSpec {
                            ty: r_spec.ty,
                            optional: true,
                        },
                    );
                }
            }
            Object(left)
        }
        _ => Any,
    }
}

/// Generate typed model definitions for `value` in `lang`.
pub fn generate_types(value: &Value, lang: JsonCodegenLang, root_name: &str) -> String {
    let root_ident = to_pascal_case(root_name);
    let root_ty = infer_type(value);
    let mut defs: Vec<String> = Vec::new();
    let mut used_names: HashSet<String> = HashSet::new();

    match lang {
        JsonCodegenLang::TypeScript => {
            if let InferredType::Object(fields) = root_ty {
                emit_ts_interface(&root_ident, &fields, &mut defs, &mut used_names);
            } else {
                let expr = ts_type_name(&root_ty, &root_ident, &mut defs, &mut used_names);
                defs.push(format!("export type {root_ident} = {expr};"));
            }
            defs.join("\n\n")
        }
        JsonCodegenLang::Rust => {
            let mut out = vec!["use serde::{Deserialize, Serialize};".to_owned()];
            if let InferredType::Object(fields) = root_ty {
                emit_rust_struct(&root_ident, &fields, &mut defs, &mut used_names);
            } else {
                let expr = rust_type_name(&root_ty, &root_ident, &mut defs, &mut used_names);
                defs.push(format!("pub type {root_ident} = {expr};"));
            }
            out.extend(defs);
            out.join("\n\n")
        }
        JsonCodegenLang::Go => {
            if let InferredType::Object(fields) = root_ty {
                emit_go_struct(&root_ident, &fields, &mut defs, &mut used_names);
            } else {
                let expr = go_type_name(&root_ty, &root_ident, &mut defs, &mut used_names);
                defs.push(format!("type {root_ident} = {expr}"));
            }
            defs.join("\n\n")
        }
        JsonCodegenLang::Java => {
            if let InferredType::Object(fields) = root_ty {
                emit_java_class(&root_ident, &fields, &mut defs, &mut used_names);
            } else {
                let expr = java_type_name(&root_ty, &root_ident, &mut defs, &mut used_names);
                defs.push(format!(
                    "public class {root_ident} {{\n    public {expr} value;\n}}"
                ));
            }
            defs.join("\n\n")
        }
        JsonCodegenLang::Python => {
            let mut out = vec![
                "from dataclasses import dataclass\nfrom typing import Any, List, Optional"
                    .to_owned(),
            ];
            if let InferredType::Object(fields) = root_ty {
                emit_python_dataclass(&root_ident, &fields, &mut defs, &mut used_names);
            } else {
                let expr = python_type_name(&root_ty, &root_ident, &mut defs, &mut used_names);
                defs.push(format!("{root_ident} = {expr}"));
            }
            out.extend(defs);
            out.join("\n\n")
        }
    }
}

fn alloc_type_name(base: &str, used: &mut HashSet<String>) -> String {
    let pascal = to_pascal_case(base);
    let candidate = if pascal.is_empty() {
        "Item".to_owned()
    } else {
        pascal
    };
    if used.insert(candidate.clone()) {
        return candidate;
    }
    for n in 2..=999 {
        let next = format!("{candidate}{n}");
        if used.insert(next.clone()) {
            return next;
        }
    }
    candidate
}

fn emit_ts_interface(
    name: &str,
    fields: &BTreeMap<String, FieldSpec>,
    defs: &mut Vec<String>,
    used: &mut HashSet<String>,
) {
    used.insert(name.to_owned());
    let mut lines = vec![format!("export interface {name} {{")];
    for (key, spec) in fields {
        let hint = singularize_hint(key);
        let ty = ts_type_name(&spec.ty, &hint, defs, used);
        let opt = if spec.optional { "?" } else { "" };
        let prop = if is_valid_js_ident(key) {
            key.clone()
        } else {
            format!("\"{key}\"")
        };
        lines.push(format!("  {prop}{opt}: {ty};"));
    }
    lines.push("}".to_owned());
    defs.push(lines.join("\n"));
}

fn ts_type_name(
    ty: &InferredType,
    hint: &str,
    defs: &mut Vec<String>,
    used: &mut HashSet<String>,
) -> String {
    match ty {
        InferredType::Null => "null".to_owned(),
        InferredType::Bool => "boolean".to_owned(),
        InferredType::Int | InferredType::Float => "number".to_owned(),
        InferredType::String => "string".to_owned(),
        InferredType::Any => "unknown".to_owned(),
        InferredType::Array(inner) => {
            let elem = ts_type_name(inner, &singularize_hint(hint), defs, used);
            format!("{elem}[]")
        }
        InferredType::Object(fields) => {
            let name = alloc_type_name(hint, used);
            emit_ts_interface(&name, fields, defs, used);
            name
        }
    }
}

fn emit_rust_struct(
    name: &str,
    fields: &BTreeMap<String, FieldSpec>,
    defs: &mut Vec<String>,
    used: &mut HashSet<String>,
) {
    used.insert(name.to_owned());
    let mut lines = vec![
        "#[derive(Debug, Clone, Serialize, Deserialize)]".to_owned(),
        format!("pub struct {name} {{"),
    ];
    for (key, spec) in fields {
        let hint = singularize_hint(key);
        let base_ty = rust_type_name(&spec.ty, &hint, defs, used);
        let field_ty = if spec.optional {
            format!("Option<{base_ty}>")
        } else {
            base_ty
        };
        let rust_name = to_snake_case(key);
        let escaped_name = escape_rust_ident(&rust_name);
        if escaped_name != *key {
            lines.push(format!("    #[serde(rename = \"{key}\")]"));
        }
        lines.push(format!("    pub {escaped_name}: {field_ty},"));
    }
    lines.push("}".to_owned());
    defs.push(lines.join("\n"));
}

fn rust_type_name(
    ty: &InferredType,
    hint: &str,
    defs: &mut Vec<String>,
    used: &mut HashSet<String>,
) -> String {
    match ty {
        InferredType::Null | InferredType::Any => "serde_json::Value".to_owned(),
        InferredType::Bool => "bool".to_owned(),
        InferredType::Int => "i64".to_owned(),
        InferredType::Float => "f64".to_owned(),
        InferredType::String => "String".to_owned(),
        InferredType::Array(inner) => {
            let elem = rust_type_name(inner, &singularize_hint(hint), defs, used);
            format!("Vec<{elem}>")
        }
        InferredType::Object(fields) => {
            let name = alloc_type_name(hint, used);
            emit_rust_struct(&name, fields, defs, used);
            name
        }
    }
}

fn emit_go_struct(
    name: &str,
    fields: &BTreeMap<String, FieldSpec>,
    defs: &mut Vec<String>,
    used: &mut HashSet<String>,
) {
    used.insert(name.to_owned());
    let mut lines = vec![format!("type {name} struct {{")];
    for (key, spec) in fields {
        let hint = singularize_hint(key);
        let base_ty = go_type_name(&spec.ty, &hint, defs, used);
        let field_ty = if spec.optional && !base_ty.starts_with("[]") && base_ty != "any" {
            format!("*{base_ty}")
        } else {
            base_ty
        };
        let field_name = to_pascal_case(key);
        let tag = if spec.optional {
            format!("`json:\"{key},omitempty\"`")
        } else {
            format!("`json:\"{key}\"`")
        };
        lines.push(format!("\t{field_name} {field_ty} {tag}"));
    }
    lines.push("}".to_owned());
    defs.push(lines.join("\n"));
}

fn go_type_name(
    ty: &InferredType,
    hint: &str,
    defs: &mut Vec<String>,
    used: &mut HashSet<String>,
) -> String {
    match ty {
        InferredType::Null | InferredType::Any => "any".to_owned(),
        InferredType::Bool => "bool".to_owned(),
        InferredType::Int => "int64".to_owned(),
        InferredType::Float => "float64".to_owned(),
        InferredType::String => "string".to_owned(),
        InferredType::Array(inner) => {
            let elem = go_type_name(inner, &singularize_hint(hint), defs, used);
            format!("[]{elem}")
        }
        InferredType::Object(fields) => {
            let name = alloc_type_name(hint, used);
            emit_go_struct(&name, fields, defs, used);
            name
        }
    }
}

fn emit_java_class(
    name: &str,
    fields: &BTreeMap<String, FieldSpec>,
    defs: &mut Vec<String>,
    used: &mut HashSet<String>,
) {
    used.insert(name.to_owned());
    let mut lines = vec![format!("public class {name} {{")];
    for (key, spec) in fields {
        let hint = singularize_hint(key);
        let ty = java_type_name(&spec.ty, &hint, defs, used);
        let field_name = to_camel_case(key);
        lines.push(format!("    public {ty} {field_name};"));
    }
    lines.push("}".to_owned());
    defs.push(lines.join("\n"));
}

fn java_type_name(
    ty: &InferredType,
    hint: &str,
    defs: &mut Vec<String>,
    used: &mut HashSet<String>,
) -> String {
    match ty {
        InferredType::Null | InferredType::Any => "Object".to_owned(),
        InferredType::Bool => "Boolean".to_owned(),
        InferredType::Int => "Long".to_owned(),
        InferredType::Float => "Double".to_owned(),
        InferredType::String => "String".to_owned(),
        InferredType::Array(inner) => {
            let elem = java_type_name(inner, &singularize_hint(hint), defs, used);
            format!("List<{elem}>")
        }
        InferredType::Object(fields) => {
            let name = alloc_type_name(hint, used);
            emit_java_class(&name, fields, defs, used);
            name
        }
    }
}

fn emit_python_dataclass(
    name: &str,
    fields: &BTreeMap<String, FieldSpec>,
    defs: &mut Vec<String>,
    used: &mut HashSet<String>,
) {
    used.insert(name.to_owned());
    let mut required = Vec::new();
    let mut optional = Vec::new();
    for (key, spec) in fields {
        let hint = singularize_hint(key);
        let base_ty = python_type_name(&spec.ty, &hint, defs, used);
        let py_name = to_snake_case(key);
        if spec.optional {
            optional.push(format!("    {py_name}: Optional[{base_ty}] = None"));
        } else {
            required.push(format!("    {py_name}: {base_ty}"));
        }
    }
    let mut lines = vec!["@dataclass".to_owned(), format!("class {name}:")];
    if required.is_empty() && optional.is_empty() {
        lines.push("    pass".to_owned());
    } else {
        lines.extend(required);
        lines.extend(optional);
    }
    defs.push(lines.join("\n"));
}

fn python_type_name(
    ty: &InferredType,
    hint: &str,
    defs: &mut Vec<String>,
    used: &mut HashSet<String>,
) -> String {
    match ty {
        InferredType::Null | InferredType::Any => "Any".to_owned(),
        InferredType::Bool => "bool".to_owned(),
        InferredType::Int => "int".to_owned(),
        InferredType::Float => "float".to_owned(),
        InferredType::String => "str".to_owned(),
        InferredType::Array(inner) => {
            let elem = python_type_name(inner, &singularize_hint(hint), defs, used);
            format!("List[{elem}]")
        }
        InferredType::Object(fields) => {
            let name = alloc_type_name(hint, used);
            emit_python_dataclass(&name, fields, defs, used);
            name
        }
    }
}

fn split_words(raw: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut current = String::new();
    let mut prev_lower = false;
    for ch in raw.chars() {
        if !ch.is_alphanumeric() {
            if !current.is_empty() {
                words.push(std::mem::take(&mut current));
            }
            prev_lower = false;
            continue;
        }
        if ch.is_uppercase() && prev_lower && !current.is_empty() {
            words.push(std::mem::take(&mut current));
        }
        current.push(ch.to_ascii_lowercase());
        prev_lower = ch.is_lowercase() || ch.is_ascii_digit();
    }
    if !current.is_empty() {
        words.push(current);
    }
    words
}

fn to_pascal_case(raw: &str) -> String {
    let words = split_words(raw);
    if words.is_empty() {
        return "Item".to_owned();
    }
    let mut out = String::new();
    for w in words {
        let mut chars = w.chars();
        if let Some(first) = chars.next() {
            out.push(first.to_ascii_uppercase());
            out.extend(chars);
        }
    }
    if out.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        out.insert(0, 'T');
    }
    out
}

fn to_camel_case(raw: &str) -> String {
    let words = split_words(raw);
    if words.is_empty() {
        return "field".to_owned();
    }
    let mut out = String::new();
    for (idx, w) in words.into_iter().enumerate() {
        if idx == 0 {
            out.push_str(&w);
        } else {
            let mut chars = w.chars();
            if let Some(first) = chars.next() {
                out.push(first.to_ascii_uppercase());
                out.extend(chars);
            }
        }
    }
    if out.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        out.insert(0, '_');
    }
    out
}

fn to_snake_case(raw: &str) -> String {
    let words = split_words(raw);
    if words.is_empty() {
        return "field".to_owned();
    }
    let mut out = words.join("_");
    if out.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        out.insert(0, '_');
    }
    out
}

fn singularize_hint(raw: &str) -> String {
    if raw.len() > 3 && raw.ends_with("ies") {
        format!("{}y", &raw[..raw.len() - 3])
    } else if raw.len() > 2 && raw.ends_with('s') && !raw.ends_with("ss") {
        raw[..raw.len() - 1].to_owned()
    } else {
        raw.to_owned()
    }
}

fn is_valid_js_ident(s: &str) -> bool {
    let mut chars = s.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    (first.is_ascii_alphabetic() || first == '_' || first == '$')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$')
}

fn escape_rust_ident(name: &str) -> String {
    const RUST_KEYWORDS: &[&str] = &[
        "as", "async", "await", "break", "const", "continue", "crate", "dyn", "else", "enum",
        "extern", "false", "fn", "for", "if", "impl", "in", "let", "loop", "match", "mod", "move",
        "mut", "pub", "ref", "return", "self", "Self", "static", "struct", "super", "trait",
        "true", "type", "unsafe", "use", "where", "while",
    ];
    if RUST_KEYWORDS.contains(&name) {
        format!("r#{name}")
    } else {
        name.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repairs_relaxed_json_comments_single_quotes_unquoted_keys_and_trailing_commas() {
        let relaxed = r#"{
            // line comment
            foo: 'bar',
            /* block */
            nested: { ok: True, none_val: None, },
            arr: [1, 2,],
        }"#;
        let opts = JsonToolOptions {
            tolerant_repair: true,
            ..JsonToolOptions::default()
        };
        let res = evaluate(relaxed, &opts);
        assert!(res.error.is_none(), "unexpected error: {:?}", res.error);
        let parsed: Value = serde_json::from_str(&res.output).expect("valid repaired json");
        assert_eq!(parsed["foo"], "bar");
        assert_eq!(parsed["nested"]["ok"], true);
        assert!(parsed["nested"]["none_val"].is_null());
        assert_eq!(parsed["arr"], serde_json::json!([1, 2]));
    }

    #[test]
    fn formats_minifies_and_sorts_keys_recursively() {
        let input = r#"{"z":1,"a":{"d":2,"b":3}}"#;
        let opts = JsonToolOptions {
            mode: JsonToolMode::Format,
            format_style: JsonFormatStyle::Compact,
            sort_keys: true,
            ..JsonToolOptions::default()
        };
        let res = evaluate(input, &opts);
        assert_eq!(res.output, r#"{"a":{"b":3,"d":2},"z":1}"#);
        let stats = res.stats.expect("stats");
        assert_eq!(stats.root_type, "Object");
        assert_eq!(stats.key_count, 4);
    }

    #[test]
    fn escapes_unescapes_and_deeply_expands_nested_json_strings() {
        let opts = JsonToolOptions {
            mode: JsonToolMode::Escape,
            escape_op: JsonEscapeOp::DeepUnescape,
            ..JsonToolOptions::default()
        };
        let res = evaluate(SAMPLE_JSON, &opts);
        assert!(res.error.is_none());
        let parsed: Value = serde_json::from_str(&res.output).expect("expanded json");
        assert_eq!(parsed["meta"]["payload"]["trace_id"], "tr-9042");
        assert_eq!(parsed["meta"]["payload"]["retries"], 3);

        let esc = evaluate(
            r#"{"a":1}"#,
            &JsonToolOptions {
                mode: JsonToolMode::Escape,
                escape_op: JsonEscapeOp::Escape,
                ..JsonToolOptions::default()
            },
        );
        assert_eq!(esc.output, r#""{\"a\":1}""#);

        let unesc = evaluate(
            &esc.output,
            &JsonToolOptions {
                mode: JsonToolMode::Escape,
                escape_op: JsonEscapeOp::Unescape,
                format_style: JsonFormatStyle::Compact,
                ..JsonToolOptions::default()
            },
        );
        assert_eq!(unesc.output, r#"{"a":1}"#);
    }

    #[test]
    fn evaluates_jsonpath_wildcards_recursive_descent_slices_and_filters() {
        let parsed: Value = serde_json::from_str(SAMPLE_JSON).unwrap();

        let names = eval_jsonpath(&parsed, "$.items[*].name").unwrap();
        assert_eq!(names, vec![&Value::from("alpha"), &Value::from("beta")]);

        let filtered = eval_jsonpath(&parsed, "$.items[?(@.price > 20)].name").unwrap();
        assert_eq!(filtered, vec![&Value::from("beta")]);

        let recursive = eval_jsonpath(&parsed, "$..id").unwrap();
        assert_eq!(recursive, vec![&Value::from(101), &Value::from(102)]);

        let last = eval_jsonpath(&parsed, "$.items[-1].id").unwrap();
        assert_eq!(last, vec![&Value::from(102)]);
    }

    #[test]
    fn generates_typed_models_for_all_supported_languages() {
        let parsed: Value = serde_json::from_str(SAMPLE_JSON).unwrap();

        let ts = generate_types(&parsed, JsonCodegenLang::TypeScript, "Response");
        assert!(ts.contains("export interface Response"));
        assert!(ts.contains("note?: string;"));

        let rs = generate_types(&parsed, JsonCodegenLang::Rust, "Response");
        assert!(rs.contains("pub struct Response"));
        assert!(rs.contains("pub note: Option<String>,"));

        let go = generate_types(&parsed, JsonCodegenLang::Go, "Response");
        assert!(go.contains("type Response struct"));
        assert!(go.contains("`json:\"note,omitempty\"`"));

        let java = generate_types(&parsed, JsonCodegenLang::Java, "Response");
        assert!(java.contains("public class Response"));

        let py = generate_types(&parsed, JsonCodegenLang::Python, "Response");
        assert!(py.contains("@dataclass"));
        assert!(py.contains("note: Optional[str] = None"));
    }
}
