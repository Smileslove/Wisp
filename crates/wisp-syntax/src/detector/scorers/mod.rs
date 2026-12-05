//! Layer 2 (L2): Modular feature scorers grouped by language family.
//!
//! Adding a new L2 language requires only:
//! 1. Implementing `pub(super) fn score_<lang>(ctx: &SampleContext<'_>) -> u8`
//!    in the matching family submodule (`markup_data`, `scripting`, or `systems_oop`).
//! 2. Adding a `(Language::..., ...)` entry to [`INDEPENDENT_SCORERS`] below.
//! 3. Adding at least one positive sample to `benchmark_tests.rs` (enforced by tests).

mod markup_data;
mod scripting;
mod systems_oop;

use super::context::SampleContext;
use super::Candidate;
use crate::Language;

/// Function signature for an independent L2 language scorer.
pub(super) type ScorerFn = fn(&SampleContext<'_>) -> u8;

/// Static registry of independent L2 language scorers.
///
/// Close-cousin superset pairs (`JavaScript`/`TypeScript` and `CSS`/`SCSS`) are
/// resolved separately in [`score_top_two`] so superset specificity can cleanly
/// arbitrate against the base language.
const INDEPENDENT_SCORERS: &[(Language, ScorerFn)] = &[
    // Markup, configuration & data formats
    (Language::Json, markup_data::score_json),
    (Language::Html, markup_data::score_html),
    (Language::Xml, markup_data::score_xml),
    (Language::Markdown, markup_data::score_markdown),
    (Language::Yaml, markup_data::score_yaml),
    (Language::Toml, markup_data::score_toml_truncated),
    (Language::Ini, markup_data::score_ini),
    (Language::Graphql, markup_data::score_graphql),
    // Scripting, query & operational formats
    (Language::Python, scripting::score_python),
    (Language::Bash, scripting::score_bash),
    (Language::Makefile, scripting::score_makefile),
    (Language::Log, scripting::score_log),
    (Language::Sql, scripting::score_sql),
    (Language::Php, scripting::score_php),
    (Language::Ruby, scripting::score_ruby),
    // Systems & compiled OOP languages
    (Language::Rust, systems_oop::score_rust),
    (Language::Go, systems_oop::score_go),
    (Language::Java, systems_oop::score_java),
    (Language::C, systems_oop::score_c),
    (Language::Cpp, systems_oop::score_cpp),
    (Language::CSharp, systems_oop::score_csharp),
    (Language::Swift, systems_oop::score_swift),
    (Language::Kotlin, systems_oop::score_kotlin),
];

/// Evaluate all registered L2 scorers and return `(best, second)` without heap allocation.
pub(super) fn score_top_two(ctx: &SampleContext<'_>) -> (Candidate, Candidate) {
    let mut best = Candidate::new(Language::Text, 0);
    let mut second = Candidate::new(Language::Text, 0);

    let mut push = |candidate: Candidate| {
        if candidate.score > best.score {
            second = best;
            best = candidate;
        } else if candidate.score > second.score {
            second = candidate;
        }
    };

    for &(language, scorer) in INDEPENDENT_SCORERS {
        push(Candidate::new(language, scorer(ctx)));
    }

    let (js, ts) = score_js_ts_pair(ctx);
    push(js);
    push(ts);

    let (css, scss) = score_css_scss_pair(ctx);
    push(css);
    push(scss);

    (best, second)
}

fn score_js_ts_pair(ctx: &SampleContext<'_>) -> (Candidate, Candidate) {
    let js_raw = scripting::score_javascript(ctx);
    let ts_specific = scripting::score_typescript_specific(ctx);
    let ts_score = (js_raw / 2).saturating_add(ts_specific).min(100);
    let js_score = if ts_specific >= 60 {
        js_raw.saturating_sub(20)
    } else {
        js_raw
    };
    (
        Candidate::new(Language::JavaScript, js_score),
        Candidate::new(Language::TypeScript, ts_score),
    )
}

fn score_css_scss_pair(ctx: &SampleContext<'_>) -> (Candidate, Candidate) {
    let css_raw = markup_data::score_css(ctx);
    let scss_specific = markup_data::score_scss_specific(ctx);
    let scss_score = if scss_specific > 0 && (css_raw >= 30 || scss_specific >= 70) {
        (css_raw / 2).saturating_add(scss_specific).min(100)
    } else {
        0
    };
    let css_score = if scss_specific >= 40 {
        css_raw.saturating_sub(20)
    } else {
        css_raw
    };
    (
        Candidate::new(Language::Css, css_score),
        Candidate::new(Language::Scss, scss_score),
    )
}

/// All languages actively scored in Layer 2 (used by regression tests to verify corpus coverage).
#[cfg(test)]
pub(super) fn registered_languages() -> Vec<Language> {
    let mut langs: Vec<Language> = INDEPENDENT_SCORERS
        .iter()
        .map(|&(language, _)| language)
        .collect();
    langs.extend_from_slice(&[
        Language::JavaScript,
        Language::TypeScript,
        Language::Css,
        Language::Scss,
    ]);
    langs
}
