//! Pure-domain URL & Query String inspector and builder.
//!
//! Zero external HTTP/URL crate dependencies: parses Scheme, UserInfo, Host,
//! Port, Path, Query parameters (with automatic `%XX` and `+` decoding), and
//! Fragment, and can export Query params as JSON or rebuild an encoded URL.

use crate::transforms;
use serde_json::{Map, Value};
use std::fmt::Write as _;

/// Sample URL for quick inspection.
pub const SAMPLE_URL: &str =
    "https://api.example.com:8443/v2/search?q=Wisp+%E5%B7%A5%E5%85%B7%E7%AE%B1&tag=rust&tag=dev&page=1#results";

/// Active mode in the URL Inspector workbench.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UrlMode {
    /// Parse a full URL or raw query string into structured parts & params.
    #[default]
    Parse,
    /// Encode `key=value` lines (optionally preceded by a base URL) into a URL.
    Build,
}

/// Output produced by one run of the URL Inspector workbench.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct UrlResult {
    pub output: String,
    pub output_lines: Vec<String>,
    pub query_json: Option<String>,
    pub summary: String,
    pub error: Option<String>,
}

/// Execute the URL Inspector in `mode` (`as_json` formats query params as JSON in Parse mode).
pub fn run_url_tool(input: &str, mode: UrlMode, as_json: bool) -> UrlResult {
    match mode {
        UrlMode::Parse => parse_url(input, as_json),
        UrlMode::Build => build_url(input),
    }
}

fn decode_query_component(raw: &str) -> String {
    let plus_as_space = raw.replace('+', " ");
    transforms::url_decode(&plus_as_space).unwrap_or(plus_as_space)
}

fn parse_query_pairs(query: &str) -> Vec<(String, String)> {
    if query.is_empty() {
        return Vec::new();
    }
    query
        .split('&')
        .filter(|segment| !segment.is_empty())
        .map(|segment| match segment.split_once('=') {
            Some((k, v)) => (decode_query_component(k), decode_query_component(v)),
            None => (decode_query_component(segment), String::new()),
        })
        .collect()
}

fn pairs_to_json(pairs: &[(String, String)]) -> String {
    let mut map: Map<String, Value> = Map::new();
    for (k, v) in pairs {
        match map.get_mut(k) {
            Some(Value::Array(arr)) => arr.push(Value::String(v.clone())),
            Some(existing) => {
                let prev = existing.take();
                *existing = Value::Array(vec![prev, Value::String(v.clone())]);
            }
            None => {
                map.insert(k.clone(), Value::String(v.clone()));
            }
        }
    }
    serde_json::to_string_pretty(&Value::Object(map)).unwrap_or_else(|_| "{}".to_owned())
}

