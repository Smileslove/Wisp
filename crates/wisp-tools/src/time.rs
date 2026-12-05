//! Pure-domain Timestamp & Cron parser and next-run preview engine.
//!
//! Zero UI / OS dependencies: supports automatic Unix timestamp unit detection
//! (seconds / milliseconds / microseconds / nanoseconds), human date-time
//! parsing, batch line conversion, and standard 5-field (plus optional 6-field)
//! Cron expression scheduling.

use anyhow::{anyhow, bail, Result};
use chrono::{
    DateTime, Datelike, Duration, Local, NaiveDate, NaiveDateTime, TimeZone, Timelike, Utc, Weekday,
};
use std::fmt::Write as _;

/// Active mode in the Timestamp & Cron workbench.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TimeMode {
    /// Unix timestamp <-> formatted local/UTC/ISO 8601 conversion.
    #[default]
    Timestamp,
    /// Cron expression human description and upcoming trigger preview.
    Cron,
}

/// Output produced by one run of the Timestamp & Cron workbench.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TimeResult {
    pub output: String,
    pub output_lines: Vec<String>,
    pub summary: String,
    pub error: Option<String>,
}

/// Execute the Timestamp & Cron workbench against `input` using `Local::now()`.
pub fn run_time_tool(input: &str, mode: TimeMode) -> TimeResult {
    run_time_tool_at(input, mode, Local::now())
}

/// Deterministic entry point accepting an explicit reference `now` timestamp
/// (used directly by unit tests).
pub fn run_time_tool_at(input: &str, mode: TimeMode, now: DateTime<Local>) -> TimeResult {
    match mode {
        TimeMode::Timestamp => run_timestamp_at(input, now),
        TimeMode::Cron => run_cron_at(input, now),
    }
}

fn ok_result(output: String, summary: String) -> TimeResult {
    let output_lines = if output.is_empty() {
        vec![String::new()]
    } else {
        output.split('\n').map(str::to_owned).collect()
    };
    TimeResult {
        output,
        output_lines,
        summary,
        error: None,
    }
}

fn err_result(err: impl Into<String>) -> TimeResult {
    TimeResult {
        output: String::new(),
        output_lines: vec![String::new()],
        summary: "解析失败".to_owned(),
        error: Some(err.into()),
    }
}

fn run_timestamp_at(input: &str, now: DateTime<Local>) -> TimeResult {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        let out = format_single_datetime(now, now, "当前系统时间");
        return ok_result(out, "当前时间".to_owned());
    }

    let non_empty_lines: Vec<&str> = trimmed
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();

    if non_empty_lines.len() == 1 {
        match parse_instant(non_empty_lines[0]) {
            Ok((dt, hint)) => {
                let out = format_single_datetime(dt, now, hint);
                ok_result(out, format!("已识别为 {hint}"))
            }
            Err(err) => err_result(err.to_string()),
        }
    } else {
        let mut out = String::new();
        let mut ok_count = 0usize;
        let mut err_count = 0usize;
        for (idx, line) in non_empty_lines.iter().enumerate() {
            if idx > 0 {
                out.push('\n');
            }
            match parse_instant(line) {
                Ok((dt, hint)) => {
                    ok_count += 1;
                    let is_numeric = line.parse::<i128>().is_ok();
                    if is_numeric {
                        let _ = write!(
                            out,
                            "{line}  ->  {} ({hint})",
                            dt.format("%Y-%m-%d %H:%M:%S %:z")
                        );
                    } else {
                        let _ = write!(
                            out,
                            "{line}  ->  {} s  /  {} ms",
                            dt.timestamp(),
                            dt.timestamp_millis()
                        );
                    }
                }
                Err(err) => {
                    err_count += 1;
                    let _ = write!(out, "{line}  ->  [错误: {err}]");
                }
            }
        }
        let summary = if err_count == 0 {
            format!("批量转换 {ok_count} 条")
        } else {
            format!("成功 {ok_count} 条，失败 {err_count} 条")
        };
        ok_result(out, summary)
    }
}

