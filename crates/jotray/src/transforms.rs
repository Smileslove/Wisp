//! Developer micro-utilities and command registry for the Command Palette (`⌘K` / `⌘⇧P`).
//!
//! All text transformations are pure functions operating on UTF-8 strings so they can be
//! applied atomically to either the active selection or the full active block inside one
//! undoable editor transaction.

use anyhow::{anyhow, bail, Context, Result};
use chrono::{DateTime, Local, NaiveDate, NaiveDateTime, TimeZone, Utc};
use std::collections::HashSet;
use uuid::Uuid;

/// Stable identifier for every built-in Command Palette action.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum PaletteCommandId {
    JsonFormat,
    JsonMinify,
    JsonEscape,
    JsonUnescape,
    Base64Encode,
    Base64Decode,
    UrlEncode,
    UrlDecode,
    TimestampToDate,
    DateToTimestamp,
    LinesSortAsc,
    LinesSortDesc,
    LinesDedupe,
    LinesRemoveEmpty,
    LinesTrim,
    GenerateUuid,
    InsertTimestampSec,
    InsertTimestampMs,
    InsertIsoNow,
    NewMathBlock,
    SwitchToMathBlock,
    BlockCopy,
    BlockToggleCollapse,
    BlockMoveUp,
    BlockMoveDown,
    ToolOpenDiff,
    ToolDiffSendLeft,
    ToolDiffSendRight,
    AppFormat,
    AppNewNote,
    AppNewBlock,
    AppToggleTheme,
    AppToggleSidebar,
    AppToggleAlwaysOnTop,
    AppToggleWordWrap,
    AppOpenSettings,
}

impl PaletteCommandId {
    /// Stable string identifier for UI views and diagnostics.
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::JsonFormat => "json.format",
            Self::JsonMinify => "json.minify",
            Self::JsonEscape => "json.escape",
            Self::JsonUnescape => "json.unescape",
            Self::Base64Encode => "base64.encode",
            Self::Base64Decode => "base64.decode",
            Self::UrlEncode => "url.encode",
            Self::UrlDecode => "url.decode",
            Self::TimestampToDate => "time.to_date",
            Self::DateToTimestamp => "time.to_timestamp",
            Self::LinesSortAsc => "lines.sort_asc",
            Self::LinesSortDesc => "lines.sort_desc",
            Self::LinesDedupe => "lines.dedupe",
            Self::LinesRemoveEmpty => "lines.remove_empty",
            Self::LinesTrim => "lines.trim",
            Self::GenerateUuid => "gen.uuid",
            Self::InsertTimestampSec => "gen.timestamp_sec",
            Self::InsertTimestampMs => "gen.timestamp_ms",
            Self::InsertIsoNow => "gen.iso_now",
            Self::NewMathBlock => "math.new_block",
            Self::SwitchToMathBlock => "math.switch_block",
            Self::BlockCopy => "block.copy",
            Self::BlockToggleCollapse => "block.toggle_collapse",
            Self::BlockMoveUp => "block.move_up",
            Self::BlockMoveDown => "block.move_down",
            Self::ToolOpenDiff => "tool.diff",
            Self::ToolDiffSendLeft => "tool.diff_send_left",
            Self::ToolDiffSendRight => "tool.diff_send_right",
            Self::AppFormat => "app.format",
            Self::AppNewNote => "app.new_note",
            Self::AppNewBlock => "app.new_block",
            Self::AppToggleTheme => "app.toggle_theme",
            Self::AppToggleSidebar => "app.toggle_sidebar",
            Self::AppToggleAlwaysOnTop => "app.toggle_always_on_top",
            Self::AppToggleWordWrap => "app.toggle_word_wrap",
            Self::AppOpenSettings => "app.open_settings",
        }
    }
}

/// Static metadata for one Command Palette entry.
#[derive(Debug, Clone, Copy)]
struct PaletteCommandSpec {
    id: PaletteCommandId,
    category: &'static str,
    label: &'static str,
    keywords: &'static str,
    mac_shortcut: &'static str,
    other_shortcut: &'static str,
}