fn parse_url(input: &str, as_json: bool) -> UrlResult {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return UrlResult {
            output: String::new(),
            output_lines: vec![String::new()],
            query_json: None,
            summary: "等待输入 URL".to_owned(),
            error: None,
        };
    }

    // Take first non-empty line if user pasted trailing blank lines.
    let raw = trimmed.lines().next().unwrap_or(trimmed).trim();

    let (without_fragment, fragment) = match raw.split_once('#') {
        Some((before, frag)) => (before, Some(frag)),
        None => (raw, None),
    };

    let (base, query_raw) = match without_fragment.split_once('?') {
        Some((b, q)) => (b, Some(q)),
        None => {
            // Treat bare `a=1&b=2` without scheme/slash as pure query string.
            if !without_fragment.contains("://")
                && !without_fragment.starts_with('/')
                && without_fragment.contains('=')
            {
                ("", Some(without_fragment))
            } else {
                (without_fragment, None)
            }
        }
    };

    let mut scheme: Option<&str> = None;
    let mut userinfo: Option<&str> = None;
    let mut host: Option<&str> = None;
    let mut port: Option<&str> = None;
    let path: &str;

    if let Some((sch, rest)) = base.split_once("://") {
        scheme = Some(sch);
        let (authority, p) = match rest.find('/') {
            Some(idx) => (&rest[..idx], &rest[idx..]),
            None => (rest, "/"),
        };
        path = p;

        let host_port = match authority.rsplit_once('@') {
            Some((u, hp)) => {
                userinfo = Some(u);
                hp
            }
            None => authority,
        };

        if host_port.starts_with('[') {
            // IPv6 literal host like [::1]:8080
            if let Some(end_bracket) = host_port.find(']') {
                host = Some(&host_port[..=end_bracket]);
                if let Some(p_str) = host_port[end_bracket + 1..].strip_prefix(':') {
                    if !p_str.is_empty() {
                        port = Some(p_str);
                    }
                }
            } else {
                host = Some(host_port);
            }
        } else if let Some((h, p_str)) = host_port.rsplit_once(':') {
            host = Some(h);
            if !p_str.is_empty() {
                port = Some(p_str);
            }
        } else if !host_port.is_empty() {
            host = Some(host_port);
        }
    } else {
        path = base;
    }

    let pairs = query_raw.map(parse_query_pairs).unwrap_or_default();
    let query_json = pairs_to_json(&pairs);

    if as_json {
        let output_lines = query_json.split('\n').map(str::to_owned).collect();
        return UrlResult {
            output: query_json.clone(),
            output_lines,
            query_json: Some(query_json),
            summary: format!("{} 个 Query 参数 (JSON)", pairs.len()),
            error: None,
        };
    }

    let mut out = String::new();
    let has_structure = scheme.is_some()
        || userinfo.is_some()
        || host.is_some()
        || port.is_some()
        || !path.is_empty()
        || fragment.is_some();
    if has_structure {
        let _ = writeln!(out, "=== URL 结构 ===");
        if let Some(s) = scheme {
            let _ = writeln!(out, "协议 (Scheme):   {s}");
        }
        if let Some(u) = userinfo {
            let _ = writeln!(out, "凭据 (UserInfo): {u}");
        }
        if let Some(h) = host {
            let _ = writeln!(out, "主机 (Host):     {h}");
        }
        if let Some(p) = port {
            let _ = writeln!(out, "端口 (Port):     {p}");
        }
        if !path.is_empty() {
            let decoded_path = transforms::url_decode(path).unwrap_or_else(|_| path.to_owned());
            let _ = writeln!(out, "路径 (Path):     {path}");
            if decoded_path != path {
                let _ = writeln!(out, "路径 (解码后):   {decoded_path}");
            }
        }
        if let Some(frag) = fragment {
            let decoded_frag = transforms::url_decode(frag).unwrap_or_else(|_| frag.to_owned());
            let _ = writeln!(out, "锚点 (Fragment): #{decoded_frag}");
        }
        let _ = writeln!(out);
    }
    let _ = writeln!(out, "=== Query 参数 ({} 项) ===", pairs.len());
    if pairs.is_empty() {
        let _ = write!(out, "（无 Query 参数）");
    } else {
        let key_width = pairs
            .iter()
            .map(|(k, _)| k.chars().count())
            .max()
            .unwrap_or(0)
            .min(28);
        for (idx, (k, v)) in pairs.iter().enumerate() {
            if idx > 0 {
                out.push('\n');
            }
            let pad = key_width.saturating_sub(k.chars().count());
            let _ = write!(out, "  {:>2}. {k}{} = {v}", idx + 1, " ".repeat(pad));
        }
    }

    let output_lines = out.split('\n').map(str::to_owned).collect();
    let summary = match host {
        Some(h) => format!("{h} · {} 个参数", pairs.len()),
        None => format!("{} 个 Query 参数", pairs.len()),
    };
    UrlResult {
        output: out,
        output_lines,
        query_json: Some(query_json),
        summary,
        error: None,
    }
}