fn format_single_datetime(dt: DateTime<Local>, now: DateTime<Local>, hint: &str) -> String {
    let utc = dt.with_timezone(&Utc);
    let secs = dt.timestamp();
    let millis = dt.timestamp_millis();
    let micros = dt.timestamp_micros();
    let weekday = weekday_zh(dt.weekday());
    let relative = format_relative(dt.signed_duration_since(now));

    let mut out = String::new();
    let _ = writeln!(out, "识别类型:   {hint}");
    let _ = writeln!(
        out,
        "本地时间:   {} ({weekday})",
        dt.format("%Y-%m-%d %H:%M:%S %:z")
    );
    let _ = writeln!(out, "UTC 时间:   {}", utc.format("%Y-%m-%d %H:%M:%S UTC"));
    let _ = writeln!(
        out,
        "ISO 8601:   {}",
        dt.to_rfc3339_opts(chrono::SecondsFormat::Secs, false)
    );
    let _ = writeln!(out, "RFC 2822:   {}", dt.to_rfc2822());
    let _ = writeln!(out);
    let _ = writeln!(out, "Unix (秒):  {secs}");
    let _ = writeln!(out, "Unix (毫秒): {millis}");
    let _ = writeln!(out, "Unix (微秒): {micros}");
    let _ = writeln!(out);
    let _ = write!(
        out,
        "相对当前:   {relative}\n年内第几天: 第 {} 天 (第 {:02} 周)",
        dt.ordinal(),
        dt.iso_week().week()
    );
    out
}

fn parse_instant(raw: &str) -> Result<(DateTime<Local>, &'static str)> {
    let s = raw.trim().trim_matches('"').trim_matches('\'');
    if s.is_empty() {
        bail!("输入为空");
    }

    // 1. Integer Unix timestamp with automatic unit detection by digit count
    if let Ok(value) = s.parse::<i128>() {
        let digits = value.unsigned_abs().to_string().len();
        let (secs, nanos, hint) = if digits <= 11 {
            (
                i64::try_from(value).map_err(|_| anyhow!("时间戳超出范围"))?,
                0u32,
                "Unix 秒",
            )
        } else if digits <= 14 {
            let secs = i64::try_from(value.div_euclid(1_000))
                .map_err(|_| anyhow!("毫秒时间戳超出范围"))?;
            let rem_ms = value.rem_euclid(1_000) as u32;
            (secs, rem_ms * 1_000_000, "Unix 毫秒")
        } else if digits <= 17 {
            let secs = i64::try_from(value.div_euclid(1_000_000))
                .map_err(|_| anyhow!("微秒时间戳超出范围"))?;
            let rem_us = value.rem_euclid(1_000_000) as u32;
            (secs, rem_us * 1_000, "Unix 微秒")
        } else {
            let secs = i64::try_from(value.div_euclid(1_000_000_000))
                .map_err(|_| anyhow!("纳秒时间戳超出范围"))?;
            let rem_ns = value.rem_euclid(1_000_000_000) as u32;
            (secs, rem_ns, "Unix 纳秒")
        };

        let utc = DateTime::<Utc>::from_timestamp(secs, nanos)
            .ok_or_else(|| anyhow!("无效的 Unix 时间戳: {s}"))?;
        return Ok((utc.with_timezone(&Local), hint));
    }

    // 2. Float Unix timestamp in seconds (e.g. 1700000000.123)
    if let Ok(float_secs) = s.parse::<f64>() {
        if float_secs.is_finite() {
            let secs = float_secs.floor() as i64;
            let nanos = ((float_secs - float_secs.floor()) * 1_000_000_000.0).round() as u32;
            if let Some(utc) = DateTime::<Utc>::from_timestamp(secs, nanos.min(999_999_999)) {
                return Ok((utc.with_timezone(&Local), "Unix 浮点秒"));
            }
        }
    }

    // 3. RFC 3339 / ISO 8601 with offset
    if let Ok(dt) = DateTime::parse_from_rfc3339(s) {
        return Ok((dt.with_timezone(&Local), "RFC 3339 / ISO 8601"));
    }

    // 4. RFC 2822
    if let Ok(dt) = DateTime::parse_from_rfc2822(s) {
        return Ok((dt.with_timezone(&Local), "RFC 2822"));
    }

    // 5. Common local datetime formats
    const DATETIME_FORMATS: &[&str] = &[
        "%Y-%m-%d %H:%M:%S%.f",
        "%Y-%m-%d %H:%M:%S",
        "%Y-%m-%d %H:%M",
        "%Y/%m/%d %H:%M:%S%.f",
        "%Y/%m/%d %H:%M:%S",
        "%Y/%m/%d %H:%M",
        "%Y-%m-%dT%H:%M:%S%.f",
        "%Y-%m-%dT%H:%M:%S",
        "%Y-%m-%dT%H:%M",
    ];
    for fmt in DATETIME_FORMATS {
        if let Ok(naive) = NaiveDateTime::parse_from_str(s, fmt) {
            let local = Local
                .from_local_datetime(&naive)
                .earliest()
                .ok_or_else(|| anyhow!("无法将本地时间映射到当前时区"))?;
            return Ok((local, "本地日期时间"));
        }
    }

    // 6. Date-only formats
    for fmt in ["%Y-%m-%d", "%Y/%m/%d"] {
        if let Ok(date) = NaiveDate::parse_from_str(s, fmt) {
            if let Some(naive) = date.and_hms_opt(0, 0, 0) {
                let local = Local
                    .from_local_datetime(&naive)
                    .earliest()
                    .ok_or_else(|| anyhow!("无法将日期映射到当前时区"))?;
                return Ok((local, "日期 (00:00:00)"));
            }
        }
    }

    bail!("无法识别的时间格式。支持 Unix 秒/毫秒/微秒、ISO 8601 或 YYYY-MM-DD HH:MM:SS")
}

