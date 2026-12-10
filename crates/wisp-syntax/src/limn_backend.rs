//! Private MIT `limn-hl` grammar and token adapter.
//!
//! All `limn` types stay strictly inside this module so the rest of `wisp-syntax`
//! and downstream crates never couple to upstream lexer details.

use limn::{lang, Grammar, Token as LimnToken, TokenKind as LimnTokenKind};

use crate::highlighter::TokenKind;
use crate::languages::Language;

/// Return the `limn-hl` grammar for languages handled by the block-level engine.
///
/// Languages that rely on Wisp's specialized semantics (Markdown/Astro embedded
/// fences and frontmatter, HTML/XML tag+attribute splitting, CSV/TSV column
/// coloring, Log severity, Diff/LaTeX) intentionally remain on the line-by-line
/// `winc-syntax` backend.
pub(crate) fn grammar(language: Language) -> Option<&'static Grammar> {
    let grammar = match language {
        Language::Python => lang::py(),
        Language::Rust => lang::rs(),
        Language::TypeScript => lang::ts(),
        Language::JavaScript => lang::js(),
        Language::ArkTs => lang::arkts(),
        Language::Go => lang::go(),
        Language::C => lang::c(),
        Language::Cpp => lang::cpp(),
        Language::ObjectiveC => lang::objc(),
        Language::ObjectiveCpp => lang::objcpp(),
        Language::Java => lang::java(),
        Language::Kotlin => lang::kt(),
        Language::Swift => lang::swift(),
        Language::Scala => lang::scala(),
        Language::Groovy => lang::groovy(),
        Language::CSharp => lang::cs(),
        Language::Php => lang::php(),
        Language::Ruby => lang::rb(),
        Language::Lua => lang::lua(),
        Language::Perl => lang::perl(),
        Language::R => lang::r(),
        Language::Dart => lang::dart(),
        Language::Zig => lang::zig(),
        Language::Haskell => lang::haskell(),
        Language::Elixir => lang::elixir(),
        Language::Erlang => lang::erlang(),
        Language::Julia => lang::julia(),
        Language::Clojure => lang::clojure(),
        Language::Ocaml => lang::ocaml(),
        Language::FSharp => lang::fsharp(),
        Language::Bash => lang::bash(),
        Language::Fish => lang::fish(),
        Language::PowerShell => lang::powershell(),
        Language::Batch => lang::bat(),
        Language::Dockerfile => lang::docker(),
        Language::Makefile => lang::make(),
        Language::CMake => lang::cmake(),
        Language::Hcl => lang::hcl(),
        Language::Protobuf => lang::proto(),
        Language::Graphql => lang::graphql(),
        Language::Nix => lang::nix(),
        Language::Toml => lang::toml(),
        Language::Yaml => lang::yaml(),
        Language::Ini => lang::ini(),
        Language::Dotenv => lang::dotenv(),
        Language::Ignore => lang::gitignore(),
        Language::Json => lang::json(),
        Language::Http => lang::http(),
        Language::Css => lang::css(),
        Language::Scss => lang::scss(),
        Language::Sass => lang::sass(),
        Language::Sql => lang::sql(),
        Language::Nginx => lang::nginx(),
        Language::Caddy => lang::caddy(),
        Language::Prisma => lang::prisma(),
        Language::Just => lang::just(),
        Language::Cue => lang::cue(),
        Language::Jq => lang::jq(),
        Language::Kdl => lang::kdl(),
        Language::Solidity => lang::solidity(),
        Language::GitAttributes => lang::gitattributes(),
        Language::Codeowners => lang::codeowners(),
        Language::Cangjie => lang::cangjie(),
        Language::Glsl => lang::glsl(),
        _ => return None,
    };
    Some(grammar)
}

pub(crate) fn supports(language: Language) -> bool {
    grammar(language).is_some()
}

pub(crate) fn map_token_kind(kind: LimnTokenKind) -> Option<TokenKind> {
    match kind {
        LimnTokenKind::Plain | LimnTokenKind::Operator | LimnTokenKind::Punctuation => None,
        LimnTokenKind::Keyword => Some(TokenKind::Keyword),
        LimnTokenKind::Type => Some(TokenKind::Type),
        LimnTokenKind::Constant => Some(TokenKind::Builtin),
        LimnTokenKind::Number => Some(TokenKind::Number),
        LimnTokenKind::String => Some(TokenKind::String),
        LimnTokenKind::Escape => Some(TokenKind::Escape),
        LimnTokenKind::Comment => Some(TokenKind::Comment),
        LimnTokenKind::Func => Some(TokenKind::Function),
        LimnTokenKind::Variable => Some(TokenKind::Variable),
        LimnTokenKind::Property => Some(TokenKind::Property),
        LimnTokenKind::Section => Some(TokenKind::Heading),
        LimnTokenKind::Inserted => Some(TokenKind::Inserted),
        LimnTokenKind::Deleted => Some(TokenKind::Deleted),
        LimnTokenKind::Error => Some(TokenKind::Warning),
    }
}

pub(crate) fn tokenize(grammar: &'static Grammar, text: &str) -> Vec<LimnToken> {
    limn::tokenize(text, Some(grammar), Some(lang::all()))
}
