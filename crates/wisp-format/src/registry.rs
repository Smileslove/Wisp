// SPDX-License-Identifier: MIT OR Apache-2.0

use crate::providers::{
    MarkdownFormatter, SqlFormatter, TomlFormatter, TypeScriptFormatter, WincJsonFormatter,
};
use crate::{
    CancellationToken, CharSelection, FormatEdit, FormatError, FormatOutcome, FormatRequest,
    FormatScope, FormatterId, FormatterProvider, MAX_FORMAT_INPUT_BYTES, MAX_FORMAT_OUTPUT_BYTES,
};
use ropey::Rope;

/// Map a live selection through a provider's descending format edits.
///
/// This deliberately returns Wisp types while keeping WinC's whitespace-aware
/// position mapping private to the format adapter boundary.
pub fn map_selection(
    edits: &[FormatEdit],
    selection: CharSelection,
) -> Result<CharSelection, FormatError> {
    let changes: Vec<_> = edits
        .iter()
        .map(|edit| {
            if edit.range.start > edit.range.end
                || edit.range.end - edit.range.start != edit.removed.chars().count()
            {
                return Err(FormatError::Invariant(
                    "edit range and removed text disagree",
                ));
            }
            Ok(winc_core::Change {
                start: edit.range.start,
                removed: edit.removed.clone(),
                inserted: edit.replacement.clone(),
            })
        })
        .collect::<Result<_, _>>()?;
    let mapped = winc_core::diff::map_positions(&changes, &[selection.anchor, selection.head]);
    if mapped.len() != 2 {
        return Err(FormatError::Invariant("selection mapping length changed"));
    }
    Ok(CharSelection::new(mapped[0], mapped[1]))
}

/// Ordered formatter provider registry.
pub struct FormatterRegistry {
    providers: Vec<Box<dyn FormatterProvider>>,
}

impl FormatterRegistry {
    /// Registry containing Wisp's built-in P0 providers.
    pub fn built_in() -> Self {
        Self {
            providers: vec![
                Box::new(WincJsonFormatter),
                Box::new(SqlFormatter),
                Box::new(TypeScriptFormatter),
                Box::new(MarkdownFormatter),
                Box::new(TomlFormatter),
            ],
        }
    }

    /// Registry used by the application.
    ///
    /// This intentionally contains only formatters bundled into Wisp. It does
    /// not inspect `PATH`, launch a shell, or depend on user-installed tools.
    pub fn standard() -> Self {
        Self::built_in()
    }

    /// Format with the first provider supporting the effective language and scope.
    pub fn format(
        &self,
        request: &FormatRequest,
        cancel: &CancellationToken,
    ) -> Result<FormatOutcome, FormatError> {
        cancel.check()?;
        if request.text.len() > MAX_FORMAT_INPUT_BYTES {
            return Err(FormatError::InputTooLarge {
                actual_bytes: request.text.len(),
                limit_bytes: MAX_FORMAT_INPUT_BYTES,
            });
        }
        let language_providers: Vec<_> = self
            .providers
            .iter()
            .filter(|provider| provider.descriptor().languages.contains(&request.language))
            .collect();
        if language_providers.is_empty() {
            return Err(FormatError::UnsupportedLanguage(request.language));
        }
        let scope_providers: Vec<_> = language_providers
            .into_iter()
            .filter(|provider| {
                !matches!(request.scope, crate::FormatScope::Selection(_))
                    || provider.descriptor().selection
            })
            .collect();
        if scope_providers.is_empty() {
            return Err(FormatError::UnsupportedScope);
        }
        let provider = scope_providers
            .into_iter()
            .find(|provider| {
                request.language_origin == crate::LanguageOrigin::Manual
                    || provider.descriptor().auto_safe
            })
            .ok_or(FormatError::UnsupportedLanguage(request.language))?;
        let input_chars = validate_request(request)?;
        let descriptor = provider.descriptor();
        let outcome = provider.format(request, cancel)?;
        cancel.check()?;
        normalize_outcome(request, input_chars, descriptor.id, outcome)
    }

    /// Descriptors in provider resolution order.
    pub fn descriptors(
        &self,
    ) -> impl ExactSizeIterator<Item = &'static crate::FormatterDescriptor> + '_ {
        self.providers.iter().map(|provider| provider.descriptor())
    }
}

