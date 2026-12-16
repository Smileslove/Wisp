//! L2 scorers for scripting, web dynamic, query, build, and operational formats.

use super::super::context::{
    contains_word, starts_with_word, SampleContext, KW_DO, KW_DONE, KW_ELIF, KW_ESAC, KW_FI,
    KW_LAMBDA, KW_THEN,
};

pub(super) fn score_python(ctx: &SampleContext<'_>) -> u8 {
    let lower = ctx.lower.as_str();
    let mut score = 0u8;
    for &line in &ctx.trimmed_lines {
        if (line.starts_with("def ") && line.contains('(') && line.contains(':'))
            || (line.starts_with("async def ") && line.contains('(') && line.contains(':'))
            || (line.starts_with("class ") && line.contains(':'))
        {
            score = score.saturating_add(48);
        }
        if line.starts_with("from ") && line.contains(" import ") {
            score = score.saturating_add(30);
        } else if line.starts_with("import ") && !line.contains(';') && !line.contains(" from ") {
            score = score.saturating_add(16);
        }
        if line.starts_with('@') && !line.starts_with("@media") && !line.starts_with("@Override") {
            score = score.saturating_add(12);
        }
    }
    if lower.contains("if __name__") && lower.contains("__main__") {
        score = score.saturating_add(55);
    }
    if ctx.has_kw(KW_ELIF | KW_LAMBDA) {
        score = score.saturating_add(22);
    }
    if lower.contains("print(") || lower.contains("self.") {
        score = score.saturating_add(16);
    }
    if ctx.lines.iter().any(|line| line.starts_with("    "))
        && ctx.lines.iter().any(|line| line.trim_end().ends_with(':'))
    {
        score = score.saturating_add(18);
    }
    score.min(100)
}

pub(super) fn score_bash(ctx: &SampleContext<'_>) -> u8 {
    let mut score = 0u8;
    if ctx.trimmed.contains("$(") {
        score = score.saturating_add(30);
    }
    if ctx.trimmed.contains("${") {
        score = score.saturating_add(25);
    }
    if ctx.trimmed.contains("&&") || ctx.trimmed.contains("||") {
        score = score.saturating_add(14);
    }
    if ctx.trimmed.contains(" | ") {
        score = score.saturating_add(14);
    }
    if ctx.trimmed.contains("2>&1") || ctx.trimmed.contains(" >/dev/null") {
        score = score.saturating_add(28);
    }
    if (ctx.kw_flags & (KW_THEN | KW_FI | KW_DO | KW_DONE | KW_ESAC)).count_ones() >= 2 {
        score = score.saturating_add(45);
    }

    let mut cli_hits = 0usize;
    let mut line_continuations = 0usize;
    for &raw in &ctx.lines {
        let line = raw.trim_start();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.trim_end().ends_with('\\') {
            line_continuations += 1;
        }
        if line.starts_with("export ")
            && !line.starts_with("export const ")
            && !line.starts_with("export default ")
            && !line.starts_with("export function ")
            && !line.starts_with("export interface ")
            && !line.starts_with("export type ")
            && !line.starts_with("export async ")
        {
            score = score.saturating_add(24);
        }
        if line.starts_with("set -") {
            score = score.saturating_add(28);
        }
        if looks_like_shell_assignment(line) {
            score = score.saturating_add(15);
        }
        // Tab-indented commands are typically Makefile recipes, not standalone shell snippets.
        if !raw.starts_with('\t') {
            let cli_pts = score_cli_command_line(line);
            if cli_pts > 0 {
                cli_hits += 1;
                if cli_hits == 1 {
                    score = score.saturating_add(cli_pts);
                } else if cli_hits <= 3 {
                    score = score.saturating_add(18);
                }
            }
        }
    }
    if cli_hits > 0 && line_continuations > 0 {
        score = score.saturating_add(16);
    }
    score.min(100)
}

