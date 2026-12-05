// SPDX-License-Identifier: MIT OR Apache-2.0

//! Shared contract tests enforced across every built-in formatter provider.
//!
//! Any new language or provider registered in `FormatterRegistry::built_in()`
//! must satisfy these invariants:
//! 1. Unique language ownership (no duplicate routing conflicts).
//! 2. Idempotency (`format(format(x)) == Unchanged`).
//! 3. CRLF and final-newline preservation.
//! 4. Cooperative cancellation (`Cancelled` returned immediately).
//! 5. UTF-8 / CJK literal and comment preservation.
//! 6. Selection scope + base-indent preservation.

use crate::{
    CancellationToken, CharSelection, FormatEdit, FormatError, FormatOutcome, FormatRequest,
    FormatScope, FormatStyle, FormatterRegistry, IndentStyle, LanguageOrigin, LineEnding,
};
use ropey::Rope;
use std::collections::HashSet;
use std::sync::Arc;
use wisp_syntax::Language;

const SAMPLES: &[(Language, &str)] = &[
    (Language::Json, "{\"中文\":1,\"items\":[true,false]}"),
    (Language::Json, "{ // 注释\n\"a\":1, }"),
    (
        Language::Sql,
        "select id,name from users where note='中文' and active=true;",
    ),
    (
        Language::Java,
        "class Demo{void run(){String s=\"中文\";if(a>0){foo(s);}}}",
    ),
    (
        Language::C,
        "#include <stdio.h>\nint add(int a,int b){/* 中文 */return a+b;}",
    ),
    (
        Language::Cpp,
        "#include <vector>\nint f(){std::vector<int> v;return v.size();}",
    ),
    (
        Language::Go,
        "package main\nfunc main(){msg:=\"中文\"\nif len(msg)>0{println(msg)}}",
    ),
    (
        Language::Rust,
        "fn greet<'a>(s:&'a str)->&'a str{// 中文\nprintln!(\"{}\",s);s}",
    ),
    (
        Language::JavaScript,
        "const f=(a,b)=>{const s=\"中文\";return a+b;};",
    ),
    (
        Language::TypeScript,
        "const f=(a:number,b?:string):number=>{return a+1;};",
    ),
    (Language::Xml, "<root><item>中文</item></root>"),
    (
        Language::Html,
        "<!DOCTYPE html><html><body><p>中文</p><br></body></html>",
    ),
    (
        Language::Svg,
        "<svg viewBox=\"0 0 10 10\"><rect width=\"10\" height=\"10\"/></svg>",
    ),
    (Language::Css, ".box>a:hover{color:#fff;/* 中文 */}"),
    (Language::Scss, "$c:#fff;// 中文\n.btn{&:hover{color:$c;}}"),
    (Language::Less, "@c:#fff;// 中文\n.btn{color:@c;}"),
];

fn make_request(language: Language, text: &str, style: FormatStyle) -> FormatRequest {
    FormatRequest {
        language,
        language_origin: LanguageOrigin::Automatic,
        raw_language_hint: None,
        text: Arc::from(text),
        selection: CharSelection::caret(0),
        scope: FormatScope::WholeBlock,
        style,
    }
}

fn apply(text: &str, edits: &[FormatEdit]) -> String {
    let mut rope = Rope::from(text);
    for edit in edits {
        assert_eq!(rope.slice(edit.range.clone()).to_string(), edit.removed);
        rope.remove(edit.range.clone());
        rope.insert(edit.range.start, &edit.replacement);
    }
    rope.to_string()
}

#[test]
fn built_in_providers_own_disjoint_languages_and_have_contract_samples() {
    let registry = FormatterRegistry::built_in();
    let mut seen = HashSet::new();
    for descriptor in registry.descriptors() {
        assert!(descriptor.built_in, "built_in provider must set built_in");
        for &lang in descriptor.languages {
            assert!(
                seen.insert(lang),
                "duplicate built-in provider registered for {lang:?}"
            );
            assert!(
                SAMPLES.iter().any(|(sample_lang, _)| *sample_lang == lang),
                "missing contract test sample for registered language {lang:?}"
            );
        }
    }
}