fn weekday_zh(wd: Weekday) -> &'static str {
    match wd {
        Weekday::Mon => "周一",
        Weekday::Tue => "周二",
        Weekday::Wed => "周三",
        Weekday::Thu => "周四",
        Weekday::Fri => "周五",
        Weekday::Sat => "周六",
        Weekday::Sun => "周日",
    }
}

/// Format a signed `chrono::Duration` as a compact Chinese relative string.
pub fn format_relative(delta: Duration) -> String {
    let secs = delta.num_seconds();
    if secs.abs() < 5 {
        return "刚刚".to_owned();
    }
    let future = secs > 0;
    let abs = secs.unsigned_abs();
    let text = if abs < 60 {
        format!("{abs} 秒")
    } else if abs < 3600 {
        let m = abs / 60;
        let s = abs % 60;
        if s == 0 {
            format!("{m} 分钟")
        } else {
            format!("{m} 分 {s} 秒")
        }
    } else if abs < 86_400 {
        let h = abs / 3600;
        let m = (abs % 3600) / 60;
        if m == 0 {
            format!("{h} 小时")
        } else {
            format!("{h} 小时 {m} 分")
        }
    } else {
        let d = abs / 86_400;
        let h = (abs % 86_400) / 3600;
        if h == 0 {
            format!("{d} 天")
        } else {
            format!("{d} 天 {h} 小时")
        }
    };
    if future {
        format!("{text}后")
    } else {
        format!("{text}前")
    }
}

// ---------------------------------------------------------------------------
// Cron parser (standard 5-field: min hour dom month dow, plus aliases)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct CronSchedule {
    minutes: Vec<u32>,
    hours: Vec<u32>,
    doms: Vec<u32>,
    dom_any: bool,
    months: Vec<u32>,
    dows: Vec<u32>,
    dow_any: bool,
    raw_fields: [String; 5],
}