/// Score a single line if it looks like a real terminal/CLI invocation
/// (e.g. `curl -X POST https://...`, `git checkout -b ...`, `docker compose up -d`).
fn score_cli_command_line(line: &str) -> u8 {
    let mut rest = line.trim();
    if let Some(after_prompt) = rest.strip_prefix("$ ") {
        rest = after_prompt.trim_start();
    }
    if let Some(after_sudo) = rest.strip_prefix("sudo ") {
        rest = after_sudo.trim_start();
    }
    let mut parts = rest.split_whitespace();
    let Some(cmd) = parts.next() else {
        return 0;
    };
    let args: Vec<&str> = parts.collect();
    if args.is_empty() {
        return 0;
    }

    let has_flag = args.iter().any(|a| {
        (a.starts_with("--") && a.len() >= 3)
            || (a.starts_with('-') && a.len() >= 2 && a.as_bytes()[1].is_ascii_alphabetic())
    });
    let has_shell_op = rest.contains(" | ")
        || rest.contains(" && ")
        || rest.contains(" > ")
        || rest.contains(" >> ")
        || rest.ends_with('\\');
    let has_path_or_url = args.iter().any(|a| {
        a.starts_with("http://")
            || a.starts_with("https://")
            || a.starts_with("./")
            || a.starts_with("../")
            || a.starts_with("~/")
            || a.starts_with('/')
    });

    // Tier 1: Unambiguous developer CLI binaries (virtually never start prose sentences).
    const TIER1_CLIS: &[&str] = &[
        "curl",
        "wget",
        "git",
        "docker",
        "docker-compose",
        "kubectl",
        "helm",
        "terraform",
        "npm",
        "npx",
        "pnpm",
        "yarn",
        "bun",
        "cargo",
        "rustup",
        "pip",
        "pip3",
        "uv",
        "pytest",
        "python3",
        "brew",
        "apt",
        "apt-get",
        "yum",
        "dnf",
        "pacman",
        "systemctl",
        "journalctl",
        "ssh",
        "scp",
        "rsync",
        "sftp",
        "chmod",
        "chown",
        "mkdir",
        "grep",
        "rg",
        "sed",
        "awk",
        "xargs",
        "jq",
        "yq",
        "gh",
        "cmake",
        "lsof",
        "pkill",
        "netstat",
        "nslookup",
        "openssl",
        "psql",
        "mysql",
        "redis-cli",
        "sqlite3",
        "mongosh",
        "gcloud",
        "ffmpeg",
        "adb",
        "xcrun",
        "xcodebuild",
        "nginx",
        "caddy",
        "pm2",
        "tmux",
        "nohup",
    ];
    if TIER1_CLIS.contains(&cmd) {
        let mut pts = 76u8;
        if has_flag {
            pts = pts.saturating_add(12);
        }
        if has_shell_op || has_path_or_url {
            pts = pts.saturating_add(8);
        }
        return pts;
    }

    // Tier 2: Common shell builtins / short words that could appear in prose;
    // require explicit CLI flags, shell operators, or paths.
    const TIER2_CLIS: &[&str] = &[
        "ls", "ll", "cd", "rm", "cp", "mv", "ln", "cat", "head", "tail", "find", "tar", "zip",
        "unzip", "gzip", "ps", "kill", "ping", "dig", "nc", "echo", "env", "source", "which",
        "make", "go", "node", "deno", "python", "java", "mvn", "gradle", "aws", "az", "swift",
        "flutter", "pod",
    ];
    if TIER2_CLIS.contains(&cmd) && (has_flag || has_shell_op || has_path_or_url) {
        let mut pts = 72u8;
        if has_flag && (has_shell_op || has_path_or_url) {
            pts = pts.saturating_add(14);
        } else if has_flag {
            pts = pts.saturating_add(10);
        }
        return pts;
    }

    0
}

