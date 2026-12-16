//! Pure-Rust line-by-line Math Block evaluator for Wisp (`language = "math"`).
//!
//! Supports:
//! - Arithmetic with precedence (`+`, `-`, `*`, `/`, `%`, `^`/`**`, parentheses, unary `-`)
//! - Bitwise ops (`<<`, `>>`, `&`, `|`, `~`) and radix literals (`0xff`, `0b1010`, `0o755`)
//! - Radix conversions (`255 in hex`, `0xff + 16 to bin`, `0o755 as dec`)
//! - Variables (`qps = 1200`, `daily = qps * 86400`), `ans`/`_`, constants (`pi`, `e`)
//! - Byte (`B`, `KB`, `MB`, `GB`, `TB`, `PB`) and time (`ns`, `us`, `ms`, `s`, `m`, `h`, `d`, `w`)
//!   units with arithmetic and explicit conversion (`2.5 GB in MB`, `3h + 20m in s`)
//! - Functions (`sqrt`, `abs`, `round`, `floor`, `ceil`, `ln`, `log10`, `log2`, `min`, `max`,
//!   `sum`, `avg`) plus bare `sum`/`total`/`avg` over the preceding consecutive section
//! - Inline `#` / `//` comments; prose lines silently produce `None`.

use std::collections::HashMap;

const MAX_RECURSION_DEPTH: usize = 64;

/// Cached per-block Math evaluation results keyed by block ID and content revision.
pub type MathBlockCache = HashMap<String, (u64, Vec<Option<MathLineResult>>)>;

/// Evaluated display & copy values for a single line in a Math Block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MathLineResult {
    /// Formatted annotation shown at the end of the line (e.g. `= 2,560 MB`).
    pub display: String,
    /// Clean value copied to the clipboard on click (e.g. `2560 MB` or `103680000`).
    pub copy_value: String,
}

/// Dimension of a physical/computing unit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Dimension {
    Scalar,
    Bytes,
    Time,
}

/// Target display unit for byte/time values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum UnitKind {
    None,
    // Bytes (1024-based developer convention)
    B,
    KB,
    MB,
    GB,
    TB,
    PB,
    // Time
    Ns,
    Us,
    Ms,
    Sec,
    Min,
    Hour,
    Day,
    Week,
}

impl UnitKind {
    fn parse(token: &str) -> Option<Self> {
        match token.to_ascii_lowercase().as_str() {
            "b" | "byte" | "bytes" => Some(Self::B),
            "kb" | "kib" => Some(Self::KB),
            "mb" | "mib" => Some(Self::MB),
            "gb" | "gib" => Some(Self::GB),
            "tb" | "tib" => Some(Self::TB),
            "pb" | "pib" => Some(Self::PB),
            "ns" => Some(Self::Ns),
            "us" | "µs" | "μs" => Some(Self::Us),
            "ms" => Some(Self::Ms),
            "s" | "sec" | "secs" | "second" | "seconds" => Some(Self::Sec),
            "m" | "min" | "mins" | "minute" | "minutes" => Some(Self::Min),
            "h" | "hr" | "hrs" | "hour" | "hours" => Some(Self::Hour),
            "d" | "day" | "days" => Some(Self::Day),
            "w" | "wk" | "wks" | "week" | "weeks" => Some(Self::Week),
            _ => None,
        }
    }

    fn dimension(self) -> Dimension {
        match self {
            Self::None => Dimension::Scalar,
            Self::B | Self::KB | Self::MB | Self::GB | Self::TB | Self::PB => Dimension::Bytes,
            Self::Ns
            | Self::Us
            | Self::Ms
            | Self::Sec
            | Self::Min
            | Self::Hour
            | Self::Day
            | Self::Week => Dimension::Time,
        }
    }