const COMMANDS: &[PaletteCommandSpec] = &[
    PaletteCommandSpec {
        id: PaletteCommandId::JsonFormat,
        category: "JSON",
        label: "JSON 格式化（美化）",
        keywords: "json format pretty beautify indent 格式化 美化",
        mac_shortcut: "",
        other_shortcut: "",
    },
    PaletteCommandSpec {
        id: PaletteCommandId::JsonMinify,
        category: "JSON",
        label: "JSON 压缩（单行）",
        keywords: "json minify compact compress 压缩 单行",
        mac_shortcut: "",
        other_shortcut: "",
    },
    PaletteCommandSpec {
        id: PaletteCommandId::JsonEscape,
        category: "JSON",
        label: "JSON 字符串转义",
        keywords: "json escape string 转义",
        mac_shortcut: "",
        other_shortcut: "",
    },
    PaletteCommandSpec {
        id: PaletteCommandId::JsonUnescape,
        category: "JSON",
        label: "JSON 字符串反转义",
        keywords: "json unescape string 反转义 还原",
        mac_shortcut: "",
        other_shortcut: "",
    },
    PaletteCommandSpec {
        id: PaletteCommandId::Base64Encode,
        category: "编码",
        label: "Base64 编码",
        keywords: "base64 b64 encode 编码",
        mac_shortcut: "",
        other_shortcut: "",
    },
    PaletteCommandSpec {
        id: PaletteCommandId::Base64Decode,
        category: "编码",
        label: "Base64 解码",
        keywords: "base64 b64 decode jwt 解码",
        mac_shortcut: "",
        other_shortcut: "",
    },
    PaletteCommandSpec {
        id: PaletteCommandId::UrlEncode,
        category: "编码",
        label: "URL 编码",
        keywords: "url uri percent encode 编码",
        mac_shortcut: "",
        other_shortcut: "",
    },
    PaletteCommandSpec {
        id: PaletteCommandId::UrlDecode,
        category: "编码",
        label: "URL 解码",
        keywords: "url uri percent decode 解码",
        mac_shortcut: "",
        other_shortcut: "",
    },
    PaletteCommandSpec {
        id: PaletteCommandId::TimestampToDate,
        category: "时间",
        label: "时间戳 → 本地日期时间",
        keywords: "timestamp ts unix epoch date time 时间戳 日期",
        mac_shortcut: "",
        other_shortcut: "",
    },
    PaletteCommandSpec {
        id: PaletteCommandId::DateToTimestamp,
        category: "时间",
        label: "日期时间 → Unix 时间戳",
        keywords: "date time to timestamp ts unix epoch 日期 时间戳",
        mac_shortcut: "",
        other_shortcut: "",
    },
    PaletteCommandSpec {
        id: PaletteCommandId::LinesSortAsc,
        category: "文本",
        label: "行排序（升序 A → Z）",
        keywords: "sort lines asc 排序 升序",
        mac_shortcut: "",
        other_shortcut: "",
    },
    PaletteCommandSpec {
        id: PaletteCommandId::LinesSortDesc,
        category: "文本",
        label: "行排序（降序 Z → A）",
        keywords: "sort lines desc reverse 排序 降序 倒序",
        mac_shortcut: "",
        other_shortcut: "",
    },
    PaletteCommandSpec {
        id: PaletteCommandId::LinesDedupe,
        category: "文本",
        label: "行去重（保留顺序）",
        keywords: "dedupe unique uniq lines 去重 唯一",
        mac_shortcut: "",
        other_shortcut: "",
    },
    PaletteCommandSpec {
        id: PaletteCommandId::LinesRemoveEmpty,
        category: "文本",
        label: "移除空行",
        keywords: "remove empty blank lines 空行 清理",
        mac_shortcut: "",
        other_shortcut: "",
    },
    PaletteCommandSpec {
        id: PaletteCommandId::LinesTrim,
        category: "文本",
        label: "去除每行首尾空白",
        keywords: "trim whitespace strip lines 空白 空格",
        mac_shortcut: "",
        other_shortcut: "",
    },
    PaletteCommandSpec {
        id: PaletteCommandId::GenerateUuid,
        category: "生成",
        label: "生成 UUID v4",
        keywords: "uuid guid generate v4 生成",
        mac_shortcut: "",
        other_shortcut: "",
    },
    PaletteCommandSpec {
        id: PaletteCommandId::InsertTimestampSec,
        category: "生成",
        label: "插入当前 Unix 时间戳（秒）",
        keywords: "now timestamp ts unix sec seconds 当前 时间戳 秒",
        mac_shortcut: "",
        other_shortcut: "",
    },
    PaletteCommandSpec {
        id: PaletteCommandId::InsertTimestampMs,
        category: "生成",
        label: "插入当前 Unix 时间戳（毫秒）",
        keywords: "now timestamp ts unix ms millis 当前 时间戳 毫秒",
        mac_shortcut: "",
        other_shortcut: "",
    },
    PaletteCommandSpec {
        id: PaletteCommandId::InsertIsoNow,
        category: "生成",
        label: "插入当前 ISO 8601 时间",
        keywords: "now iso8601 rfc3339 date time 当前 日期 时间",
        mac_shortcut: "",
        other_shortcut: "",
    },
    PaletteCommandSpec {
        id: PaletteCommandId::NewMathBlock,
        category: "计算",
        label: "新建计算块（Math）",
        keywords: "math calc calculator block new 新建 计算块 算术",
        mac_shortcut: "",
        other_shortcut: "",
    },
    PaletteCommandSpec {
        id: PaletteCommandId::SwitchToMathBlock,
        category: "计算",
        label: "切换当前块为计算块（Math）",
        keywords: "math calc calculator mode language 切换 计算块 算术",
        mac_shortcut: "",
        other_shortcut: "",
    },
    PaletteCommandSpec {
        id: PaletteCommandId::BlockCopy,
        category: "块",
        label: "复制当前块全文",
        keywords: "copy block all text 复制 整块 全文",
        mac_shortcut: "",
        other_shortcut: "",
    },
    PaletteCommandSpec {
        id: PaletteCommandId::BlockToggleCollapse,
        category: "块",
        label: "折叠 / 展开当前块",
        keywords: "collapse fold expand unfold block 折叠 展开 收起 块",
        mac_shortcut: "",
        other_shortcut: "",
    },
    PaletteCommandSpec {
        id: PaletteCommandId::BlockMoveUp,
        category: "块",
        label: "上移当前块",
        keywords: "move reorder block up 上移 调整顺序 块",
        mac_shortcut: "⌥⌘↑",
        other_shortcut: "Ctrl+Alt+Up",
    },
    PaletteCommandSpec {
        id: PaletteCommandId::BlockMoveDown,
        category: "块",
        label: "下移当前块",
        keywords: "move reorder block down 下移 调整顺序 块",
        mac_shortcut: "⌥⌘↓",
        other_shortcut: "Ctrl+Alt+Down",
    },
    PaletteCommandSpec {
        id: PaletteCommandId::ToolOpenDiff,
        category: "工具",
        label: "打开工具箱：文本对比（Diff）",
        keywords: "diff compare tools workbench 对比 比较 差异 工具箱",
        mac_shortcut: "",
        other_shortcut: "",
    },
    PaletteCommandSpec {
        id: PaletteCommandId::ToolDiffSendLeft,
        category: "工具",
        label: "发送当前块到文本对比（左侧）",
        keywords: "diff compare left send block 对比 左侧 原文本",
        mac_shortcut: "",
        other_shortcut: "",
    },
    PaletteCommandSpec {
        id: PaletteCommandId::ToolDiffSendRight,
        category: "工具",
        label: "发送当前块到文本对比（右侧）",
        keywords: "diff compare right send block 对比 右侧 新文本",
        mac_shortcut: "",
        other_shortcut: "",
    },
    PaletteCommandSpec {
        id: PaletteCommandId::AppFormat,
        category: "编辑",
        label: "格式化选区 / 当前块",
        keywords: "format prettier dprint 格式化",
        mac_shortcut: "⇧⌥F",
        other_shortcut: "Shift+Alt+F",
    },
    PaletteCommandSpec {
        id: PaletteCommandId::AppNewNote,
        category: "笔记",
        label: "新建笔记",
        keywords: "new note document 新建 笔记",
        mac_shortcut: "⌘N",
        other_shortcut: "Ctrl+N",
    },
    PaletteCommandSpec {
        id: PaletteCommandId::AppNewBlock,
        category: "笔记",
        label: "新建块",
        keywords: "new block split 新建 块",
        mac_shortcut: "⌘⇧N",
        other_shortcut: "Ctrl+Shift+N",
    },
    PaletteCommandSpec {
        id: PaletteCommandId::AppToggleTheme,
        category: "界面",
        label: "切换深色 / 浅色主题",
        keywords: "theme dark light night day 主题 深色 浅色",
        mac_shortcut: "",
        other_shortcut: "",
    },
    PaletteCommandSpec {
        id: PaletteCommandId::AppToggleSidebar,
        category: "界面",
        label: "显示 / 隐藏侧栏",
        keywords: "sidebar panel toggle 侧栏 边栏",
        mac_shortcut: "⌘B",
        other_shortcut: "Ctrl+B",
    },
    PaletteCommandSpec {
        id: PaletteCommandId::AppToggleAlwaysOnTop,
        category: "界面",
        label: "切换始终置顶（钉住 / 失焦自动隐藏）",
        keywords: "pin always on top float blur hide 置顶 钉住 失焦 自动隐藏",
        mac_shortcut: "",
        other_shortcut: "",
    },
    PaletteCommandSpec {
        id: PaletteCommandId::AppToggleWordWrap,
        category: "编辑",
        label: "切换自动换行",
        keywords: "wrap word wrap line 换行",
        mac_shortcut: "⌥Z",
        other_shortcut: "Alt+Z",
    },
    PaletteCommandSpec {
        id: PaletteCommandId::AppOpenSettings,
        category: "界面",
        label: "打开设置",
        keywords: "settings preferences config 设置 偏好",
        mac_shortcut: "⌘,",
        other_shortcut: "Ctrl+,",
    },
];

