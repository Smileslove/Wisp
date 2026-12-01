// SPDX-License-Identifier: MIT OR Apache-2.0

//! Fixed virtual filenames used only to select a parser dialect.
//!
//! A block has no filesystem identity. Raw language hints are matched against a
//! small allow-list and are never interpreted as paths.

use crate::FormatRequest;
use jotray_syntax::Language;
use std::path::Path;

pub(super) fn script(request: &FormatRequest) -> &'static Path {
    let hint = request
        .raw_language_hint
        .as_deref()
        .unwrap_or_default()
        .trim();
    match request.language {
        Language::JavaScript if hint.eq_ignore_ascii_case("mjs") => Path::new("snippet.mjs"),
        Language::JavaScript => Path::new("snippet.js"),
        Language::TypeScript if hint.eq_ignore_ascii_case("tsx") => Path::new("snippet.tsx"),
        Language::TypeScript => Path::new("snippet.ts"),
        _ => Path::new("snippet.js"),
    }
}

/// Optional parser fallback for canonical UI choices and Auto detection.
///
/// The fallback remains a fixed internal path. It is attempted only after the
/// normal JavaScript/TypeScript parser rejects the block, so valid TypeScript
/// angle-bracket syntax never gets reinterpreted as JSX.
pub(super) fn script_fallback(request: &FormatRequest) -> Option<&'static Path> {
    let primary = script(request);
    match request.language {
        Language::JavaScript if primary == Path::new("snippet.js") => {
            Some(Path::new("snippet.jsx"))
        }
        Language::TypeScript if primary == Path::new("snippet.ts") => {
            Some(Path::new("snippet.tsx"))
        }
        _ => None,
    }
}

pub(super) fn toml() -> &'static Path {
    Path::new("snippet.toml")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CharSelection, FormatScope, FormatStyle, LanguageOrigin};
    use std::sync::Arc;

    fn request(language: Language, hint: &str) -> FormatRequest {
        FormatRequest {
            language,
            language_origin: LanguageOrigin::Manual,
            raw_language_hint: Some(Arc::from(hint)),
            text: Arc::from(""),
            selection: CharSelection::caret(0),
            scope: FormatScope::WholeBlock,
            style: FormatStyle::default(),
        }
    }

    #[test]
    fn only_published_dialect_hints_affect_the_virtual_name() {
        assert_eq!(
            script(&request(Language::JavaScript, "mjs")),
            Path::new("snippet.mjs")
        );
        assert_eq!(
            script(&request(Language::TypeScript, "tsx")),
            Path::new("snippet.tsx")
        );
        assert_eq!(
            script(&request(Language::TypeScript, "../../secret.tsx")),
            Path::new("snippet.ts")
        );
        assert_eq!(
            script_fallback(&request(Language::TypeScript, "typescript")),
            Some(Path::new("snippet.tsx"))
        );
        assert_eq!(
            script_fallback(&request(Language::JavaScript, "javascript")),
            Some(Path::new("snippet.jsx"))
        );
        assert_eq!(script_fallback(&request(Language::TypeScript, "tsx")), None);
        assert_eq!(toml(), Path::new("snippet.toml"));
        assert_ne!(toml(), Path::new("Cargo.toml"));
    }
}