    /// Factor to convert 1 of `self` into the canonical base unit (bytes or seconds).
    fn to_base_factor(self) -> f64 {
        match self {
            Self::None | Self::B | Self::Sec => 1.0,
            Self::KB => 1024.0,
            Self::MB => 1024.0 * 1024.0,
            Self::GB => 1024.0 * 1024.0 * 1024.0,
            Self::TB => 1024.0_f64.powi(4),
            Self::PB => 1024.0_f64.powi(5),
            Self::Ns => 1e-9,
            Self::Us => 1e-6,
            Self::Ms => 1e-3,
            Self::Min => 60.0,
            Self::Hour => 3600.0,
            Self::Day => 86_400.0,
            Self::Week => 604_800.0,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::None => "",
            Self::B => "B",
            Self::KB => "KB",
            Self::MB => "MB",
            Self::GB => "GB",
            Self::TB => "TB",
            Self::PB => "PB",
            Self::Ns => "ns",
            Self::Us => "us",
            Self::Ms => "ms",
            Self::Sec => "s",
            Self::Min => "m",
            Self::Hour => "h",
            Self::Day => "d",
            Self::Week => "w",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OutputFormat {
    Default,
    Hex,
    Bin,
    Oct,
    Dec,
    Unit(UnitKind),
}

/// Value stored in canonical base units (bytes for `Bytes`, seconds for `Time`, raw for `Scalar`).
#[derive(Debug, Clone, Copy)]
struct Value {
    base: f64,
    unit: UnitKind,
}

impl Value {
    fn scalar(v: f64) -> Self {
        Self {
            base: v,
            unit: UnitKind::None,
        }
    }

    fn with_unit(amount: f64, unit: UnitKind) -> Self {
        Self {
            base: amount * unit.to_base_factor(),
            unit,
        }
    }

    fn dimension(self) -> Dimension {
        self.unit.dimension()
    }

    fn in_unit(self, target: UnitKind) -> Option<f64> {
        if self.dimension() != target.dimension() {
            return None;
        }
        Some(self.base / target.to_base_factor())
    }
}

/// Evaluate every line of a Math Block, returning one `Option<MathLineResult>` per line.
pub fn evaluate_math_block(content: &str) -> Vec<Option<MathLineResult>> {
    let mut vars: HashMap<String, Value> = HashMap::new();
    let mut last_value: Option<Value> = None;
    let mut section_values: Vec<Value> = Vec::new();
    let mut results = Vec::new();

    for raw_line in content.split('\n') {
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        let stripped = strip_comment(line).trim();
        if stripped.is_empty() {
            section_values.clear();
            results.push(None);
            continue;
        }

        // Check for optional `var = expr` assignment (not `==`).
        let (mut assign_name, mut expr_str) = split_assignment(stripped);

        // Support trailing `=` on expressions (e.g. `1 + 1 =`, `2.5 GB in MB =`,
        // `sum =`, `x = 1 + 1 =`). When a built-in aggregate/keyword like `sum =`
        // was parsed as an empty assignment, reinterpret it as a trailing-`=` query.
        let mut has_trailing_eq = false;
        if let Some(lhs) = assign_name {
            if expr_str.is_empty()
                && matches!(
                    lhs.to_ascii_lowercase().as_str(),
                    "sum" | "total" | "avg" | "ans" | "_"
                )
            {
                assign_name = None;
                expr_str = lhs;
                has_trailing_eq = true;
            }
        }
        if !has_trailing_eq {
            let (without_eq, stripped_eq) = strip_trailing_equals(expr_str);
            if stripped_eq {
                expr_str = without_eq;
                has_trailing_eq = true;
            }
        }
        // Only omit the leading `= ` in the ghost annotation when the raw line
        // itself ends with `=` (so `1 + 1 = # note` still renders `= 2` after the comment).
        let omit_eq_prefix = has_trailing_eq && strip_trailing_equals(line).1;

        // Bare section aggregates: `sum`, `total`, `avg`
        let lower_expr = expr_str.trim().to_ascii_lowercase();
        if matches!(lower_expr.as_str(), "sum" | "total" | "avg") {
            if let Some(val) = evaluate_section_aggregate(&lower_expr, &section_values) {
                if let Some(name) = assign_name {
                    vars.insert(name.to_owned(), val);
                }
                last_value = Some(val);
                let formatted = format_result(val, OutputFormat::Default, omit_eq_prefix);
                section_values.clear();
                results.push(formatted);
            } else {
                results.push(None);
            }
            continue;
        }

        // Parse optional trailing conversion (`in hex`, `to MB`, `as s`)
        let (core_expr, target_format) = split_output_conversion(expr_str);

        // Ignore plain single-word identifiers or prose that aren't variables/constants
        // unless they actually resolve cleanly.
        let mut eval_vars = vars.clone();
        if let Some(prev) = last_value {
            eval_vars.insert("ans".to_owned(), prev);
            eval_vars.insert("_".to_owned(), prev);
        }

        match evaluate_expression(core_expr, &eval_vars) {
            Some(val) if val.base.is_finite() => {
                // Avoid cluttering lines that are just a bare number literal without
                // assignment, trailing `=`, or conversion (e.g. `42`), unless it's a
                // radix literal (`0xff`) or has a unit/conversion or is assigned (`x = 42`).
                if assign_name.is_none()
                    && target_format == OutputFormat::Default
                    && !has_trailing_eq
                    && is_plain_decimal_literal(core_expr.trim())
                {
                    section_values.push(val);
                    last_value = Some(val);
                    results.push(None);
                    continue;
                }

                let stored = match target_format {
                    OutputFormat::Unit(u) if val.dimension() == u.dimension() => Value {
                        base: val.base,
                        unit: u,
                    },
                    _ => val,
                };

                if let Some(name) = assign_name {
                    vars.insert(name.to_owned(), stored);
                }
                last_value = Some(stored);
                section_values.push(stored);
                results.push(format_result(stored, target_format, omit_eq_prefix));
            }
            _ => {
                results.push(None);
            }
        }
    }

    results
}

fn evaluate_section_aggregate(kind: &str, values: &[Value]) -> Option<Value> {
    if values.is_empty() {
        return None;
    }
    let dim = values[0].dimension();
    if !values.iter().all(|v| v.dimension() == dim) {
        return None;
    }
    let unit = values.last()?.unit;
    let sum_base: f64 = values.iter().map(|v| v.base).sum();
    let result_base = if kind == "avg" {
        sum_base / values.len() as f64
    } else {
        sum_base
    };
    Some(Value {
        base: result_base,
        unit,
    })
}

fn strip_comment(line: &str) -> &str {
    let bytes = line.as_bytes();
    for i in 0..bytes.len() {
        if bytes[i] == b'#' {
            return &line[..i];
        }
        if bytes[i] == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            return &line[..i];
        }
    }
    line
}

fn strip_trailing_equals(s: &str) -> (&str, bool) {
    let trimmed = s.trim_end();
    if let Some(before) = trimmed.strip_suffix('=') {
        let prev = before.as_bytes().last().copied();
        if !matches!(prev, Some(b'=' | b'!' | b'<' | b'>')) {
            return (before.trim_end(), true);
        }
    }
    (trimmed, false)
}

/// Returns `true` when `line` ends with a single trailing `=` suitable for
/// `Tab` inline completion (e.g. `1 + 1 =`, `2.5 GB in MB =`, `sum =`), while
/// excluding variable assignments (`x =`, `x = 1 + 1 =`) and comparison ops.
pub fn is_trailing_equals_completion_line(line: &str) -> bool {
    let trimmed = line.trim_end_matches(['\r', '\n']).trim();
    if trimmed.is_empty() || strip_comment(trimmed).trim() != trimmed {
        return false;
    }
    let (before_eq, has_eq) = strip_trailing_equals(trimmed);
    if !has_eq || before_eq.is_empty() {
        return false;
    }
    if split_assignment(before_eq).0.is_some() {
        return false;
    }
    // Exclude bare variable assignment waiting for its RHS (e.g. `qps =`),
    // while allowing built-in queries (`sum =`, `total =`, `avg =`, `ans =`, `_ =`).
    if is_valid_ident(before_eq)
        && !matches!(
            before_eq.to_ascii_lowercase().as_str(),
            "sum" | "total" | "avg" | "ans" | "_" | "pi" | "e"
        )
    {
        return false;
    }
    true
}

fn split_assignment(line: &str) -> (Option<&str>, &str) {
    let Some(eq_idx) = line.find('=') else {
        return (None, line);
    };
    let bytes = line.as_bytes();
    if eq_idx + 1 < bytes.len() && bytes[eq_idx + 1] == b'=' {
        return (None, line);
    }
    if eq_idx > 0 && matches!(bytes[eq_idx - 1], b'!' | b'<' | b'>' | b'=') {
        return (None, line);
    }
    let lhs = line[..eq_idx].trim();
    if is_valid_ident(lhs) && !matches!(lhs.to_ascii_lowercase().as_str(), "pi" | "e") {
        (Some(lhs), line[eq_idx + 1..].trim())
    } else {
        (None, line)
    }
}

fn is_valid_ident(s: &str) -> bool {
    let mut chars = s.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !(first.is_ascii_alphabetic() || first == '_') {
        return false;
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn is_plain_decimal_literal(s: &str) -> bool {
    if s.is_empty() {
        return false;
    }
    let s = s.strip_prefix('-').unwrap_or(s);
    if s.is_empty()
        || s.starts_with("0x")
        || s.starts_with("0X")
        || s.starts_with("0b")
        || s.starts_with("0o")
    {
        return false;
    }
    let mut seen_dot = false;
    let mut seen_digit = false;
    for ch in s.chars() {
        if ch.is_ascii_digit() {
            seen_digit = true;
        } else if ch == '_' {
            continue;
        } else if ch == '.' && !seen_dot {
            seen_dot = true;
        } else {
            return false;
        }
    }
    seen_digit
}

fn split_output_conversion(expr: &str) -> (&str, OutputFormat) {
    let trimmed = expr.trim();
    let lower = trimmed.to_ascii_lowercase();
    for keyword in [" in ", " to ", " as "] {
        if let Some(pos) = lower.rfind(keyword) {
            let lhs = trimmed[..pos].trim();
            let rhs = trimmed[pos + keyword.len()..].trim();
            if lhs.is_empty() || rhs.is_empty() || rhs.contains(' ') {
                continue;
            }
            let fmt = match rhs.to_ascii_lowercase().as_str() {
                "hex" | "hexadecimal" => Some(OutputFormat::Hex),
                "bin" | "binary" => Some(OutputFormat::Bin),
                "oct" | "octal" => Some(OutputFormat::Oct),
                "dec" | "decimal" => Some(OutputFormat::Dec),
                _ => UnitKind::parse(rhs).map(OutputFormat::Unit),
            };
            if let Some(fmt) = fmt {
                return (lhs, fmt);
            }
        }
    }
    (trimmed, OutputFormat::Default)
}

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Number(f64),
    Ident(String),
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Caret,
    Tilde,
    Amp,
    Pipe,
    Shl,
    Shr,
    LParen,
    RParen,
    Comma,
}

fn tokenize(input: &str) -> Option<Vec<Token>> {
    let bytes = input.as_bytes();
    let mut tokens = Vec::new();
    let mut i = 0;

    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        // Radix or decimal number
        if b.is_ascii_digit() || (b == b'.' && i + 1 < bytes.len() && bytes[i + 1].is_ascii_digit())
        {
            if b == b'0' && i + 2 <= bytes.len() && i + 1 < bytes.len() {
                let next = bytes[i + 1];
                if matches!(next, b'x' | b'X' | b'b' | b'B' | b'o' | b'O') {
                    let radix = match next {
                        b'x' | b'X' => 16,
                        b'b' | b'B' => 2,
                        _ => 8,
                    };
                    i += 2;
                    let start = i;
                    while i < bytes.len()
                        && (bytes[i] == b'_' || (bytes[i] as char).is_digit(radix))
                    {
                        i += 1;
                    }
                    let raw: String = input[start..i].chars().filter(|&c| c != '_').collect();
                    if raw.is_empty() {
                        return None;
                    }
                    let parsed = u64::from_str_radix(&raw, radix).ok()?;
                    tokens.push(Token::Number(parsed as f64));
                    continue;
                }
            }

            let start = i;
            let mut seen_dot = false;
            while i < bytes.len() {
                let c = bytes[i];
                if c.is_ascii_digit() || c == b'_' {
                    i += 1;
                } else if c == b'.' && !seen_dot {
                    seen_dot = true;
                    i += 1;
                } else {
                    break;
                }
            }
            // Optional scientific exponent `e+3` / `e-3` / `e6`
            if i < bytes.len() && matches!(bytes[i], b'e' | b'E') {
                let save = i;
                i += 1;
                if i < bytes.len() && matches!(bytes[i], b'+' | b'-') {
                    i += 1;
                }
                let exp_start = i;
                while i < bytes.len() && bytes[i].is_ascii_digit() {
                    i += 1;
                }
                if i == exp_start {
                    i = save;
                }
            }
            let raw: String = input[start..i].chars().filter(|&c| c != '_').collect();
            let num: f64 = raw.parse().ok()?;
            tokens.push(Token::Number(num));
            continue;
        }

        // Identifiers (ASCII + `µ` for `µs`)
        if b.is_ascii_alphabetic()
            || b == b'_'
            || input[i..].starts_with('µ')
            || input[i..].starts_with('μ')
        {
            let start = i;
            for (off, ch) in input[i..].char_indices() {
                if ch.is_ascii_alphanumeric() || ch == '_' || ch == 'µ' || ch == 'μ' {
                    i = start + off + ch.len_utf8();
                } else {
                    break;
                }
            }
            tokens.push(Token::Ident(input[start..i].to_owned()));
            continue;
        }

        // Two-char operators
        if i + 1 < bytes.len() {
            match (b, bytes[i + 1]) {
                (b'*', b'*') => {
                    tokens.push(Token::Caret);
                    i += 2;
                    continue;
                }
                (b'<', b'<') => {
                    tokens.push(Token::Shl);
                    i += 2;
                    continue;
                }
                (b'>', b'>') => {
                    tokens.push(Token::Shr);
                    i += 2;
                    continue;
                }
                _ => {}
            }
        }

        let single = match b {
            b'+' => Token::Plus,
            b'-' => Token::Minus,
            b'*' => Token::Star,
            b'/' => Token::Slash,
            b'%' => Token::Percent,
            b'^' => Token::Caret,
            b'~' => Token::Tilde,
            b'&' => Token::Amp,
            b'|' => Token::Pipe,
            b'(' => Token::LParen,
            b')' => Token::RParen,
            b',' => Token::Comma,
            _ => return None,
        };
        tokens.push(single);
        i += 1;
    }

    if tokens.is_empty() {
        None
    } else {
        Some(tokens)
    }
}

struct Parser<'a> {
    tokens: &'a [Token],
    pos: usize,
    vars: &'a HashMap<String, Value>,
    depth: usize,
}

fn evaluate_expression(expr: &str, vars: &HashMap<String, Value>) -> Option<Value> {
    let tokens = tokenize(expr)?;
    let mut parser = Parser {
        tokens: &tokens,
        pos: 0,
        vars,
        depth: 0,
    };
    let val = parser.parse_bit_or()?;
    if parser.pos != parser.tokens.len() {
        return None;
    }
    val.base.is_finite().then_some(val)
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.pos)
    }

    fn next_token(&mut self) -> Option<&Token> {
        let tok = self.tokens.get(self.pos)?;
        self.pos += 1;
        Some(tok)
    }

    fn parse_bit_or(&mut self) -> Option<Value> {
        let mut left = self.parse_bit_and()?;
        while matches!(self.peek(), Some(Token::Pipe)) {
            self.next_token();
            let right = self.parse_bit_and()?;
            if left.dimension() != Dimension::Scalar || right.dimension() != Dimension::Scalar {
                return None;
            }
            left = Value::scalar(((left.base as i64) | (right.base as i64)) as f64);
        }
        Some(left)
    }

    fn parse_bit_and(&mut self) -> Option<Value> {
        let mut left = self.parse_shift()?;
        while matches!(self.peek(), Some(Token::Amp)) {
            self.next_token();
            let right = self.parse_shift()?;
            if left.dimension() != Dimension::Scalar || right.dimension() != Dimension::Scalar {
                return None;
            }
            left = Value::scalar(((left.base as i64) & (right.base as i64)) as f64);
        }
        Some(left)
    }

    fn parse_shift(&mut self) -> Option<Value> {
        let mut left = self.parse_add()?;
        while matches!(self.peek(), Some(Token::Shl | Token::Shr)) {
            let is_shl = matches!(self.next_token(), Some(Token::Shl));
            let right = self.parse_add()?;
            if left.dimension() != Dimension::Scalar || right.dimension() != Dimension::Scalar {
                return None;
            }
            let shift = right.base as i64;
            if !(0..=62).contains(&shift) {
                return None;
            }
            let res = if is_shl {
                (left.base as i64).checked_shl(shift as u32)?
            } else {
                (left.base as i64).checked_shr(shift as u32)?
            };
            left = Value::scalar(res as f64);
        }
        Some(left)
    }

    fn parse_add(&mut self) -> Option<Value> {
        let mut left = self.parse_mul()?;
        while matches!(self.peek(), Some(Token::Plus | Token::Minus)) {
            let is_plus = matches!(self.next_token(), Some(Token::Plus));
            let right = self.parse_mul()?;
            if left.dimension() != right.dimension() {
                return None;
            }
            let base = if is_plus {
                left.base + right.base
            } else {
                left.base - right.base
            };
            left = Value {
                base,
                unit: left.unit,
            };
        }
        Some(left)
    }

    fn parse_mul(&mut self) -> Option<Value> {
        let mut left = self.parse_power()?;
        while matches!(
            self.peek(),
            Some(Token::Star | Token::Slash | Token::Percent)
        ) {
            let op = self.next_token()?.clone();
            let right = self.parse_power()?;
            left = match op {
                Token::Star => match (left.dimension(), right.dimension()) {
                    (Dimension::Scalar, _) => Value {
                        base: left.base * right.base,
                        unit: right.unit,
                    },
                    (_, Dimension::Scalar) => Value {
                        base: left.base * right.base,
                        unit: left.unit,
                    },
                    _ => return None,
                },
                Token::Slash => {
                    if right.base == 0.0 {
                        return None;
                    }
                    match (left.dimension(), right.dimension()) {
                        (_, Dimension::Scalar) => Value {
                            base: left.base / right.base,
                            unit: left.unit,
                        },
                        (a, b) if a == b => Value::scalar(left.base / right.base),
                        _ => return None,
                    }
                }
                Token::Percent => {
                    if right.base == 0.0 || left.dimension() != right.dimension() {
                        return None;
                    }
                    Value {
                        base: left.base % right.base,
                        unit: left.unit,
                    }
                }
                _ => return None,
            };
        }
        Some(left)
    }

    fn parse_power(&mut self) -> Option<Value> {
        let base = self.parse_unary()?;
        if matches!(self.peek(), Some(Token::Caret)) {
            self.next_token();
            let exp = self.parse_power()?;
            if base.dimension() != Dimension::Scalar || exp.dimension() != Dimension::Scalar {
                return None;
            }
            if exp.base.abs() > 1000.0 {
                return None;
            }
            let val = base.base.powf(exp.base);
            return val.is_finite().then_some(Value::scalar(val));
        }
        Some(base)
    }

    fn parse_unary(&mut self) -> Option<Value> {
        if self.depth >= MAX_RECURSION_DEPTH {
            return None;
        }
        self.depth += 1;
        let result = match self.peek() {
            Some(Token::Plus) => {
                self.next_token();
                self.parse_unary()
            }
            Some(Token::Minus) => {
                self.next_token();
                let val = self.parse_unary()?;
                Some(Value {
                    base: -val.base,
                    unit: val.unit,
                })
            }
            Some(Token::Tilde) => {
                self.next_token();
                let val = self.parse_unary()?;
                if val.dimension() != Dimension::Scalar {
                    None
                } else {
                    Some(Value::scalar((!(val.base as i64)) as f64))
                }
            }
            _ => self.parse_primary(),
        };
        self.depth -= 1;
        result
    }

    fn parse_primary(&mut self) -> Option<Value> {
        let val = match self.next_token()?.clone() {
            Token::Number(n) => {
                // Support trailing percentage (`15%` -> `0.15`) or unit (`2.5 GB`, `100ms`)
                if matches!(self.peek(), Some(Token::Percent))
                    && !matches!(
                        self.tokens.get(self.pos + 1),
                        Some(Token::Number(_) | Token::Ident(_) | Token::LParen)
                    )
                {
                    self.next_token();
                    Value::scalar(n / 100.0)
                } else if let Some(Token::Ident(unit_name)) = self.peek().cloned() {
                    if let Some(unit) = UnitKind::parse(&unit_name) {
                        self.next_token();
                        Value::with_unit(n, unit)
                    } else {
                        Value::scalar(n)
                    }
                } else {
                    Value::scalar(n)
                }
            }
            Token::LParen => {
                let inner = self.parse_bit_or()?;
                if !matches!(self.next_token(), Some(Token::RParen)) {
                    return None;
                }
                inner
            }
            Token::Ident(name) => {
                if matches!(self.peek(), Some(Token::LParen)) {
                    self.parse_function_call(&name)?
                } else if let Some(&v) = self.vars.get(&name) {
                    v
                } else {
                    match name.to_ascii_lowercase().as_str() {
                        "pi" => Value::scalar(std::f64::consts::PI),
                        "e" => Value::scalar(std::f64::consts::E),
                        _ => return None,
                    }
                }
            }
            _ => return None,
        };
        Some(val)
    }

    fn parse_function_call(&mut self, name: &str) -> Option<Value> {
        self.next_token(); // consume '('
        let mut args = Vec::new();
        if !matches!(self.peek(), Some(Token::RParen)) {
            loop {
                args.push(self.parse_bit_or()?);
                if matches!(self.peek(), Some(Token::Comma)) {
                    self.next_token();
                } else {
                    break;
                }
            }
        }
        if !matches!(self.next_token(), Some(Token::RParen)) {
            return None;
        }

        let lower = name.to_ascii_lowercase();
        match lower.as_str() {
            "sqrt" if args.len() == 1 && args[0].dimension() == Dimension::Scalar => {
                (args[0].base >= 0.0).then_some(Value::scalar(args[0].base.sqrt()))
            }
            "abs" if args.len() == 1 => Some(Value {
                base: args[0].base.abs(),
                unit: args[0].unit,
            }),
            "round" if args.len() == 1 && args[0].dimension() == Dimension::Scalar => {
                Some(Value::scalar(args[0].base.round()))
            }
            "floor" if args.len() == 1 && args[0].dimension() == Dimension::Scalar => {
                Some(Value::scalar(args[0].base.floor()))
            }
            "ceil" if args.len() == 1 && args[0].dimension() == Dimension::Scalar => {
                Some(Value::scalar(args[0].base.ceil()))
            }
            "ln" if args.len() == 1 && args[0].dimension() == Dimension::Scalar => {
                (args[0].base > 0.0).then_some(Value::scalar(args[0].base.ln()))
            }
            "log10" if args.len() == 1 && args[0].dimension() == Dimension::Scalar => {
                (args[0].base > 0.0).then_some(Value::scalar(args[0].base.log10()))
            }
            "log2" if args.len() == 1 && args[0].dimension() == Dimension::Scalar => {
                (args[0].base > 0.0).then_some(Value::scalar(args[0].base.log2()))
            }
            "sin" if args.len() == 1 && args[0].dimension() == Dimension::Scalar => {
                Some(Value::scalar(args[0].base.sin()))
            }
            "cos" if args.len() == 1 && args[0].dimension() == Dimension::Scalar => {
                Some(Value::scalar(args[0].base.cos()))
            }
            "tan" if args.len() == 1 && args[0].dimension() == Dimension::Scalar => {
                Some(Value::scalar(args[0].base.tan()))
            }
            "sum" | "avg" | "min" | "max" if !args.is_empty() => {
                let dim = args[0].dimension();
                if !args.iter().all(|a| a.dimension() == dim) {
                    return None;
                }
                let unit = args[0].unit;
                let base = match lower.as_str() {
                    "sum" => args.iter().map(|a| a.base).sum(),
                    "avg" => args.iter().map(|a| a.base).sum::<f64>() / args.len() as f64,
                    "min" => args.iter().map(|a| a.base).fold(f64::INFINITY, f64::min),
                    "max" => args
                        .iter()
                        .map(|a| a.base)
                        .fold(f64::NEG_INFINITY, f64::max),
                    _ => unreachable!(),
                };
                Some(Value { base, unit })
            }
            _ => None,
        }
    }
}

