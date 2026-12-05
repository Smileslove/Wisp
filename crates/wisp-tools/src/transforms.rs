//! Pure text transformation and generator utilities for Wisp blocks and developer tools.
//!
//! All text transformations are pure functions operating on UTF-8 strings so they can be
//! applied atomically to a block or selection inside one undoable editor transaction, or
//! reused inside standalone Tools workspace panels.

use anyhow::{anyhow, bail, Context, Result};
use chrono::{DateTime, Local, NaiveDate, NaiveDateTime, TimeZone, Utc};
use std::collections::HashSet;
use uuid::Uuid;

/// Generate a random RFC 4122 UUID v4 string.
pub fn generate_uuid_v4() -> String {
    Uuid::new_v4().to_string()
}

/// Return the current Unix timestamp in seconds.
pub fn now_timestamp_secs() -> String {
    Utc::now().timestamp().to_string()
}

/// Return the current Unix timestamp in milliseconds.
pub fn now_timestamp_millis() -> String {
    Utc::now().timestamp_millis().to_string()
}

/// Return the current local date-time formatted as ISO 8601 / RFC 3339.
pub fn now_iso8601() -> String {
    Local::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, false)
}

/// Format JSON with 2-space indentation.
pub fn json_format(input: &str) -> Result<String> {
    let value: serde_json::Value =
        serde_json::from_str(input.trim()).context("内容不是有效的 JSON")?;
    serde_json::to_string_pretty(&value).context("JSON 格式化失败")
}

/// Minify JSON onto a single compact line.
pub fn json_minify(input: &str) -> Result<String> {
    let value: serde_json::Value =
        serde_json::from_str(input.trim()).context("内容不是有效的 JSON")?;
    serde_json::to_string(&value).context("JSON 压缩失败")
}

/// Escape raw text as a JSON string literal's inner content (without outer quotes).
pub fn json_escape(input: &str) -> String {
    match serde_json::to_string(input) {
        Ok(quoted) if quoted.len() >= 2 => quoted[1..quoted.len() - 1].to_string(),
        Ok(other) => other,
        Err(_) => input.to_string(),
    }
}

/// Unescape either a quoted JSON string (`"..."`) or raw JSON-escaped text (`{\"a\":1}`).
pub fn json_unescape(input: &str) -> Result<String> {
    let trimmed = input.trim();
    if trimmed.starts_with('"') && trimmed.ends_with('"') && trimmed.len() >= 2 {
        return serde_json::from_str::<String>(trimmed).context("不是有效的 JSON 转义字符串");
    }
    let wrapped = format!("\"{input}\"");
    serde_json::from_str::<String>(&wrapped).context("无法反转义 JSON 字符串")
}

/// Encode bytes to standard RFC 4648 Base64.
pub fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    let (chunks, rem) = bytes.as_chunks::<3>();
    for chunk in chunks {
        let n = (u32::from(chunk[0]) << 16) | (u32::from(chunk[1]) << 8) | u32::from(chunk[2]);
        out.push(TABLE[((n >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3f) as usize] as char);
        out.push(TABLE[((n >> 6) & 0x3f) as usize] as char);
        out.push(TABLE[(n & 0x3f) as usize] as char);
    }
    match rem.len() {
        1 => {
            let n = u32::from(rem[0]) << 16;
            out.push(TABLE[((n >> 18) & 0x3f) as usize] as char);
            out.push(TABLE[((n >> 12) & 0x3f) as usize] as char);
            out.push('=');
            out.push('=');
        }
        2 => {
            let n = (u32::from(rem[0]) << 16) | (u32::from(rem[1]) << 8);
            out.push(TABLE[((n >> 18) & 0x3f) as usize] as char);
            out.push(TABLE[((n >> 12) & 0x3f) as usize] as char);
            out.push(TABLE[((n >> 6) & 0x3f) as usize] as char);
            out.push('=');
        }
        _ => {}
    }
    out
}

/// Decode standard or URL-safe Base64 (with optional padding and whitespace) to UTF-8.
pub fn base64_decode_utf8(input: &str) -> Result<String> {
    let cleaned: Vec<u8> = input.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if cleaned.is_empty() {
        return Ok(String::new());
    }

    let mut values = Vec::with_capacity(cleaned.len());
    let mut padding = 0_usize;
    for &byte in &cleaned {
        if byte == b'=' {
            padding += 1;
            continue;
        }
        if padding > 0 {
            bail!("Base64 填充符 `=` 位置无效");
        }
        let val = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => bail!("Base64 包含非法字符 `{}`", byte as char),
        };
        values.push(val);
    }

    if values.len() % 4 == 1 {
        bail!("Base64 长度无效");
    }

    let mut out = Vec::with_capacity((values.len() * 3) / 4);
    let (chunks, rem) = values.as_chunks::<4>();
    for chunk in chunks {
        let n = (u32::from(chunk[0]) << 18)
            | (u32::from(chunk[1]) << 12)
            | (u32::from(chunk[2]) << 6)
            | u32::from(chunk[3]);
        out.push(((n >> 16) & 0xff) as u8);
        out.push(((n >> 8) & 0xff) as u8);
        out.push((n & 0xff) as u8);
    }
    match rem.len() {
        2 => {
            let n = (u32::from(rem[0]) << 18) | (u32::from(rem[1]) << 12);
            out.push(((n >> 16) & 0xff) as u8);
        }
        3 => {
            let n =
                (u32::from(rem[0]) << 18) | (u32::from(rem[1]) << 12) | (u32::from(rem[2]) << 6);
            out.push(((n >> 16) & 0xff) as u8);
            out.push(((n >> 8) & 0xff) as u8);
        }
        _ => {}
    }

    String::from_utf8(out).context("Base64 解码结果不是有效的 UTF-8 文本")
}

