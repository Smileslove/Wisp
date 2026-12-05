//! Pure-domain offline JWT (JSON Web Token) inspector.
//!
//! Decodes Base64URL Header and Payload segments locally without any network
//! calls, pretty-prints JSON, and interprets registered timestamp claims
//! (`exp`, `iat`, `nbf`) against the local clock.

use crate::time::format_relative;
use crate::transforms;
use chrono::{DateTime, Local, Utc};
use serde_json::Value;
use std::fmt::Write as _;

/// Sample HS256 JWT token for quick inspection & demos.
pub const SAMPLE_JWT: &str = "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiJ1c2VyXzEwMjQiLCJuYW1lIjoiV2lzcCBEZXZlbG9wZXIiLCJyb2xlIjoiYWRtaW4iLCJpYXQiOjE3MDAwMDAwMDAsImV4cCI6MTg5MzQ1NjAwMH0.SflKxwRJSMeKKF2QT4fwpMeJf36POk6yJV_adQssw5c";

/// Structured result of inspecting a JWT string.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct JwtResult {
    pub output: String,
    pub output_lines: Vec<String>,
    pub header_json: Option<String>,
    pub payload_json: Option<String>,
    pub summary: String,
    pub error: Option<String>,
}

/// Inspect a JWT string using `Local::now()`.
pub fn inspect_jwt(input: &str) -> JwtResult {
    inspect_jwt_at(input, Local::now())
}

/// Deterministic JWT inspection using an explicit `now` timestamp.
pub fn inspect_jwt_at(input: &str, now: DateTime<Local>) -> JwtResult {
    let mut token = input.trim();
    if token.is_empty() {
        return JwtResult {
            output: String::new(),
            output_lines: vec![String::new()],
            header_json: None,
            payload_json: None,
            summary: "等待输入 JWT".to_owned(),
            error: None,
        };
    }

    // Strip common wrappers like `Bearer <token>` or surrounding quotes.
    if let Some(rest) = token
        .strip_prefix("Bearer ")
        .or_else(|| token.strip_prefix("bearer "))
        .or_else(|| token.strip_prefix("BEARER "))
    {
        token = rest.trim();
    }
    token = token.trim_matches('"').trim_matches('\'').trim();

    let parts: Vec<&str> = token.split('.').collect();
    if parts.len() != 3 && parts.len() != 2 {
        return err_result(format!(
            "JWT 应包含 3 段（header.payload.signature），当前检测到 {} 段",
            parts.len()
        ));
    }

    let header_str = match transforms::base64_decode_utf8(parts[0]) {
        Ok(s) => s,
        Err(err) => return err_result(format!("Header Base64URL 解码失败: {err}")),
    };
    let payload_str = match transforms::base64_decode_utf8(parts[1]) {
        Ok(s) => s,
        Err(err) => return err_result(format!("Payload Base64URL 解码失败: {err}")),
    };

    let header_val: Value = match serde_json::from_str(&header_str) {
        Ok(v) => v,
        Err(err) => return err_result(format!("Header 不是有效的 JSON: {err}")),
    };
    let payload_val: Value = match serde_json::from_str(&payload_str) {
        Ok(v) => v,
        Err(err) => return err_result(format!("Payload 不是有效的 JSON: {err}")),
    };

    let header_pretty =
        serde_json::to_string_pretty(&header_val).unwrap_or_else(|_| header_val.to_string());
    let payload_pretty =
        serde_json::to_string_pretty(&payload_val).unwrap_or_else(|_| payload_val.to_string());

    let alg = header_val
        .get("alg")
        .and_then(Value::as_str)
        .unwrap_or("未知");
    let typ = header_val
        .get("typ")
        .and_then(Value::as_str)
        .unwrap_or("JWT");
    let sig_part = parts.get(2).copied().unwrap_or("");

    let mut exp_status = "未声明 exp".to_owned();
    let mut claims_lines = Vec::new();

    if let Some(obj) = payload_val.as_object() {
        for (key, label) in [
            ("iss", "签发方 (iss)"),
            ("sub", "主体 (sub)"),
            ("aud", "受众 (aud)"),
            ("jti", "令牌ID (jti)"),
        ] {
            if let Some(v) = obj.get(key) {
                let text = match v {
                    Value::String(s) => s.clone(),
                    other => other.to_string(),
                };
                claims_lines.push(format!("{label}: {text}"));
            }
        }

        if let Some(iat) = claim_timestamp_secs(obj.get("iat")) {
            if let Some(utc) = DateTime::<Utc>::from_timestamp(iat, 0) {
                let local = utc.with_timezone(&Local);
                let rel = format_relative(local.signed_duration_since(now));
                claims_lines.push(format!(
                    "签发时间 (iat): {} ({rel})",
                    local.format("%Y-%m-%d %H:%M:%S %:z")
                ));
            }
        }
        if let Some(nbf) = claim_timestamp_secs(obj.get("nbf")) {
            if let Some(utc) = DateTime::<Utc>::from_timestamp(nbf, 0) {
                let local = utc.with_timezone(&Local);
                let rel = format_relative(local.signed_duration_since(now));
                let active = if local <= now {
                    "已生效"
                } else {
                    "尚未生效"
                };
                claims_lines.push(format!(
                    "生效时间 (nbf): {} ({active}, {rel})",
                    local.format("%Y-%m-%d %H:%M:%S %:z")
                ));
            }
        }
        if let Some(exp) = claim_timestamp_secs(obj.get("exp")) {
            if let Some(utc) = DateTime::<Utc>::from_timestamp(exp, 0) {
                let local = utc.with_timezone(&Local);
                let delta = local.signed_duration_since(now);
                let rel = format_relative(delta);
                let state = if delta.num_seconds() <= 0 {
                    format!("已过期 ({rel})")
                } else {
                    format!("有效 ({rel}过期)")
                };
                exp_status = state.clone();
                claims_lines.push(format!(
                    "过期时间 (exp): {} [{state}]",
                    local.format("%Y-%m-%d %H:%M:%S %:z")
                ));
            }
        }
    }

    let mut out = String::new();
    let _ = writeln!(out, "算法: {alg}  |  类型: {typ}  |  状态: {exp_status}");
    if !claims_lines.is_empty() {
        let _ = writeln!(out);
        let _ = writeln!(out, "=== 标准声明 (Claims) ===");
        for line in &claims_lines {
            let _ = writeln!(out, "{line}");
        }
    }
    let _ = writeln!(out);
    let _ = writeln!(out, "=== Header ===");
    let _ = writeln!(out, "{header_pretty}");
    let _ = writeln!(out);
    let _ = writeln!(out, "=== Payload ===");
    let _ = writeln!(out, "{payload_pretty}");
    let _ = writeln!(out);
    let _ = writeln!(out, "=== Signature ===");
    if sig_part.is_empty() {
        let _ = write!(out, "（无签名段）");
    } else {
        let _ = write!(
            out,
            "{sig_part}\n（长度 {} 字符；本地仅解码结构，未校验服务端密钥）",
            sig_part.len()
        );
    }

    let output_lines = out.split('\n').map(str::to_owned).collect();
    JwtResult {
        output: out,
        output_lines,
        header_json: Some(header_pretty),
        payload_json: Some(payload_pretty),
        summary: format!("{alg} · {exp_status}"),
        error: None,
    }
}