/// Materialized row displayed in the Command Palette after filtering and live previews.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PaletteEntry {
    pub(crate) id: PaletteCommandId,
    pub(crate) category: &'static str,
    pub(crate) label: &'static str,
    pub(crate) hint: String,
    /// Optional pure computed preview value (e.g. converted timestamp) copyable with `⌘C`.
    pub(crate) copy_preview: Option<String>,
}

/// Filter and rank Command Palette entries for `query`, attaching live previews when
/// `sample_input` (active selection or short block) matches a convertible value.
pub(crate) fn filter_palette_commands(
    query: &str,
    sample_input: Option<&str>,
) -> Vec<PaletteEntry> {
    let trimmed = query.trim().to_lowercase();
    let tokens: Vec<&str> = trimmed.split_whitespace().collect();

    let ts_preview = sample_input.and_then(|input| timestamp_to_local_date(input).ok());
    let date_preview = sample_input.and_then(|input| date_to_timestamp_secs(input).ok());

    let mut ranked: Vec<(i32, usize, PaletteEntry)> = Vec::new();
    for (index, spec) in COMMANDS.iter().enumerate() {
        let score = if tokens.is_empty() {
            // When query is empty, float live-preview time conversions to the top so
            // selecting a timestamp and pressing ⌘K immediately offers the conversion.
            if spec.id == PaletteCommandId::TimestampToDate && ts_preview.is_some() {
                1000
            } else if spec.id == PaletteCommandId::DateToTimestamp && date_preview.is_some() {
                990
            } else {
                0
            }
        } else {
            match score_command(spec, &tokens) {
                Some(score) => score,
                None => continue,
            }
        };

        let (hint, copy_preview) = match spec.id {
            PaletteCommandId::TimestampToDate => {
                if let Some(ref preview) = ts_preview {
                    (format!("→ {preview}"), Some(preview.clone()))
                } else {
                    (String::new(), None)
                }
            }
            PaletteCommandId::DateToTimestamp => {
                if let Some(ref preview) = date_preview {
                    (format!("→ {preview}"), Some(preview.clone()))
                } else {
                    (String::new(), None)
                }
            }
            PaletteCommandId::InsertTimestampSec => {
                let now = Utc::now().timestamp().to_string();
                (now.clone(), Some(now))
            }
            _ => {
                let shortcut = if cfg!(target_os = "macos") {
                    spec.mac_shortcut
                } else {
                    spec.other_shortcut
                };
                (shortcut.to_string(), None)
            }
        };

        ranked.push((
            score,
            index,
            PaletteEntry {
                id: spec.id,
                category: spec.category,
                label: spec.label,
                hint,
                copy_preview,
            },
        ));
    }

    ranked.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    ranked.into_iter().map(|(_, _, entry)| entry).collect()
}