#[test]
fn every_registered_language_is_idempotent_and_preserves_utf8() {
    let registry = FormatterRegistry::built_in();
    let style = FormatStyle {
        indent: IndentStyle::Spaces(4),
        line_ending: LineEnding::Lf,
    };

    for &(language, sample) in SAMPLES {
        let first = registry
            .format(
                &make_request(language, sample, style),
                &CancellationToken::default(),
            )
            .unwrap_or_else(|err| panic!("first format failed for {language:?}: {err}"));
        let formatted = match first {
            FormatOutcome::Unchanged { .. } => sample.to_owned(),
            FormatOutcome::Changed { edits, .. } => apply(sample, &edits),
        };
        if sample.contains("中文") {
            assert!(
                formatted.contains("中文"),
                "UTF-8 content lost for {language:?}: {formatted}"
            );
        }

        let second = registry
            .format(
                &make_request(language, &formatted, style),
                &CancellationToken::default(),
            )
            .unwrap_or_else(|err| panic!("second format failed for {language:?}: {err}"));
        assert!(
            matches!(second, FormatOutcome::Unchanged { .. }),
            "formatter is not idempotent for {language:?}:\nfirst:\n{formatted}\nsecond:\n{second:?}"
        );
    }
}

#[test]
fn every_registered_language_preserves_crlf_and_final_newline() {
    let registry = FormatterRegistry::built_in();
    let style = FormatStyle {
        indent: IndentStyle::Spaces(2),
        line_ending: LineEnding::CrLf,
    };

    for &(language, sample) in SAMPLES {
        let with_crlf = format!("{}\r\n", sample.replace('\n', "\r\n"));
        let outcome = registry
            .format(
                &make_request(language, &with_crlf, style),
                &CancellationToken::default(),
            )
            .unwrap_or_else(|err| panic!("CRLF format failed for {language:?}: {err}"));
        let formatted = match outcome {
            FormatOutcome::Unchanged { .. } => with_crlf.clone(),
            FormatOutcome::Changed { edits, .. } => apply(&with_crlf, &edits),
        };
        assert!(
            formatted.ends_with("\r\n"),
            "final CRLF lost for {language:?}: {formatted:?}"
        );
        assert!(
            !formatted.replace("\r\n", "").contains('\n'),
            "stray LF emitted for {language:?}: {formatted:?}"
        );
    }
}

#[test]
fn every_registered_language_honors_cancellation() {
    let registry = FormatterRegistry::built_in();
    let cancelled = CancellationToken::default();
    cancelled.cancel();

    for &(language, sample) in SAMPLES {
        let req = make_request(language, sample, FormatStyle::default());
        assert_eq!(
            registry.format(&req, &cancelled),
            Err(FormatError::Cancelled),
            "cancellation ignored for {language:?}"
        );
    }
}

#[test]
fn selection_format_preserves_outer_base_indentation() {
    let registry = FormatterRegistry::built_in();
    let source = "class App {\n    void run() {\n        if(a>0){b();}\n    }\n}";
    let needle = "        if(a>0){b();}";
    let start = source.find(needle).expect("needle");
    let end = start + needle.len();

    let request = FormatRequest {
        language: Language::Java,
        language_origin: LanguageOrigin::Manual,
        raw_language_hint: None,
        text: Arc::from(source),
        selection: CharSelection::new(start, end),
        scope: FormatScope::Selection(start..end),
        style: FormatStyle {
            indent: IndentStyle::Spaces(4),
            line_ending: LineEnding::Lf,
        },
    };
    let FormatOutcome::Changed { edits, .. } = registry
        .format(&request, &CancellationToken::default())
        .expect("selection format should succeed")
    else {
        panic!("compact selection should change");
    };
    let formatted = apply(source, &edits);
    assert_eq!(
        formatted,
        "class App {\n    void run() {\n        if (a > 0) {\n            b();\n        }\n    }\n}"
    );
}