pub(super) fn score_makefile(ctx: &SampleContext<'_>) -> u8 {
    let mut score = 0u8;
    let mut has_phony = false;
    let mut has_target_rule = false;
    let mut has_tab_recipe = false;

    for (idx, &raw) in ctx.lines.iter().enumerate() {
        let trimmed = raw.trim();
        if trimmed.starts_with(".PHONY:") {
            has_phony = true;
            score = score.saturating_add(50);
        }
        if is_makefile_target(raw) {
            has_target_rule = true;
            if ctx
                .lines
                .get(idx + 1)
                .is_some_and(|next| next.starts_with('\t'))
            {
                has_tab_recipe = true;
            }
        }
        if raw.starts_with('\t') && !trimmed.is_empty() {
            has_tab_recipe = true;
        }
    }
    if has_target_rule && has_tab_recipe {
        score = score.saturating_add(55);
    }
    if ctx.trimmed.contains("$(") && (has_phony || has_target_rule) {
        score = score.saturating_add(20);
    }
    if ctx.trimmed.contains("?=") || (has_target_rule && ctx.trimmed.contains(":=")) {
        score = score.saturating_add(15);
    }
    score.min(96)
}

pub(super) fn score_log(ctx: &SampleContext<'_>) -> u8 {
    if ctx.lines.len() < 2 {
        return 0;
    }
    let mut timestamp_lines = 0usize;
    let mut level_lines = 0usize;
    let mut combined_lines = 0usize;

    for &line in &ctx.trimmed_lines {
        if line.is_empty() {
            continue;
        }
        let has_ts = starts_with_log_timestamp(line);
        let has_lvl = has_log_level(line);
        if has_ts {
            timestamp_lines += 1;
        }
        if has_lvl {
            level_lines += 1;
        }
        if has_ts && has_lvl {
            combined_lines += 1;
        }
    }

    if combined_lines >= 2 {
        return (76u8.saturating_add((combined_lines.min(5) * 4) as u8)).min(95);
    }
    if timestamp_lines >= 3 && level_lines >= 1 {
        return 82;
    }
    0
}

pub(super) fn score_javascript(ctx: &SampleContext<'_>) -> u8 {
    let lower = ctx.lower.as_str();
    let mut score = 0u8;
    for line in lower.lines().map(str::trim_start) {
        if line.starts_with("function ") || line.starts_with("async function ") {
            score = score.saturating_add(40);
        }
        if ["const ", "let ", "var "]
            .iter()
            .any(|prefix| line.starts_with(prefix) && line.contains('='))
        {
            score = score.saturating_add(28);
        }
        if line.starts_with("import ") && line.contains(" from ") {
            score = score.saturating_add(28);
        }
        if line.starts_with("export default ")
            || line.starts_with("export const ")
            || line.starts_with("export function ")
            || line.starts_with("export async ")
        {
            score = score.saturating_add(22);
        }
    }
    if ctx.trimmed.contains("=>") {
        score = score.saturating_add(35);
    }
    if lower.contains("console.") || lower.contains("document.") || lower.contains("require(") {
        score = score.saturating_add(26);
    }
    if ctx.has_braces && ctx.has_semicolon {
        score = score.saturating_add(12);
    }
    score.min(100)
}

pub(super) fn score_typescript_specific(ctx: &SampleContext<'_>) -> u8 {
    let lower = ctx.lower.as_str();
    let mut score = 0u8;
    for line in lower.lines().map(str::trim_start) {
        if (line.starts_with("interface ") || line.starts_with("export interface "))
            && line.contains('{')
        {
            score = score.saturating_add(75);
        }
        if (line.starts_with("type ") || line.starts_with("export type ")) && line.contains('=') {
            score = score.saturating_add(75);
        }
        if line.starts_with("enum ")
            || line.starts_with("export enum ")
            || line.contains(" implements ")
        {
            score = score.saturating_add(45);
        }
    }
    if [
        ": string",
        ": number",
        ": boolean",
        ": unknown",
        ": never",
        ": void",
        ": record<",
        ": promise<",
    ]
    .iter()
    .any(|marker| lower.contains(marker))
    {
        score = score.saturating_add(40);
    }
    if lower.contains(" as const") || lower.contains(" as unknown") || lower.contains("readonly ") {
        score = score.saturating_add(30);
    }
    score.min(100)
}