fn score_command(spec: &PaletteCommandSpec, tokens: &[&str]) -> Option<i32> {
    let label = spec.label.to_lowercase();
    let category = spec.category.to_lowercase();
    let keywords = spec.keywords.to_lowercase();
    let id = spec.id.as_str();

    let mut total = 0_i32;
    for token in tokens {
        let token_score = if label.starts_with(token) {
            120
        } else if label.contains(token) {
            90
        } else if category == *token {
            85
        } else if keywords
            .split_whitespace()
            .any(|word| word.starts_with(token))
        {
            80
        } else if keywords.contains(token) || id.contains(token) {
            60
        } else if is_subsequence(token, &label) || is_subsequence(token, &keywords) {
            30
        } else {
            return None;
        };
        total += token_score;
    }
    Some(total)
}

fn is_subsequence(needle: &str, haystack: &str) -> bool {
    let mut needle_chars = needle.chars();
    let Some(mut expected) = needle_chars.next() else {
        return true;
    };
    for ch in haystack.chars() {
        if ch == expected {
            match needle_chars.next() {
                Some(next) => expected = next,
                None => return true,
            }
        }
    }
    false
}

/// Apply a pure text transformation command to `input`.
pub(crate) fn apply_text_transform(id: PaletteCommandId, input: &str) -> Result<String> {
    match id {
        PaletteCommandId::JsonFormat => json_format(input),
        PaletteCommandId::JsonMinify => json_minify(input),
        PaletteCommandId::JsonEscape => Ok(json_escape(input)),
        PaletteCommandId::JsonUnescape => json_unescape(input),
        PaletteCommandId::Base64Encode => Ok(base64_encode(input.as_bytes())),
        PaletteCommandId::Base64Decode => base64_decode_utf8(input),
        PaletteCommandId::UrlEncode => Ok(url_encode(input)),
        PaletteCommandId::UrlDecode => url_decode(input),
        PaletteCommandId::TimestampToDate => timestamp_to_local_date(input),
        PaletteCommandId::DateToTimestamp => date_to_timestamp_secs(input),
        PaletteCommandId::LinesSortAsc => Ok(sort_lines(input, false)),
        PaletteCommandId::LinesSortDesc => Ok(sort_lines(input, true)),
        PaletteCommandId::LinesDedupe => Ok(dedupe_lines(input)),
        PaletteCommandId::LinesRemoveEmpty => Ok(remove_empty_lines(input)),
        PaletteCommandId::LinesTrim => Ok(trim_lines(input)),
        _ => bail!("command {} is not a text transformation", id.as_str()),
    }
}