fn run_cron_at(input: &str, now: DateTime<Local>) -> TimeResult {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return ok_result(
            "请输入 5 段标准 Cron 表达式（分 时 日 月 周），例如：\n  */5 * * * *     每 5 分钟\n  0 9 * * 1-5     工作日每天 09:00\n  0 0 1 * *       每月 1 日 00:00\n  @daily          每天 00:00".to_owned(),
            "等待输入 Cron".to_owned(),
        );
    }

    let line = trimmed.lines().next().unwrap_or(trimmed).trim();
    let schedule = match parse_cron(line) {
        Ok(s) => s,
        Err(err) => return err_result(err.to_string()),
    };

    let runs = next_cron_runs(&schedule, now, 10);
    let mut out = String::new();
    let _ = writeln!(out, "表达式:     {}", schedule.raw_fields.join(" "));
    let _ = writeln!(
        out,
        "字段拆解:   分={} | 时={} | 日={} | 月={} | 周={}",
        schedule.raw_fields[0],
        schedule.raw_fields[1],
        schedule.raw_fields[2],
        schedule.raw_fields[3],
        schedule.raw_fields[4]
    );
    let _ = writeln!(out, "语义说明:   {}", describe_cron(&schedule));
    let _ = writeln!(out);
    let _ = writeln!(out, "接下来 {} 次触发时间（本地时区）:", runs.len());
    for (idx, dt) in runs.iter().enumerate() {
        let rel = format_relative(dt.signed_duration_since(now));
        let _ = writeln!(
            out,
            "  {:>2}. {} ({})   [{}]",
            idx + 1,
            dt.format("%Y-%m-%d %H:%M"),
            weekday_zh(dt.weekday()),
            rel
        );
    }
    if runs.is_empty() {
        let _ = writeln!(out, "  （未来 4 年内无匹配触发时间）");
    }

    ok_result(
        out.trim_end_matches('\n').to_owned(),
        format!("未来 {} 次触发", runs.len()),
    )
}

fn parse_cron(expr: &str) -> Result<CronSchedule> {
    let expanded = match expr.trim().to_ascii_lowercase().as_str() {
        "@yearly" | "@annually" => "0 0 1 1 *",
        "@monthly" => "0 0 1 * *",
        "@weekly" => "0 0 * * 0",
        "@daily" | "@midnight" => "0 0 * * *",
        "@hourly" => "0 * * * *",
        _ => expr.trim(),
    };

    let parts: Vec<&str> = expanded.split_whitespace().collect();
    let fields: [&str; 5] = match parts.as_slice() {
        [m, h, dom, mon, dow] => [*m, *h, *dom, *mon, *dow],
        [_sec, m, h, dom, mon, dow] => [*m, *h, *dom, *mon, *dow],
        _ => {
            bail!(
                "Cron 表达式需要 5 段（分 时 日 月 周），当前包含 {} 段",
                parts.len()
            );
        }
    };

    let minutes = parse_cron_field(fields[0], 0, 59, false, false)?;
    let hours = parse_cron_field(fields[1], 0, 23, false, false)?;
    let doms = parse_cron_field(fields[2], 1, 31, false, false)?;
    let months = parse_cron_field(fields[3], 1, 12, true, false)?;
    let mut dows = parse_cron_field(fields[4], 0, 7, false, true)?;
    for d in &mut dows {
        if *d == 7 {
            *d = 0;
        }
    }
    dows.sort_unstable();
    dows.dedup();

    Ok(CronSchedule {
        minutes,
        hours,
        doms,
        dom_any: fields[2] == "*" || fields[2] == "?",
        months,
        dows,
        dow_any: fields[4] == "*" || fields[4] == "?",
        raw_fields: [
            fields[0].to_owned(),
            fields[1].to_owned(),
            fields[2].to_owned(),
            fields[3].to_owned(),
            fields[4].to_owned(),
        ],
    })
}

