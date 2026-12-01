// SPDX-License-Identifier: MIT OR Apache-2.0

use jotray_syntax::Language;
use std::ops::Range;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// Maximum UTF-8 input size accepted by the interactive formatter registry.
pub const MAX_FORMAT_INPUT_BYTES: usize = 4 * 1024 * 1024;

/// Maximum UTF-8 output size accepted from a formatter provider.
pub const MAX_FORMAT_OUTPUT_BYTES: usize = 16 * 1024 * 1024;

/// Stable identifier for one formatter provider.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FormatterId(pub &'static str);

/// Whether a block language came from content detection or an explicit choice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LanguageOrigin {
    /// The effective language was detected from the current block text.
    Automatic,
    /// The user explicitly selected the language.
    Manual,
}

/// A directional selection expressed as Unicode-scalar offsets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CharSelection {
    /// Fixed end of the selection.
    pub anchor: usize,
    /// Moving/caret end of the selection.
    pub head: usize,
}

impl CharSelection {
    /// Construct a directional selection.
    pub const fn new(anchor: usize, head: usize) -> Self {
        Self { anchor, head }
    }

    /// Construct a collapsed caret.
    pub const fn caret(at: usize) -> Self {
        Self::new(at, at)
    }
}

/// Portion of a block to format.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FormatScope {
    /// Format the complete block.
    WholeBlock,
    /// Format a complete syntactic value within this character range.
    Selection(Range<usize>),
}

/// Indentation requested by the editor settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IndentStyle {
    /// Indent with one tab per level.
    Tabs,
    /// Indent with the given number of spaces per level.
    Spaces(u8),
}

impl IndentStyle {
    pub(crate) fn unit(self) -> String {
        match self {
            Self::Tabs => "\t".to_owned(),
            Self::Spaces(width) => " ".repeat(usize::from(width.clamp(1, 8))),
        }
    }
}

/// Line-ending convention preserved across formatting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineEnding {
    /// Line feed.
    Lf,
    /// Carriage return followed by line feed.
    CrLf,
}

impl LineEnding {
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Lf => "\n",
            Self::CrLf => "\r\n",
        }
    }
}

/// Style settings supplied to a formatter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FormatStyle {
    /// Indentation convention.
    pub indent: IndentStyle,
    /// Line-ending convention.
    pub line_ending: LineEnding,
}

impl Default for FormatStyle {
    fn default() -> Self {
        Self {
            indent: IndentStyle::Spaces(4),
            line_ending: LineEnding::Lf,
        }
    }
}

/// Immutable input to one formatting provider.
#[derive(Debug, Clone)]
pub struct FormatRequest {
    /// Effective syntax language. This is resolved before provider selection.
    pub language: Language,
    /// Whether that effective language was automatic or explicit.
    pub language_origin: LanguageOrigin,
    /// Original manual hint when one exists; it is never interpreted as a file path.
    pub raw_language_hint: Option<Arc<str>>,
    /// Complete block text.
    pub text: Arc<str>,
    /// Current live selection to map through formatting edits.
    pub selection: CharSelection,
    /// Requested formatting scope.
    pub scope: FormatScope,
    /// Editor formatting preferences.
    pub style: FormatStyle,
}

/// One verified replacement expressed in the original text's character offsets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormatEdit {
    /// Removed character range in the original text.
    pub range: Range<usize>,
    /// Expected original text. The editor must verify it before applying the batch.
    pub removed: String,
    /// Replacement text.
    pub replacement: String,
}

/// Successful formatter result.
///
/// Providers may construct edits in any order. [`crate::FormatterRegistry`]
/// validates them and returns `Changed` edits in stable descending offset order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FormatOutcome {
    /// The block already has the requested layout.
    Unchanged {
        /// Provider that inspected the block.
        formatter: FormatterId,
    },
    /// A set of replacements and mapped selection.
    Changed {
        /// Provider that produced the result.
        formatter: FormatterId,
        /// Replacements in descending character-offset order after registry validation.
        edits: Vec<FormatEdit>,
        /// Selection after applying every edit.
        selection: CharSelection,
    },
}

/// Stable formatting failure categories suitable for controller/UI mapping.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FormatError {
    /// The source exceeds the bounded interactive formatting budget.
    InputTooLarge {
        /// Source size in UTF-8 bytes.
        actual_bytes: usize,
        /// Maximum accepted source size in UTF-8 bytes.
        limit_bytes: usize,
    },
    /// A provider produced output beyond the accepted formatting budget.
    OutputTooLarge {
        /// Result size in UTF-8 bytes.
        actual_bytes: usize,
        /// Maximum accepted result size in UTF-8 bytes.
        limit_bytes: usize,
    },
    /// A bundled formatter rejected syntactically invalid or unsupported input.
    FormatterRejected {
        /// Stable formatter identity.
        formatter: FormatterId,
        /// Sanitized, bounded diagnostic text.
        diagnostic: String,
        /// Whether the original diagnostic exceeded the retained budget.
        truncated: bool,
    },
    /// The requested external formatter is not installed in an absolute PATH entry.
    ExternalToolUnavailable {
        /// Stable executable name.
        tool: &'static str,
    },
    /// Safe process-tree supervision is not implemented on this platform.
    ExternalToolUnsupportedPlatform {
        /// Stable executable name.
        tool: &'static str,
    },
    /// The external formatter could not be started or supervised.
    ExternalToolSpawnFailed {
        /// Stable executable name.
        tool: &'static str,
    },
    /// The external formatter exceeded its fixed interactive deadline.
    ExternalToolTimedOut {
        /// Stable executable name.
        tool: &'static str,
        /// Deadline in milliseconds.
        timeout_ms: u64,
    },
    /// The external formatter rejected the input or exited unsuccessfully.
    ExternalToolFailed {
        /// Stable executable name.
        tool: &'static str,
        /// Process exit code when the platform supplied one.
        exit_code: Option<i32>,
        /// Sanitized, bounded diagnostic text.
        diagnostic: String,
        /// Whether the original diagnostic exceeded the retained budget.
        truncated: bool,
    },
    /// The external formatter produced stdout that was not valid UTF-8.
    ExternalToolInvalidUtf8 {
        /// Stable executable name.
        tool: &'static str,
    },
    /// No registered provider supports the effective language.
    UnsupportedLanguage(Language),
    /// The provider cannot format the requested scope.
    UnsupportedScope,
    /// The requested character range or selection lies outside the input.
    InvalidRange,
    /// No JSON value was present in the requested range.
    JsonNotFound,
    /// Strict JSON syntax is invalid at this character offset.
    InvalidJson { offset: usize },
    /// The JSON value ended before it was complete.
    IncompleteJson,
    /// JSON nesting exceeded the bounded parser limit.
    JsonTooDeep,
    /// The request was cancelled before a result could be produced.
    Cancelled,
    /// A formatter provider terminated unexpectedly.
    ProviderFailed,
    /// A provider returned edits that violate the formatting contract.
    Invariant(&'static str),
}