/// Percent-encode a UTF-8 string (RFC 3986 unreserved characters pass through).
pub fn url_encode(input: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push('%');
            out.push(HEX[(byte >> 4) as usize] as char);
            out.push(HEX[(byte & 0x0f) as usize] as char);
        }
    }
    out
}

/// Percent-decode a URL-encoded UTF-8 string (`+` decodes as space).
pub fn url_decode(input: &str) -> Result<String> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'%' => {
                if index + 2 >= bytes.len() {
                    bail!("URL 编码不完整");
                }
                let hi = hex_value(bytes[index + 1])
                    .ok_or_else(|| anyhow!("URL 编码包含非法十六进制字符"))?;
                let lo = hex_value(bytes[index + 2])
                    .ok_or_else(|| anyhow!("URL 编码包含非法十六进制字符"))?;
                out.push((hi << 4) | lo);
                index += 3;
            }
            b'+' => {
                out.push(b' ');
                index += 1;
            }
            other => {
                out.push(other);
                index += 1;
            }
        }
    }
    String::from_utf8(out).context("URL 解码结果不是有效的 UTF-8 文本")
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// Convert a Unix timestamp (10-digit seconds or 13-digit milliseconds) to local datetime.
pub fn timestamp_to_local_date(input: &str) -> Result<String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        bail!("未检测到时间戳");
    }
    let raw: i64 = trimmed
        .parse()
        .context("请输入 10 位（秒）或 13 位（毫秒）Unix 时间戳")?;
    let abs = raw.unsigned_abs();
    let (dt, has_millis) = if abs >= 100_000_000_000 {
        // Milliseconds (12+ digits, e.g. 1733282849123)
        let utc = DateTime::<Utc>::from_timestamp_millis(raw)
            .ok_or_else(|| anyhow!("毫秒时间戳超出有效范围"))?;
        (utc.with_timezone(&Local), true)
    } else if abs >= 1_000_000_000 {
        // Seconds (10 digits, e.g. 1733282849)
        let utc = DateTime::<Utc>::from_timestamp(raw, 0)
            .ok_or_else(|| anyhow!("秒级时间戳超出有效范围"))?;
        (utc.with_timezone(&Local), false)
    } else {
        bail!("请输入 10 位（秒）或 13 位（毫秒）Unix 时间戳");
    };

    if has_millis {
        Ok(dt.format("%Y-%m-%d %H:%M:%S%.3f").to_string())
    } else {
        Ok(dt.format("%Y-%m-%d %H:%M:%S").to_string())
    }
}

/// Convert a datetime string (RFC 3339, `YYYY-MM-DD HH:MM:SS`, or `YYYY-MM-DD`) to Unix seconds.
pub fn date_to_timestamp_secs(input: &str) -> Result<String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        bail!("未检测到日期时间");
    }
    if let Ok(dt) = DateTime::parse_from_rfc3339(trimmed) {
        return Ok(dt.timestamp().to_string());
    }
    for fmt in [
        "%Y-%m-%d %H:%M:%S%.f",
        "%Y-%m-%d %H:%M:%S",
        "%Y-%m-%d %H:%M",
        "%Y/%m/%d %H:%M:%S",
        "%Y/%m/%d %H:%M",
        "%Y-%m-%dT%H:%M:%S%.f",
        "%Y-%m-%dT%H:%M:%S",
    ] {
        if let Ok(naive) = NaiveDateTime::parse_from_str(trimmed, fmt) {
            let local = Local
                .from_local_datetime(&naive)
                .earliest()
                .ok_or_else(|| anyhow!("无法将本地时间转换为时间戳"))?;
            return Ok(local.timestamp().to_string());
        }
    }
    for fmt in ["%Y-%m-%d", "%Y/%m/%d"] {
        if let Ok(date) = NaiveDate::parse_from_str(trimmed, fmt) {
            if let Some(naive) = date.and_hms_opt(0, 0, 0) {
                let local = Local
                    .from_local_datetime(&naive)
                    .earliest()
                    .ok_or_else(|| anyhow!("无法将本地日期转换为时间戳"))?;
                return Ok(local.timestamp().to_string());
            }
        }
    }
    bail!("无法识别日期格式（支持 YYYY-MM-DD HH:MM:SS 或 ISO 8601）")
}