/// Produce text for a generator command (inserted at cursor or replacing selection).
pub(crate) fn generate_value(id: PaletteCommandId) -> Option<String> {
    match id {
        PaletteCommandId::GenerateUuid => Some(Uuid::new_v4().to_string()),
        PaletteCommandId::InsertTimestampSec => Some(Utc::now().timestamp().to_string()),
        PaletteCommandId::InsertTimestampMs => Some(Utc::now().timestamp_millis().to_string()),
        PaletteCommandId::InsertIsoNow => {
            Some(Local::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, false))
        }
        _ => None,
    }
}

/// Format JSON with 2-space indentation.
pub(crate) fn json_format(input: &str) -> Result<String> {
    let value: serde_json::Value =
        serde_json::from_str(input.trim()).context("内容不是有效的 JSON")?;
    serde_json::to_string_pretty(&value).context("JSON 格式化失败")
}

/// Minify JSON onto a single compact line.
pub(crate) fn json_minify(input: &str) -> Result<String> {
    let value: serde_json::Value =
        serde_json::from_str(input.trim()).context("内容不是有效的 JSON")?;
    serde_json::to_string(&value).context("JSON 压缩失败")
}

/// Escape raw text as a JSON string literal's inner content (without outer quotes).
pub(crate) fn json_escape(input: &str) -> String {
    match serde_json::to_string(input) {
        Ok(quoted) if quoted.len() >= 2 => quoted[1..quoted.len() - 1].to_string(),
        Ok(other) => other,
        Err(_) => input.to_string(),
    }
}

