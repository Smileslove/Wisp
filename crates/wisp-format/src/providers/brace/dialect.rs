// SPDX-License-Identifier: MIT OR Apache-2.0

//! Language dialect table for the shared brace-family formatter.
//!
//! Adding a new C-family / brace-delimited language only requires adding a
//! static [`BraceDialect`] entry here and listing its [`Language`] in
//! `providers/brace/mod.rs`.

use wisp_syntax::Language;

/// Declarative syntax profile for one brace-delimited programming language.
#[derive(Debug, Clone, Copy)]
pub(super) struct BraceDialect {
    pub(super) language: Language,
    /// Rust supports nested `/* /* */ */` block comments.
    pub(super) nested_block_comments: bool,
    /// C / C++ `#include` / `#define` preprocessor directives stay at column 0.
    pub(super) has_preprocessor: bool,
    /// Rust `#[...]` and `#![...]` attributes glue `#` to `[` / `!`.
    pub(super) has_rust_attributes: bool,
    /// Rust `'a` / `'static` lifetimes vs `'x'` char literals.
    pub(super) has_rust_lifetimes: bool,
    /// Rust `r#"..."#`, `br#"..."#`, `cr#"..."#` raw strings.
    pub(super) has_rust_raw_strings: bool,
    /// C++ `R"delim(...)delim"` raw strings and user-defined literal suffixes.
    pub(super) has_cpp_raw_strings: bool,
    /// C / C++ prefixed strings and chars (`L"..."`, `u8"..."`, `u"..."`, `U"..."`).
    pub(super) has_cpp_prefixed_strings: bool,
    /// C++14 single-quote digit separators (`1'000'000`).
    pub(super) has_digit_separators: bool,
    /// Java `"""..."""` text blocks.
    pub(super) has_triple_quotes: bool,
    /// Go / JS / TS `` `...` `` backtick strings.
    pub(super) has_backtick_strings: bool,
    /// JS / TS backtick template strings support `\` escapes; Go raw strings do not.
    pub(super) backtick_has_escapes: bool,
    /// JS / TS `/pattern/flags` regular expression literals.
    pub(super) has_regex_literals: bool,
    /// `->` has spaces around it in Rust/Java (`fn f() -> i32`, `x -> x + 1`),
    /// but is tightly bound in C/C++ (`ptr->field`).
    pub(super) spaced_arrow: bool,
    /// Whether `::` path separator is used (Rust / C++ / Java method refs).
    pub(super) has_double_colon: bool,
    /// Language allows `$` inside identifiers (Java / JS / TS).
    pub(super) dollar_in_ident: bool,
    /// Control-flow keywords that take a space before `(` (e.g. `if (x)`).
    pub(super) control_keywords: &'static [&'static str],
}

pub(super) const SUPPORTED_LANGUAGES: &[Language] = &[
    Language::Java,
    Language::C,
    Language::Cpp,
    Language::Go,
    Language::Rust,
    Language::JavaScript,
    Language::TypeScript,
];

const JAVA_DIALECT: BraceDialect = BraceDialect {
    language: Language::Java,
    nested_block_comments: false,
    has_preprocessor: false,
    has_rust_attributes: false,
    has_rust_lifetimes: false,
    has_rust_raw_strings: false,
    has_cpp_raw_strings: false,
    has_cpp_prefixed_strings: false,
    has_digit_separators: false,
    has_triple_quotes: true,
    has_backtick_strings: false,
    backtick_has_escapes: false,
    has_regex_literals: false,
    spaced_arrow: true,
    has_double_colon: true,
    dollar_in_ident: true,
    control_keywords: &[
        "if",
        "for",
        "while",
        "switch",
        "catch",
        "synchronized",
        "return",
        "throw",
    ],
};