fn build_url(input: &str) -> UrlResult {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return UrlResult {
            output: String::new(),
            output_lines: vec![String::new()],
            query_json: None,
            summary: "等待输入参数".to_owned(),
            error: None,
        };
    }

    // If input is a JSON object, encode all keys/values directly as query string.
    if trimmed.starts_with('{') {
        match serde_json::from_str::<Value>(trimmed) {
            Ok(Value::Object(map)) => {
                let mut encoded_pairs = Vec::new();
                for (k, v) in map {
                    match v {
                        Value::Array(items) => {
                            for item in items {
                                let val_str = json_scalar_to_string(item);
                                encoded_pairs.push(format!(
                                    "{}={}",
                                    transforms::url_encode(&k),
                                    transforms::url_encode(&val_str)
                                ));
                            }
                        }
                        other => {
                            let val_str = json_scalar_to_string(other);
                            encoded_pairs.push(format!(
                                "{}={}",
                                transforms::url_encode(&k),
                                transforms::url_encode(&val_str)
                            ));
                        }
                    }
                }
                let out = encoded_pairs.join("&");
                let count = encoded_pairs.len();
                return UrlResult {
                    output_lines: vec![out.clone()],
                    output: out,
                    query_json: None,
                    summary: format!("已从 JSON 拼装 {count} 个参数"),
                    error: None,
                };
            }
            Ok(_) => {
                return UrlResult {
                    output: String::new(),
                    output_lines: vec![String::new()],
                    query_json: None,
                    summary: "拼装失败".to_owned(),
                    error: Some("JSON 拼装模式需要顶层为对象 `{ ... }`".to_owned()),
                };
            }
            Err(err) => {
                return UrlResult {
                    output: String::new(),
                    output_lines: vec![String::new()],
                    query_json: None,
                    summary: "拼装失败".to_owned(),
                    error: Some(format!("JSON 解析失败: {err}")),
                };
            }
        }
    }

    let mut base_url: Option<String> = None;
    let mut encoded_pairs = Vec::new();
    for line in trimmed.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if base_url.is_none()
            && encoded_pairs.is_empty()
            && (line.contains("://") || line.starts_with('/'))
        {
            base_url = Some(line.trim_end_matches(['?', '&']).to_owned());
            continue;
        }
        let (k, v) = if let Some((k, v)) = line.split_once('=') {
            (k.trim(), v.trim())
        } else if let Some((k, v)) = line.split_once(':') {
            (k.trim(), v.trim())
        } else {
            (line, "")
        };
        if !k.is_empty() {
            encoded_pairs.push(format!(
                "{}={}",
                transforms::url_encode(k),
                transforms::url_encode(v)
            ));
        }
    }

    let query = encoded_pairs.join("&");
    let out = match base_url {
        Some(base) if query.is_empty() => base,
        Some(base) if base.contains('?') => format!("{base}&{query}"),
        Some(base) => format!("{base}?{query}"),
        None => query,
    };
    UrlResult {
        output_lines: vec![out.clone()],
        output: out,
        query_json: None,
        summary: format!("已拼装 {} 个参数", encoded_pairs.len()),
        error: None,
    }
}

fn json_scalar_to_string(v: Value) -> String {
    match v {
        Value::String(s) => s,
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_full_url_and_exports_json() {
        let res = run_url_tool(SAMPLE_URL, UrlMode::Parse, false);
        assert!(res.error.is_none());
        assert!(res.output.contains("api.example.com"));
        assert!(res.output.contains("Wisp 工具箱"));
        assert!(res.summary.contains("4 个参数"));

        let json_res = run_url_tool(SAMPLE_URL, UrlMode::Parse, true);
        assert!(json_res.output.contains("\"tag\": ["));
        assert!(json_res.output.contains("\"Wisp 工具箱\""));
    }

    #[test]
    fn builds_encoded_url_from_lines_and_json() {
        let res = run_url_tool(
            "https://example.com/search\nq = 你好 世界\npage = 2",
            UrlMode::Build,
            false,
        );
        assert!(res.error.is_none());
        assert_eq!(
            res.output,
            "https://example.com/search?q=%E4%BD%A0%E5%A5%BD%20%E4%B8%96%E7%95%8C&page=2"
        );

        let from_json = run_url_tool(r#"{"a":"1","b":["x","y"]}"#, UrlMode::Build, false);
        assert!(from_json.error.is_none());
        assert!(from_json.output.contains("a=1"));
        assert!(from_json.output.contains("b=x&b=y"));
    }
}