/// Unescape either a quoted JSON string (`"..."`) or raw JSON-escaped text (`{\"a\":1}`).
pub(crate) fn json_unescape(input: &str) -> Result<String> {
    let trimmed = input.trim();
    if trimmed.starts_with('"') && trimmed.ends_with('"') && trimmed.len() >= 2 {
        return serde_json::from_str::<String>(trimmed).context("不是有效的 JSON 转义字符串");
    }
    let wrapped = format!("\"{input}\"");
    serde_json::from_str::<String>(&wrapped).context("无法反转义 JSON 字符串")
}

/// Encode bytes to standard RFC 4648 Base64.
pub(crate) fn base64_encode(bytes: &[u8]) -> String {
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
pub(crate) fn base64_decode_utf8(input: &str) -> Result<String> {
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
pub(crate) fn url_encode(input: &str) -> String {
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
pub(crate) fn url_decode(input: &str) -> Result<String> {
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
pub(crate) fn timestamp_to_local_date(input: &str) -> Result<String> {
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
pub(crate) fn date_to_timestamp_secs(input: &str) -> Result<String> {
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
pub(crate) fn sort_lines(input: &str, descending: bool) -> String {
    let (sep, trailing) = detect_line_ending(input);
    let mut lines: Vec<&str> = split_logical_lines(input);
    lines.sort();
    if descending {
        lines.reverse();
    }
    join_logical_lines(&lines, sep, trailing)
}

/// Remove duplicate lines while preserving the first occurrence order.
pub(crate) fn dedupe_lines(input: &str) -> String {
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
pub(crate) fn remove_empty_lines(input: &str) -> String {
    let (sep, trailing) = detect_line_ending(input);
    let out: Vec<&str> = split_logical_lines(input)
        .into_iter()
        .filter(|line| !line.trim().is_empty())
        .collect();
    join_logical_lines(&out, sep, trailing)
}

/// Trim leading and trailing whitespace on every line.
pub(crate) fn trim_lines(input: &str) -> String {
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
        let encoded = base64_encode("你好 Jotray!".as_bytes());
        assert_eq!(
            base64_decode_utf8(&encoded).expect("decode standard"),
            "你好 Jotray!"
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

    #[test]
    fn filter_palette_commands_ranks_fuzzy_queries_and_previews_timestamps() {
        let results = filter_palette_commands("b64 dec", None);
        assert_eq!(
            results.first().map(|e| e.id),
            Some(PaletteCommandId::Base64Decode)
        );

        let ts_results = filter_palette_commands("", Some("1733282849"));
        assert_eq!(
            ts_results.first().map(|e| e.id),
            Some(PaletteCommandId::TimestampToDate)
        );
        assert!(ts_results[0].hint.starts_with("→ "));
        assert!(ts_results[0].copy_preview.is_some());
    }
}