fn claim_timestamp_secs(value: Option<&Value>) -> Option<i64> {
    let v = value?;
    v.as_i64().or_else(|| {
        v.as_f64()
            .filter(|f| f.is_finite())
            .map(|f| f.trunc() as i64)
    })
}

fn err_result(msg: String) -> JwtResult {
    JwtResult {
        output: String::new(),
        output_lines: vec![String::new()],
        header_json: None,
        payload_json: None,
        summary: "解析失败".to_owned(),
        error: Some(msg),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_bearer_jwt_and_checks_expiration() {
        let now = DateTime::<Utc>::from_timestamp(1_750_000_000, 0)
            .unwrap()
            .with_timezone(&Local);
        let res = inspect_jwt_at(&format!("Bearer {SAMPLE_JWT}"), now);
        assert!(res.error.is_none());
        assert!(res.summary.contains("HS256"));
        assert!(res.summary.contains("有效"));
        assert!(res.header_json.as_deref().unwrap().contains("HS256"));
        assert!(res.payload_json.as_deref().unwrap().contains("user_1024"));

        let future = DateTime::<Utc>::from_timestamp(1_950_000_000, 0)
            .unwrap()
            .with_timezone(&Local);
        let expired = inspect_jwt_at(SAMPLE_JWT, future);
        assert!(expired.summary.contains("已过期"));
    }

    #[test]
    fn rejects_invalid_jwt() {
        let res = inspect_jwt("not-a-jwt");
        assert!(res.error.is_some());
    }
}