fn strip_leading_sql_comments(mut input: &str) -> &str {
    loop {
        let trimmed = input.trim_start();
        if let Some(rest) = trimmed.strip_prefix("--") {
            match rest.find('\n') {
                Some(nl) => input = &rest[nl + 1..],
                None => return "",
            }
        } else if let Some(rest) = trimmed.strip_prefix("/*") {
            match rest.find("*/") {
                Some(end) => input = &rest[end + 2..],
                None => return "",
            }
        } else {
            return trimmed;
        }
    }
}

pub(super) fn score_sql(ctx: &SampleContext<'_>) -> u8 {
    let lower = ctx.lower.as_str();
    let effective = strip_leading_sql_comments(lower);
    if ![
        "select", "insert", "update", "delete", "create", "alter", "drop", "with", "explain",
        "use", "set", "begin", "show", "truncate", "replace",
    ]
    .iter()
    .any(|keyword| starts_with_word(effective, keyword))
    {
        return 0;
    }

    let structural_pair = (contains_word(lower, "select") && contains_word(lower, "from"))
        || (contains_word(lower, "insert") && contains_word(lower, "into"))
        || (contains_word(lower, "replace") && contains_word(lower, "into"))
        || (contains_word(lower, "update") && contains_word(lower, "set"))
        || (contains_word(lower, "delete") && contains_word(lower, "from"))
        || (contains_word(lower, "create")
            && [
                "table",
                "index",
                "view",
                "database",
                "schema",
                "trigger",
                "procedure",
                "function",
            ]
            .iter()
            .any(|obj| contains_word(lower, obj)))
        || (contains_word(lower, "alter") && contains_word(lower, "table"))
        || (contains_word(lower, "drop")
            && ["table", "index", "view", "database", "schema"]
                .iter()
                .any(|obj| contains_word(lower, obj)))
        || (contains_word(lower, "truncate") && contains_word(lower, "table"));
    if !structural_pair {
        return 0;
    }

    let mut score = 58u8;
    if ctx.trimmed.contains('*') || ctx.has_equals || ctx.has_semicolon {
        score = score.saturating_add(18);
    }
    // Uppercase SQL keyword pairs (e.g. `SELECT ... FROM ...`) strongly distinguish
    // short queries from English prose like `select name from people`.
    if (ctx.trimmed.contains("SELECT ") && ctx.trimmed.contains("FROM "))
        || (ctx.trimmed.contains("INSERT ") && ctx.trimmed.contains("INTO "))
        || (ctx.trimmed.contains("UPDATE ") && ctx.trimmed.contains("SET "))
        || (ctx.trimmed.contains("DELETE ") && ctx.trimmed.contains("FROM "))
        || ctx.trimmed.contains("CREATE TABLE ")
        || ctx.trimmed.contains("ALTER TABLE ")
    {
        score = score.saturating_add(14);
    }
    let extra_keywords = [
        "where", "join", "values", "group", "order", "limit", "primary",
    ]
    .iter()
    .filter(|word| contains_word(lower, word))
    .count();
    score = score.saturating_add((extra_keywords.min(3) * 10) as u8);
    if ctx.lines.len() > 1 {
        score = score.saturating_add(8);
    }
    score.min(100)
}

pub(super) fn score_php(ctx: &SampleContext<'_>) -> u8 {
    let lower = ctx.lower.as_str();
    let mut score = 0u8;
    if lower.contains("<?php") {
        return 100;
    }
    if ctx.trimmed.contains("$this->") {
        score = score.saturating_add(55);
    }
    if ctx.trimmed.contains("$_GET")
        || ctx.trimmed.contains("$_POST")
        || ctx.trimmed.contains("$_SERVER")
        || ctx.trimmed.contains("$_SESSION")
    {
        score = score.saturating_add(55);
    }
    if ctx
        .trimmed_lines
        .iter()
        .any(|line| line.starts_with("echo ") && line.ends_with(';'))
    {
        score = score.saturating_add(30);
    }
    if ctx.trimmed.contains("function ") && ctx.trimmed.contains("($") {
        score = score.saturating_add(45);
    }
    if ctx.trimmed.contains("->") && ctx.trimmed.contains('$') && ctx.has_semicolon {
        score = score.saturating_add(25);
    }
    score.min(100)
}