fn format_result(
    value: Value,
    format: OutputFormat,
    omit_eq_prefix: bool,
) -> Option<MathLineResult> {
    if !value.base.is_finite() {
        return None;
    }
    let prefix = if omit_eq_prefix { "" } else { "= " };
    match format {
        OutputFormat::Hex | OutputFormat::Bin | OutputFormat::Oct => {
            if value.dimension() != Dimension::Scalar {
                return None;
            }
            let rounded = value.base.round();
            if (value.base - rounded).abs() > 1e-6 || rounded.abs() > (i64::MAX as f64) {
                return None;
            }
            let int = rounded as i64;
            let raw = match format {
                OutputFormat::Hex => {
                    if int < 0 {
                        format!("-0x{:x}", int.unsigned_abs())
                    } else {
                        format!("0x{int:x}")
                    }
                }
                OutputFormat::Bin => {
                    if int < 0 {
                        format!("-0b{:b}", int.unsigned_abs())
                    } else {
                        format!("0b{int:b}")
                    }
                }
                OutputFormat::Oct => {
                    if int < 0 {
                        format!("-0o{:o}", int.unsigned_abs())
                    } else {
                        format!("0o{int:o}")
                    }
                }
                _ => unreachable!(),
            };
            Some(MathLineResult {
                display: format!("{prefix}{raw}"),
                copy_value: raw,
            })
        }
        OutputFormat::Unit(target) => {
            let amount = value.in_unit(target)?;
            let (pretty, plain) = format_number(amount);
            let label = target.label();
            Some(MathLineResult {
                display: format!("{prefix}{pretty} {label}"),
                copy_value: format!("{plain} {label}"),
            })
        }
        OutputFormat::Dec | OutputFormat::Default => {
            let amount = value.in_unit(value.unit)?;
            let (pretty, plain) = format_number(amount);
            let label = value.unit.label();
            if label.is_empty() {
                Some(MathLineResult {
                    display: format!("{prefix}{pretty}"),
                    copy_value: plain,
                })
            } else {
                Some(MathLineResult {
                    display: format!("{prefix}{pretty} {label}"),
                    copy_value: format!("{plain} {label}"),
                })
            }
        }
    }
}

