// SPDX-License-Identifier: GPL-3.0-or-later

use std::collections::HashSet;

use wisp_syntax::Language;

use super::*;
use crate::test_support::{MockModel, MockText};
use crate::ShortcutView;

#[test]
fn find_insert_preserves_multiline_and_tabs() {
    let mut state = ShellState::new(ThemeMode::Dark);
    state.open_find(true, None);
    state.find_insert("a\tb\r\nc\rd\0e");
    assert_eq!(state.find_query(), "a\tb\nc\nde");

    state.find_set_focus(true);
    state.find_insert("x\ty\nz");
    assert_eq!(state.find_replacement(), "x\ty\nz");
}

const TEST_SHORTCUT: ShortcutView<'static> = ShortcutView {
    category: "Editor",
    label: "Example command",
    keys: "⌘E",
};
static MANY_SHORTCUTS: [ShortcutView<'static>; 20] = [TEST_SHORTCUT; 20];

#[test]
fn language_choices_cover_all_supported_languages_after_auto_and_text() {
    let choices = language_choices();
    let expected_languages = Language::supported().len();
    assert_eq!(expected_languages, 83);
    assert_eq!(choices.len(), expected_languages + 4);
    assert_eq!(choices[0].hint, AUTO_LANGUAGE_HINT);
    assert_eq!(choices[1].hint, Language::Text.canonical_id());
    assert_eq!(choices[2].hint, MATH_LANGUAGE_HINT);
    assert_eq!(choices[3].hint, TODO_LANGUAGE_HINT);
    assert_eq!(
        choices
            .iter()
            .map(|choice| choice.hint)
            .collect::<HashSet<_>>()
            .len(),
        expected_languages + 4
    );
    assert_eq!(
        choices[4..]
            .iter()
            .map(|choice| choice.hint)
            .collect::<Vec<_>>(),
        Language::supported()
            .iter()
            .map(|language| language.canonical_id())
            .collect::<Vec<_>>()
    );
}

#[test]
fn language_filter_matches_only_labels_ids_and_hint_aliases() {
    for (query, expected) in [
        ("PY", Language::Python),
        ("GoLaNg", Language::Go),
        ("POSTGRES", Language::Sql),
        ("Dockerfile", Language::Dockerfile),
        ("Makefile", Language::Makefile),
        ("C++", Language::Cpp),
        ("F#", Language::FSharp),
    ] {
        let choices = filtered_language_choices(query);
        assert!(
            choices.iter().any(|choice| {
                choice.label == expected.display_name() && choice.hint == expected.canonical_id()
            }),
            "{query:?} must find {}",
            expected.display_name()
        );
    }

    for query in [
        "Dockerfile.py",
        "CMakeLists.txt",
        ".env.json",
        "README.md",
        ".rs",
        "src/main.rs",
    ] {
        assert!(
            filtered_language_choices(query).is_empty(),
            "filename-like query {query:?} must not infer a language"
        );
    }
}

#[test]
fn unknown_manual_hint_does_not_select_a_known_language() {
    assert!(!language_hint_matches("MyDSL", "markdown"));
    assert!(!language_hint_matches("Dockerfile.py", "dockerfile"));
    assert!(!language_hint_matches("auto", "auto"));
}

#[test]
fn constructor_sets_interactive_defaults() {
    let state = ShellState::new(ThemeMode::Light);
    assert_eq!(state.theme, ThemeMode::Light);
    assert!(state.sidebar_visible);
    assert!(state.editor_focused);
    assert!(state.caret_visible);
    assert_eq!(state.sidebar_width, DEFAULT_SIDEBAR_WIDTH);
}

#[test]
fn local_actions_toggle_shell_state() {
    let mut state = ShellState::default();
    assert!(state.apply_local(HitTarget::ToggleSidebar));
    assert!(!state.sidebar_visible);
    assert!(state.apply_local(HitTarget::ToggleTheme));
    assert_eq!(state.theme, ThemeMode::Light);
    assert!(!state.apply_local(HitTarget::NewBlock));
}

#[test]
fn empty_preedit_clears_composition() {
    let mut state = ShellState::default();
    state.set_preedit("拼".to_owned(), Some((3, 3)));
    assert!(state.preedit.is_some());
    state.set_preedit(String::new(), None);
    assert!(state.preedit.is_none());
}

#[test]
fn selected_search_query_is_replaced_or_deleted_as_a_unit() {
    let mut state = ShellState {
        sidebar_visible: false,
        ..ShellState::default()
    };
    state.focus_search();
    assert!(state.sidebar_visible);
    assert!(state.search_insert("中文 query"));
    assert!(state.search_select_all());
    assert!(state.search_insert("替换"));
    assert_eq!(state.search_query, "替换");
    assert!(state.search_select_all());
    assert!(state.search_backspace());
    assert!(state.search_query.is_empty());

    assert!(state.search_insert("a界"));
    assert!(state.search_backspace());
    assert_eq!(state.search_query, "a");
}

#[test]
fn popup_menus_and_modal_settings_dismiss_in_order() {
    let mut state = ShellState::default();
    assert!(state.apply_local(HitTarget::ToggleSettingsMenu));
    assert!(state.settings_is_open());
    assert_eq!(state.open_menu, None);
    assert!(state.apply_local(HitTarget::ToggleSettingsMenu));
    assert!(!state.settings_is_open());
    assert!(state.apply_local(HitTarget::ToggleLanguageMenu));
    assert_eq!(state.open_menu, Some(OpenMenu::Language));
    assert!(state.apply_local(HitTarget::ToggleIndentMenu));
    assert_eq!(state.open_menu, Some(OpenMenu::Indent));
    assert!(state.dismiss_overlays());
    assert_eq!(state.open_menu, None);
    assert!(!state.dismiss_overlays());
}

#[test]
fn language_menu_search_navigation_and_focus_are_isolated() {
    let mut state = ShellState::default();
    assert!(state.editor_focused);
    assert!(state.apply_local(HitTarget::ToggleLanguageMenu));
    assert!(state.language_menu_is_open());
    assert!(!state.editor_focused);
    assert_eq!(state.language_menu_query(), "");
    assert_eq!(state.language_menu_activate_focused(), None);

    assert!(state.language_menu_insert("type"));
    assert_eq!(state.language_menu_query(), "type");
    assert_eq!(
        state.language_menu_activate_focused(),
        Some(HitTarget::SetLanguage("typescript"))
    );
    assert!(state.language_menu_select_all());
    assert!(state.language_menu_insert("rust"));
    assert_eq!(state.language_menu_query(), "rust");
    assert_eq!(
        state.language_menu_activate_focused(),
        Some(HitTarget::SetLanguage("rust"))
    );
    assert!(state.language_menu_clear_search());
    assert!(state.language_menu_move(false));
    assert_eq!(
        state.language_menu_activate_focused(),
        Some(HitTarget::SetLanguage("text"))
    );

    state.set_preedit("输入".to_owned(), Some((0, 3)));
    assert!(state.dismiss_overlays());
    assert!(state.language_menu_is_open());
    assert!(state.preedit.is_none());
    assert!(state.dismiss_overlays());
    assert!(!state.language_menu_is_open());
    assert!(state.editor_focused);
    assert!(state.language_menu_query().is_empty());

    state.focus_search();
    assert!(state.search_focused);
    assert!(state.apply_local(HitTarget::ToggleLanguageMenu));
    assert!(!state.search_focused);
    assert!(state.dismiss_overlays());
    assert!(state.search_focused);
    assert!(!state.editor_focused);
}

#[test]
fn language_menu_initial_focus_tracks_the_active_block() {
    let mut model = MockModel::mixed();
    model.documents[0].blocks[0].language = "rust".to_owned();
    let mut state = ShellState::default();
    let mut renderer = UiRenderer::offscreen(520.0, 260.0, 1.0, state.theme)
        .expect("offscreen renderer must load platform fonts");

    assert!(state.apply_local(HitTarget::ToggleLanguageMenu));
    assert!(state.draw(&mut renderer, &model, ""));
    assert_eq!(
        state.language_menu_activate_focused(),
        Some(HitTarget::SetLanguage("rust"))
    );

    assert!(state.apply_local(HitTarget::ToggleLanguageMenu));
    model.documents[0].blocks[0].language_auto = true;
    assert!(state.apply_local(HitTarget::ToggleLanguageMenu));
    assert!(state.draw(&mut renderer, &model, ""));
    assert_eq!(
        state.language_menu_activate_focused(),
        Some(HitTarget::SetLanguage("auto"))
    );

    assert!(state.apply_local(HitTarget::ToggleLanguageMenu));
    model.documents[0].blocks[0].language = "MyDSL".to_owned();
    model.documents[0].blocks[0].language_auto = false;
    assert!(state.apply_local(HitTarget::ToggleLanguageMenu));
    assert!(state.draw(&mut renderer, &model, ""));
    assert_eq!(state.language_menu_activate_focused(), None);
    assert!(state.language_menu_move(false));
    assert_eq!(
        state.language_menu_activate_focused(),
        Some(HitTarget::SetLanguage("auto"))
    );

    assert!(state.apply_local(HitTarget::ToggleLanguageMenu));
    assert!(state.apply_local(HitTarget::ToggleLanguageMenu));
    assert!(state.draw(&mut renderer, &model, ""));
    assert!(state.language_menu_move(true));
    assert_eq!(
        state.language_menu_activate_focused(),
        Some(HitTarget::SetLanguage(
            wisp_syntax::Language::supported()
                .last()
                .map_or("text", |language| language.canonical_id())
        ))
    );
}

#[test]
fn language_menu_wheel_scrolls_only_its_single_column() {
    let model = MockModel::mixed();
    let mut state = ShellState::default();
    let mut renderer = UiRenderer::offscreen(520.0, 260.0, 1.0, state.theme)
        .expect("offscreen renderer must load platform fonts");
    assert!(state.apply_local(HitTarget::ToggleLanguageMenu));
    assert!(state.draw(&mut renderer, &model, ""));
    assert!(state.language_menu.visible_rows < language_choices().len());
    let card = state.language_menu.last_card;
    state.pointer = Some((card.x + card.w / 2.0, card.y + card.h / 2.0));
    let editor_scroll = state.scroll_y;

    assert!(state.wheel(-80.0));
    assert!(state.language_menu.scroll_row > 0);
    assert_eq!(state.scroll_y, editor_scroll);
    assert!(state.draw(&mut renderer, &model, ""));
    assert!(!state
        .hit_regions()
        .iter()
        .any(|(_, action)| *action == HitTarget::SetLanguage("auto")));

    assert!(state.language_menu_move(false));
    assert_eq!(
        state.language_menu_activate_focused(),
        Some(HitTarget::SetLanguage(MATH_LANGUAGE_HINT))
    );
}

#[test]
fn modal_settings_replace_background_hits_and_keep_choices_open() {
    let model = MockModel::mixed();
    let mut state = ShellState::default();
    let mut renderer = UiRenderer::offscreen(800.0, 500.0, 1.0, state.theme)
        .expect("offscreen renderer must load the platform fonts");

    assert!(state.apply_local(HitTarget::ToggleSettingsMenu));
    assert!(state.apply_local(HitTarget::SelectSettingsPage(SettingsPage::Appearance)));
    assert!(state.draw(&mut renderer, &model, "Saved"));
    assert!(state.settings_is_open());
    assert!(!state.hit_regions().iter().any(|(_, action)| matches!(
        action,
        HitTarget::NewDocument | HitTarget::EditorPosition { .. }
    )));
    let settings_theme = state
        .hit_regions()
        .iter()
        .rev()
        .find(|(_, action)| *action == HitTarget::SetTheme(ThemeMode::Light))
        .map(|(rect, _)| *rect)
        .expect("settings panel must expose an explicit light-theme choice");
    let action = state.pointer_down(
        settings_theme.x + settings_theme.w / 2.0,
        settings_theme.y + settings_theme.h / 2.0,
    );
    assert_eq!(action, Some(HitTarget::SetTheme(ThemeMode::Light)));
    assert!(state.settings_is_open());
    assert!(!state.apply_local(action.expect("painted settings row must be actionable")));

    let card = state.settings.last_card;
    assert_eq!(
        state.pointer_down(card.x - 1.0, card.y - 1.0),
        Some(HitTarget::CloseSettings)
    );
    assert!(state.apply_local(HitTarget::CloseSettings));
    assert!(!state.settings_is_open());
    assert!(state.hit_regions().is_empty());
}

#[test]
fn settings_query_is_independent_and_page_selection_exits_global_results() {
    let mut state = ShellState {
        search_query: "note query".to_owned(),
        ..ShellState::default()
    };
    assert!(state.apply_local(HitTarget::ToggleSettingsMenu));
    assert!(state.apply_local(HitTarget::FocusSettingsSearch));
    assert!(state.settings_insert("字号"));
    assert_eq!(state.settings_query(), "字号");
    assert_eq!(state.search_query, "note query");

    assert!(state.apply_local(HitTarget::SelectSettingsPage(SettingsPage::Shortcuts)));
    assert!(state.settings_query().is_empty());
    assert_eq!(state.settings.selected, SettingsPage::Shortcuts);
    assert!(!state.settings_search_focused());
}

#[test]
fn indent_choice_supports_keyboard_cycle_and_activation_without_closing_modal() {
    let mut state = ShellState::default();
    assert!(state.apply_local(HitTarget::ToggleSettingsMenu));
    assert!(state.apply_local(HitTarget::SelectSettingsPage(SettingsPage::Editor)));
    state.settings.focused = SettingsFocus::Indent;
    state.settings.keyboard = true;
    assert!(state.apply_local(HitTarget::ToggleSettingsChoice(SettingsChoice::Indent)));
    assert_eq!(
        state.settings.focused,
        SettingsFocus::IndentChoice(IndentStyle::Spaces(4))
    );
    assert!(state.settings_choice_move(false));
    assert_eq!(
        state.settings_activate_focused(),
        Some(HitTarget::SetIndent(IndentStyle::Spaces(8)))
    );
    assert_eq!(state.settings.choice, None);
    assert_eq!(state.settings.focused, SettingsFocus::Indent);
    assert!(state.settings_is_open());
}

#[test]
fn font_picker_query_is_independent_and_escape_restores_global_search_focus() {
    let mut state = ShellState::default();
    assert!(state.apply_local(HitTarget::ToggleSettingsMenu));
    assert!(state.apply_local(HitTarget::FocusSettingsSearch));
    assert!(state.settings_insert("字体"));
    assert!(state.apply_local(HitTarget::ToggleSettingsChoice(SettingsChoice::EditorFont,)));
    assert_eq!(state.settings_query(), "");
    assert!(state.settings_search_focused());

    assert!(state.settings_insert("mono"));
    assert_eq!(state.settings_query(), "mono");
    assert_eq!(state.settings.query, "字体");
    assert!(state.settings_select_all());
    assert!(state.settings_insert("Menlo"));
    assert_eq!(state.settings_query(), "Menlo");
    assert_eq!(state.settings.query, "字体");

    assert!(state.dismiss_overlays());
    assert!(state.settings_is_open());
    assert_eq!(state.settings.choice, None);
    assert_eq!(state.settings_query(), "字体");
    assert!(state.settings_search_focused());
    assert_eq!(state.settings.focused, SettingsFocus::Search);
}

#[test]
fn editor_font_picker_prioritizes_monospace_and_activates_filtered_first_item() {
    let catalog = crate::load_font_catalog();
    let choices = filtered_font_choices(SettingsChoice::EditorFont, "");
    assert!(choices.first().is_some_and(|item| item.is_default));
    let first_proportional = choices
        .iter()
        .position(|item| !item.is_default && !item.monospace);
    if let Some(index) = first_proportional {
        assert!(choices[index..].iter().all(|item| !item.monospace));
    }

    let query = catalog.first().map_or("default", |family| family.name);
    let expected = filtered_font_choices(SettingsChoice::EditorFont, query)
        .first()
        .map(|item| item.name)
        .expect("default or an installed font must match the query");
    let mut state = ShellState::default();
    assert!(state.apply_local(HitTarget::ToggleSettingsMenu));
    assert!(state.apply_local(HitTarget::ToggleSettingsChoice(SettingsChoice::EditorFont,)));
    assert!(state.settings_insert(query));
    assert_eq!(
        state.settings_activate_focused(),
        Some(HitTarget::SetEditorFontFamily(expected))
    );
    assert!(!state.apply_local(HitTarget::SetEditorFontFamily(expected)));
    assert!(state.settings_is_open());
    assert_eq!(state.settings.choice, None);
}

#[test]
fn catalog_ready_reconciles_untouched_picker_but_not_user_input() {
    let family = crate::load_font_catalog()
        .first()
        .map(|font| font.name)
        .expect("system font catalog must expose a family");
    let mut state = ShellState::default();
    assert!(state.apply_local(HitTarget::ToggleSettingsMenu));
    state.settings.editor_font_family = family.to_owned();
    assert!(state.apply_local(HitTarget::ToggleSettingsChoice(SettingsChoice::EditorFont,)));

    state.settings.font_picker.selected_name = Some("");
    state.settings.font_picker.catalog_loaded = false;
    state
        .settings
        .font_picker
        .reconcile_current_when_catalog_ready = true;
    state.settings.refresh_font_picker_catalog();
    assert_eq!(state.settings.font_picker.selected_name, Some(family));

    state
        .settings
        .font_picker
        .reconcile_current_when_catalog_ready = true;
    assert!(state.settings_insert("user query"));
    assert!(
        !state
            .settings
            .font_picker
            .reconcile_current_when_catalog_ready
    );
    let selected_after_input = state.settings.font_picker.selected_name;
    state.settings.font_picker.catalog_loaded = false;
    state.settings.refresh_font_picker_catalog();
    assert_eq!(
        state.settings.font_picker.selected_name,
        selected_after_input
    );
}

#[test]
fn clearing_an_empty_font_result_restores_the_configured_family() {
    let family = crate::load_font_catalog()
        .first()
        .map(|font| font.name)
        .expect("system font catalog must expose a family");
    let mut state = ShellState::default();
    assert!(state.apply_local(HitTarget::ToggleSettingsMenu));
    state.settings.editor_font_family = family.to_owned();
    assert!(state.apply_local(HitTarget::ToggleSettingsChoice(SettingsChoice::EditorFont,)));
    assert_eq!(state.settings.font_picker.selected_name, Some(family));

    assert!(state.settings_insert("__font_name_that_cannot_exist__"));
    assert_eq!(state.settings.font_picker.selected_name, None);
    assert_eq!(state.settings_activate_focused(), None);
    assert!(state.settings_clear_search());
    assert_eq!(state.settings.font_picker.selected_name, Some(family));
    assert_eq!(
        state.settings_activate_focused(),
        Some(HitTarget::SetEditorFontFamily(family))
    );
}

#[test]
fn unavailable_configured_family_uses_default_without_erasing_its_name() {
    crate::load_font_catalog();
    let mut state = ShellState::default();
    assert!(state.apply_local(HitTarget::ToggleSettingsMenu));
    state.settings.ui_font_family = "__missing_ui_font__".to_owned();
    assert!(state.apply_local(HitTarget::ToggleSettingsChoice(SettingsChoice::UiFont,)));

    assert_eq!(state.settings.ui_font_family, "__missing_ui_font__");
    assert_eq!(state.settings.font_picker.selected_name, Some(""));
    assert_eq!(
        state.settings_activate_focused(),
        Some(HitTarget::SetUiFontFamily(""))
    );
}

#[test]
fn settings_wheel_is_modal_and_tab_reveals_offscreen_controls() {
    let mut model = MockModel::mixed();
    model.shortcuts = &MANY_SHORTCUTS;
    let mut state = ShellState::default();
    let mut renderer = UiRenderer::offscreen(400.0, 300.0, 1.0, state.theme)
        .expect("offscreen renderer must load platform fonts");
    assert!(state.apply_local(HitTarget::ToggleSettingsMenu));
    assert!(state.apply_local(HitTarget::FocusSettingsSearch));
    assert!(state.settings_insert("e"));
    assert!(state.draw(&mut renderer, &model, "Saved"));
    assert!(state.settings.max_scroll_y > 0.0);

    let body = state.settings.last_body;
    state.pointer = Some((body.x + body.w / 2.0, body.y + body.h / 2.0));
    let editor_scroll = state.scroll_y;
    assert!(state.wheel(-80.0));
    assert!(state.settings.scroll_y > 0.0);
    assert_eq!(state.scroll_y, editor_scroll);

    state.settings.scroll_y = state.settings.max_scroll_y;
    state.settings.focused = SettingsFocus::Page(SettingsPage::Shortcuts);
    let old_scroll = state.settings.scroll_y;
    assert!(state.settings_focus_next(false));
    assert_eq!(state.settings.focused, SettingsFocus::AlwaysOnTop);
    assert!(state.settings.scroll_y < old_scroll);
}

#[test]
fn narrow_settings_tab_focus_matches_painted_hits_at_min_and_max_ui_size() {
    for ui_font_size in [10, 24] {
        let mut model = MockModel::mixed();
        model.typography.ui_font_size = ui_font_size;
        let mut state = ShellState::default();
        let mut renderer = UiRenderer::offscreen(400.0, 300.0, 1.0, state.theme)
            .expect("offscreen renderer must load platform fonts");
        assert!(state.apply_local(HitTarget::ToggleSettingsMenu));
        assert!(state.draw(&mut renderer, &model, ""));

        let focus_count = state.settings.focusable().len();
        for _ in 0..focus_count {
            assert!(state.settings_focus_next(false));
            if !state.draw(&mut renderer, &model, "") {
                assert!(state.draw(&mut renderer, &model, ""));
            }
            if let Some(expected) = state.settings.action_for_focus() {
                assert!(
                    state
                        .hit_regions()
                        .iter()
                        .any(|(_, action)| *action == expected),
                    "{ui_font_size}px focus {:?} had no painted hit for {expected:?}",
                    state.settings.focused
                );
            }
        }
    }
}

#[test]
fn increasing_ui_size_reveals_the_resized_stepper_before_hits_are_reused() {
    let mut model = MockModel::mixed();
    model.typography.ui_font_size = 14;
    let mut state = ShellState::default();
    let mut renderer = UiRenderer::offscreen(400.0, 300.0, 1.0, state.theme)
        .expect("offscreen renderer must load platform fonts");
    assert!(state.apply_local(HitTarget::ToggleSettingsMenu));
    assert!(state.apply_local(HitTarget::SelectSettingsPage(SettingsPage::Appearance)));
    assert!(state.draw(&mut renderer, &model, ""));
    state.settings.focused = SettingsFocus::UiFontSizeIncrease;
    state.settings.keyboard = true;

    for ui_font_size in 15..=24 {
        model.typography.ui_font_size = ui_font_size;
        if !state.draw(&mut renderer, &model, "") {
            assert!(state.hit_regions().is_empty());
            assert!(state.draw(&mut renderer, &model, ""));
        }
        assert!(state
            .hit_regions()
            .iter()
            .any(|(_, action)| { *action == HitTarget::SetUiFontSize(ui_font_size - 1) }));
    }
}

#[test]
fn leaving_window_cancels_an_in_progress_tab_drag() {
    let mut state = ShellState {
        pointer: Some((30.0, 20.0)),
        tab_drag: Some(TabDrag {
            from: 0,
            target: 1,
            start_x: 10.0,
            start_y: 20.0,
            current_x: 30.0,
            current_y: 20.0,
            started: true,
        }),
        ..ShellState::default()
    };
    assert!(state.pointer_left());
    assert!(state.pointer.is_none());
    assert!(state.tab_drag.is_none());
    assert!(state.pointer_up(50.0, 20.0).is_none());
}

#[test]
fn tab_drag_animates_neighbor_slide_and_drop_settle() {
    let mut state = ShellState::default();
    state.tab_slots = vec![
        (Rect::new(0.0, 0.0, 100.0, 28.0), 0),
        (Rect::new(104.0, 0.0, 120.0, 28.0), 1),
        (Rect::new(228.0, 0.0, 90.0, 28.0), 2),
    ];
    state.hits = state
        .tab_slots
        .iter()
        .map(|&(rect, idx)| (rect, HitTarget::SelectDocument(idx)))
        .collect();

    assert_eq!(
        state.pointer_down(50.0, 14.0),
        Some(HitTarget::SelectDocument(0))
    );
    assert!(state.pointer_moved(260.0, 14.0));
    assert_eq!(state.tab_drag(), Some((0, 2, true)));
    // Dragged tab follows pointer and clamps within visible tab span (last right - width = 318 - 100 = 218).
    assert_eq!(state.tab_drag_visual_x(), Some((0, 210.0)));
    assert!(state.has_active_animations());

    // Advance a few frames: neighbors 1 and 2 slide left toward -104px.
    assert!(state.step_animations(1.0 / 60.0));
    assert!(state.tab_drag_offset(1) < 0.0);
    assert!(state.tab_drag_offset(2) < 0.0);
    for _ in 0..40 {
        state.step_animations(1.0 / 60.0);
    }
    assert!((state.tab_drag_offset(1) + 104.0).abs() < 1.0);
    assert!((state.tab_drag_offset(2) + 104.0).abs() < 1.0);
    assert!(!state.has_active_animations());

    // Dropping emits ReorderDocument and seeds a settle animation for the dropped tab.
    assert_eq!(
        state.pointer_up(260.0, 14.0),
        Some(HitTarget::ReorderDocument { from: 0, to: 2 })
    );
    assert!(state.has_active_animations());
    assert!(state.tab_drag_offset(0) < 0.0);
    for _ in 0..40 {
        state.step_animations(1.0 / 60.0);
    }
    assert!(!state.has_active_animations());
    assert_eq!(state.tab_drag_offset(0), 0.0);
}

#[test]
fn sidebar_drag_animates_neighbor_slide_and_drop_settle() {
    let mut state = ShellState::default();
    let row_h = crate::layout::ShellMetrics::new(state.settings.ui_font_size).row_height;
    state.sidebar_slots = vec![
        (Rect::new(4.0, 40.0, 180.0, row_h), 0),
        (Rect::new(4.0, 40.0 + row_h, 180.0, row_h), 1),
        (Rect::new(4.0, 40.0 + row_h * 2.0, 180.0, row_h), 2),
    ];
    state.hits = state
        .sidebar_slots
        .iter()
        .map(|&(rect, idx)| (rect, HitTarget::SelectDocument(idx)))
        .collect();

    assert_eq!(
        state.pointer_down(40.0, 40.0 + row_h * 0.5),
        Some(HitTarget::SelectDocument(0))
    );
    assert!(state.pointer_moved(40.0, 40.0 + row_h * 2.2));
    assert_eq!(state.sidebar_drag(), Some((0, 2, true)));
    assert!(state.has_active_animations());

    for _ in 0..40 {
        state.step_animations(1.0 / 60.0);
    }
    assert!((state.sidebar_drag_offset(1) + row_h).abs() < 1.0);
    assert!((state.sidebar_drag_offset(2) + row_h).abs() < 1.0);

    assert_eq!(
        state.pointer_up(40.0, 40.0 + row_h * 2.2),
        Some(HitTarget::ReorderSidebarDocument { from: 0, to: 2 })
    );
    // Dropped note now resides at index 2 and smoothly settles to 0.
    assert!(state.has_active_animations());
    for _ in 0..40 {
        state.step_animations(1.0 / 60.0);
    }
    assert!(!state.has_active_animations());
    assert_eq!(state.sidebar_drag_offset(2), 0.0);
}

#[test]
fn caret_reveal_is_one_shot_and_does_not_override_manual_wheel() {
    let content = (0..80)
        .map(|line| format!("line {line}"))
        .collect::<Vec<_>>()
        .join("\n");
    let mut model = MockModel::mixed();
    model.documents[0].blocks[0].text.clone_from(&content);
    model.documents[0].blocks[0].revision = 2;
    model.editor_text = MockText(content);
    model.editor_revision = 2;
    model.selection = crate::SelectionView::cursor(crate::TextPosition::new(79, 7));
    let mut state = ShellState::default();
    let mut renderer = UiRenderer::offscreen(800.0, 500.0, 1.0, state.theme)
        .expect("offscreen renderer must load the platform fonts");

    state.request_reveal_caret();
    assert!(state.draw(&mut renderer, &model, "Saved"));
    let revealed = state.scroll_y;
    assert!(revealed > 0.0);
    assert!(state.caret_rect().is_some());

    assert!(state.wheel(120.0));
    let manually_scrolled = state.scroll_y;
    assert!(manually_scrolled < revealed);
    assert!(state.draw(&mut renderer, &model, "Saved"));
    assert_eq!(state.scroll_y, manually_scrolled);

    state.request_reveal_caret();
    assert!(state.draw(&mut renderer, &model, "Saved"));
    assert!(state.scroll_y > manually_scrolled);
}