pub(super) fn score_ruby(ctx: &SampleContext<'_>) -> u8 {
    let mut score = 0u8;
    let mut has_def = false;
    let mut has_end = false;

    for &line in &ctx.trimmed_lines {
        if line.starts_with("def ") && !line.ends_with(':') {
            has_def = true;
            score = score.saturating_add(36);
        }
        if line == "end" {
            has_end = true;
        }
        if line.starts_with("require '")
            || line.starts_with("require \"")
            || line.starts_with("require_relative ")
        {
            score = score.saturating_add(38);
        }
        if line.starts_with("attr_accessor ")
            || line.starts_with("attr_reader ")
            || line.starts_with("attr_writer ")
        {
            score = score.saturating_add(55);
        }
        if line.starts_with("puts ") {
            score = score.saturating_add(26);
        }
        if line.starts_with("class ") && line.contains(" < ") && !line.contains('{') {
            score = score.saturating_add(35);
        }
        if line.starts_with("module ") && !line.contains('{') && !line.ends_with(';') {
            score = score.saturating_add(25);
        }
    }
    if has_def && has_end {
        score = score.saturating_add(35);
    }
    if ctx.trimmed.contains(".each do |") || ctx.trimmed.contains(".map do |") {
        score = score.saturating_add(42);
    }
    if ctx.trimmed.contains("#{") && has_end {
        score = score.saturating_add(18);
    }
    score.min(100)
}

fn is_makefile_target(raw: &str) -> bool {
    if raw.starts_with(' ') || raw.starts_with('\t') || raw.starts_with('#') {
        return false;
    }
    let Some((target, rest)) = raw.split_once(':') else {
        return false;
    };
    if rest.starts_with('=') || rest.starts_with(':') {
        return false;
    }
    !target.is_empty()
        && !target.contains(' ')
        && target
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b'/' | b'%'))
}

fn starts_with_log_timestamp(line: &str) -> bool {
    let bytes = line.as_bytes();
    // Match `YYYY-MM-DD HH:MM:SS` or `YYYY-MM-DDTHH:MM:SS` (optionally wrapped in `[`).
    let slice = if bytes.first() == Some(&b'[') {
        &bytes[1..]
    } else {
        bytes
    };
    if slice.len() < 19 {
        return false;
    }
    slice[0..4].iter().all(u8::is_ascii_digit)
        && (slice[4] == b'-' || slice[4] == b'/')
        && slice[5..7].iter().all(u8::is_ascii_digit)
        && (slice[7] == b'-' || slice[7] == b'/')
        && slice[8..10].iter().all(u8::is_ascii_digit)
        && (slice[10] == b' ' || slice[10] == b'T')
        && slice[11..13].iter().all(u8::is_ascii_digit)
        && slice[13] == b':'
        && slice[14..16].iter().all(u8::is_ascii_digit)
        && slice[16] == b':'
        && slice[17..19].iter().all(u8::is_ascii_digit)
}

fn has_log_level(line: &str) -> bool {
    [
        " INFO ",
        " WARN ",
        " WARNING ",
        " ERROR ",
        " DEBUG ",
        " TRACE ",
        " FATAL ",
        "[INFO]",
        "[WARN]",
        "[ERROR]",
        "[DEBUG]",
        "[TRACE]",
        "[FATAL]",
        " INFO:",
        " WARN:",
        " ERROR:",
        " DEBUG:",
    ]
    .iter()
    .any(|marker| line.contains(marker))
}

fn looks_like_shell_assignment(line: &str) -> bool {
    let Some((name, _)) = line.split_once('=') else {
        return false;
    };
    !name.is_empty()
        && name
            .chars()
            .all(|ch| ch.is_ascii_uppercase() || ch.is_ascii_digit() || ch == '_')
        && name
            .chars()
            .next()
            .is_some_and(|ch| ch.is_ascii_uppercase() || ch == '_')
}