fn validate_request(request: &FormatRequest) -> Result<usize, FormatError> {
    let input_chars = request.text.chars().count();
    if request.selection.anchor > input_chars || request.selection.head > input_chars {
        return Err(FormatError::InvalidRange);
    }
    if let FormatScope::Selection(range) = &request.scope {
        if range.start > range.end || range.end > input_chars {
            return Err(FormatError::InvalidRange);
        }
    }
    Ok(input_chars)
}

fn normalize_outcome(
    request: &FormatRequest,
    input_chars: usize,
    expected_formatter: FormatterId,
    outcome: FormatOutcome,
) -> Result<FormatOutcome, FormatError> {
    match outcome {
        FormatOutcome::Unchanged { formatter } => {
            validate_formatter_id(formatter, expected_formatter)?;
            Ok(FormatOutcome::Unchanged { formatter })
        }
        FormatOutcome::Changed {
            formatter,
            mut edits,
            selection,
        } => {
            validate_formatter_id(formatter, expected_formatter)?;
            if edits.is_empty() {
                // Selection-only changes are deliberately outside the formatting
                // contract, so an empty edit set is a canonical no-op.
                return Ok(FormatOutcome::Unchanged { formatter });
            }

            let source = Rope::from(request.text.as_ref());
            for edit in &edits {
                validate_edit(request, &source, input_chars, edit)?;
            }
            edits.retain(|edit| edit.removed != edit.replacement);
            if edits.is_empty() {
                return Ok(FormatOutcome::Unchanged { formatter });
            }
            edits.sort_by(|left, right| {
                right.range.start.cmp(&left.range.start).then_with(|| {
                    let left_replaces = left.range.start != left.range.end;
                    let right_replaces = right.range.start != right.range.end;
                    right_replaces.cmp(&left_replaces)
                })
            });
            validate_non_overlapping(&edits)?;

            let mut output_bytes = request.text.len();
            let mut output_chars = input_chars;
            for edit in &edits {
                output_bytes = output_bytes
                    .checked_sub(edit.removed.len())
                    .and_then(|size| size.checked_add(edit.replacement.len()))
                    .ok_or(FormatError::Invariant("formatted output length overflowed"))?;
                output_chars = output_chars
                    .checked_sub(edit.range.end - edit.range.start)
                    .and_then(|size| size.checked_add(edit.replacement.chars().count()))
                    .ok_or(FormatError::Invariant("formatted output length overflowed"))?;
            }
            if output_bytes > MAX_FORMAT_OUTPUT_BYTES {
                return Err(FormatError::OutputTooLarge {
                    actual_bytes: output_bytes,
                    limit_bytes: MAX_FORMAT_OUTPUT_BYTES,
                });
            }
            if selection.anchor > output_chars || selection.head > output_chars {
                return Err(FormatError::Invariant(
                    "formatted selection lies outside the result",
                ));
            }

            Ok(FormatOutcome::Changed {
                formatter,
                edits,
                selection,
            })
        }
    }
}

fn validate_formatter_id(actual: FormatterId, expected: FormatterId) -> Result<(), FormatError> {
    if actual != expected {
        return Err(FormatError::Invariant(
            "provider returned a different formatter id",
        ));
    }
    Ok(())
}

fn validate_edit(
    request: &FormatRequest,
    source: &Rope,
    input_chars: usize,
    edit: &FormatEdit,
) -> Result<(), FormatError> {
    if edit.range.start > edit.range.end || edit.range.end > input_chars {
        return Err(FormatError::Invariant("formatter edit range is invalid"));
    }
    if edit.range.end - edit.range.start != edit.removed.chars().count() {
        return Err(FormatError::Invariant(
            "edit range and removed text disagree",
        ));
    }
    if !source
        .slice(edit.range.clone())
        .chars()
        .eq(edit.removed.chars())
    {
        return Err(FormatError::Invariant(
            "formatter removed text does not match the source",
        ));
    }
    if let FormatScope::Selection(scope) = &request.scope {
        if edit.range.start < scope.start || edit.range.end > scope.end {
            return Err(FormatError::Invariant(
                "formatter edit lies outside the selected scope",
            ));
        }
    }
    Ok(())
}

