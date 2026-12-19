// SPDX-License-Identifier: GPL-3.0-or-later

//! Language picker menu, context menu state, and undo banner types.

use std::sync::OnceLock;

use super::settings::FocusSnapshot;
use crate::Rect;

/// Ephemeral floating banner offering one-click undo after deleting a note.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct UndoBanner {
    pub(crate) message: String,
    pub(crate) expires_at: std::time::Instant,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum OpenMenu {
    Language,
    LineEnding,
    Indent,
    EditorContext {
        x: i32,
        y: i32,
    },
    DiffContext {
        pane: crate::DiffPane,
        x: i32,
        y: i32,
    },
    TabContext {
        document_index: usize,
        x: i32,
        y: i32,
    },
    BlockActions(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct LanguageChoice {
    pub(crate) label: &'static str,
    pub(crate) hint: &'static str,
    pub(crate) language: Option<wisp_syntax::Language>,
}

pub(crate) const AUTO_LANGUAGE_HINT: &str = "auto";
pub(crate) const MATH_LANGUAGE_HINT: &str = "math";
pub(crate) const TODO_LANGUAGE_HINT: &str = "todo";

/// Auto, plain text, Math, Todo, and the complete pinned WinC language catalog.
pub(crate) fn language_choices() -> &'static [LanguageChoice] {
    static CHOICES: OnceLock<Vec<LanguageChoice>> = OnceLock::new();
    CHOICES.get_or_init(|| {
        let mut choices = Vec::with_capacity(wisp_syntax::Language::supported().len() + 4);
        choices.push(LanguageChoice {
            label: "Auto",
            hint: AUTO_LANGUAGE_HINT,
            language: None,
        });
        choices.push(LanguageChoice {
            label: wisp_syntax::Language::Text.display_name(),
            hint: wisp_syntax::Language::Text.canonical_id(),
            language: Some(wisp_syntax::Language::Text),
        });
        choices.push(LanguageChoice {
            label: "Math",
            hint: MATH_LANGUAGE_HINT,
            language: None,
        });
        choices.push(LanguageChoice {
            label: "Todo",
            hint: TODO_LANGUAGE_HINT,
            language: None,
        });
        choices.extend(
            wisp_syntax::Language::supported()
                .iter()
                .copied()
                .map(|language| LanguageChoice {
                    label: language.display_name(),
                    hint: language.canonical_id(),
                    language: Some(language),
                }),
        );
        choices
    })
}

pub(crate) fn language_hint_matches(active: &str, candidate: &str) -> bool {
    if active.trim().eq_ignore_ascii_case(MATH_LANGUAGE_HINT)
        && candidate.trim().eq_ignore_ascii_case(MATH_LANGUAGE_HINT)
    {
        return true;
    }
    if active.trim().eq_ignore_ascii_case(TODO_LANGUAGE_HINT)
        && candidate.trim().eq_ignore_ascii_case(TODO_LANGUAGE_HINT)
    {
        return true;
    }
    let active_language = wisp_syntax::Language::from_hint(active);
    active_language != wisp_syntax::Language::Unknown
        && wisp_syntax::Language::from_hint(candidate) == active_language
}

pub(crate) fn filtered_language_choices(query: &str) -> Vec<LanguageChoice> {
    let normalized_query = query.trim().to_ascii_lowercase();
    language_choices()
        .iter()
        .copied()
        .filter(|choice| {
            normalized_query.is_empty()
                || choice
                    .label
                    .to_ascii_lowercase()
                    .contains(&normalized_query)
                || choice.hint.to_ascii_lowercase().contains(&normalized_query)
                || (choice.hint == MATH_LANGUAGE_HINT
                    && ["calc", "calculator", "计算", "算术"]
                        .iter()
                        .any(|alias| alias.contains(&normalized_query)))
                || (choice.hint == TODO_LANGUAGE_HINT
                    && ["todo", "task", "tasks", "checklist", "待办", "清单"]
                        .iter()
                        .any(|alias| alias.contains(&normalized_query)))
                || choice.language.is_some_and(|language| {
                    language
                        .hint_aliases()
                        .iter()
                        .any(|alias| alias.to_ascii_lowercase().contains(&normalized_query))
                })
        })
        .collect()
}

#[derive(Debug, Clone)]
pub(crate) struct LanguageMenuState {
    pub(crate) query: String,
    pub(crate) query_all_selected: bool,
    pub(crate) selected_hint: Option<&'static str>,
    pub(crate) scroll_row: usize,
    pub(crate) visible_rows: usize,
    pub(crate) last_card: Rect,
    pub(super) before: FocusSnapshot,
}

impl Default for LanguageMenuState {
    fn default() -> Self {
        Self {
            query: String::new(),
            query_all_selected: false,
            selected_hint: None,
            scroll_row: 0,
            visible_rows: 1,
            last_card: Rect::default(),
            before: FocusSnapshot::default(),
        }
    }
}