fn parse_cron_field(
    field: &str,
    min: u32,
    max: u32,
    allow_month_names: bool,
    allow_dow_names: bool,
) -> Result<Vec<u32>> {
    let mut values = Vec::new();
    for item in field.split(',') {
        let item = item.trim();
        if item.is_empty() {
            bail!("Cron 字段存在空片段: `{field}`");
        }
        let (base, step) = if let Some((l, r)) = item.split_once('/') {
            let step: u32 = r
                .parse()
                .map_err(|_| anyhow!("无效的步长 `{r}`（位于 `{field}`）"))?;
            if step == 0 {
                bail!("步长不能为 0（位于 `{field}`）");
            }
            (l, step)
        } else {
            (item, 1)
        };

        let (start, end) = if base == "*" || base == "?" {
            (min, max)
        } else if let Some((a, b)) = base.split_once('-') {
            let start = parse_cron_atom(a, min, max, allow_month_names, allow_dow_names)?;
            let end = parse_cron_atom(b, min, max, allow_month_names, allow_dow_names)?;
            if start > end {
                bail!("区间起止非法 `{base}`（起值大于止值）");
            }
            (start, end)
        } else {
            let single = parse_cron_atom(base, min, max, allow_month_names, allow_dow_names)?;
            if step > 1 {
                (single, max)
            } else {
                (single, single)
            }
        };

        let mut v = start;
        while v <= end {
            values.push(v);
            match v.checked_add(step) {
                Some(next) => v = next,
                None => break,
            }
        }
    }
    values.sort_unstable();
    values.dedup();
    if values.is_empty() {
        bail!("Cron 字段 `{field}` 未匹配任何值");
    }
    Ok(values)
}

fn parse_cron_atom(
    token: &str,
    min: u32,
    max: u32,
    allow_month_names: bool,
    allow_dow_names: bool,
) -> Result<u32> {
    let upper = token.trim().to_ascii_uppercase();
    if allow_month_names {
        let named = match upper.as_str() {
            "JAN" => Some(1),
            "FEB" => Some(2),
            "MAR" => Some(3),
            "APR" => Some(4),
            "MAY" => Some(5),
            "JUN" => Some(6),
            "JUL" => Some(7),
            "AUG" => Some(8),
            "SEP" => Some(9),
            "OCT" => Some(10),
            "NOV" => Some(11),
            "DEC" => Some(12),
            _ => None,
        };
        if let Some(v) = named {
            return Ok(v);
        }
    }
    if allow_dow_names {
        let named = match upper.as_str() {
            "SUN" => Some(0),
            "MON" => Some(1),
            "TUE" => Some(2),
            "WED" => Some(3),
            "THU" => Some(4),
            "FRI" => Some(5),
            "SAT" => Some(6),
            _ => None,
        };
        if let Some(v) = named {
            return Ok(v);
        }
    }
    let n: u32 = upper
        .parse()
        .map_err(|_| anyhow!("无效的 Cron 数值 `{token}`"))?;
    if n < min || n > max {
        bail!("Cron 数值 `{token}` 超出允许范围 {min}..={max}");
    }
    Ok(n)
}

fn next_cron_runs(
    schedule: &CronSchedule,
    now: DateTime<Local>,
    count: usize,
) -> Vec<DateTime<Local>> {
    let mut results = Vec::with_capacity(count);
    // Start at the next whole minute after `now`.
    let start_naive = (now.naive_local() + Duration::minutes(1))
        .with_second(0)
        .and_then(|dt| dt.with_nanosecond(0))
        .unwrap_or_else(|| now.naive_local() + Duration::minutes(1));

    let max_year = start_naive.year() + 4;
    let mut cur = start_naive;

    while results.len() < count && cur.year() <= max_year {
        // 1. Month
        if !schedule.months.contains(&cur.month()) {
            let next_month = schedule.months.iter().copied().find(|&m| m > cur.month());
            let (year, month) = match next_month {
                Some(m) => (cur.year(), m),
                None => (cur.year() + 1, schedule.months[0]),
            };
            match NaiveDate::from_ymd_opt(year, month, 1).and_then(|d| d.and_hms_opt(0, 0, 0)) {
                Some(next) => {
                    cur = next;
                    continue;
                }
                None => break,
            }
        }

        // 2. Day of month / Day of week (standard cron OR semantics when both restricted)
        let dom_match = schedule.doms.contains(&cur.day());
        let dow_num = cur.weekday().num_days_from_sunday();
        let dow_match = schedule.dows.contains(&dow_num);
        let day_ok = match (schedule.dom_any, schedule.dow_any) {
            (true, true) => true,
            (false, true) => dom_match,
            (true, false) => dow_match,
            (false, false) => dom_match || dow_match,
        };
        if !day_ok {
            let next_day = cur.date().succ_opt().and_then(|d| d.and_hms_opt(0, 0, 0));
            match next_day {
                Some(next) => {
                    cur = next;
                    continue;
                }
                None => break,
            }
        }

        // 3. Hour
        if !schedule.hours.contains(&cur.hour()) {
            if let Some(&h) = schedule.hours.iter().find(|&&h| h > cur.hour()) {
                if let Some(next) = cur.date().and_hms_opt(h, 0, 0) {
                    cur = next;
                    continue;
                }
            }
            match cur.date().succ_opt().and_then(|d| d.and_hms_opt(0, 0, 0)) {
                Some(next) => {
                    cur = next;
                    continue;
                }
                None => break,
            }
        }

        // 4. Minute
        if !schedule.minutes.contains(&cur.minute()) {
            if let Some(&m) = schedule.minutes.iter().find(|&&m| m > cur.minute()) {
                if let Some(next) = cur.date().and_hms_opt(cur.hour(), m, 0) {
                    cur = next;
                    continue;
                }
            }
            cur += Duration::hours(1);
            cur = cur.with_minute(0).unwrap_or(cur);
            continue;
        }

        if let Some(local_dt) = Local.from_local_datetime(&cur).earliest() {
            results.push(local_dt);
        }
        cur += Duration::minutes(1);
    }

    results
}