/// Sort lines ascending or descending while preserving CRLF vs LF line endings.
pub fn sort_lines(input: &str, descending: bool) -> String {
    let (sep, trailing) = detect_line_ending(input);
    let mut lines: Vec<&str> = split_logical_lines(input);
    lines.sort();
    if descending {
        lines.reverse();
    }
    join_logical_lines(&lines, sep, trailing)
}

/// Remove duplicate lines while preserving the first occurrence order.
pub fn dedupe_lines(input: &str) -> String {
    let (sep, trailing) = detect_line_ending(input);
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for line in split_logical_lines(input) {
        if seen.insert(line) {
            out.push(line);
        }
    }
    join_logical_lines(&out, sep, trailing)
}

/// Remove empty or whitespace-only lines.
pub fn remove_empty_lines(input: &str) -> String {
    let (sep, trailing) = detect_line_ending(input);
    let out: Vec<&str> = split_logical_lines(input)
        .into_iter()
        .filter(|line| !line.trim().is_empty())
        .collect();
    join_logical_lines(&out, sep, trailing)
}

/// Trim leading and trailing whitespace on every line.
pub fn trim_lines(input: &str) -> String {
    let (sep, trailing) = detect_line_ending(input);
    let out: Vec<&str> = split_logical_lines(input)
        .into_iter()
        .map(str::trim)
        .collect();
    join_logical_lines(&out, sep, trailing)
}

fn detect_line_ending(input: &str) -> (&'static str, bool) {
    let sep = if input.contains("\r\n") { "\r\n" } else { "\n" };
    let trailing = input.ends_with('\n');
    (sep, trailing)
}

fn split_logical_lines(input: &str) -> Vec<&str> {
    let stripped = input
        .strip_suffix("\r\n")
        .or_else(|| input.strip_suffix('\n'))
        .unwrap_or(input);
    if stripped.is_empty() {
        return Vec::new();
    }
    stripped.lines().collect()
}

fn join_logical_lines(lines: &[&str], sep: &str, trailing: bool) -> String {
    let mut joined = lines.join(sep);
    if trailing && !joined.is_empty() {
        joined.push_str(sep);
    }
    joined
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_format_minify_and_escape_round_trip() {
        let raw = r#"{"b":2,"a":[1,true]}"#;
        let pretty = json_format(raw).expect("format json");
        assert!(pretty.contains('\n'));
        assert_eq!(
            json_minify(&pretty).expect("minify json"),
            r#"{"a":[1,true],"b":2}"#
        );

        let escaped = json_escape("hello \"world\"\nline2");
        assert_eq!(escaped, r#"hello \"world\"\nline2"#);
        assert_eq!(
            json_unescape(&escaped).expect("unescape raw"),
            "hello \"world\"\nline2"
        );
        assert_eq!(
            json_unescape(&format!("\"{escaped}\"")).expect("unescape quoted"),
            "hello \"world\"\nline2"
        );
    }

    #[test]
    fn base64_handles_unicode_url_safe_and_missing_padding() {
        let encoded = base64_encode("你好 Wisp!".as_bytes());
        assert_eq!(
            base64_decode_utf8(&encoded).expect("decode standard"),
            "你好 Wisp!"
        );
        // URL-safe JWT segment without padding
        let jwt_payload = "eyJzdWIiOiIxMjM0NTY3ODkwIiwibmFtZSI6IkpvaG4gRG9lIn0";
        assert_eq!(
            base64_decode_utf8(jwt_payload).expect("decode url-safe"),
            r#"{"sub":"1234567890","name":"John Doe"}"#
        );
        assert!(base64_decode_utf8("not*valid*b64").is_err());
    }

    #[test]
    fn url_encode_and_decode_round_trip_utf8() {
        let original = "hello world & 中文=100%";
        let encoded = url_encode(original);
        assert_eq!(encoded, "hello%20world%20%26%20%E4%B8%AD%E6%96%87%3D100%25");
        assert_eq!(url_decode(&encoded).expect("decode url"), original);
        assert_eq!(url_decode("a+b%20c").expect("decode plus"), "a b c");
    }

    #[test]
    fn timestamp_and_date_conversion_round_trip() {
        let secs = "1733282849";
        let formatted = timestamp_to_local_date(secs).expect("ts to date");
        assert_eq!(
            date_to_timestamp_secs(&formatted).expect("date to ts"),
            secs
        );
        let millis = timestamp_to_local_date("1733282849123").expect("ms to date");
        assert!(millis.ends_with(".123"));
        assert_eq!(
            date_to_timestamp_secs("2024-12-04T03:27:29Z").expect("rfc3339"),
            "1733282849"
        );
    }

    #[test]
    fn line_transforms_preserve_trailing_newline_and_order() {
        assert_eq!(sort_lines("b\na\nc\n", false), "a\nb\nc\n");
        assert_eq!(sort_lines("b\na\nc", true), "c\nb\na");
        assert_eq!(dedupe_lines("b\na\nb\nc\na\n"), "b\na\nc\n");
        assert_eq!(remove_empty_lines("a\n\n  \nb\n"), "a\nb\n");
        assert_eq!(trim_lines("  a \n\tb  "), "a\nb");
    }
}
