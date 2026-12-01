// SPDX-License-Identifier: MIT OR Apache-2.0

use crate::providers::WincJsonFormatter;
use crate::{
    CancellationToken, CharSelection, FormatEdit, FormatError, FormatOutcome, FormatRequest,
    FormatterProvider,
};

/// Map a live selection through a provider's descending format edits.
///
/// This deliberately returns Jotray types while keeping WinC's whitespace-aware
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
    /// Registry containing Jotray's built-in P0 providers.
    pub fn built_in() -> Self {
        Self {
            providers: vec![Box::new(WincJsonFormatter)],
        }
    }

    /// Format with the first provider supporting the effective language and scope.
    pub fn format(
        &self,
        request: &FormatRequest,
        cancel: &CancellationToken,
    ) -> Result<FormatOutcome, FormatError> {
        cancel.check()?;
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
        provider.format(request, cancel)
    }

    /// Descriptors in provider resolution order.
    pub fn descriptors(
        &self,
    ) -> impl ExactSizeIterator<Item = &'static crate::FormatterDescriptor> + '_ {
        self.providers.iter().map(|provider| provider.descriptor())
    }
}

impl Default for FormatterRegistry {
    fn default() -> Self {
        Self::built_in()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{FormatScope, FormatStyle, FormatterDescriptor, FormatterId, LanguageOrigin};
    use jotray_syntax::Language;
    use std::sync::Arc;

    const WHOLE_ONLY: FormatterDescriptor = FormatterDescriptor {
        id: FormatterId("whole-only"),
        name: "Whole only",
        languages: &[Language::Json],
        selection: false,
        auto_safe: true,
        built_in: true,
    };

    struct WholeOnly;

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
}