fn validate_non_overlapping(edits: &[FormatEdit]) -> Result<(), FormatError> {
    let mut index = 0;
    let mut previous_start = None;
    while index < edits.len() {
        let group_start = edits[index].range.start;
        let mut non_empty = 0;
        let mut end = index;
        while end < edits.len() && edits[end].range.start == group_start {
            if edits[end].range.start != edits[end].range.end {
                non_empty += 1;
            }
            if previous_start.is_some_and(|upper_start| edits[end].range.end > upper_start) {
                return Err(FormatError::Invariant("formatter edits overlap"));
            }
            end += 1;
        }
        if non_empty > 1 {
            return Err(FormatError::Invariant("formatter edits overlap"));
        }
        previous_start = Some(group_start);
        index = end;
    }
    Ok(())
}

impl Default for FormatterRegistry {
    fn default() -> Self {
        Self::standard()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{FormatScope, FormatStyle, FormatterDescriptor, FormatterId, LanguageOrigin};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use wisp_syntax::Language;

    const WHOLE_ONLY: FormatterDescriptor = FormatterDescriptor {
        id: FormatterId("whole-only"),
        name: "Whole only",
        languages: &[Language::Json],
        selection: false,
        auto_safe: true,
        built_in: true,
    };
    const TEST_FORMATTER: FormatterId = FormatterId("test-provider");
    const TEST_DESCRIPTOR: FormatterDescriptor = FormatterDescriptor {
        id: TEST_FORMATTER,
        name: "Test provider",
        languages: &[Language::Json],
        selection: true,
        auto_safe: true,
        built_in: true,
    };

    struct WholeOnly;

    struct FixedProvider {
        outcome: FormatOutcome,
        calls: Arc<AtomicUsize>,
    }

    impl FormatterProvider for WholeOnly {
        fn descriptor(&self) -> &'static FormatterDescriptor {
            &WHOLE_ONLY
        }

        fn format(
            &self,
            _request: &FormatRequest,
            _cancel: &CancellationToken,
        ) -> Result<FormatOutcome, FormatError> {
            Ok(FormatOutcome::Unchanged {
                formatter: WHOLE_ONLY.id,
            })
        }
    }

    impl FormatterProvider for FixedProvider {
        fn descriptor(&self) -> &'static FormatterDescriptor {
            &TEST_DESCRIPTOR
        }