impl std::fmt::Display for FormatError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InputTooLarge {
                actual_bytes,
                limit_bytes,
            } => write!(
                f,
                "格式化输入过大（{actual_bytes} 字节，上限 {limit_bytes} 字节）"
            ),
            Self::OutputTooLarge {
                actual_bytes,
                limit_bytes,
            } => write!(
                f,
                "格式化结果过大（{actual_bytes} 字节，上限 {limit_bytes} 字节）"
            ),
            Self::FormatterRejected {
                formatter,
                diagnostic,
                truncated,
            } => {
                write!(f, "内置格式化器 {} 无法处理当前内容", formatter.0)?;
                if !diagnostic.is_empty() {
                    write!(f, "：{diagnostic}")?;
                }
                if *truncated {
                    f.write_str("…")?;
                }
                Ok(())
            }
            Self::ExternalToolUnavailable { tool } => {
                write!(f, "未找到外部格式化器 {tool}")
            }
            Self::ExternalToolUnsupportedPlatform { tool } => {
                write!(f, "当前平台暂不支持安全运行 {tool}")
            }
            Self::ExternalToolSpawnFailed { tool } => {
                write!(f, "无法启动外部格式化器 {tool}")
            }
            Self::ExternalToolTimedOut { tool, timeout_ms } => {
                write!(f, "外部格式化器 {tool} 超时（{timeout_ms} 毫秒）")
            }
            Self::ExternalToolFailed {
                tool,
                exit_code,
                diagnostic,
                truncated,
            } => {
                write!(f, "外部格式化器 {tool} 执行失败")?;
                if let Some(exit_code) = exit_code {
                    write!(f, "（退出码 {exit_code}）")?;
                }
                if !diagnostic.is_empty() {
                    write!(f, "：{diagnostic}")?;
                }
                if *truncated {
                    f.write_str("…")?;
                }
                Ok(())
            }
            Self::ExternalToolInvalidUtf8 { tool } => {
                write!(f, "外部格式化器 {tool} 返回了无效文本")
            }
            Self::UnsupportedLanguage(language) => {
                write!(f, "暂不支持格式化 {}", language.canonical_id())
            }
            Self::UnsupportedScope => f.write_str("当前格式化器不支持所选范围"),
            Self::InvalidRange => f.write_str("格式化范围无效"),
            Self::JsonNotFound => f.write_str("所选范围内没有 JSON 值"),
            Self::InvalidJson { offset } => write!(f, "JSON 语法错误，位置 {offset}"),
            Self::IncompleteJson => f.write_str("JSON 内容不完整"),
            Self::JsonTooDeep => f.write_str("JSON 嵌套层级过深"),
            Self::Cancelled => f.write_str("格式化已取消"),
            Self::ProviderFailed => f.write_str("格式化器运行失败"),
            Self::Invariant(message) => write!(f, "格式化结果无效：{message}"),
        }
    }
}

impl std::error::Error for FormatError {}

/// Provider capabilities shown to the registry and future settings UI.
#[derive(Debug, Clone, Copy)]
pub struct FormatterDescriptor {
    /// Stable provider ID.
    pub id: FormatterId,
    /// User-facing provider name.
    pub name: &'static str,
    /// Languages supported by this provider.
    pub languages: &'static [Language],
    /// Whether a complete selected value can be formatted.
    pub selection: bool,
    /// Whether an automatic language may route to this provider.
    pub auto_safe: bool,
    /// Whether the provider runs inside the Jotray process.
    pub built_in: bool,
}

/// Synchronous provider contract. The application owns the background worker.
pub trait FormatterProvider: Send + Sync {
    /// Static provider metadata.
    fn descriptor(&self) -> &'static FormatterDescriptor;

    /// Format a request or return a stable failure.
    ///
    /// The registry validates identity, ranges, source text, scope, overlap,
    /// output budget, and result selection before exposing this outcome.
    fn format(
        &self,
        request: &FormatRequest,
        cancel: &CancellationToken,
    ) -> Result<FormatOutcome, FormatError>;
}

/// Cheap, cloneable cooperative cancellation flag.
#[derive(Debug, Clone, Default)]
pub struct CancellationToken(Arc<AtomicBool>);

impl CancellationToken {
    /// Mark the associated request as cancelled.
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Release);
    }

    /// Whether cancellation has been requested.
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }

    pub(crate) fn check(&self) -> Result<(), FormatError> {
        if self.is_cancelled() {
            Err(FormatError::Cancelled)
        } else {
            Ok(())
        }
    }
}