fn describe_cron(s: &CronSchedule) -> String {
    let [m, h, dom, mon, dow] = &s.raw_fields;
    let mut parts = Vec::new();
    if mon != "*" {
        parts.push(format!("{mon} 月"));
    }
    if dow != "*" && dow != "?" {
        parts.push(format!("周 {dow}"));
    }
    if dom != "*" && dom != "?" {
        parts.push(format!("每月 {dom} 日"));
    }
    if h == "*" && m.starts_with("*/") {
        parts.push(format!("每 {} 分钟", &m[2..]));
    } else if h == "*" && m == "*" {
        parts.push("每分钟".to_owned());
    } else if h == "*" {
        parts.push(format!("每小时第 {m} 分"));
    } else if m == "0" && h.starts_with("*/") {
        parts.push(format!("每 {} 小时整点", &h[2..]));
    } else {
        parts.push(format!("{h} 时 {m} 分"));
    }
    if parts.is_empty() {
        "按规则触发".to_owned()
    } else {
        parts.join("，")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixed_now() -> DateTime<Local> {
        let utc = DateTime::<Utc>::from_timestamp(1_700_000_000, 0).unwrap();
        utc.with_timezone(&Local)
    }

    #[test]
    fn parses_seconds_and_milliseconds_timestamps() {
        let now = fixed_now();
        let secs_res = run_time_tool_at("1700000000", TimeMode::Timestamp, now);
        assert!(secs_res.error.is_none());
        assert!(secs_res.output.contains("Unix 秒"));
        assert!(secs_res.output.contains("1700000000000"));

        let ms_res = run_time_tool_at("1700000000123", TimeMode::Timestamp, now);
        assert!(ms_res.error.is_none());
        assert!(ms_res.output.contains("Unix 毫秒"));
    }

    #[test]
    fn parses_iso_and_batch_lines() {
        let now = fixed_now();
        let iso = run_time_tool_at("2023-11-14T22:13:20Z", TimeMode::Timestamp, now);
        assert!(iso.error.is_none());
        assert!(iso.output.contains("1700000000"));

        let batch = run_time_tool_at("1700000000\n2023-11-14T22:13:20Z", TimeMode::Timestamp, now);
        assert!(batch.error.is_none());
        assert_eq!(batch.output_lines.len(), 2);
        assert!(batch.summary.contains("批量转换 2 条"));
    }

    #[test]
    fn parses_cron_and_computes_next_runs() {
        let now = fixed_now();
        let res = run_time_tool_at("*/15 * * * *", TimeMode::Cron, now);
        assert!(res.error.is_none());
        assert!(res.output.contains("每 15 分钟"));
        assert!(res.summary.contains("未来 10 次触发"));

        let bad = run_time_tool_at("99 * * * *", TimeMode::Cron, now);
        assert!(bad.error.is_some());
    }
}