        fn format(
            &self,
            _request: &FormatRequest,
            _cancel: &CancellationToken,
        ) -> Result<FormatOutcome, FormatError> {
            self.calls.fetch_add(1, Ordering::Relaxed);
            Ok(self.outcome.clone())
        }
    }

    fn request(text: impl Into<Arc<str>>) -> FormatRequest {
        FormatRequest {
            language: Language::Json,
            language_origin: LanguageOrigin::Manual,
            raw_language_hint: Some(Arc::from("json")),
            text: text.into(),
            selection: CharSelection::caret(0),
            scope: FormatScope::WholeBlock,
            style: FormatStyle::default(),
        }
    }

    fn registry_with(outcome: FormatOutcome) -> (FormatterRegistry, Arc<AtomicUsize>) {
        let calls = Arc::new(AtomicUsize::new(0));
        let provider = FixedProvider {
            outcome,
            calls: Arc::clone(&calls),
        };
        (
            FormatterRegistry {
                providers: vec![Box::new(provider)],
            },
            calls,
        )
    }

    fn changed(edits: Vec<FormatEdit>, selection: CharSelection) -> FormatOutcome {
        FormatOutcome::Changed {
            formatter: TEST_FORMATTER,
            edits,
            selection,
        }
    }

    fn assert_invariant(request: &FormatRequest, outcome: FormatOutcome, message: &'static str) {
        let (registry, _) = registry_with(outcome);
        assert_eq!(
            registry.format(request, &CancellationToken::default()),
            Err(FormatError::Invariant(message))
        );
    }

    #[test]
    fn built_in_registry_remains_deterministic_and_tool_free() {
        let descriptors = FormatterRegistry::built_in()
            .descriptors()
            .map(|descriptor| (descriptor.id, descriptor.built_in))
            .collect::<Vec<_>>();
        assert_eq!(
            descriptors,
            vec![
                (FormatterId("winc-json"), true),
                (FormatterId("wisp-sql"), true),
                (FormatterId("dprint-typescript"), true),
                (FormatterId("dprint-markdown"), true),
                (FormatterId("dprint-toml"), true),
            ]
        );
    }

    #[test]
    fn automatic_javascript_routes_to_the_bundled_provider() {
        let mut input = request("const note={local:true};");
        input.language = Language::JavaScript;
        input.language_origin = LanguageOrigin::Automatic;
        input.raw_language_hint = None;
        let outcome = FormatterRegistry::built_in()
            .format(&input, &CancellationToken::default())
            .expect("automatic JavaScript should use the bundled provider");
        assert!(matches!(
            outcome,
            FormatOutcome::Changed {
                formatter: FormatterId("dprint-typescript"),
                ..
            }
        ));
    }

    #[test]
    fn automatic_sql_routes_to_the_bundled_provider() {
        let mut input = request("select id, title from notes where archived = false;");
        input.language = Language::Sql;
        input.language_origin = LanguageOrigin::Automatic;
        input.raw_language_hint = None;
        let outcome = FormatterRegistry::built_in()
            .format(&input, &CancellationToken::default())
            .expect("automatic SQL should use the bundled provider");
        assert!(matches!(
            outcome,
            FormatOutcome::Changed {
                formatter: FormatterId("wisp-sql"),
                ..
            }
        ));
    }

    #[test]
    fn standard_registry_is_tool_free_on_every_platform() {
        let descriptors = FormatterRegistry::standard()
            .descriptors()
            .map(|descriptor| {
                (
                    descriptor.id,
                    descriptor.languages,
                    descriptor.selection,
                    descriptor.built_in,
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(descriptors.len(), 5);
        assert!(descriptors.iter().all(|descriptor| descriptor.3));
        assert!(!descriptors.iter().any(|descriptor| descriptor
            .1
            .iter()
            .any(|language| matches!(language, Language::Rust | Language::Go))));

        for (language, source) in [
            (Language::Rust, "fn main() {}"),
            (Language::Go, "package main\nfunc main() {}"),
        ] {
            let mut input = request(source);
            input.language = language;
            input.raw_language_hint = Some(Arc::from(language.canonical_id()));
            assert_eq!(
                FormatterRegistry::standard().format(&input, &CancellationToken::default()),
                Err(FormatError::UnsupportedLanguage(language))
            );
        }
    }

    #[test]
    fn live_backward_selection_maps_through_whitespace_edits() {
        let edits = vec![FormatEdit {
            range: 0..7,
            removed: "{\"a\":1}".into(),
            replacement: "{\n  \"a\": 1\n}".into(),
        }];
        let mapped = map_selection(&edits, CharSelection::new(6, 1))
            .expect("valid edit should map positions");
        assert!(mapped.anchor > mapped.head);
    }

    #[test]
    fn mapping_rejects_inconsistent_edit_contract() {
        let edits = vec![FormatEdit {
            range: 0..2,
            removed: "x".into(),
            replacement: "y".into(),
        }];
        assert_eq!(
            map_selection(&edits, CharSelection::caret(0)),
            Err(FormatError::Invariant(
                "edit range and removed text disagree"
            ))
        );
    }

    #[test]
    fn selection_scope_reports_its_own_capability_error() {
        let registry = FormatterRegistry {
            providers: vec![Box::new(WholeOnly)],
        };
        let request = FormatRequest {
            language: Language::Json,
            language_origin: LanguageOrigin::Manual,
            raw_language_hint: Some(Arc::from("json")),
            text: Arc::from("{}"),
            selection: CharSelection::new(0, 2),
            scope: FormatScope::Selection(0..2),
            style: FormatStyle::default(),
        };

        assert_eq!(
            registry.format(&request, &CancellationToken::default()),
            Err(FormatError::UnsupportedScope)
        );
    }

    #[test]
    fn input_budget_counts_utf8_bytes_and_stops_before_provider() {
        let unit = "界";
        let mut exact = unit.repeat(MAX_FORMAT_INPUT_BYTES / unit.len());
        exact.push_str(&"x".repeat(MAX_FORMAT_INPUT_BYTES - exact.len()));
        assert_eq!(exact.len(), MAX_FORMAT_INPUT_BYTES);

        let (registry, calls) = registry_with(FormatOutcome::Unchanged {
            formatter: TEST_FORMATTER,
        });
        assert_eq!(
            registry.format(&request(exact.clone()), &CancellationToken::default()),
            Ok(FormatOutcome::Unchanged {
                formatter: TEST_FORMATTER
            })
        );
        assert_eq!(calls.load(Ordering::Relaxed), 1);

        let oversized = format!("{exact}{unit}");
        assert_eq!(oversized.len(), MAX_FORMAT_INPUT_BYTES + unit.len());
        assert_eq!(
            registry.format(&request(oversized), &CancellationToken::default()),
            Err(FormatError::InputTooLarge {
                actual_bytes: MAX_FORMAT_INPUT_BYTES + unit.len(),
                limit_bytes: MAX_FORMAT_INPUT_BYTES,
            })
        );
        assert_eq!(calls.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn provider_edits_are_stably_sorted_by_descending_start() {
        let input = request("a界bcdef");
        let outcome = changed(
            vec![
                FormatEdit {
                    range: 1..2,
                    removed: "界".into(),
                    replacement: "世".into(),
                },
                FormatEdit {
                    range: 5..7,
                    removed: "ef".into(),
                    replacement: "EF".into(),
                },
                FormatEdit {
                    range: 3..4,
                    removed: "c".into(),
                    replacement: "C".into(),
                },
                FormatEdit {
                    range: 2..2,
                    removed: String::new(),
                    replacement: "x".into(),
                },
                FormatEdit {
                    range: 2..2,
                    removed: String::new(),
                    replacement: "y".into(),
                },
            ],
            CharSelection::caret(0),
        );
        let (registry, _) = registry_with(outcome);
        let FormatOutcome::Changed { edits, .. } = registry
            .format(&input, &CancellationToken::default())
            .expect("valid provider edits should be accepted")
        else {
            panic!("non-empty edits must remain changed");
        };

        assert_eq!(
            edits
                .iter()
                .map(|edit| (edit.range.start, edit.replacement.as_str()))
                .collect::<Vec<_>>(),
            vec![(5, "EF"), (3, "C"), (2, "x"), (2, "y"), (1, "世")]
        );
    }

    #[test]
    fn same_start_replacement_precedes_stable_insertions_for_mapping() {
        let input = request("abc");
        let outcome = changed(
            vec![
                FormatEdit {
                    range: 1..1,
                    removed: String::new(),
                    replacement: "x".into(),
                },
                FormatEdit {
                    range: 1..2,
                    removed: "b".into(),
                    replacement: "B".into(),
                },
                FormatEdit {
                    range: 1..1,
                    removed: String::new(),
                    replacement: "y".into(),
                },
            ],
            CharSelection::caret(1),
        );
        let (registry, _) = registry_with(outcome);
        let FormatOutcome::Changed { edits, .. } = registry
            .format(&input, &CancellationToken::default())
            .expect("valid same-offset edits should be normalized")
        else {
            panic!("non-empty edits must remain changed");
        };

        assert_eq!(
            edits
                .iter()
                .map(|edit| (edit.range.clone(), edit.replacement.as_str()))
                .collect::<Vec<_>>(),
            vec![(1..2, "B"), (1..1, "x"), (1..1, "y")]
        );
        assert_eq!(
            map_selection(&edits, CharSelection::caret(1)),
            Ok(CharSelection::caret(3))
        );
    }

    #[test]
    fn overlapping_provider_edits_are_rejected() {
        let input = request("abcdef");
        assert_invariant(
            &input,
            changed(
                vec![
                    FormatEdit {
                        range: 1..4,
                        removed: "bcd".into(),
                        replacement: "B".into(),
                    },
                    FormatEdit {
                        range: 3..5,
                        removed: "de".into(),
                        replacement: "D".into(),
                    },
                ],
                CharSelection::caret(0),
            ),
            "formatter edits overlap",
        );
    }

    #[test]
    fn out_of_bounds_and_reversed_provider_ranges_are_rejected() {
        let input = request("abcdef");
        for edit in [
            FormatEdit {
                range: 5..7,
                removed: "f".into(),
                replacement: "F".into(),
            },
            FormatEdit {
                range: std::ops::Range { start: 4, end: 3 },
                removed: String::new(),
                replacement: "x".into(),
            },
        ] {
            assert_invariant(
                &input,
                changed(vec![edit], CharSelection::caret(0)),
                "formatter edit range is invalid",
            );
        }
    }

    #[test]
    fn removed_text_must_match_range_length_and_source() {
        let input = request("a界bc");
        assert_invariant(
            &input,
            changed(
                vec![FormatEdit {
                    range: 1..3,
                    removed: "界".into(),
                    replacement: "x".into(),
                }],
                CharSelection::caret(0),
            ),
            "edit range and removed text disagree",
        );
        assert_invariant(
            &input,
            changed(
                vec![FormatEdit {
                    range: 1..3,
                    removed: "界x".into(),
                    replacement: "x".into(),
                }],
                CharSelection::caret(0),
            ),
            "formatter removed text does not match the source",
        );
    }

    #[test]
    fn selection_scope_rejects_edits_outside_the_captured_range() {
        let mut input = request("abcdef");
        input.scope = FormatScope::Selection(2..5);
        input.selection = CharSelection::new(2, 5);
        assert_invariant(
            &input,
            changed(
                vec![FormatEdit {
                    range: 1..2,
                    removed: "b".into(),
                    replacement: "B".into(),
                }],
                CharSelection::new(2, 5),
            ),
            "formatter edit lies outside the selected scope",
        );
    }

    #[test]
    fn result_selection_must_be_within_the_formatted_text() {
        let input = request("abc");
        assert_invariant(
            &input,
            changed(
                vec![FormatEdit {
                    range: 0..1,
                    removed: "a".into(),
                    replacement: "A".into(),
                }],
                CharSelection::caret(4),
            ),
            "formatted selection lies outside the result",
        );
    }

    #[test]
    fn oversized_provider_output_is_rejected() {
        let exact = "x".repeat(MAX_FORMAT_OUTPUT_BYTES);
        let (exact_registry, _) = registry_with(changed(
            vec![FormatEdit {
                range: 0..1,
                removed: "a".into(),
                replacement: exact,
            }],
            CharSelection::caret(0),
        ));
        assert!(matches!(
            exact_registry.format(&request("a"), &CancellationToken::default()),
            Ok(FormatOutcome::Changed { .. })
        ));

        let input = request("a");
        let replacement = "x".repeat(MAX_FORMAT_OUTPUT_BYTES + 1);
        let actual_bytes = replacement.len();
        let (registry, _) = registry_with(changed(
            vec![FormatEdit {
                range: 0..1,
                removed: "a".into(),
                replacement,
            }],
            CharSelection::caret(0),
        ));

        assert_eq!(
            registry.format(&input, &CancellationToken::default()),
            Err(FormatError::OutputTooLarge {
                actual_bytes,
                limit_bytes: MAX_FORMAT_OUTPUT_BYTES,
            })
        );
    }

    #[test]
    fn provider_must_return_its_descriptor_id() {
        let input = request("abc");
        let (registry, _) = registry_with(FormatOutcome::Unchanged {
            formatter: FormatterId("impostor"),
        });
        assert_eq!(
            registry.format(&input, &CancellationToken::default()),
            Err(FormatError::Invariant(
                "provider returned a different formatter id"
            ))
        );
    }

    #[test]
    fn empty_changed_outcome_is_normalized_to_unchanged() {
        let input = request("abc");
        let (registry, _) = registry_with(changed(Vec::new(), CharSelection::caret(0)));
        assert_eq!(
            registry.format(&input, &CancellationToken::default()),
            Ok(FormatOutcome::Unchanged {
                formatter: TEST_FORMATTER
            })
        );
    }

    #[test]
    fn identity_edits_cannot_create_selection_only_dirty_transactions() {
        let input = request("abc");
        let (registry, _) = registry_with(changed(
            vec![FormatEdit {
                range: 0..1,
                removed: "a".into(),
                replacement: "a".into(),
            }],
            CharSelection::caret(2),
        ));

        assert_eq!(
            registry.format(&input, &CancellationToken::default()),
            Ok(FormatOutcome::Unchanged {
                formatter: TEST_FORMATTER
            })
        );
    }
}