fn format_number(value: f64) -> (String, String) {
    let cleaned = if value.abs() < 1e-12 { 0.0 } else { value };
    let plain = if (cleaned - cleaned.round()).abs() < 1e-9 && cleaned.abs() < 1e15 {
        format!("{}", cleaned.round() as i64)
    } else if cleaned.abs() >= 1e15 || (cleaned != 0.0 && cleaned.abs() < 1e-6) {
        format!("{cleaned:.6e}")
    } else {
        let s = format!("{cleaned:.6}");
        s.trim_end_matches('0').trim_end_matches('.').to_owned()
    };

    let pretty = if plain.contains('e') || plain.contains('E') {
        plain.clone()
    } else {
        add_thousands_separators(&plain)
    };
    (pretty, plain)
}

fn add_thousands_separators(plain: &str) -> String {
    let (sign, rest) = match plain.strip_prefix('-') {
        Some(stripped) => ("-", stripped),
        None => ("", plain),
    };
    let (int_part, frac_part) = match rest.split_once('.') {
        Some((i, f)) => (i, Some(f)),
        None => (rest, None),
    };
    if int_part.len() <= 3 {
        return plain.to_owned();
    }
    let mut grouped = String::with_capacity(plain.len() + int_part.len() / 3);
    grouped.push_str(sign);
    for (idx, ch) in int_part.chars().enumerate() {
        let remaining = int_part.len() - idx;
        if idx > 0 && remaining.is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(ch);
    }
    if let Some(frac) = frac_part {
        grouped.push('.');
        grouped.push_str(frac);
    }
    grouped
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evaluates_variables_arithmetic_and_comments() {
        let doc = "\
# Capacity estimate
qps = 1200
daily = qps * 86400 // requests per day
daily / 1_000_000
";
        let res = evaluate_math_block(doc);
        assert_eq!(res[0], None);
        assert_eq!(res[1].as_ref().map(|r| r.display.as_str()), Some("= 1,200"));
        assert_eq!(
            res[2].as_ref().map(|r| r.display.as_str()),
            Some("= 103,680,000")
        );
        assert_eq!(
            res[2].as_ref().map(|r| r.copy_value.as_str()),
            Some("103680000")
        );
        assert_eq!(
            res[3].as_ref().map(|r| r.display.as_str()),
            Some("= 103.68")
        );
    }

    #[test]
    fn evaluates_radix_literals_bitwise_and_conversions() {
        let doc = "\
0xff + 16 in hex
42 to bin
0o755 in dec
(1 << 10) in hex
";
        let res = evaluate_math_block(doc);
        assert_eq!(res[0].as_ref().map(|r| r.display.as_str()), Some("= 0x10f"));
        assert_eq!(
            res[1].as_ref().map(|r| r.display.as_str()),
            Some("= 0b101010")
        );
        assert_eq!(res[2].as_ref().map(|r| r.display.as_str()), Some("= 493"));
        assert_eq!(res[3].as_ref().map(|r| r.display.as_str()), Some("= 0x400"));
    }

    #[test]
    fn evaluates_byte_and_time_units() {
        let doc = "\
2.5 GB in MB
512 MB * 4 in GB
3h + 20m in s
100ms * 50 in s
";
        let res = evaluate_math_block(doc);
        assert_eq!(
            res[0].as_ref().map(|r| r.display.as_str()),
            Some("= 2,560 MB")
        );
        assert_eq!(
            res[0].as_ref().map(|r| r.copy_value.as_str()),
            Some("2560 MB")
        );
        assert_eq!(res[1].as_ref().map(|r| r.display.as_str()), Some("= 2 GB"));
        assert_eq!(
            res[2].as_ref().map(|r| r.display.as_str()),
            Some("= 12,000 s")
        );
        assert_eq!(res[3].as_ref().map(|r| r.display.as_str()), Some("= 5 s"));
    }

    #[test]
    fn evaluates_functions_ans_and_section_aggregates() {
        let doc = "\
10 + 5
ans * 2
sum

sqrt(144) + max(2, 8, 5)
";
        let res = evaluate_math_block(doc);
        assert_eq!(res[0].as_ref().map(|r| r.display.as_str()), Some("= 15"));
        assert_eq!(res[1].as_ref().map(|r| r.display.as_str()), Some("= 30"));
        assert_eq!(res[2].as_ref().map(|r| r.display.as_str()), Some("= 45"));
        assert_eq!(res[3], None);
        assert_eq!(res[4].as_ref().map(|r| r.display.as_str()), Some("= 20"));
    }

    #[test]
    fn ignores_prose_and_division_by_zero_gracefully() {
        let doc = "\
这是一个普通中文标题
10 / 0
2 + 2
";
        let res = evaluate_math_block(doc);
        assert_eq!(res[0], None);
        assert_eq!(res[1], None);
        assert_eq!(res[2].as_ref().map(|r| r.display.as_str()), Some("= 4"));
    }

    #[test]
    fn evaluates_trailing_equals_without_duplicate_prefix() {
        let doc = "\
1 + 1 =
2.5 GB in MB = 
x = 10 * 2 =
x =
1 + 1 = 2
1 + 1 = # with comment

10
20
sum =
";
        let res = evaluate_math_block(doc);
        assert_eq!(res[0].as_ref().map(|r| r.display.as_str()), Some("2"));
        assert_eq!(res[0].as_ref().map(|r| r.copy_value.as_str()), Some("2"));
        assert_eq!(
            res[1].as_ref().map(|r| r.display.as_str()),
            Some("2,560 MB")
        );
        assert_eq!(res[2].as_ref().map(|r| r.display.as_str()), Some("20"));
        // Incomplete assignment `x =` stays silent.
        assert_eq!(res[3], None);
        // Already-written equation `1 + 1 = 2` stays silent.
        assert_eq!(res[4], None);
        // Trailing `=` before a comment still keeps `= ` after the comment text.
        assert_eq!(res[5].as_ref().map(|r| r.display.as_str()), Some("= 2"));
        // Section aggregate `sum =` evaluates cleanly without duplicate `=`.
        assert_eq!(res[9].as_ref().map(|r| r.display.as_str()), Some("30"));

        assert!(is_trailing_equals_completion_line("1 + 1 ="));
        assert!(is_trailing_equals_completion_line("2.5 GB in MB = "));
        assert!(is_trailing_equals_completion_line("sum ="));
        assert!(!is_trailing_equals_completion_line("x ="));
        assert!(!is_trailing_equals_completion_line("x = 1 + 1 ="));
        assert!(!is_trailing_equals_completion_line("1 + 1 == "));
        assert!(!is_trailing_equals_completion_line("1 + 1 = # comment"));
    }
}