const C_DIALECT: BraceDialect = BraceDialect {
    language: Language::C,
    nested_block_comments: false,
    has_preprocessor: true,
    has_rust_attributes: false,
    has_rust_lifetimes: false,
    has_rust_raw_strings: false,
    has_cpp_raw_strings: false,
    has_cpp_prefixed_strings: true,
    has_digit_separators: false,
    has_triple_quotes: false,
    has_backtick_strings: false,
    backtick_has_escapes: false,
    has_regex_literals: false,
    spaced_arrow: false,
    has_double_colon: false,
    dollar_in_ident: false,
    control_keywords: &["if", "for", "while", "switch", "return", "sizeof"],
};

const CPP_DIALECT: BraceDialect = BraceDialect {
    language: Language::Cpp,
    nested_block_comments: false,
    has_preprocessor: true,
    has_rust_attributes: false,
    has_rust_lifetimes: false,
    has_rust_raw_strings: false,
    has_cpp_raw_strings: true,
    has_cpp_prefixed_strings: true,
    has_digit_separators: true,
    has_triple_quotes: false,
    has_backtick_strings: false,
    backtick_has_escapes: false,
    has_regex_literals: false,
    spaced_arrow: false,
    has_double_colon: true,
    dollar_in_ident: false,
    control_keywords: &[
        "if", "for", "while", "switch", "catch", "return", "throw", "co_await",
    ],
};

const GO_DIALECT: BraceDialect = BraceDialect {
    language: Language::Go,
    nested_block_comments: false,
    has_preprocessor: false,
    has_rust_attributes: false,
    has_rust_lifetimes: false,
    has_rust_raw_strings: false,
    has_cpp_raw_strings: false,
    has_cpp_prefixed_strings: false,
    has_digit_separators: false,
    has_triple_quotes: false,
    has_backtick_strings: true,
    backtick_has_escapes: false,
    has_regex_literals: false,
    spaced_arrow: true,
    has_double_colon: false,
    dollar_in_ident: false,
    control_keywords: &["if", "for", "switch", "select", "return", "go", "defer"],
};

const RUST_DIALECT: BraceDialect = BraceDialect {
    language: Language::Rust,
    nested_block_comments: true,
    has_preprocessor: false,
    has_rust_attributes: true,
    has_rust_lifetimes: true,
    has_rust_raw_strings: true,
    has_cpp_raw_strings: false,
    has_cpp_prefixed_strings: false,
    has_digit_separators: false,
    has_triple_quotes: false,
    has_backtick_strings: false,
    backtick_has_escapes: false,
    has_regex_literals: false,
    spaced_arrow: true,
    has_double_colon: true,
    dollar_in_ident: false,
    control_keywords: &["if", "for", "while", "match", "return", "in", "where"],
};

const JS_DIALECT: BraceDialect = BraceDialect {
    language: Language::JavaScript,
    nested_block_comments: false,
    has_preprocessor: false,
    has_rust_attributes: false,
    has_rust_lifetimes: false,
    has_rust_raw_strings: false,
    has_cpp_raw_strings: false,
    has_cpp_prefixed_strings: false,
    has_digit_separators: false,
    has_triple_quotes: false,
    has_backtick_strings: true,
    backtick_has_escapes: true,
    has_regex_literals: true,
    spaced_arrow: true,
    has_double_colon: false,
    dollar_in_ident: true,
    control_keywords: &[
        "if", "for", "while", "switch", "catch", "with", "return", "throw", "await", "yield",
    ],
};

const TS_DIALECT: BraceDialect = BraceDialect {
    language: Language::TypeScript,
    ..JS_DIALECT
};

pub(super) fn dialect_for(language: Language) -> Option<&'static BraceDialect> {
    match language {
        Language::Java => Some(&JAVA_DIALECT),
        Language::C => Some(&C_DIALECT),
        Language::Cpp => Some(&CPP_DIALECT),
        Language::Go => Some(&GO_DIALECT),
        Language::Rust => Some(&RUST_DIALECT),
        Language::JavaScript => Some(&JS_DIALECT),
        Language::TypeScript => Some(&TS_DIALECT),
        _ => None,
    }
}
