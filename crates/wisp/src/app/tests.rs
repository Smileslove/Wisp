//! Integration and interaction tests for `WispApp`.

use super::*;
use crate::shortcuts::Command;
use winit::keyboard::{Key, NamedKey, PhysicalKey};
use wisp_editor::CharSelection as EditorCharSelection;
use wisp_ui::layout::MIN_SIDEBAR_WIDTH;
use wisp_ui::{BlockTransformAction, Layout, SidebarView, TextPosition, ToolKind, UiAction};

use std::time::{Duration, Instant};
use winit::keyboard::KeyCode;
use wisp_ui::{SettingsChoice, SettingsPage, UiModel};

fn offscreen_app(directory: &std::path::Path) -> Result<WispApp> {
    let session = PersistentSession::load(Some(directory))?;
    let mut app = WispApp::new(session, SaveWorker::new(|| {})?, FormatWorker::new(|| {})?);
    app.renderer = Some(
        UiRenderer::offscreen(1100.0, 740.0, 1.0, app.shell.theme).map_err(anyhow::Error::msg)?,
    );
    Ok(app)
}

fn click_painted_action(app: &mut WispApp, action: UiAction) -> Result<()> {
    app.redraw()?;
    let (rect, _) = app
        .shell
        .hit_regions()
        .iter()
        .rfind(|(_, target)| *target == action)
        .context("requested action has no painted control")?;
    app.pointer = Some((rect.x + rect.w / 2.0, rect.y + rect.h / 2.0));
    app.handle_pointer_down()
}

fn painted_action_count(app: &mut WispApp, action: UiAction) -> Result<usize> {
    app.redraw()?;
    Ok(app
        .shell
        .hit_regions()
        .iter()
        .filter(|(_, target)| *target == action)
        .count())
}

fn wait_for_format(app: &mut WispApp) -> Result<()> {
    let deadline = Instant::now() + Duration::from_secs(2);
    while app.active_format_request.is_some() {
        app.finish_format()?;
        if Instant::now() >= deadline {
            bail!("format worker did not complete");
        }
        std::thread::yield_now();
    }
    Ok(())
}

#[test]
fn format_shortcut_applies_json_as_one_undoable_transaction() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let mut app = offscreen_app(directory.path())?;
    let compact = "{\"mode\":\"quick-note\",\"local\":true}";
    app.session.model.set_language("json")?;
    app.session.model.insert(compact)?;

    app.run_command(Command::Format)?;
    assert!(app.active_format_request.is_some());
    wait_for_format(&mut app)?;

    let formatted = app.session.model.editor()?.get_content();
    assert_eq!(
        formatted,
        "{\n    \"mode\": \"quick-note\",\n    \"local\": true\n}"
    );
    assert!(app.active_format_request.is_none());
    assert!(app.session.model.undo()?);
    assert_eq!(app.session.model.editor()?.get_content(), compact);
    assert!(app.session.model.redo()?);
    assert_eq!(app.session.model.editor()?.get_content(), formatted);
    Ok(())
}

#[test]
fn bundled_sql_formatter_uses_the_same_undoable_runtime_path() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let mut app = offscreen_app(directory.path())?;
    let compact = "select id, title from notes where archived = false;";
    app.session.model.set_language("sql")?;
    app.session.model.insert(compact)?;

    app.run_command(Command::Format)?;
    wait_for_format(&mut app)?;

    let formatted = "SELECT\n    id,\n    title\nFROM notes\nWHERE archived = FALSE;";
    assert_eq!(app.session.model.editor()?.get_content(), formatted);
    assert!(app.session.model.undo()?);
    assert_eq!(app.session.model.editor()?.get_content(), compact);
    assert!(app.session.model.redo()?);
    assert_eq!(app.session.model.editor()?.get_content(), formatted);
    Ok(())
}

#[test]
fn backward_unicode_crlf_selection_formats_only_its_json() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let mut app = offscreen_app(directory.path())?;
    let prefix = "前🙂\r\n";
    let compact = "{\"界\":{\"值\":1}}";
    let suffix = "\r\n后";
    let original = format!("{prefix}{compact}{suffix}");
    let start = prefix.chars().count();
    let end = start + compact.chars().count();
    let backward = EditorCharSelection::new(end, start);
    app.session.model.set_language("json")?;
    app.session.config.indent_spaces = 0;
    app.session.model.insert(&original)?;
    app.session
        .model
        .editor_mut()?
        .set_selection_offsets(backward)?;

    app.start_format()?;
    assert!(app.active_format_request.is_some());
    wait_for_format(&mut app)?;

    let expected_json = "{\r\n\t\"界\": {\r\n\t\t\"值\": 1\r\n\t}\r\n}";
    let expected = format!("{prefix}{expected_json}{suffix}");
    assert_eq!(app.session.model.editor()?.get_content(), expected);
    let formatted_selection = app.session.model.editor()?.selection_offsets();
    assert_eq!(formatted_selection.head, start);
    assert_eq!(
        formatted_selection.anchor,
        start + expected_json.chars().count()
    );

    assert!(app.session.model.undo()?);
    assert_eq!(app.session.model.editor()?.get_content(), original);
    assert_eq!(app.session.model.editor()?.selection_offsets(), backward);
    assert!(app.session.model.redo()?);
    assert_eq!(app.session.model.editor()?.get_content(), expected);
    assert_eq!(
        app.session.model.editor()?.selection_offsets(),
        formatted_selection
    );
    Ok(())
}

#[test]
fn invalid_json_selection_does_not_fall_back_to_the_whole_block() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let mut app = offscreen_app(directory.path())?;
    let original = "before {\"a\":1} after";
    let start = original
        .chars()
        .position(|character| character == '{')
        .context("json start")?;
    let full_end = start + "{\"a\":1}".chars().count();
    let partial = EditorCharSelection::new(start, full_end - 1);
    app.session.model.set_language("json")?;
    app.session.model.insert(original)?;
    app.session
        .model
        .editor_mut()?
        .set_selection_offsets(partial)?;
    let block_id = app
        .session
        .model
        .workspace()
        .current_document()
        .and_then(|document| document.current_block())
        .context("active block")?
        .id
        .clone();
    let revision = app.session.model.block_revision(&block_id);
    let undo_count = app.session.model.editor()?.undo_stack.undo_count();

    app.start_format()?;
    wait_for_format(&mut app)?;

    assert_eq!(app.session.model.editor()?.get_content(), original);
    assert_eq!(app.session.model.editor()?.selection_offsets(), partial);
    assert_eq!(app.session.model.block_revision(&block_id), revision);
    assert_eq!(
        app.session.model.editor()?.undo_stack.undo_count(),
        undo_count
    );
    assert!(app.action_error.is_some());
    Ok(())
}

#[test]
fn moving_cursor_during_selection_format_maps_the_live_position() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let mut app = offscreen_app(directory.path())?;
    let prefix = "before ";
    let compact = "{\"a\":1}";
    let suffix = " after";
    let original = format!("{prefix}{compact}{suffix}");
    let start = prefix.chars().count();
    let end = start + compact.chars().count();
    app.session.model.set_language("json")?;
    app.session.model.insert(&original)?;
    app.session
        .model
        .editor_mut()?
        .set_selection_offsets(EditorCharSelection::new(start, end))?;

    app.start_format()?;
    app.session
        .model
        .editor_mut()?
        .set_selection_offsets(EditorCharSelection::cursor(original.chars().count()))?;
    wait_for_format(&mut app)?;

    let formatted = app.session.model.editor()?.get_content();
    assert!(formatted.starts_with("before {\n"));
    assert!(formatted.ends_with("} after"));
    assert_eq!(
        app.session.model.editor()?.selection_offsets(),
        EditorCharSelection::cursor(formatted.chars().count())
    );
    Ok(())
}

#[test]
fn repeated_selection_format_keeps_only_the_latest_range() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let mut app = offscreen_app(directory.path())?;
    let first = "{\"first\":1}";
    let separator = "\n---\n";
    let second = "{\"second\":2}";
    let original = format!("{first}{separator}{second}");
    let second_start = first.chars().count() + separator.chars().count();
    app.session.model.set_language("json")?;
    app.session.model.insert(&original)?;
    app.session
        .model
        .editor_mut()?
        .set_selection_offsets(EditorCharSelection::new(0, first.chars().count()))?;
    app.start_format()?;
    app.session
        .model
        .editor_mut()?
        .set_selection_offsets(EditorCharSelection::new(
            second_start,
            original.chars().count(),
        ))?;
    app.start_format()?;

    wait_for_format(&mut app)?;

    let formatted = app.session.model.editor()?.get_content();
    assert!(formatted.starts_with(&format!("{first}{separator}")));
    assert!(formatted.ends_with("{\n    \"second\": 2\n}"));
    assert!(!formatted.contains("\"first\": 1"));
    Ok(())
}

#[test]
fn automatic_json_can_format_but_stale_result_never_overwrites_new_input() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let mut app = offscreen_app(directory.path())?;
    let compact = "{\"mode\":\"quick-note\"}";
    app.session.model.insert(compact)?;

    app.start_format()?;
    // The worker owns the old snapshot; this edit advances the block revision
    // before the event-loop thread accepts any completion.
    app.session.model.insert("x")?;
    wait_for_format(&mut app)?;

    assert_eq!(
        app.session.model.editor()?.get_content(),
        format!("{compact}x")
    );
    assert!(app.action_error.is_none());
    Ok(())
}

#[test]
fn format_result_is_stale_after_indentation_setting_changes() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let mut app = offscreen_app(directory.path())?;
    let compact = "{\"mode\":\"quick-note\"}";
    app.session.model.set_language("json")?;
    app.session.model.insert(compact)?;

    app.start_format()?;
    app.session.config.indent_spaces = 2;
    wait_for_format(&mut app)?;

    assert_eq!(app.session.model.editor()?.get_content(), compact);
    assert!(app.action_error.is_none());
    Ok(())
}

#[test]
fn unsupported_manual_language_reports_a_recoverable_action_error() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let mut app = offscreen_app(directory.path())?;
    app.session.model.set_language("haskell")?;
    app.session.model.insert("main = putStrLn \"hi\"")?;

    app.start_format()?;
    wait_for_format(&mut app)?;

    assert!(app
        .action_error
        .as_deref()
        .is_some_and(|error| error.contains("暂不支持格式化 haskell")));
    assert_eq!(
        app.session.model.editor()?.get_content(),
        "main = putStrLn \"hi\""
    );
    Ok(())
}

#[test]
fn bundled_brace_formatter_handles_rust_and_go_without_host_tools() -> Result<()> {
    for (language, source, expected) in [
        (
            "rust",
            "fn main(){println!(\"local\");}",
            "fn main() {\n    println!(\"local\");\n}",
        ),
        (
            "go",
            "package main\nfunc main(){x:=1}",
            "package main\nfunc main() {\n    x := 1\n}",
        ),
    ] {
        let directory = tempfile::tempdir()?;
        let mut app = offscreen_app(directory.path())?;
        app.session.model.set_language(language)?;
        app.session.model.insert(source)?;

        app.start_format()?;
        wait_for_format(&mut app)?;

        assert_eq!(app.session.model.editor()?.get_content(), expected);
        assert!(app.action_error.is_none());
        assert!(app.session.model.undo()?);
        assert_eq!(app.session.model.editor()?.get_content(), source);
    }
    Ok(())
}

#[test]
fn painted_controls_route_options_and_selection_through_the_bridge() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let mut app = offscreen_app(directory.path())?;
    click_painted_action(&mut app, UiAction::NewDocument)?;
    assert_eq!(app.session.model.workspace().documents.len(), 2);
    app.session.model.insert("前🙂note\r\nsecond")?;
    click_painted_action(&mut app, UiAction::NewBlock)?;
    app.session.model.insert("second block")?;
    app.shell.set_preedit("输入中".to_owned(), Some((0, 3)));
    app.apply_ui_action(UiAction::SelectBlock(0))?;
    assert!(app.shell.preedit.is_none());

    click_painted_action(&mut app, UiAction::ToggleLanguageMenu)?;
    assert!(app.shell.language_menu_insert("rust"));
    click_painted_action(&mut app, UiAction::SetLanguage("rust"))?;
    let block = app
        .session
        .model
        .workspace()
        .current_document()
        .and_then(|document| document.current_block())
        .context("selected block disappeared")?;
    assert_eq!(block.language, "rust");

    click_painted_action(&mut app, UiAction::ToggleLineEndingMenu)?;
    click_painted_action(&mut app, UiAction::SetLineEnding(wisp_ui::LineEnding::Lf))?;
    assert_eq!(
        app.session.model.editor()?.get_content(),
        "前🙂note\nsecond"
    );
    assert_eq!(
        app.session.model.line_ending(),
        crate::model::LineEnding::Lf
    );
    click_painted_action(&mut app, UiAction::ToggleIndentMenu)?;
    click_painted_action(&mut app, UiAction::SetIndent(wisp_ui::IndentStyle::Tabs))?;
    assert_eq!(app.session.config.indent_spaces, 0);

    app.apply_ui_action(UiAction::EditorPosition {
        block_index: 0,
        line: 0,
        column: 2,
    })?;
    assert_eq!(app.session.model.editor()?.selection.start, (0, 2));
    assert!(app.shell.editor_focused);
    assert!(!app.shell.search_focused);
    app.redraw()?;
    Ok(())
}

#[test]
fn routed_tabs_and_search_keep_document_identity_and_restore_focus() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let mut app = offscreen_app(directory.path())?;
    app.apply_ui_action(UiAction::NewDocument)?;
    app.apply_ui_action(UiAction::NewDocument)?;
    app.session.model.insert("前🙂needle")?;
    let document_id = app.session.model.workspace().documents[2].id.clone();
    app.apply_ui_action(UiAction::ReorderDocument { from: 2, to: 0 })?;
    assert_eq!(app.session.model.open_document_index(0), Some(2));
    app.apply_ui_action(UiAction::SelectDocument(0))?;
    for index in 0..3 {
        app.apply_ui_action(UiAction::CloseDocument(index))?;
    }
    assert!(!app.shell.editor_focused);
    assert!(!app.session.model.has_open_documents());

    app.apply_ui_action(UiAction::FocusSearch)?;
    app.shell.search_insert("needle");
    app.redraw()?;
    assert_eq!(app.session.model.search_results().len(), 1);
    click_painted_action(&mut app, UiAction::SelectSearchResult(0))?;
    assert_eq!(
        app.session
            .model
            .workspace()
            .current_document()
            .context("search lost document")?
            .id,
        document_id
    );
    assert!(app.shell.editor_focused);
    assert!(!app.shell.search_focused);
    assert_eq!(app.session.model.editor()?.selection.start, (0, 2));

    app.apply_ui_action(UiAction::CloseDocument(2))?;
    app.apply_ui_action(UiAction::ReopenClosedDocument)?;
    assert_eq!(app.session.model.editor()?.get_content(), "前🙂needle");
    app.apply_ui_action(UiAction::ShowAllDocuments)?;
    assert_eq!(app.session.model.open_document_ids().len(), 3);
    app.apply_ui_action(UiAction::ShowSearch)?;
    click_painted_action(&mut app, UiAction::ClearSearch)?;
    assert!(app.shell.search_query.is_empty());
    app.apply_ui_action(UiAction::ShowNotes)?;
    assert!(app.shell.editor_focused);
    app.redraw()?;
    Ok(())
}

#[test]
fn shell_only_controls_preserve_content_and_respect_resize_bounds() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let mut app = offscreen_app(directory.path())?;
    app.session.model.insert("unchanged 笔记")?;
    let theme = app.shell.theme;

    assert_eq!(painted_action_count(&mut app, UiAction::ToggleTheme)?, 1);
    click_painted_action(&mut app, UiAction::ToggleTheme)?;
    assert_ne!(app.shell.theme, theme);
    assert_eq!(
        theme_from_config(&app.session.config.theme),
        app.shell.theme
    );

    click_painted_action(&mut app, UiAction::ToggleSettingsMenu)?;
    assert!(app.shell.settings_is_open());
    click_painted_action(
        &mut app,
        UiAction::SelectSettingsPage(SettingsPage::Appearance),
    )?;
    click_painted_action(&mut app, UiAction::ToggleSidebar)?;
    assert!(!app.shell.sidebar_visible);
    assert!(!app.session.config.sidebar_visible);
    assert!(app.shell.settings_is_open());
    click_painted_action(&mut app, UiAction::ToggleSidebar)?;
    assert!(app.shell.sidebar_visible);
    assert!(app.session.config.sidebar_visible);
    click_painted_action(&mut app, UiAction::CloseSettings)?;
    assert!(!app.shell.settings_is_open());
    assert_eq!(painted_action_count(&mut app, UiAction::ToggleTheme)?, 1);

    click_painted_action(&mut app, UiAction::ToggleLanguageMenu)?;
    app.shell.dismiss_overlays();

    app.redraw()?;
    let edge = app.shell.layout(1100.0, 740.0).sidebar_width;
    app.pointer = Some((edge, 100.0));
    app.handle_pointer_down()?;
    assert!(app.sidebar_dragging);
    app.update_sidebar_drag(-100.0);
    assert_eq!(app.shell.sidebar_width, MIN_SIDEBAR_WIDTH);
    app.session.set_ui_font_size(24);
    app.update_sidebar_drag(-100.0);
    assert_eq!(
        app.shell.sidebar_width,
        Layout::clamped_sidebar_width(1100.0, -100.0, 24)
    );
    app.update_sidebar_drag(2000.0);
    assert_eq!(app.shell.sidebar_width, SIDEBAR_MAX);
    app.sidebar_dragging = false;
    app.update_sidebar_drag(0.0);
    assert_eq!(app.shell.sidebar_width, SIDEBAR_MAX);
    assert_eq!(app.session.model.editor()?.get_content(), "unchanged 笔记");
    assert_eq!(app.session.model.workspace().documents.len(), 1);
    Ok(())
}

fn primary_modifier() -> ModifiersState {
    if cfg!(target_os = "macos") {
        ModifiersState::SUPER
    } else {
        ModifiersState::CONTROL
    }
}

fn key(app: &mut WispApp, code: KeyCode, logical: Key, text: Option<&str>) -> Result<()> {
    app.handle_key_input(&logical, PhysicalKey::Code(code), text)
}

#[test]
fn modal_routes_keyboard_and_ime_without_editing_the_note() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let mut app = offscreen_app(directory.path())?;
    app.session.model.insert("keep this note 原文")?;
    let selection = app.session.model.editor()?.selection;
    app.modifiers = primary_modifier();
    key(&mut app, KeyCode::Comma, Key::Character(",".into()), None)?;
    assert!(app.shell.settings_is_open());
    assert!(!app.shell.editor_focused);
    app.apply_ui_action(UiAction::SelectSettingsPage(SettingsPage::Editor))?;
    app.redraw()?;
    for code in [
        KeyCode::KeyN,
        KeyCode::KeyW,
        KeyCode::KeyZ,
        KeyCode::KeyX,
        KeyCode::KeyV,
    ] {
        key(&mut app, code, Key::Character("x".into()), None)?;
    }
    app.modifiers = ModifiersState::empty();
    key(
        &mut app,
        KeyCode::KeyX,
        Key::Character("x".into()),
        Some("x"),
    )?;
    key(
        &mut app,
        KeyCode::Backspace,
        Key::Named(NamedKey::Backspace),
        None,
    )?;
    app.handle_ime_commit("不应进入笔记".to_owned())?;
    assert_eq!(
        app.session.model.editor()?.get_content(),
        "keep this note 原文"
    );
    assert_eq!(app.session.model.editor()?.selection, selection);
    assert_eq!(app.session.model.workspace().documents.len(), 1);
    assert!(app.session.model.has_open_documents());

    app.apply_ui_action(UiAction::FocusSettingsSearch)?;
    key(
        &mut app,
        KeyCode::KeyA,
        Key::Character("a".into()),
        Some("a"),
    )?;
    app.modifiers = primary_modifier();
    key(&mut app, KeyCode::KeyA, Key::Character("a".into()), None)?;
    app.handle_ime_commit("字号".to_owned())?;
    assert_eq!(app.shell.settings_query(), "字号");
    app.redraw()?;
    assert!(app.shell.caret_rect().is_some());
    assert_eq!(
        app.session.model.editor()?.get_content(),
        "keep this note 原文"
    );

    app.shell.set_preedit("输入中".to_owned(), Some((0, 3)));
    app.modifiers = ModifiersState::empty();
    key(
        &mut app,
        KeyCode::Escape,
        Key::Named(NamedKey::Escape),
        None,
    )?;
    assert!(app.shell.settings_is_open());
    assert!(app.shell.preedit.is_none());
    key(
        &mut app,
        KeyCode::Escape,
        Key::Named(NamedKey::Escape),
        None,
    )?;
    assert!(!app.shell.settings_is_open());
    assert!(app.shell.editor_focused);
    key(
        &mut app,
        KeyCode::KeyX,
        Key::Character("x".into()),
        Some("x"),
    )?;
    assert!(app.session.model.editor()?.get_content().ends_with('x'));
    Ok(())
}

#[test]
fn manual_language_menu_enter_keeps_the_active_language() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let mut app = offscreen_app(directory.path())?;
    app.session.model.insert("fn main() {}")?;
    app.apply_ui_action(UiAction::SetLanguage("rust"))?;

    app.apply_ui_action(UiAction::ToggleLanguageMenu)?;
    app.redraw()?;
    assert_eq!(
        app.shell.language_menu_activate_focused(),
        Some(UiAction::SetLanguage("rust"))
    );
    key(&mut app, KeyCode::Enter, Key::Named(NamedKey::Enter), None)?;

    let block = app
        .session
        .model
        .workspace()
        .current_document()
        .and_then(|document| document.current_block())
        .context("active block disappeared")?;
    assert_eq!(block.language, "rust");
    assert_eq!(block.language_mode, wisp_core::LanguageMode::Manual);
    assert!(!app.shell.language_menu_is_open());
    Ok(())
}

#[test]
fn language_menu_routes_search_keyboard_and_ime_without_editing_the_note() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let mut app = offscreen_app(directory.path())?;
    app.session.model.insert("keep this note 原文")?;
    let original = app.session.model.editor()?.get_content();
    let document_count = app.session.model.workspace().documents.len();

    app.apply_ui_action(UiAction::ToggleLanguageMenu)?;
    assert!(app.shell.language_menu_is_open());
    assert!(!app.shell.editor_focused);
    app.redraw()?;
    app.modifiers = primary_modifier();
    key(&mut app, KeyCode::KeyN, Key::Character("n".into()), None)?;
    assert_eq!(
        app.session.model.workspace().documents.len(),
        document_count
    );
    assert!(app.shell.language_menu_is_open());

    app.modifiers = ModifiersState::empty();
    key(
        &mut app,
        KeyCode::ArrowDown,
        Key::Named(NamedKey::ArrowDown),
        None,
    )?;
    key(&mut app, KeyCode::Enter, Key::Named(NamedKey::Enter), None)?;
    let block = app
        .session
        .model
        .workspace()
        .current_document()
        .and_then(|document| document.current_block())
        .context("active block disappeared")?;
    assert_eq!(block.language, "text");
    assert_eq!(block.language_mode, wisp_core::LanguageMode::Manual);
    assert!(!app.shell.language_menu_is_open());
    assert!(app.shell.editor_focused);

    app.apply_ui_action(UiAction::ToggleLanguageMenu)?;
    app.shell.set_preedit("ty".to_owned(), Some((0, 2)));
    app.redraw()?;
    assert!(app.shell.caret_rect().is_some());
    app.handle_ime_commit("type".to_owned())?;
    assert_eq!(app.shell.language_menu_query(), "type");
    assert_eq!(app.session.model.editor()?.get_content(), original);
    key(&mut app, KeyCode::Enter, Key::Named(NamedKey::Enter), None)?;
    let block = app
        .session
        .model
        .workspace()
        .current_document()
        .and_then(|document| document.current_block())
        .context("active block disappeared")?;
    assert_eq!(block.language, "typescript");
    assert_eq!(block.language_mode, wisp_core::LanguageMode::Manual);

    app.apply_ui_action(UiAction::ToggleLanguageMenu)?;
    app.shell.set_preedit("输入中".to_owned(), Some((0, 3)));
    key(
        &mut app,
        KeyCode::Escape,
        Key::Named(NamedKey::Escape),
        None,
    )?;
    assert!(!app.shell.language_menu_is_open());
    assert!(app.shell.language_menu_query().is_empty());
    assert!(app.shell.preedit.is_none());
    assert!(app.shell.editor_focused);
    assert_eq!(app.session.model.editor()?.get_content(), original);
    Ok(())
}

#[test]
fn settings_changes_stay_open_and_reach_rendered_model_and_storage() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let mut app = offscreen_app(directory.path())?;
    app.session.model.insert("note body")?;
    app.session.save()?;
    click_painted_action(&mut app, UiAction::ToggleSettingsMenu)?;
    click_painted_action(
        &mut app,
        UiAction::SelectSettingsPage(SettingsPage::Appearance),
    )?;
    click_painted_action(
        &mut app,
        UiAction::SetAppearanceMode(wisp_ui::AppearanceMode::Light),
    )?;
    click_painted_action(&mut app, UiAction::SetTheme(ThemeMode::Light))?;
    click_painted_action(&mut app, UiAction::SelectSettingsPage(SettingsPage::Editor))?;
    click_painted_action(&mut app, UiAction::SetEditorFontSize(15))?;
    click_painted_action(&mut app, UiAction::SetLineNumbers(false))?;
    click_painted_action(
        &mut app,
        UiAction::ToggleSettingsChoice(SettingsChoice::Indent),
    )?;
    app.redraw()?;
    key(
        &mut app,
        KeyCode::ArrowDown,
        Key::Named(NamedKey::ArrowDown),
        None,
    )?;
    key(&mut app, KeyCode::Enter, Key::Named(NamedKey::Enter), None)?;
    assert!(app.shell.settings_is_open());
    let options = AppView::from_config(&app.session.model, &app.session.config)?.options();
    assert_eq!(options.font_size, 15);
    assert!(!options.show_line_numbers);
    assert_eq!(options.indent, wisp_ui::IndentStyle::Spaces(8));
    assert_eq!(app.shell.theme, ThemeMode::Light);
    app.session.save()?;
    let reloaded = PersistentSession::load(Some(directory.path()))?;
    assert_eq!(reloaded.config.font_size, 15);
    assert!(!reloaded.config.show_line_numbers);
    assert_eq!(reloaded.config.indent_spaces, 8);
    assert_eq!(reloaded.config.theme, "light");
    assert_eq!(reloaded.model.editor()?.get_content(), "note body");
    Ok(())
}

#[test]
fn appearance_mode_follows_system_and_remembers_light_dark_preferences() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let mut app = offscreen_app(directory.path())?;
    assert_eq!(app.shell.appearance_mode, wisp_ui::AppearanceMode::System);
    assert_eq!(app.shell.light_theme, ThemeMode::Light);
    assert_eq!(app.shell.dark_theme, ThemeMode::Dark);
    assert_eq!(app.shell.theme, ThemeMode::Dark);

    // OS switching to light updates effective theme automatically in System mode.
    app.set_system_dark(false);
    assert_eq!(app.shell.theme, ThemeMode::Light);

    // Selecting Paper updates preferred light theme and applies immediately while OS is light.
    click_painted_action(&mut app, UiAction::ToggleSettingsMenu)?;
    click_painted_action(
        &mut app,
        UiAction::SelectSettingsPage(SettingsPage::Appearance),
    )?;
    click_painted_action(&mut app, UiAction::SetTheme(ThemeMode::Paper))?;
    assert_eq!(app.shell.appearance_mode, wisp_ui::AppearanceMode::System);
    assert_eq!(app.shell.light_theme, ThemeMode::Paper);
    assert_eq!(app.shell.theme, ThemeMode::Paper);

    // Selecting Charcoal in System mode while OS is light keeps System mode and light appearance,
    // saving Charcoal for when dark mode becomes active.
    click_painted_action(&mut app, UiAction::SetTheme(ThemeMode::Charcoal))?;
    assert_eq!(app.shell.appearance_mode, wisp_ui::AppearanceMode::System);
    assert_eq!(app.shell.dark_theme, ThemeMode::Charcoal);
    assert_eq!(app.shell.theme, ThemeMode::Paper);

    // When OS switches to dark, the remembered Charcoal theme activates automatically.
    app.set_system_dark(true);
    assert_eq!(app.shell.theme, ThemeMode::Charcoal);

    // Explicit Light mode stays Light even when picking a different dark preference.
    click_painted_action(
        &mut app,
        UiAction::SetAppearanceMode(wisp_ui::AppearanceMode::Light),
    )?;
    assert_eq!(app.shell.theme, ThemeMode::Paper);
    click_painted_action(&mut app, UiAction::SetTheme(ThemeMode::Slate))?;
    assert_eq!(app.shell.appearance_mode, wisp_ui::AppearanceMode::Light);
    assert_eq!(app.shell.dark_theme, ThemeMode::Slate);
    assert_eq!(app.shell.theme, ThemeMode::Paper);

    // Switching back to System mode applies the updated dark preference (OS is dark).
    click_painted_action(
        &mut app,
        UiAction::SetAppearanceMode(wisp_ui::AppearanceMode::System),
    )?;
    assert_eq!(app.shell.appearance_mode, wisp_ui::AppearanceMode::System);
    assert_eq!(app.shell.theme, ThemeMode::Slate);

    app.session.save()?;
    let reloaded = PersistentSession::load(Some(directory.path()))?;
    assert_eq!(reloaded.config.appearance_mode, "system");
    assert_eq!(reloaded.config.light_theme, "paper");
    assert_eq!(reloaded.config.dark_theme, "slate");
    Ok(())
}

#[test]
fn font_picker_keeps_input_modal_and_persists_independent_typography() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let mut app = offscreen_app(directory.path())?;
    let catalog = wisp_ui::load_font_catalog();
    let editor_family = catalog
        .iter()
        .find(|font| font.monospace)
        .or_else(|| catalog.first())
        .context("system font catalog is empty")?
        .name;
    let ui_family = catalog
        .iter()
        .filter(|font| !font.monospace)
        .max_by_key(|font| font.name.len())
        .context("system catalog has no interface font")?
        .name;
    app.session.model.insert("Original 中文 🙂 note")?;
    let original_selection = app.session.model.editor()?.selection;
    app.redraw()?;
    let original_top_bar = app.shell.layout(1100.0, 740.0).top_bar.h;

    click_painted_action(&mut app, UiAction::ToggleSettingsMenu)?;
    click_painted_action(&mut app, UiAction::SelectSettingsPage(SettingsPage::Editor))?;
    click_painted_action(
        &mut app,
        UiAction::ToggleSettingsChoice(SettingsChoice::EditorFont),
    )?;
    app.handle_ime_commit(editor_family.to_owned())?;
    assert_eq!(app.shell.settings_query(), editor_family);
    click_painted_action(&mut app, UiAction::SetEditorFontFamily(editor_family))?;
    assert!(app.shell.settings_is_open());
    assert_eq!(app.session.config.editor_font_family, editor_family);

    click_painted_action(
        &mut app,
        UiAction::SelectSettingsPage(SettingsPage::Appearance),
    )?;
    // Scroll the Appearance page down so the UI font controls below the theme preview cards are visible.
    app.redraw()?;
    let layout = app.shell.layout(1100.0, 740.0);
    app.shell.pointer = Some((layout.window.w / 2.0, layout.window.h / 2.0));
    let _ = app.shell.wheel(-400.0);
    click_painted_action(&mut app, UiAction::SetUiFontSize(15))?;
    click_painted_action(
        &mut app,
        UiAction::ToggleSettingsChoice(SettingsChoice::UiFont),
    )?;
    app.handle_ime_commit(ui_family.to_owned())?;
    app.redraw()?;
    key(&mut app, KeyCode::Enter, Key::Named(NamedKey::Enter), None)?;
    app.redraw()?;
    assert_eq!(app.session.config.ui_font_family, ui_family);
    assert!(app.shell.settings_is_open());
    assert!(app.shell.layout(1100.0, 740.0).top_bar.h > original_top_bar);

    let view = AppView::from_config(&app.session.model, &app.session.config)?;
    assert_eq!(view.typography().editor_font_family, editor_family);
    assert_eq!(view.typography().ui_font_family, ui_family);
    assert_eq!(view.typography().ui_font_size, 15);
    assert_eq!(view.options().font_size, 14);
    assert_eq!(
        app.session.model.editor()?.get_content(),
        "Original 中文 🙂 note"
    );
    assert_eq!(app.session.model.editor()?.selection, original_selection);
    app.session.save()?;
    let reloaded = PersistentSession::load(Some(directory.path()))?;
    assert_eq!(reloaded.config.editor_font_family, editor_family);
    assert_eq!(reloaded.config.ui_font_family, ui_family);
    assert_eq!(reloaded.config.ui_font_size, 15);
    Ok(())
}

#[test]
fn modal_blocks_background_drag_and_restores_visible_focus() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let mut app = offscreen_app(directory.path())?;
    app.apply_ui_action(UiAction::ShowSearch)?;
    app.shell.search_insert("existing note search");
    app.redraw()?;
    app.sidebar_dragging = true;
    app.apply_ui_action(UiAction::ToggleSettingsMenu)?;
    assert!(!app.sidebar_dragging);
    app.redraw()?;
    let width = app.shell.sidebar_width;
    let edge = app.shell.layout(1100.0, 740.0).sidebar_width;
    app.pointer = Some((edge, 100.0));
    app.handle_pointer_down()?;
    app.update_sidebar_drag(400.0);
    assert!(!app.sidebar_dragging);
    assert_eq!(app.shell.sidebar_width, width);
    assert!(app.shell.settings_is_open());
    app.apply_ui_action(UiAction::ToggleSidebar)?;
    app.apply_ui_action(UiAction::CloseSettings)?;
    assert!(!app.shell.search_focused);
    assert!(app.shell.editor_focused);
    assert_eq!(app.shell.search_query, "existing note search");
    Ok(())
}

#[test]
fn hiding_search_returns_input_to_a_visible_editor() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let session = PersistentSession::load(Some(directory.path()))?;
    let mut app = WispApp::new(session, SaveWorker::new(|| {})?, FormatWorker::new(|| {})?);
    app.apply_ui_action(UiAction::ShowSearch)?;
    app.shell.set_preedit("输入中".to_owned(), Some((0, 3)));
    assert!(app.shell.search_focused);
    assert!(!app.shell.editor_focused);
    app.apply_ui_action(UiAction::ToggleSidebar)?;
    assert!(!app.shell.sidebar_visible);
    assert!(!app.shell.search_focused);
    assert!(app.shell.editor_focused);
    assert!(app.shell.preedit.is_none());

    app.apply_ui_action(UiAction::ShowSearch)?;
    assert!(app.shell.sidebar_visible);
    assert!(app.shell.search_focused);
    app.apply_ui_action(UiAction::ShowNotes)?;
    assert!(app.shell.editor_focused);
    assert!(!app.shell.search_focused);
    Ok(())
}

#[test]
fn mouse_drag_multi_click_gutter_and_shift_keys_select_text() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let mut app = offscreen_app(directory.path())?;
    app.session
        .model
        .insert("alpha beta gamma\nsecond line\nthird line")?;
    app.redraw()?;

    let pos_rect = |app: &WispApp, line: usize, column: usize| -> (f32, f32) {
        app.shell
            .hit_regions()
            .iter()
            .find_map(|(rect, target)| match *target {
                UiAction::EditorPosition {
                    block_index: 0,
                    line: l,
                    column: c,
                } if l == line && c == column => {
                    Some((rect.x + rect.w * 0.5, rect.y + rect.h * 0.5))
                }
                _ => None,
            })
            .expect("expected painted EditorPosition hit")
    };

    // 1. Character drag selection from (0, 6) to (0, 10) selects "beta".
    let p_start = pos_rect(&app, 0, 6);
    let p_end = pos_rect(&app, 0, 10);
    app.pointer = Some(p_start);
    app.handle_pointer_down()?;
    assert_eq!(app.session.model.selected_text()?, None);
    app.pointer = Some(p_end);
    assert!(app.update_editor_drag(p_end.0, p_end.1)?);
    assert_eq!(app.session.model.selected_text()?.as_deref(), Some("beta"));
    app.editor_drag = None;

    // 2. Shift+click extends selection to (0, 16) -> "beta gamma".
    let p_gamma_end = pos_rect(&app, 0, 16);
    app.modifiers = ModifiersState::SHIFT;
    app.pointer = Some(p_gamma_end);
    app.last_click = None;
    app.handle_pointer_down()?;
    assert_eq!(
        app.session.model.selected_text()?.as_deref(),
        Some("beta gamma")
    );
    app.modifiers = ModifiersState::empty();
    app.editor_drag = None;

    // 3. Double-click selects word; triple-click selects entire line.
    let p_beta = pos_rect(&app, 0, 7);
    app.last_click = None;
    app.pointer = Some(p_beta);
    app.handle_pointer_down()?;
    app.editor_drag = None;
    app.handle_pointer_down()?;
    assert_eq!(app.session.model.selected_text()?.as_deref(), Some("beta"));
    app.editor_drag = None;
    app.handle_pointer_down()?;
    assert_eq!(
        app.session.model.selected_text()?.as_deref(),
        Some("alpha beta gamma\n")
    );
    app.editor_drag = None;

    // 4. Clicking gutter selects line 1, and dragging down to line 2 extends to both lines.
    let gutter1 = app
        .shell
        .hit_regions()
        .iter()
        .find_map(|(rect, target)| match *target {
            UiAction::EditorGutter {
                block_index: 0,
                line: 1,
            } => Some((rect.x + rect.w * 0.5, rect.y + rect.h * 0.5)),
            _ => None,
        })
        .expect("expected painted gutter hit for line 1");
    app.pointer = Some(gutter1);
    app.handle_pointer_down()?;
    assert_eq!(
        app.session.model.selected_text()?.as_deref(),
        Some("second line\n")
    );
    let p_line2 = pos_rect(&app, 2, 2);
    app.update_editor_drag(p_line2.0, p_line2.1)?;
    assert_eq!(
        app.session.model.selected_text()?.as_deref(),
        Some("second line\nthird line")
    );
    app.editor_drag = None;

    // 5. Cursor icon reports Text over editor text.
    assert_eq!(
        app.shell.cursor_kind_at(p_beta.0, p_beta.1),
        CursorKind::Text
    );
    Ok(())
}

#[test]
fn context_menu_and_in_block_find_replace_work_end_to_end() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let mut app = offscreen_app(directory.path())?;
    app.session.model.insert("Foo bar foo baz FOO")?;
    app.redraw()?;

    // 1. Editor context menu paints cut/copy/paste/select-all/format/new-block hits.
    let vp = app.shell.editor_viewport_rect();
    app.shell.open_editor_context_menu(vp.x + 40.0, vp.y + 40.0);
    app.redraw()?;
    assert!(app
        .shell
        .hit_regions()
        .iter()
        .any(|(_, target)| *target == UiAction::EditorSelectAll));
    app.apply_ui_action(UiAction::EditorSelectAll)?;
    assert_eq!(
        app.session.model.selected_text()?.as_deref(),
        Some("Foo bar foo baz FOO")
    );

    // 2. Open in-block find bar seeded with "foo", verify case-insensitive and case-sensitive counts.
    app.session.model.move_cursor_to(0, 0)?;
    app.open_find_bar(true)?;
    app.shell.find_insert("foo");
    app.run_find_step(true, true)?;
    assert_eq!(app.session.model.selected_text()?.as_deref(), Some("Foo"));
    app.redraw()?;
    assert!(app
        .shell
        .hit_regions()
        .iter()
        .any(|(_, target)| *target == UiAction::FindReplaceAll));

    // Toggle case-sensitive: only lowercase "foo" matches.
    app.apply_ui_action(UiAction::FindToggleCase)?;
    assert_eq!(app.session.model.selected_text()?.as_deref(), Some("foo"));

    // Toggle back to case-insensitive and replace all 3 occurrences in one undoable batch.
    app.apply_ui_action(UiAction::FindToggleCase)?;
    app.shell.find_set_focus(true);
    app.shell.find_insert("qux");
    app.apply_ui_action(UiAction::FindReplaceAll)?;
    assert_eq!(
        app.session.model.editor()?.get_content(),
        "qux bar qux baz qux"
    );
    assert!(app.session.model.undo()?);
    assert_eq!(
        app.session.model.editor()?.get_content(),
        "Foo bar foo baz FOO"
    );

    // Closing find bar restores focus to the editor.
    app.apply_ui_action(UiAction::FindClose)?;
    assert!(!app.shell.find_is_open());
    assert!(app.shell.editor_focused);
    Ok(())
}

#[test]
fn custom_global_hotkey_recording_window_geometry_and_visibility_toggle_work() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let mut app = offscreen_app(directory.path())?;

    // 1. Open settings -> Shortcuts page and verify the global hotkey controls render.
    app.apply_ui_action(UiAction::ToggleSettingsMenu)?;
    app.apply_ui_action(UiAction::SelectSettingsPage(
        wisp_ui::SettingsPage::Shortcuts,
    ))?;
    app.redraw()?;
    assert!(app
        .shell
        .hit_regions()
        .iter()
        .any(|(_, target)| *target == UiAction::StartRecordGlobalHotkey));
    assert!(app
        .shell
        .hit_regions()
        .iter()
        .any(|(_, target)| *target == UiAction::ResetGlobalHotkey));

    // 2. Record a custom global hotkey (Cmd+Alt+J) and persist it.
    app.apply_ui_action(UiAction::StartRecordGlobalHotkey)?;
    assert!(app.shell.is_recording_hotkey());
    app.modifiers = ModifiersState::SUPER | ModifiersState::ALT;
    app.handle_key_input(
        &Key::Character("j".into()),
        PhysicalKey::Code(KeyCode::KeyJ),
        None,
    )?;
    assert!(!app.shell.is_recording_hotkey());
    assert_eq!(app.session.config.hotkey_toggle, "Cmd+Alt+J");
    assert!(app.hotkey_status.is_none());

    // 3. Persist window size & position and verify round-trip reload.
    app.session.set_window_size(1120, 760);
    app.session.set_window_position(140, 96);
    assert!(app.session.save()?);

    let reloaded = PersistentSession::load(Some(directory.path()))?;
    assert_eq!(reloaded.config.hotkey_toggle, "Cmd+Alt+J");
    assert_eq!(reloaded.config.window_width, 1120);
    assert_eq!(reloaded.config.window_height, 760);
    assert_eq!(reloaded.config.window_x, Some(140));
    assert_eq!(reloaded.config.window_y, Some(96));

    // 4. Clearing via Backspace disables the hotkey; Reset restores platform default.
    app.apply_ui_action(UiAction::StartRecordGlobalHotkey)?;
    app.modifiers = ModifiersState::empty();
    app.handle_key_input(
        &Key::Named(NamedKey::Backspace),
        PhysicalKey::Code(KeyCode::Backspace),
        None,
    )?;
    assert!(!app.shell.is_recording_hotkey());
    assert_eq!(app.session.config.hotkey_toggle, "");
    assert_eq!(app.hotkey_display, "未设置");

    app.apply_ui_action(UiAction::ResetGlobalHotkey)?;
    assert_eq!(
        app.session.config.hotkey_toggle,
        hotkey::default_hotkey_spec()
    );

    // 5. Close settings and verify toggle_window hides and restores visibility.
    app.apply_ui_action(UiAction::CloseSettings)?;
    assert!(app.window_visible);
    app.window_focused = true;
    app.toggle_window();
    assert!(!app.window_visible);
    assert!(!app.window_focused);
    app.toggle_window();
    assert!(app.window_visible);
    assert!(app.window_focused);
    Ok(())
}

#[test]
fn block_action_menu_transforms_target_block_and_supports_undo() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let session = PersistentSession::load(Some(directory.path()))?;
    let mut app = WispApp::new(session, SaveWorker::new(|| {})?, FormatWorker::new(|| {})?);

    // 1. Minify a JSON block via its per-block context action and undo cleanly.
    app.session.model.insert("{\n  \"b\": 2,\n  \"a\": 1\n}")?;
    app.apply_ui_action(UiAction::RunBlockAction {
        block_index: 0,
        action: BlockTransformAction::JsonMinify,
    })?;
    assert_eq!(
        app.session.model.editor()?.get_content(),
        r#"{"a":1,"b":2}"#
    );

    app.session.model.undo()?;
    assert_eq!(
        app.session.model.editor()?.get_content(),
        "{\n  \"b\": 2,\n  \"a\": 1\n}"
    );

    // 2. Line deduplication & sorting operate directly on the targeted block.
    app.apply_ui_action(UiAction::NewBlock)?;
    app.session.model.insert("cherry\napple\nbanana\napple")?;
    app.apply_ui_action(UiAction::RunBlockAction {
        block_index: 1,
        action: BlockTransformAction::LinesDedupe,
    })?;
    assert_eq!(
        app.session.model.editor()?.get_content(),
        "cherry\napple\nbanana"
    );
    app.apply_ui_action(UiAction::RunBlockAction {
        block_index: 1,
        action: BlockTransformAction::LinesSortAsc,
    })?;
    assert_eq!(
        app.session.model.editor()?.get_content(),
        "apple\nbanana\ncherry"
    );

    // 3. Invalid JSON transform never mutates the block and surfaces an action error.
    app.session.model.select_all()?;
    app.session.model.insert("{broken json")?;
    app.apply_ui_action(UiAction::RunBlockAction {
        block_index: 1,
        action: BlockTransformAction::JsonMinify,
    })?;
    assert_eq!(app.session.model.editor()?.get_content(), "{broken json");
    assert!(app.action_error.is_some());
    Ok(())
}

#[test]
fn math_block_mode_evaluates_live_annotations() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let session = PersistentSession::load(Some(directory.path()))?;
    let mut app = WispApp::new(session, SaveWorker::new(|| {})?, FormatWorker::new(|| {})?);

    // Create a Math block via NewBlock + language selection
    app.apply_ui_action(UiAction::NewBlock)?;
    app.apply_ui_action(UiAction::SetLanguage("math"))?;

    app.session
        .model
        .insert("qps = 1200\ndaily = qps * 86400\n2.5 GB in MB")?;
    app.sync_math_annotations();

    let view = AppView::from_config(&app.session.model, &app.session.config)?
        .with_math_annotations(&app.math_cache);
    let active_block = app
        .session
        .model
        .workspace()
        .current_document()
        .expect("doc")
        .current_block_index;
    assert_eq!(
        wisp_ui::UiModel::block_line_annotation(&view, active_block, 0),
        Some("= 1,200")
    );
    assert_eq!(
        wisp_ui::UiModel::block_line_annotation(&view, active_block, 1),
        Some("= 103,680,000")
    );
    assert_eq!(
        wisp_ui::UiModel::block_line_annotation(&view, active_block, 2),
        Some("= 2,560 MB")
    );
    Ok(())
}

#[test]
fn math_block_trailing_equals_displays_without_duplicate_and_completes_on_tab() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let session = PersistentSession::load(Some(directory.path()))?;
    let mut app = WispApp::new(session, SaveWorker::new(|| {})?, FormatWorker::new(|| {})?);

    app.apply_ui_action(UiAction::NewBlock)?;
    app.apply_ui_action(UiAction::SetLanguage("math"))?;
    app.session.model.insert("1 + 1 =")?;
    app.sync_math_annotations();

    let active_block = app
        .session
        .model
        .workspace()
        .current_document()
        .expect("doc")
        .current_block_index;
    let view = AppView::from_config(&app.session.model, &app.session.config)?
        .with_math_annotations(&app.math_cache);
    assert_eq!(
        wisp_ui::UiModel::block_line_annotation(&view, active_block, 0),
        Some("2")
    );

    assert!(app.try_accept_math_trailing_equals()?);
    assert_eq!(app.session.model.editor()?.get_content(), "1 + 1 = 2");
    app.sync_math_annotations();
    let view = AppView::from_config(&app.session.model, &app.session.config)?
        .with_math_annotations(&app.math_cache);
    assert_eq!(
        wisp_ui::UiModel::block_line_annotation(&view, active_block, 0),
        None
    );

    // Trailing `= ` (with space) should not double-insert a space.
    app.session.model.insert("\n2.5 GB in MB = ")?;
    assert!(app.try_accept_math_trailing_equals()?);
    assert_eq!(
        app.session.model.editor()?.get_content(),
        "1 + 1 = 2\n2.5 GB in MB = 2560 MB"
    );
    Ok(())
}

#[test]
fn block_quick_actions_copy_collapse_and_reorder_blocks() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let session = PersistentSession::load(Some(directory.path()))?;
    let mut app = WispApp::new(session, SaveWorker::new(|| {})?, FormatWorker::new(|| {})?);

    app.session.model.insert("first block\nline 2")?;
    app.apply_ui_action(UiAction::NewBlock)?;
    app.session.model.insert("second block")?;

    let first_id = app
        .session
        .model
        .workspace()
        .current_document()
        .expect("doc")
        .blocks[0]
        .id
        .clone();
    let second_id = app
        .session
        .model
        .workspace()
        .current_document()
        .expect("doc")
        .blocks[1]
        .id
        .clone();

    // 1. Collapse block 0; collapsed state tracks stable block ID across reorder.
    app.apply_ui_action(UiAction::ToggleCollapseBlock(0))?;
    assert!(app.shell.is_block_collapsed(&first_id));

    // 2. Move active block 1 up to index 0 via shortcut command.
    app.run_command(Command::MoveBlockUp)?;
    let doc = app
        .session
        .model
        .workspace()
        .current_document()
        .expect("doc");
    assert_eq!(doc.blocks[0].id, second_id);
    assert_eq!(doc.blocks[1].id, first_id);
    assert_eq!(doc.current_block_index, 0);
    assert!(app.shell.is_block_collapsed(&first_id));

    // 3. Selecting the collapsed block auto-expands it.
    app.apply_ui_action(UiAction::SelectBlock(1))?;
    assert!(!app.shell.is_block_collapsed(&first_id));

    // 4. Copy full block succeeds cleanly without polluting the status bar.
    app.apply_ui_action(UiAction::CopyBlock(1))?;
    assert!(app.action_error.is_none());
    Ok(())
}

#[test]
fn tools_workspace_diff_compares_blocks_and_saves_to_note() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let session = PersistentSession::load(Some(directory.path()))?;
    let mut app = WispApp::new(session, SaveWorker::new(|| {})?, FormatWorker::new(|| {})?);

    // Open Diff tool and populate left/right panes directly.
    app.apply_ui_action(UiAction::SelectTool(wisp_ui::ToolKind::Diff))?;
    assert_eq!(app.shell.sidebar_view, SidebarView::Tools);
    app.tools
        .diff
        .set_pane_text(DiffPane::Left, "line a\nport = 3000\nline c".to_owned());
    app.tools.diff.set_pane_text(
        DiffPane::Right,
        "line a\nport = 8080\nline c\nextra".to_owned(),
    );
    app.tools.diff.recompute();
    assert_eq!(
        app.tools.diff.left_editor.get_content(),
        "line a\nport = 3000\nline c"
    );
    assert_eq!(app.tools.diff.result.modified_count, 1);
    assert_eq!(app.tools.diff.result.added_count, 1);
    assert_eq!(app.tools.diff.result.removed_count, 0);

    // Toggle context-folding keeps 3 context lines around changes (all 4 rows here are within 3 lines)
    app.apply_ui_action(UiAction::DiffToggleOnlyChanges)?;
    assert_eq!(app.tools.diff.result.hunk_rows.len(), 2);

    // Navigate across hunks forward & backward
    app.apply_ui_action(UiAction::DiffNextHunk)?;
    assert_eq!(app.tools.diff.active_hunk, Some(0));
    app.apply_ui_action(UiAction::DiffNextHunk)?;
    assert_eq!(app.tools.diff.active_hunk, Some(1));
    app.apply_ui_action(UiAction::DiffPrevHunk)?;
    assert_eq!(app.tools.diff.active_hunk, Some(0));

    // Toggle Split <-> Unified view mode
    assert_eq!(app.shell.diff_view_mode, wisp_ui::DiffViewMode::Split);
    app.apply_ui_action(UiAction::DiffToggleViewMode)?;
    assert_eq!(app.shell.diff_view_mode, wisp_ui::DiffViewMode::Unified);
    app.apply_ui_action(UiAction::DiffToggleViewMode)?;
    assert_eq!(app.shell.diff_view_mode, wisp_ui::DiffViewMode::Split);

    // Toggle soft word wrap and verify horizontal scrolling in unwrapped mode
    assert!(app.shell.diff_word_wrap);
    let long_left = format!("const payload = \"{}\";\nshort", "alpha_beta_".repeat(30));
    let long_right = format!("const payload = \"{}\";\nshort", "alpha_gamma_".repeat(30));
    app.tools.diff.set_pane_text(DiffPane::Left, long_left);
    app.tools.diff.set_pane_text(DiffPane::Right, long_right);
    app.tools.diff.recompute();

    app.renderer = Some(
        UiRenderer::offscreen(1000.0, 640.0, 1.0, app.shell.theme).map_err(anyhow::Error::msg)?,
    );
    app.redraw()?;
    assert_eq!(app.shell.max_tool_scroll_x(), 0.0);

    app.apply_ui_action(UiAction::DiffToggleWordWrap)?;
    assert!(!app.shell.diff_word_wrap);
    app.redraw()?;
    assert!(
        app.shell.max_tool_scroll_x() > 0.0,
        "unwrapped long diff lines should expose horizontal scroll"
    );
    assert!(app.shell.scroll_horizontal(-80.0));
    assert!(app.shell.tool_scroll_x > 0.0);

    // Re-enabling word wrap resets horizontal scroll back to 0
    app.apply_ui_action(UiAction::DiffToggleWordWrap)?;
    assert!(app.shell.diff_word_wrap);
    assert_eq!(app.shell.tool_scroll_x, 0.0);

    // Format both panes (minified JSON -> pretty JSON) and verify undo
    app.tools
        .diff
        .set_pane_text(DiffPane::Left, r#"{"a":1,"b":2}"#.to_owned());
    app.tools
        .diff
        .set_pane_text(DiffPane::Right, r#"{"a":1,"b":3}"#.to_owned());
    app.tools.diff.recompute();
    app.apply_ui_action(UiAction::DiffFormatBoth)?;
    assert!(app.tools.diff.left_editor.get_content().contains('\n'));
    assert!(app.tools.diff.right_editor.get_content().contains('\n'));

    // Apply hunk left -> right, verify both sides match, then undo right pane
    assert_eq!(app.tools.diff.result.hunks.len(), 1);
    app.apply_ui_action(UiAction::DiffApplyHunk {
        hunk_index: 0,
        to_right: true,
    })?;
    assert_eq!(
        app.tools.diff.left_editor.get_content(),
        app.tools.diff.right_editor.get_content()
    );
    assert!(app.tools.diff.right_editor.undo());
    app.tools.diff.recompute();
    assert_eq!(app.tools.diff.result.hunks.len(), 1);

    // Manual language override & reset to auto
    app.apply_ui_action(UiAction::DiffSelectLanguage("rust"))?;
    assert_eq!(app.tools.diff.effective_language(), "rust");
    app.apply_ui_action(UiAction::DiffSelectLanguage("auto"))?;
    assert_eq!(app.tools.diff.manual_language, None);

    // In-Diff find counts matches and steps across them
    app.apply_ui_action(UiAction::DiffOpenFind)?;
    assert!(app.shell.diff_find_open);
    app.shell.diff_find_insert("\"b\"");
    app.redraw()?;
    assert_eq!(app.shell.diff_find_match_count, 2);
    app.apply_ui_action(UiAction::DiffFindStep(1))?;
    assert_eq!(app.shell.diff_find_match_index, 1);
    app.apply_ui_action(UiAction::DiffCloseFind)?;
    assert!(!app.shell.diff_find_open);
    Ok(())
}

#[test]
fn session_state_restores_tabs_cursor_and_collapsed_blocks_across_restart() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let (reordered_tabs, collapsed_id) = {
        let session = PersistentSession::load(Some(directory.path()))?;
        let mut app = WispApp::new(session, SaveWorker::new(|| {})?, FormatWorker::new(|| {})?);

        app.session
            .model
            .insert("note one line 0\nnote one line 1")?;
        app.apply_ui_action(UiAction::NewBlock)?;
        app.session.model.insert("block 1 line 0\nblock 1 line 1")?;
        app.apply_ui_action(UiAction::ToggleCollapseBlock(0))?;

        // Create two more notes, close one, and reorder the remaining tabs
        app.apply_ui_action(UiAction::NewDocument)?;
        app.session.model.insert("second note\nhello wisp")?;
        app.apply_ui_action(UiAction::NewDocument)?;
        app.session.model.insert("third note")?;
        app.apply_ui_action(UiAction::CloseDocument(2))?;
        app.apply_ui_action(UiAction::ReorderDocument { from: 1, to: 0 })?;

        // Place active cursor at (1, 6) inside the active note ("second note\nhello wisp")
        app.session.model.select_document(1)?;
        app.session.model.move_cursor_to(1, 6)?;

        let collapsed_id = app.session.model.workspace().documents[0].blocks[0]
            .id
            .clone();
        let tabs = app.session.model.open_document_ids().to_vec();
        app.session
            .sync_session_state(app.shell.collapsed_block_ids());
        app.session.save()?;
        (tabs, collapsed_id)
    };

    // Reload in a brand-new session and verify full restoration
    let reloaded = PersistentSession::load(Some(directory.path()))?;
    let app2 = WispApp::new(reloaded, SaveWorker::new(|| {})?, FormatWorker::new(|| {})?);
    assert_eq!(
        app2.session.model.open_document_ids(),
        reordered_tabs.as_slice()
    );
    assert_eq!(app2.session.model.active_cursor_position(), (1, 6));
    assert!(app2.shell.is_block_collapsed(&collapsed_id));
    Ok(())
}

#[test]
fn unpinned_window_stays_visible_on_blur_and_hotkey_refocuses_before_hiding() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let session = PersistentSession::load(Some(directory.path()))?;
    let mut app = WispApp::new(session, SaveWorker::new(|| {})?, FormatWorker::new(|| {})?);

    // Default is unpinned: losing focus (e.g. clicking an app on another monitor)
    // leaves Wisp visible at normal window z-order instead of hiding it.
    assert!(!app.session.config.always_on_top);
    assert!(app.window_visible);
    app.handle_window_focus_change(false);
    assert!(app.window_visible);
    assert!(!app.window_focused);

    // Triggering the toggle hotkey while visible-but-unfocused brings Wisp to front.
    app.toggle_window();
    assert!(app.window_visible);
    assert!(app.window_focused);

    // Triggering the toggle hotkey while visible-and-focused hides Wisp to background.
    app.toggle_window();
    assert!(!app.window_visible);
    assert!(!app.window_focused);

    // Pinned mode also keeps the window visible on blur.
    app.show_window();
    app.apply_ui_action(UiAction::SetAlwaysOnTop(true))?;
    app.handle_window_focus_change(false);
    assert!(app.window_visible);
    assert!(!app.window_focused);
    Ok(())
}

#[test]
fn show_dock_icon_setting_toggles_and_persists() -> Result<()> {
    let directory = tempfile::tempdir()?;
    {
        let session = PersistentSession::load(Some(directory.path()))?;
        let mut app = WispApp::new(session, SaveWorker::new(|| {})?, FormatWorker::new(|| {})?);
        assert!(!app.session.config.show_dock_icon);

        app.apply_ui_action(UiAction::SetShowDockIcon(true))?;
        assert!(app.session.config.show_dock_icon);
        app.session.save()?;
    }

    let reloaded = PersistentSession::load(Some(directory.path()))?;
    assert!(reloaded.config.show_dock_icon);
    Ok(())
}

#[test]
fn app_icon_style_switches_and_persists() -> Result<()> {
    let directory = tempfile::tempdir()?;
    {
        let session = PersistentSession::load(Some(directory.path()))?;
        let mut app = WispApp::new(session, SaveWorker::new(|| {})?, FormatWorker::new(|| {})?);
        assert_eq!(app.session.config.app_icon, "default");

        app.apply_ui_action(UiAction::SetAppIcon(wisp_ui::AppIconStyle::LiquidGlass))?;
        assert_eq!(app.session.config.app_icon, "liquid_glass");
        app.session.save()?;
    }

    let reloaded = PersistentSession::load(Some(directory.path()))?;
    assert_eq!(reloaded.config.app_icon, "liquid_glass");
    Ok(())
}

#[test]
fn diff_tool_supports_inline_cursor_positioning_editing_undo_and_live_recompute() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let session = PersistentSession::load(Some(directory.path()))?;
    let mut app = WispApp::new(session, SaveWorker::new(|| {})?, FormatWorker::new(|| {})?);

    app.apply_ui_action(UiAction::SelectTool(ToolKind::Diff))?;
    app.tools
        .diff
        .set_pane_text(DiffPane::Left, "alpha\nport = 3000\nomega".to_owned());
    app.tools
        .diff
        .set_pane_text(DiffPane::Right, "alpha\nport = 8080\nomega".to_owned());
    app.tools.diff.recompute();
    assert_eq!(app.tools.diff.result.modified_count, 1);

    // Place caret at line 1, col 11 ("port = 8080|") in right pane and replace "8080" with "3000"
    app.apply_ui_action(UiAction::DiffPosition {
        pane: DiffPane::Right,
        line: 1,
        column: 11,
    })?;
    assert_eq!(app.shell.diff_focused_pane, DiffPane::Right);
    assert_eq!(
        app.tools.diff.pane_selection(DiffPane::Right).caret,
        TextPosition {
            line: 1,
            column: 11
        }
    );

    for _ in 0..4 {
        app.handle_key_input(
            &Key::Named(NamedKey::Backspace),
            PhysicalKey::Code(KeyCode::Backspace),
            None,
        )?;
    }
    app.handle_key_input(
        &Key::Character("3000".into()),
        PhysicalKey::Code(KeyCode::Digit3),
        Some("3000"),
    )?;
    assert_eq!(
        app.tools.diff.right_editor.get_content(),
        "alpha\nport = 3000\nomega"
    );
    // Diff recomputes live: both sides are now identical
    assert_eq!(app.tools.diff.result.modified_count, 0);
    assert_eq!(app.tools.diff.result.added_count, 0);
    assert_eq!(app.tools.diff.result.removed_count, 0);

    // Undo reverts the typed "3000" and restores the diff immediately
    app.handle_tools_key(&Key::Character("z".into()), Some(Command::Undo), None)?;
    assert_eq!(
        app.tools.diff.right_editor.get_content(),
        "alpha\nport = \nomega"
    );
    assert_eq!(app.tools.diff.result.modified_count, 1);

    // Arrow navigation updates caret position cleanly
    app.handle_key_input(
        &Key::Named(NamedKey::ArrowUp),
        PhysicalKey::Code(KeyCode::ArrowUp),
        None,
    )?;
    assert_eq!(app.tools.diff.pane_selection(DiffPane::Right).caret.line, 0);
    Ok(())
}

#[test]
fn block_enter_family_creates_splits_and_merges_blocks() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let session = PersistentSession::load(Some(directory.path()))?;
    let mut app = WispApp::new(session, SaveWorker::new(|| {})?, FormatWorker::new(|| {})?);

    // Seed block 0 with manual rust language and two lines, then split at end of line 0.
    app.apply_ui_action(UiAction::SetLanguage("rust"))?;
    app.session.model.insert("fn a() {}\nfn b() {}")?;
    app.session.model.move_cursor_to(0, 9)?;

    app.run_command(Command::SplitBlock)?;
    {
        let doc = app.session.model.workspace().current_document().unwrap();
        assert_eq!(doc.blocks.len(), 2);
        assert_eq!(doc.current_block_index, 1);
        assert_eq!(doc.blocks[0].content, "fn a() {}");
        assert_eq!(doc.blocks[0].language, "rust");
        assert_eq!(doc.blocks[1].language, "rust");
        assert_eq!(app.session.model.editor()?.get_content(), "fn b() {}");
        assert_eq!(app.session.model.active_cursor_position(), (0, 0));
    }

    // NewBlockBefore inserts before block 1 (so at index 1, shifting "fn b() {}" to index 2).
    app.run_command(Command::NewBlockBefore)?;
    app.session.model.insert("middle")?;
    assert_eq!(
        app.session
            .model
            .workspace()
            .current_document()
            .unwrap()
            .current_block_index,
        1
    );

    // NewBlockAfter inserts after block 1 (index 2).
    app.run_command(Command::NewBlockAfter)?;
    app.session.model.insert("after-middle")?;
    assert_eq!(
        app.session
            .model
            .workspace()
            .current_document()
            .unwrap()
            .current_block_index,
        2
    );

    // NewBlockAtStart inserts at index 0; NewBlockAtEnd appends at the end.
    app.run_command(Command::NewBlockAtStart)?;
    app.session.model.insert("first")?;
    app.run_command(Command::NewBlockAtEnd)?;
    app.session.model.insert("last")?;
    {
        let doc = app.session.model.workspace().current_document().unwrap();
        assert_eq!(doc.blocks.len(), 6);
        assert_eq!(app.session.model.block_text(0)?.as_deref(), Some("first"));
        assert_eq!(
            app.session.model.block_text(1)?.as_deref(),
            Some("fn a() {}")
        );
        assert_eq!(app.session.model.block_text(2)?.as_deref(), Some("middle"));
        assert_eq!(
            app.session.model.block_text(3)?.as_deref(),
            Some("after-middle")
        );
        assert_eq!(
            app.session.model.block_text(4)?.as_deref(),
            Some("fn b() {}")
        );
        assert_eq!(app.session.model.block_text(5)?.as_deref(), Some("last"));
    }

    // MergeBlockWithPrevious merges "last" into "fn b() {}" and places cursor at join point.
    app.run_command(Command::MergeBlockWithPrevious)?;
    {
        let doc = app.session.model.workspace().current_document().unwrap();
        assert_eq!(doc.blocks.len(), 5);
        assert_eq!(doc.current_block_index, 4);
        assert_eq!(app.session.model.editor()?.get_content(), "fn b() {}\nlast");
        assert_eq!(app.session.model.active_cursor_position(), (1, 0));
    }

    // ToggleBlockCollapse and OpenLanguageMenu commands work directly on the active block.
    let active_id = app
        .session
        .model
        .workspace()
        .current_document()
        .unwrap()
        .current_block()
        .unwrap()
        .id
        .clone();
    app.run_command(Command::ToggleBlockCollapse)?;
    assert!(app.shell.is_block_collapsed(&active_id));
    app.run_command(Command::ToggleBlockCollapse)?;
    assert!(!app.shell.is_block_collapsed(&active_id));

    app.run_command(Command::OpenLanguageMenu)?;
    assert!(app.shell.language_menu_is_open());
    Ok(())
}

#[test]
fn two_stage_block_jump_and_select_all_whole_note_flow() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let session = PersistentSession::load(Some(directory.path()))?;
    let mut app = WispApp::new(session, SaveWorker::new(|| {})?, FormatWorker::new(|| {})?);

    app.session.model.insert("alpha\nbeta")?;
    app.run_command(Command::NewBlockAfter)?;
    app.session.model.insert("gamma\ndelta")?;

    // Collapse block 0, then two-stage Cmd/Ctrl+Up from block 1's end:
    // 1st jump moves to block 1 start; 2nd jump crosses to block 0 and auto-expands it.
    let block0_id = app
        .session
        .model
        .workspace()
        .current_document()
        .unwrap()
        .blocks[0]
        .id
        .clone();
    app.apply_ui_action(UiAction::ToggleCollapseBlock(0))?;
    assert!(app.shell.is_block_collapsed(&block0_id));

    let primary = if cfg!(target_os = "macos") {
        ModifiersState::SUPER
    } else {
        ModifiersState::CONTROL
    };
    app.modifiers = primary;
    app.handle_key_input(
        &Key::Named(NamedKey::ArrowUp),
        PhysicalKey::Code(KeyCode::ArrowUp),
        None,
    )?;
    assert_eq!(
        app.session
            .model
            .workspace()
            .current_document()
            .unwrap()
            .current_block_index,
        1
    );
    assert_eq!(app.session.model.active_cursor_position(), (0, 0));

    app.handle_key_input(
        &Key::Named(NamedKey::ArrowUp),
        PhysicalKey::Code(KeyCode::ArrowUp),
        None,
    )?;
    assert_eq!(
        app.session
            .model
            .workspace()
            .current_document()
            .unwrap()
            .current_block_index,
        0
    );
    assert!(!app.shell.is_block_collapsed(&block0_id));

    // Two-stage Cmd/Ctrl+Down returns to block 0 end, then crosses to block 1 end.
    app.handle_key_input(
        &Key::Named(NamedKey::ArrowDown),
        PhysicalKey::Code(KeyCode::ArrowDown),
        None,
    )?;
    assert_eq!(
        app.session
            .model
            .workspace()
            .current_document()
            .unwrap()
            .current_block_index,
        0
    );
    app.handle_key_input(
        &Key::Named(NamedKey::ArrowDown),
        PhysicalKey::Code(KeyCode::ArrowDown),
        None,
    )?;
    assert_eq!(
        app.session
            .model
            .workspace()
            .current_document()
            .unwrap()
            .current_block_index,
        1
    );
    app.modifiers = ModifiersState::empty();

    // Two-stage Cmd/Ctrl+A: 1st selects only active block; 2nd selects whole note.
    app.run_command(Command::SelectAll)?;
    assert!(!app.shell.all_blocks_selected);
    assert_eq!(
        app.session.model.selected_text()?.as_deref(),
        Some("gamma\ndelta")
    );

    app.run_command(Command::SelectAll)?;
    assert!(app.shell.all_blocks_selected);
    assert_eq!(
        app.session.model.all_blocks_text()?,
        "alpha\nbeta\n\ngamma\ndelta"
    );

    // Escape cancels whole-note selection without deleting content.
    app.handle_key_input(
        &Key::Named(NamedKey::Escape),
        PhysicalKey::Code(KeyCode::Escape),
        None,
    )?;
    assert!(!app.shell.all_blocks_selected);
    assert_eq!(app.session.model.active_document_block_count(), 2);

    // Backspace while whole-note selected clears the note down to one empty block.
    app.run_command(Command::SelectAll)?;
    app.run_command(Command::SelectAll)?;
    assert!(app.shell.all_blocks_selected);
    app.handle_key_input(
        &Key::Named(NamedKey::Backspace),
        PhysicalKey::Code(KeyCode::Backspace),
        None,
    )?;
    assert!(!app.shell.all_blocks_selected);
    assert_eq!(app.session.model.active_document_block_count(), 1);
    assert_eq!(app.session.model.editor()?.get_content(), "");
    Ok(())
}

#[test]
fn text_workbench_tool_chains_cleaning_filtering_case_sorting_and_apply_back() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let session = PersistentSession::load(Some(directory.path()))?;
    let mut app = WispApp::new(session, SaveWorker::new(|| {})?, FormatWorker::new(|| {})?);

    app.apply_ui_action(UiAction::SelectTool(ToolKind::Text))?;
    assert_eq!(app.shell.sidebar_view, SidebarView::Tools);
    assert_eq!(app.shell.active_tool, ToolKind::Text);

    app.tools.text.set_input_text(
        "  \x1b[32muser_item10\x1b[0m \n\nuser_item2\nuser_item2\n  skip_me  ".to_owned(),
    );
    app.apply_ui_action(UiAction::TextTool(wisp_ui::TextToolAction::ToggleStripAnsi))?;
    app.apply_ui_action(UiAction::TextTool(wisp_ui::TextToolAction::ToggleTrim))?;
    app.apply_ui_action(UiAction::TextTool(
        wisp_ui::TextToolAction::ToggleRemoveEmpty,
    ))?;
    app.apply_ui_action(UiAction::TextTool(wisp_ui::TextToolAction::SetFilterMode(
        wisp_ui::TextFilterKind::Include,
    )))?;
    app.tools.text.insert_ime("user".to_owned());
    app.apply_ui_action(UiAction::TextTool(wisp_ui::TextToolAction::Focus(
        wisp_ui::TextToolFocus::Find,
    )))?;
    app.tools.text.insert_ime("user".to_owned());
    app.apply_ui_action(UiAction::TextTool(wisp_ui::TextToolAction::Focus(
        wisp_ui::TextToolFocus::Replace,
    )))?;
    app.tools.text.insert_ime("order".to_owned());
    app.apply_ui_action(UiAction::TextTool(wisp_ui::TextToolAction::SetCase(
        wisp_ui::TextCaseKind::Camel,
    )))?;
    app.apply_ui_action(UiAction::TextTool(wisp_ui::TextToolAction::SetDedupe(
        wisp_ui::TextDedupeKind::Unique,
    )))?;
    app.apply_ui_action(UiAction::TextTool(wisp_ui::TextToolAction::SetSort(
        wisp_ui::TextSortKind::Natural,
    )))?;
    app.apply_ui_action(UiAction::TextTool(
        wisp_ui::TextToolAction::ToggleLineNumbers,
    ))?;

    assert_eq!(
        app.tools.text.result.output,
        "1. orderItem2\n2. orderItem10"
    );
    assert_eq!(app.tools.text.result.removed_duplicates, 1);
    assert_eq!(app.tools.text.result.filtered_out_lines, 1);
    assert_eq!(app.tools.text.result.replace_count, 3);

    // Apply output back to input resets options and inline inputs for the next round.
    app.apply_ui_action(UiAction::TextTool(
        wisp_ui::TextToolAction::ApplyOutputToInput,
    ))?;
    assert_eq!(
        app.tools.text.input_editor.get_content(),
        "1. orderItem2\n2. orderItem10"
    );
    assert!(!app.tools.text.options.is_active());
    assert!(app.tools.text.filter_input.text.is_empty());
    assert!(app.tools.text.find_input.text.is_empty());
    Ok(())
}

#[test]
fn codec_and_hash_tool_encodes_decodes_swaps_and_computes_digests() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let session = PersistentSession::load(Some(directory.path()))?;
    let mut app = WispApp::new(session, SaveWorker::new(|| {})?, FormatWorker::new(|| {})?);

    app.apply_ui_action(UiAction::SelectTool(ToolKind::Codec))?;
    assert_eq!(app.shell.active_tool, ToolKind::Codec);

    // Base64 encode then swap -> decode back to original
    app.tools.codec.set_input_text("你好 Wisp!".to_owned());
    assert_eq!(app.tools.codec.result.output, "5L2g5aW9IFdpc3Ah");

    app.apply_ui_action(UiAction::CodecTool(wisp_ui::CodecToolAction::Swap))?;
    assert_eq!(app.tools.codec.result.output, "你好 Wisp!");

    // Switch to Hash mode and verify MD5 / SHA-256 on "abc"
    app.tools.codec.set_input_text("abc".to_owned());
    app.apply_ui_action(UiAction::CodecTool(wisp_ui::CodecToolAction::SelectKind(
        wisp_ui::CodecToolKind::Hash,
    )))?;
    let hashes = app.tools.codec.result.hashes.as_ref().expect("hashes");
    assert_eq!(hashes.md5, "900150983cd24fb0d6963f7d28e17f72");
    assert_eq!(
        hashes.sha256,
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    Ok(())
}

#[test]
fn backspace_and_delete_remove_empty_blocks_without_deleting_nonempty_or_last_block() -> Result<()>
{
    let directory = tempfile::tempdir()?;
    let session = PersistentSession::load(Some(directory.path()))?;
    let mut app = WispApp::new(session, SaveWorker::new(|| {})?, FormatWorker::new(|| {})?);

    // Block 0: "ccc", Block 1: empty, Block 2: empty
    app.session.model.insert("ccc")?;
    app.apply_ui_action(UiAction::NewBlock)?;
    app.apply_ui_action(UiAction::NewBlock)?;
    assert_eq!(app.session.model.active_document_block_count(), 3);
    assert_eq!(
        app.session
            .model
            .workspace()
            .current_document()
            .map(|doc| doc.current_block_index),
        Some(2)
    );

    // Backspace in empty block 2 removes it and lands at block 1.
    app.handle_key_input(
        &Key::Named(NamedKey::Backspace),
        PhysicalKey::Code(KeyCode::Backspace),
        None,
    )?;
    assert_eq!(app.session.model.active_document_block_count(), 2);
    assert_eq!(
        app.session
            .model
            .workspace()
            .current_document()
            .map(|doc| doc.current_block_index),
        Some(1)
    );

    // Backspace in empty block 1 removes it and lands at the end of block 0 ("ccc").
    app.handle_key_input(
        &Key::Named(NamedKey::Backspace),
        PhysicalKey::Code(KeyCode::Backspace),
        None,
    )?;
    assert_eq!(app.session.model.active_document_block_count(), 1);
    assert_eq!(
        app.session
            .model
            .workspace()
            .current_document()
            .map(|doc| doc.current_block_index),
        Some(0)
    );
    assert_eq!(app.session.model.editor()?.selection.end, (0, 3));

    // Non-empty block at cursor (0, 0) must NOT be deleted on Backspace.
    app.apply_ui_action(UiAction::NewBlock)?;
    app.session.model.insert("next")?;
    app.session.model.move_doc_start(false)?;
    app.handle_key_input(
        &Key::Named(NamedKey::Backspace),
        PhysicalKey::Code(KeyCode::Backspace),
        None,
    )?;
    assert_eq!(app.session.model.active_document_block_count(), 2);
    assert_eq!(app.session.model.editor()?.get_content(), "next");

    // Empty first block removed via Delete focuses the following block at (0, 0).
    app.session.model.select_block(0)?;
    app.session.model.select_all()?;
    app.session.model.backspace()?;
    assert_eq!(app.session.model.editor()?.get_content(), "");
    app.handle_key_input(
        &Key::Named(NamedKey::Delete),
        PhysicalKey::Code(KeyCode::Delete),
        None,
    )?;
    assert_eq!(app.session.model.active_document_block_count(), 1);
    assert_eq!(app.session.model.editor()?.get_content(), "next");
    assert_eq!(app.session.model.editor()?.selection.end, (0, 0));

    // The last remaining empty block stays intact on Backspace.
    app.session.model.select_all()?;
    app.session.model.backspace()?;
    app.handle_key_input(
        &Key::Named(NamedKey::Backspace),
        PhysicalKey::Code(KeyCode::Backspace),
        None,
    )?;
    assert_eq!(app.session.model.active_document_block_count(), 1);
    assert_eq!(app.session.model.editor()?.get_content(), "");
    Ok(())
}

#[test]
fn keyboard_zooms_entire_interface_while_wheel_and_pinch_zoom_editor_only() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let session = PersistentSession::load(Some(directory.path()))?;
    let mut app = WispApp::new(session, SaveWorker::new(|| {})?, FormatWorker::new(|| {})?);

    assert_eq!(app.session.config.ui_font_size, 14);
    assert_eq!(app.session.config.font_size, 14);

    // 1. Cmd/Ctrl +/-/0 zooms both UI and editor together (including from Tools view).
    app.run_command(Command::ZoomIn)?;
    assert_eq!(app.session.config.ui_font_size, 15);
    assert_eq!(app.session.config.font_size, 15);

    app.apply_ui_action(UiAction::SelectTool(ToolKind::Text))?;
    app.modifiers = if cfg!(target_os = "macos") {
        ModifiersState::SUPER
    } else {
        ModifiersState::CONTROL
    };
    app.handle_key_input(
        &Key::Character("+".into()),
        PhysicalKey::Code(KeyCode::Equal),
        None,
    )?;
    assert_eq!(app.session.config.ui_font_size, 16);
    assert_eq!(app.session.config.font_size, 16);

    app.run_command(Command::ZoomOut)?;
    assert_eq!(app.session.config.ui_font_size, 15);
    assert_eq!(app.session.config.font_size, 15);

    app.run_command(Command::ZoomReset)?;
    assert_eq!(app.session.config.ui_font_size, 14);
    assert_eq!(app.session.config.font_size, 14);

    // 2. Cmd/Ctrl + wheel zooms editor font size only (both discrete and trackpad pixel deltas).
    app.apply_ui_action(UiAction::ShowNotes)?;
    assert!(app.handle_wheel_zoom(MouseScrollDelta::LineDelta(0.0, 1.0), 2.0));
    assert_eq!(app.session.config.font_size, 15);
    assert_eq!(app.session.config.ui_font_size, 14);

    // Sub-threshold pixel delta accumulates until crossing WHEEL_ZOOM_STEP (28 logical px).
    assert!(!app.handle_wheel_zoom(
        MouseScrollDelta::PixelDelta(winit::dpi::PhysicalPosition::new(0.0, 30.0)),
        2.0
    ));
    assert_eq!(app.session.config.font_size, 15);
    assert!(app.handle_wheel_zoom(
        MouseScrollDelta::PixelDelta(winit::dpi::PhysicalPosition::new(0.0, 30.0)),
        2.0
    ));
    assert_eq!(app.session.config.font_size, 16);
    assert_eq!(app.session.config.ui_font_size, 14);

    // 3. Trackpad pinch gesture zooms editor font size only.
    assert!(!app.handle_pinch_zoom(0.05, TouchPhase::Started));
    assert_eq!(app.session.config.font_size, 16);
    assert!(app.handle_pinch_zoom(0.05, TouchPhase::Moved));
    assert_eq!(app.session.config.font_size, 17);
    assert_eq!(app.session.config.ui_font_size, 14);

    assert!(app.handle_pinch_zoom(-0.10, TouchPhase::Moved));
    assert_eq!(app.session.config.font_size, 16);
    assert_eq!(app.session.config.ui_font_size, 14);
    assert!(!app.handle_pinch_zoom(0.0, TouchPhase::Ended));

    // 4. Wheel and pinch zoom also work inside Tools (e.g., Text Diff), and remain blocked
    //    when settings modal is open.
    app.apply_ui_action(UiAction::SelectTool(ToolKind::Diff))?;
    assert_eq!(app.shell.sidebar_view, SidebarView::Tools);
    assert_eq!(app.shell.active_tool, ToolKind::Diff);

    app.modifiers = if cfg!(target_os = "macos") {
        ModifiersState::SUPER
    } else {
        ModifiersState::CONTROL
    };
    assert!(app.handle_mouse_wheel_event(MouseScrollDelta::LineDelta(0.0, 1.0), 2.0)?);
    assert_eq!(app.session.config.font_size, 17);
    assert_eq!(app.session.config.ui_font_size, 14);

    assert!(app.handle_pinch_gesture_event(0.10, TouchPhase::Moved));
    assert_eq!(app.session.config.font_size, 18);
    assert_eq!(app.session.config.ui_font_size, 14);

    // Without Cmd/Ctrl modifier, mouse wheel does not zoom font size.
    app.modifiers = ModifiersState::empty();
    let _ = app.handle_mouse_wheel_event(MouseScrollDelta::LineDelta(0.0, 1.0), 2.0)?;
    assert_eq!(app.session.config.font_size, 18);

    // Settings overlay blocks wheel & pinch zoom.
    app.apply_ui_action(UiAction::ToggleSettingsMenu)?;
    app.modifiers = if cfg!(target_os = "macos") {
        ModifiersState::SUPER
    } else {
        ModifiersState::CONTROL
    };
    assert!(!app.handle_mouse_wheel_event(MouseScrollDelta::LineDelta(0.0, 1.0), 2.0)?);
    assert!(!app.handle_pinch_gesture_event(0.10, TouchPhase::Moved));
    assert_eq!(app.session.config.font_size, 18);
    Ok(())
}

#[test]
fn new_developer_tools_time_jwt_url_and_regex_work_end_to_end() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let session = PersistentSession::load(Some(directory.path()))?;
    let mut app = WispApp::new(session, SaveWorker::new(|| {})?, FormatWorker::new(|| {})?);

    // 1. Time & Cron tool
    app.apply_ui_action(UiAction::SelectTool(ToolKind::Time))?;
    assert_eq!(app.shell.active_tool, ToolKind::Time);
    app.tools.time.set_input_text("1700000000".to_owned());
    assert!(app.tools.time.result.error.is_none());
    assert!(app.tools.time.result.output.contains("Unix 秒"));

    app.apply_ui_action(UiAction::TimeTool(wisp_ui::TimeToolAction::FillCronPreset(
        1,
    )))?;
    assert_eq!(app.tools.time.mode, wisp_tools::time::TimeMode::Cron);
    assert!(app.tools.time.result.output.contains("0 9 * * 1-5"));
    assert!(app.tools.time.result.summary.contains("未来 10 次触发"));

    // 2. JWT Inspector tool
    app.apply_ui_action(UiAction::SelectTool(ToolKind::Jwt))?;
    app.apply_ui_action(UiAction::JwtTool(wisp_ui::JwtToolAction::FillSample))?;
    assert!(app.tools.jwt.result.error.is_none());
    assert!(app
        .tools
        .jwt
        .result
        .payload_json
        .as_deref()
        .unwrap_or("")
        .contains("user_1024"));

    // 3. URL Inspector & Builder tool
    app.apply_ui_action(UiAction::SelectTool(ToolKind::Url))?;
    app.apply_ui_action(UiAction::UrlTool(wisp_ui::UrlToolAction::FillSample))?;
    assert!(app.tools.url.result.output.contains("Wisp 工具箱"));
    app.apply_ui_action(UiAction::UrlTool(wisp_ui::UrlToolAction::ToggleJsonOutput))?;
    assert!(app.tools.url.result.output.contains("\"tag\": ["));

    app.apply_ui_action(UiAction::UrlTool(wisp_ui::UrlToolAction::SetMode(
        wisp_ui::UrlToolMode::Build,
    )))?;
    app.apply_ui_action(UiAction::UrlTool(wisp_ui::UrlToolAction::FillSample))?;
    assert!(app
        .tools
        .url
        .result
        .output
        .starts_with("https://api.example.com/v2/search?"));

    // 4. Regex Tester tool (Match + Replace + Tab focus cycling)
    app.apply_ui_action(UiAction::SelectTool(ToolKind::Regex))?;
    app.apply_ui_action(UiAction::RegexTool(wisp_ui::RegexToolAction::FillSample))?;
    assert_eq!(app.tools.regex.result.match_count, 3);
    assert_eq!(app.tools.regex.highlight_views.len(), 3);

    app.apply_ui_action(UiAction::RegexTool(wisp_ui::RegexToolAction::SetMode(
        wisp_ui::RegexToolMode::Replace,
    )))?;
    app.tools.regex.replacement.set("[$level] $mod".to_owned());
    app.tools.regex.recompute();
    assert!(app.tools.regex.result.output.contains("[ERROR] db"));

    // Verify Tab cycles focus Pattern -> Replacement -> Input -> Pattern
    app.apply_ui_action(UiAction::RegexTool(wisp_ui::RegexToolAction::Focus(
        wisp_ui::RegexToolFocus::Pattern,
    )))?;
    // Verify cursor editing inside inline pattern input (ArrowLeft + insert)
    app.tools.regex.pattern.set("ab".to_owned());
    app.handle_key_input(
        &Key::Named(NamedKey::ArrowLeft),
        PhysicalKey::Code(KeyCode::ArrowLeft),
        None,
    )?;
    app.handle_key_input(
        &Key::Character("X".into()),
        PhysicalKey::Code(KeyCode::KeyX),
        Some("X"),
    )?;
    assert_eq!(app.tools.regex.pattern.text, "aXb");
    assert_eq!(app.tools.regex.pattern.cursor, 2);

    app.handle_key_input(
        &Key::Named(NamedKey::Tab),
        PhysicalKey::Code(KeyCode::Tab),
        None,
    )?;
    assert_eq!(app.tools.regex.focus, wisp_ui::RegexToolFocus::Replacement);
    app.handle_key_input(
        &Key::Named(NamedKey::Tab),
        PhysicalKey::Code(KeyCode::Tab),
        None,
    )?;
    assert_eq!(app.tools.regex.focus, wisp_ui::RegexToolFocus::Input);
    app.handle_key_input(
        &Key::Named(NamedKey::Tab),
        PhysicalKey::Code(KeyCode::Tab),
        None,
    )?;
    assert_eq!(app.tools.regex.focus, wisp_ui::RegexToolFocus::Pattern);
    Ok(())
}

#[test]
fn toggle_comment_multiline_indent_and_selection_wrap_work_end_to_end() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let session = PersistentSession::load(Some(directory.path()))?;
    let mut app = WispApp::new(session, SaveWorker::new(|| {})?, FormatWorker::new(|| {})?);
    let primary = if cfg!(target_os = "macos") {
        ModifiersState::SUPER
    } else {
        ModifiersState::CONTROL
    };

    // 1. Toggle comment adapts to the active block's language (Rust, SQL, Python, Math, HTML).
    app.session.model.set_language("rust")?;
    app.session.model.insert("let a = 1;\nlet b = 2;")?;
    app.session.model.select_all()?;
    app.modifiers = primary;
    app.handle_key_input(
        &Key::Character("/".into()),
        PhysicalKey::Code(KeyCode::Slash),
        Some("/"),
    )?;
    assert_eq!(
        app.session.model.editor()?.get_content(),
        "// let a = 1;\n// let b = 2;"
    );

    // Toggling again uncomments cleanly.
    app.handle_key_input(
        &Key::Character("/".into()),
        PhysicalKey::Code(KeyCode::Slash),
        Some("/"),
    )?;
    assert_eq!(
        app.session.model.editor()?.get_content(),
        "let a = 1;\nlet b = 2;"
    );

    // SQL uses `-- `, Math uses `# `, HTML uses `<!-- ... -->`.
    app.session.model.set_language("sql")?;
    app.handle_key_input(
        &Key::Character("/".into()),
        PhysicalKey::Code(KeyCode::Slash),
        Some("/"),
    )?;
    assert_eq!(
        app.session.model.editor()?.get_content(),
        "-- let a = 1;\n-- let b = 2;"
    );
    app.handle_key_input(
        &Key::Character("/".into()),
        PhysicalKey::Code(KeyCode::Slash),
        Some("/"),
    )?;

    app.session.model.set_language("math")?;
    app.handle_key_input(
        &Key::Character("/".into()),
        PhysicalKey::Code(KeyCode::Slash),
        Some("/"),
    )?;
    assert_eq!(
        app.session.model.editor()?.get_content(),
        "# let a = 1;\n# let b = 2;"
    );
    app.handle_key_input(
        &Key::Character("/".into()),
        PhysicalKey::Code(KeyCode::Slash),
        Some("/"),
    )?;

    app.session.model.set_language("html")?;
    app.handle_key_input(
        &Key::Character("/".into()),
        PhysicalKey::Code(KeyCode::Slash),
        Some("/"),
    )?;
    assert_eq!(
        app.session.model.editor()?.get_content(),
        "<!-- let a = 1;\nlet b = 2; -->"
    );
    app.handle_key_input(
        &Key::Character("/".into()),
        PhysicalKey::Code(KeyCode::Slash),
        Some("/"),
    )?;
    assert_eq!(
        app.session.model.editor()?.get_content(),
        "let a = 1;\nlet b = 2;"
    );

    // 2. Multi-line Tab / Shift+Tab and Cmd+] / Cmd+[ indent & outdent.
    app.session.config.indent_spaces = 2;
    app.modifiers = ModifiersState::empty();
    app.handle_key_input(
        &Key::Named(NamedKey::Tab),
        PhysicalKey::Code(KeyCode::Tab),
        None,
    )?;
    assert_eq!(
        app.session.model.editor()?.get_content(),
        "  let a = 1;\n  let b = 2;"
    );
    app.modifiers = ModifiersState::SHIFT;
    app.handle_key_input(
        &Key::Named(NamedKey::Tab),
        PhysicalKey::Code(KeyCode::Tab),
        None,
    )?;
    assert_eq!(
        app.session.model.editor()?.get_content(),
        "let a = 1;\nlet b = 2;"
    );

    app.modifiers = primary;
    app.handle_key_input(
        &Key::Character("]".into()),
        PhysicalKey::Code(KeyCode::BracketRight),
        Some("]"),
    )?;
    assert_eq!(
        app.session.model.editor()?.get_content(),
        "  let a = 1;\n  let b = 2;"
    );
    app.handle_key_input(
        &Key::Character("[".into()),
        PhysicalKey::Code(KeyCode::BracketLeft),
        Some("["),
    )?;
    assert_eq!(
        app.session.model.editor()?.get_content(),
        "let a = 1;\nlet b = 2;"
    );

    // 3. Selection wrapping keeps selected text inside delimiters across both notes and tools.
    app.session.model.select_all()?;
    app.modifiers = ModifiersState::empty();
    app.handle_key_input(
        &Key::Character("(".into()),
        PhysicalKey::Code(KeyCode::Digit9),
        Some("("),
    )?;
    assert_eq!(
        app.session.model.editor()?.get_content(),
        "(let a = 1;\nlet b = 2;)"
    );

    // Same multi-line indent + selection wrap consistency in Tools workspace.
    app.apply_ui_action(UiAction::SelectTool(ToolKind::Text))?;
    app.tools.text.set_input_text("one\ntwo".to_owned());
    app.modifiers = primary;
    app.handle_key_input(
        &Key::Character("a".into()),
        PhysicalKey::Code(KeyCode::KeyA),
        Some("a"),
    )?;
    app.modifiers = ModifiersState::empty();
    app.handle_key_input(
        &Key::Named(NamedKey::Tab),
        PhysicalKey::Code(KeyCode::Tab),
        None,
    )?;
    assert_eq!(app.tools.text.input_editor.get_content(), "  one\n  two");
    app.modifiers = ModifiersState::SHIFT;
    app.handle_key_input(
        &Key::Named(NamedKey::Tab),
        PhysicalKey::Code(KeyCode::Tab),
        None,
    )?;
    assert_eq!(app.tools.text.input_editor.get_content(), "one\ntwo");
    app.modifiers = ModifiersState::empty();
    app.handle_key_input(
        &Key::Character("\"".into()),
        PhysicalKey::Code(KeyCode::Quote),
        Some("\""),
    )?;
    assert_eq!(app.tools.text.input_editor.get_content(), "\"one\ntwo\"");

    Ok(())
}

#[test]
fn structured_todo_block_end_to_end_workflow() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut app = offscreen_app(dir.path())?;

    // 1. Append a structured todo block and verify its top add input is focused automatically.
    app.apply_ui_action(UiAction::NewTodoBlock)?;
    assert!(app.shell.todo_input_is_active());
    let todo_block_index = app
        .session
        .model
        .workspace()
        .current_document()
        .expect("active doc")
        .current_block_index;

    // 2. Add two items via IME commit + Enter (input stays focused and clears after each Enter).
    app.handle_ime_commit("修复主题交互".to_owned())?;
    app.handle_key_input(
        &Key::Named(NamedKey::Enter),
        PhysicalKey::Code(KeyCode::Enter),
        None,
    )?;
    assert!(app.shell.todo_input_is_active());
    assert_eq!(
        app.shell
            .todo_input_state()
            .expect("input still focused")
            .text,
        ""
    );

    app.handle_ime_commit("检查设置分类".to_owned())?;
    app.handle_key_input(
        &Key::Named(NamedKey::Enter),
        PhysicalKey::Code(KeyCode::Enter),
        None,
    )?;

    let doc_index = app.session.model.workspace().current_document_index;
    let list = app
        .session
        .model
        .todo_list_for_block(doc_index, todo_block_index)
        .expect("todo list");
    assert_eq!(list.items.len(), 2);

    // 3. Toggle the newest item done and verify it sinks to the bottom of Today's bucket.
    let newest_idx = list
        .items
        .iter()
        .position(|item| item.text == "检查设置分类")
        .expect("newest item");
    app.apply_ui_action(UiAction::Todo(wisp_ui::TodoAction::ToggleItem {
        block_index: todo_block_index,
        item_index: newest_idx,
    }))?;
    let view = AppView::new(&app.session.model, 4)?
        .todo_block_view(doc_index, todo_block_index)
        .expect("todo view");
    assert_eq!(view.items.len(), 2);
    assert!(!view.items[0].done);
    assert_eq!(view.items[0].text, "修复主题交互");
    assert!(view.items[1].done);
    assert_eq!(view.items[1].text, "检查设置分类");

    // 4. Inline edit the open item and commit via Enter.
    let open_idx = view.items[0].item_index;
    app.apply_ui_action(UiAction::Todo(wisp_ui::TodoAction::StartEditItem {
        block_index: todo_block_index,
        item_index: open_idx,
    }))?;
    // Active edit field must remain hittable so clicking inside it keeps edit mode open.
    assert!(
        painted_action_count(
            &mut app,
            UiAction::Todo(wisp_ui::TodoAction::StartEditItem {
                block_index: todo_block_index,
                item_index: open_idx,
            }),
        )? > 0
    );
    app.handle_ime_commit("（已验证）".to_owned())?;
    // Clicking the same active edit field again preserves unsaved draft text.
    app.apply_ui_action(UiAction::Todo(wisp_ui::TodoAction::StartEditItem {
        block_index: todo_block_index,
        item_index: open_idx,
    }))?;
    assert!(app.shell.todo_input_is_active());
    // Move cursor to start, step right 2 chars, delete 1 char, insert replacement in the middle.
    app.handle_key_input(
        &Key::Named(NamedKey::Home),
        PhysicalKey::Code(KeyCode::Home),
        None,
    )?;
    for _ in 0..2 {
        app.handle_key_input(
            &Key::Named(NamedKey::ArrowRight),
            PhysicalKey::Code(KeyCode::ArrowRight),
            None,
        )?;
    }
    app.handle_key_input(
        &Key::Named(NamedKey::Delete),
        PhysicalKey::Code(KeyCode::Delete),
        None,
    )?;
    app.handle_ime_commit("待".to_owned())?;
    assert_eq!(
        app.shell.todo_input_state().expect("editing").text,
        "修复待题交互（已验证）"
    );
    app.handle_key_input(
        &Key::Named(NamedKey::Backspace),
        PhysicalKey::Code(KeyCode::Backspace),
        None,
    )?;
    app.handle_ime_commit("主".to_owned())?;
    app.handle_key_input(
        &Key::Named(NamedKey::Enter),
        PhysicalKey::Code(KeyCode::Enter),
        None,
    )?;
    let list = app
        .session
        .model
        .todo_list_for_block(doc_index, todo_block_index)
        .expect("todo list");
    assert_eq!(list.items[open_idx].text, "修复主题交互（已验证）");

    // 5. Workspace search matches task text and never matches serialized JSON keys.
    app.session.model.refresh_search("已验证")?;
    assert_eq!(app.session.model.search_results().len(), 1);
    app.session.model.refresh_search("created_at")?;
    assert!(app.session.model.search_results().is_empty());

    // 6. Paint a frame and verify todo controls and the "+ 待办块" shortcut are hittable.
    assert!(
        painted_action_count(
            &mut app,
            UiAction::Todo(wisp_ui::TodoAction::FocusInput {
                block_index: todo_block_index,
            }),
        )? > 0
    );
    assert!(
        painted_action_count(
            &mut app,
            UiAction::Todo(wisp_ui::TodoAction::RequestClearCompleted {
                block_index: todo_block_index,
            }),
        )? > 0
    );
    assert!(painted_action_count(&mut app, UiAction::NewTodoBlock)? > 0);

    // 7. Clear completed requires inline confirmation before removing done items.
    click_painted_action(
        &mut app,
        UiAction::Todo(wisp_ui::TodoAction::RequestClearCompleted {
            block_index: todo_block_index,
        }),
    )?;
    assert_eq!(
        app.session
            .model
            .todo_list_for_block(doc_index, todo_block_index)
            .expect("todo list")
            .items
            .len(),
        2
    );
    click_painted_action(
        &mut app,
        UiAction::Todo(wisp_ui::TodoAction::ConfirmClearCompleted {
            block_index: todo_block_index,
        }),
    )?;
    let list = app
        .session
        .model
        .todo_list_for_block(doc_index, todo_block_index)
        .expect("todo list");
    assert_eq!(list.items.len(), 1);
    assert!(!list.items[0].done);

    // 8. Typing while the todo block is active but blurred auto-focuses the top add field
    //    instead of corrupting the backing JSON payload.
    app.shell.todo_input_cancel();
    assert!(!app.shell.todo_input_is_active());
    app.handle_key_input(
        &Key::Character("x".into()),
        PhysicalKey::Code(KeyCode::KeyX),
        Some("x"),
    )?;
    assert!(app.shell.todo_input_is_active());
    assert_eq!(
        app.shell.todo_input_state().expect("auto focused").text,
        "x"
    );
    app.shell.todo_input_cancel();

    // 9. Switching away from todo (including to Auto) migrates content to clean Markdown.
    app.apply_ui_action(UiAction::SetLanguage("auto"))?;
    let migrated = app.session.model.editor()?.get_content();
    assert!(migrated.contains("- [ ] 修复主题交互（已验证）"));
    assert!(!migrated.contains("\"version\""));

    Ok(())
}

#[test]
fn sidebar_and_tab_bar_reorder_independently_and_persist() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let (expected_sidebar_ids, expected_tab_ids) = {
        let session = PersistentSession::load(Some(directory.path()))?;
        let mut app = WispApp::new(session, SaveWorker::new(|| {})?, FormatWorker::new(|| {})?);
        app.renderer = Some(
            UiRenderer::offscreen(1100.0, 740.0, 1.0, ThemeMode::Dark)
                .map_err(anyhow::Error::msg)?,
        );

        app.session.model.rename_document(0, "Note A")?;
        app.apply_ui_action(UiAction::NewDocument)?;
        app.session.model.rename_document(1, "Note B")?;
        app.apply_ui_action(UiAction::NewDocument)?;
        app.session.model.rename_document(2, "Note C")?;

        let id_a = app.session.model.workspace().documents[0].id.clone();
        let id_b = app.session.model.workspace().documents[1].id.clone();
        let id_c = app.session.model.workspace().documents[2].id.clone();

        // Render once so both sidebar_slots and tab_slots are populated.
        app.redraw()?;

        // Locate sidebar rows (inside x < sidebar_width) for doc 2 (C) and doc 0 (A).
        let layout = app.shell.layout(1100.0, 740.0);
        let row_y = |index: usize| {
            let metrics = wisp_ui::ShellMetrics::new(app.session.config.ui_font_size);
            layout.tree.y + metrics.scale(4.0) + (index as f32 + 0.5) * metrics.row_height
        };
        let row_x = layout.tree.x + 40.0;

        // 1. Drag sidebar row 2 (Note C) onto row 0 (Note A).
        assert_eq!(
            app.shell.pointer_down(row_x, row_y(2)),
            Some(UiAction::SelectDocument(2))
        );
        assert!(app.shell.pointer_moved(row_x, row_y(0)));
        let sidebar_action = app
            .shell
            .pointer_up(row_x, row_y(0))
            .expect("sidebar drag should produce ReorderSidebarDocument");
        assert_eq!(
            sidebar_action,
            UiAction::ReorderSidebarDocument { from: 2, to: 0 }
        );
        app.apply_ui_action(sidebar_action)?;

        // Sidebar order is now [C, A, B], while top tab bar order remains [A, B, C].
        let sidebar_ids: Vec<String> = app
            .session
            .model
            .workspace()
            .documents
            .iter()
            .map(|doc| doc.id.clone())
            .collect();
        assert_eq!(sidebar_ids, vec![id_c.clone(), id_a.clone(), id_b.clone()]);
        assert_eq!(
            app.session.model.open_document_ids(),
            &[id_a.clone(), id_b.clone(), id_c.clone()]
        );
        assert_eq!(
            app.session
                .model
                .workspace()
                .current_document()
                .map(|doc| doc.id.as_str()),
            Some(id_c.as_str())
        );

        // 2. Independently reorder top tab bar: move Note B (now workspace index 2) before Note A (workspace index 1).
        app.apply_ui_action(UiAction::ReorderDocument { from: 2, to: 1 })?;
        assert_eq!(
            app.session.model.open_document_ids(),
            &[id_b.clone(), id_a.clone(), id_c.clone()]
        );
        // Sidebar order must remain untouched: [C, A, B].
        let sidebar_ids_after_tab: Vec<String> = app
            .session
            .model
            .workspace()
            .documents
            .iter()
            .map(|doc| doc.id.clone())
            .collect();
        assert_eq!(sidebar_ids_after_tab, sidebar_ids);

        app.session
            .sync_session_state(app.shell.collapsed_block_ids());
        app.session.save()?;
        (sidebar_ids, vec![id_b, id_a, id_c])
    };

    // 3. Reload from disk and verify both independent orders persisted.
    let reloaded = PersistentSession::load(Some(directory.path()))?;
    let reloaded_sidebar_ids: Vec<String> = reloaded
        .model
        .workspace()
        .documents
        .iter()
        .map(|doc| doc.id.clone())
        .collect();
    assert_eq!(reloaded_sidebar_ids, expected_sidebar_ids);
    assert_eq!(
        reloaded.model.open_document_ids(),
        expected_tab_ids.as_slice()
    );
    Ok(())
}

#[test]
fn double_clicking_top_tab_renames_inline_without_opening_sidebar() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let session = PersistentSession::load(Some(directory.path()))?;
    let mut app = WispApp::new(session, SaveWorker::new(|| {})?, FormatWorker::new(|| {})?);
    app.renderer = Some(
        UiRenderer::offscreen(1100.0, 740.0, 1.0, ThemeMode::Dark).map_err(anyhow::Error::msg)?,
    );
    app.session.model.rename_document(0, "Original")?;
    app.shell.sidebar_visible = false;
    app.redraw()?;

    let layout = app.shell.layout(1100.0, 740.0);
    let tab_x = layout.tabs.x + 36.0;
    let tab_y = layout.top_bar.y + layout.top_bar.h / 2.0;
    assert!(app.shell.is_tab_slot_at(tab_x, tab_y, 0));

    // Double-click the active top-bar tab to start inline rename.
    app.pointer = Some((tab_x, tab_y));
    app.handle_pointer_down()?;
    let _ = app.shell.pointer_up(tab_x, tab_y);
    assert!(!app.shell.is_renaming_document());

    app.pointer = Some((tab_x, tab_y));
    app.handle_pointer_down()?;
    let _ = app.shell.pointer_up(tab_x, tab_y);
    assert!(app.shell.is_renaming_document());
    assert_eq!(app.shell.renaming_document_index(), Some(0));
    assert!(!app.shell.sidebar_visible);

    // Typing replaces the initially selected name; Enter commits it.
    app.handle_key_input(
        &Key::Character("Renamed".into()),
        PhysicalKey::Code(KeyCode::KeyR),
        Some("Renamed"),
    )?;
    app.handle_key_input(
        &Key::Named(NamedKey::Enter),
        PhysicalKey::Code(KeyCode::Enter),
        None,
    )?;
    assert!(!app.shell.is_renaming_document());
    assert_eq!(app.session.model.workspace().documents[0].name, "Renamed");
    assert!(!app.shell.sidebar_visible);

    // Double-click again, type draft text, and Escape cancels without modifying the title.
    app.redraw()?;
    app.pointer = Some((tab_x, tab_y));
    app.handle_pointer_down()?;
    let _ = app.shell.pointer_up(tab_x, tab_y);
    app.pointer = Some((tab_x, tab_y));
    app.handle_pointer_down()?;
    let _ = app.shell.pointer_up(tab_x, tab_y);
    assert!(app.shell.is_renaming_document());
    app.handle_key_input(
        &Key::Character("Temp".into()),
        PhysicalKey::Code(KeyCode::KeyT),
        Some("Temp"),
    )?;
    app.handle_key_input(
        &Key::Named(NamedKey::Escape),
        PhysicalKey::Code(KeyCode::Escape),
        None,
    )?;
    assert!(!app.shell.is_renaming_document());
    assert_eq!(app.session.model.workspace().documents[0].name, "Renamed");
    Ok(())
}

#[test]
fn tab_context_actions_and_delete_note_undo_work_end_to_end() -> Result<()> {
    let directory = tempfile::tempdir()?;
    {
        let session = PersistentSession::load(Some(directory.path()))?;
        let mut app = WispApp::new(session, SaveWorker::new(|| {})?, FormatWorker::new(|| {})?);
        app.renderer = Some(
            UiRenderer::offscreen(1100.0, 740.0, 1.0, ThemeMode::Dark)
                .map_err(anyhow::Error::msg)?,
        );

        app.session.model.rename_document(0, "Alpha")?;
        app.apply_ui_action(UiAction::NewDocument)?;
        app.session.model.rename_document(1, "Beta")?;
        app.session.model.insert("important beta note")?;
        app.apply_ui_action(UiAction::NewDocument)?;
        app.session.model.rename_document(2, "Gamma")?;

        // 1. Duplicate Beta: creates "Beta 副本" right after Beta with identical content.
        app.apply_ui_action(UiAction::DuplicateDocument(1))?;
        assert_eq!(app.session.model.workspace().documents.len(), 4);
        assert_eq!(app.session.model.workspace().documents[2].name, "Beta 副本");
        assert_eq!(
            app.session.model.workspace().documents[2].blocks[0].content,
            "important beta note"
        );

        // 2. Close tabs to the right of Beta (closes "Beta 副本" and "Gamma").
        app.apply_ui_action(UiAction::CloseDocumentsToRight(1))?;
        assert_eq!(app.session.model.open_document_ids().len(), 2);

        // 3. Reopen restores the most recently closed tab; CloseOtherDocuments keeps only Beta.
        app.apply_ui_action(UiAction::ReopenClosedDocument)?;
        assert_eq!(app.session.model.open_document_ids().len(), 3);
        app.apply_ui_action(UiAction::CloseOtherDocuments(1))?;
        assert_eq!(app.session.model.open_document_ids().len(), 1);
        assert_eq!(
            app.session
                .model
                .workspace()
                .current_document()
                .map(|doc| doc.name.as_str()),
            Some("Beta")
        );

        // 4. Delete Beta and verify undo banner appears, then Cmd+Z restores Beta completely.
        app.apply_ui_action(UiAction::ConfirmDeleteDocument(1))?;
        assert_eq!(app.session.model.workspace().documents.len(), 3);
        assert!(app.shell.has_undo_delete_banner());

        // Save after deletion so block files are removed on disk, then undo and save again.
        app.session.save()?;
        app.handle_key_input(
            &Key::Character("z".into()),
            PhysicalKey::Code(KeyCode::KeyZ),
            None,
        )?;
        // Without Cmd modifier, plain "z" does not trigger Undo; invoke Command::Undo directly.
        app.run_command(Command::Undo)?;
        assert!(!app.shell.has_undo_delete_banner());
        assert_eq!(app.session.model.workspace().documents.len(), 4);
        assert_eq!(app.session.model.workspace().documents[1].name, "Beta");
        assert_eq!(
            app.session.model.workspace().documents[1].blocks[0].content,
            "important beta note"
        );
        app.session.save()?;
    }

    // 5. Reload from disk and verify the restored note persisted intact.
    let reloaded = PersistentSession::load(Some(directory.path()))?;
    let beta = reloaded
        .model
        .workspace()
        .documents
        .iter()
        .find(|doc| doc.name == "Beta")
        .expect("restored Beta note should persist on disk");
    assert_eq!(beta.blocks[0].content, "important beta note");
    Ok(())
}

#[test]
fn json_workbench_end_to_end_repair_expand_query_codegen_and_save() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let session = PersistentSession::load(Some(directory.path()))?;
    let mut app = WispApp::new(session, SaveWorker::new(|| {})?, FormatWorker::new(|| {})?);
    app.renderer = Some(
        UiRenderer::offscreen(1100.0, 740.0, 1.0, ThemeMode::Dark).map_err(anyhow::Error::msg)?,
    );

    app.apply_ui_action(UiAction::SelectTool(wisp_ui::ToolKind::Json))?;
    assert_eq!(app.shell.active_tool, wisp_ui::ToolKind::Json);

    // 1. Relaxed JSON repair + key sorting + chain back to input.
    app.tools.json.set_input_text(
        "{ // comment\n z: 1, payload: '{\"nested\": True,}', a: [1, 2,], }".to_owned(),
    );
    assert!(app.tools.json.result.error.is_some());
    app.apply_ui_action(UiAction::JsonTool(
        wisp_ui::JsonToolAction::ToggleTolerantRepair,
    ))?;
    app.apply_ui_action(UiAction::JsonTool(wisp_ui::JsonToolAction::ToggleSortKeys))?;
    assert!(app.tools.json.result.error.is_none());
    app.apply_ui_action(UiAction::JsonTool(
        wisp_ui::JsonToolAction::UseOutputAsInput,
    ))?;

    // 2. Deep unescape nested JSON string inside `payload`.
    app.apply_ui_action(UiAction::JsonTool(wisp_ui::JsonToolAction::SetMode(
        wisp_ui::JsonToolMode::Escape,
    )))?;
    app.apply_ui_action(UiAction::JsonTool(wisp_ui::JsonToolAction::SetEscapeOp(
        wisp_ui::JsonEscapeOp::DeepUnescape,
    )))?;
    app.redraw()?;
    assert!(app.tools.json.result.output.contains("\"nested\": true"));

    // 3. Fill sample & run JSONPath query.
    app.apply_ui_action(UiAction::JsonTool(wisp_ui::JsonToolAction::FillSample))?;
    app.apply_ui_action(UiAction::JsonTool(wisp_ui::JsonToolAction::SetMode(
        wisp_ui::JsonToolMode::Query,
    )))?;
    app.redraw()?;
    assert_eq!(app.tools.json.result.match_count, Some(2));
    assert!(app.tools.json.result.output.contains("\"alpha\""));
    assert!(app.tools.json.result.output.contains("\"beta\""));

    // 4. Generate Rust structs and save output as a new Rust note.
    app.apply_ui_action(UiAction::JsonTool(wisp_ui::JsonToolAction::SetMode(
        wisp_ui::JsonToolMode::Codegen,
    )))?;
    app.apply_ui_action(UiAction::JsonTool(wisp_ui::JsonToolAction::SetCodegenLang(
        wisp_ui::JsonCodegenLang::Rust,
    )))?;
    app.redraw()?;
    assert!(app.tools.json.result.output.contains("pub struct Root"));
    let docs_before = app.session.model.workspace().documents.len();
    app.apply_ui_action(UiAction::JsonTool(
        wisp_ui::JsonToolAction::SaveOutputAsNote,
    ))?;
    assert_eq!(
        app.session.model.workspace().documents.len(),
        docs_before + 1
    );
    assert_eq!(app.shell.sidebar_view, wisp_ui::SidebarView::Notes);
    let saved_doc = app
        .session
        .model
        .workspace()
        .current_document()
        .expect("saved note");
    assert_eq!(saved_doc.blocks[0].language, "rust");
    assert!(app
        .session
        .model
        .editor()?
        .content
        .to_string()
        .contains("pub struct Root"));
    Ok(())
}

#[test]
fn updater_whats_new_skip_version_and_auto_check_setting_work_end_to_end() -> Result<()> {
    let directory = tempfile::tempdir()?;
    // 1. Fresh install records current version without interrupting via What's New.
    {
        let session = PersistentSession::load(Some(directory.path()))?;
        let mut app = WispApp::new(session, SaveWorker::new(|| {})?, FormatWorker::new(|| {})?);
        assert!(!app.update_modal_open);
        assert_eq!(
            app.session.config.last_seen_version.as_deref(),
            Some(crate::updater::CURRENT_VERSION)
        );
        // Simulate an older recorded version on disk for the next launch.
        app.session.mark_version_seen("0.1.0");
        app.apply_ui_action(UiAction::SetAutoCheckUpdates(false))?;
        app.session.save()?;
    }

    // 2. Upgraded launch opens What's New automatically and persists the new version.
    let session = PersistentSession::load(Some(directory.path()))?;
    assert!(!session.config.auto_check_updates);
    let mut app = WispApp::new(session, SaveWorker::new(|| {})?, FormatWorker::new(|| {})?);
    assert!(app.update_modal_open);
    assert_eq!(app.update_modal_mode, wisp_ui::UpdateModalMode::WhatsNew);
    assert!(!app.update_notes_lines.is_empty());
    assert_eq!(
        app.session.config.last_seen_version.as_deref(),
        Some(crate::updater::CURRENT_VERSION)
    );

    // 3. Escape closes the What's New modal cleanly.
    app.handle_key_input(
        &Key::Named(NamedKey::Escape),
        PhysicalKey::Code(KeyCode::Escape),
        None,
    )?;
    assert!(!app.update_modal_open);

    // 4. Simulated available release shows status badge until skipped.
    app.update_state = crate::updater::UpdateState::Available(crate::updater::UpdateRelease {
        version: "9.9.9".to_owned(),
        tag: "v9.9.9".to_owned(),
        release_url: "https://example.com/releases/v9.9.9".to_owned(),
        notes: "### 新增\n- 测试版本".to_owned(),
        asset: None,
    });
    app.refresh_update_display();
    assert!(app.update_view().show_status_badge);

    app.apply_ui_action(UiAction::Update(wisp_ui::UpdateAction::SkipVersion))?;
    assert!(!app.update_view().show_status_badge);
    assert_eq!(
        app.session.config.skipped_update_version.as_deref(),
        Some("9.9.9")
    );
    Ok(())
}

#[test]
fn markdown_live_preview_table_navigation_task_toggle_and_source_switch_end_to_end() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let session = PersistentSession::load(Some(directory.path()))?;
    let mut app = WispApp::new(session, SaveWorker::new(|| {})?, FormatWorker::new(|| {})?);
    app.renderer = Some(
        UiRenderer::offscreen(1100.0, 740.0, 1.0, ThemeMode::Dark).map_err(anyhow::Error::msg)?,
    );

    // 1. Pasting a pure GFM table should auto-detect as Markdown.
    let table_only = "| Name | Role |\n| :--- | :--- |\n| Alice | Dev |";
    assert_eq!(
        wisp_syntax::detect_content(table_only).language,
        wisp_syntax::Language::Markdown
    );

    // 2. Populate a Markdown block with heading, task list, and GFM table.
    let md =
        "# Spec\n\n- [ ] Ship table editor\n\n| Name | Role |\n| :--- | :--- |\n| Alice | Dev |";
    app.apply_ui_action(UiAction::SetLanguage("markdown"))?;
    app.session.model.insert_typed(md)?;
    app.redraw()?;

    let block_id = app
        .session
        .model
        .workspace()
        .current_document()
        .unwrap()
        .blocks[0]
        .id
        .clone();
    assert!(app.shell.is_markdown_preview_active(&block_id, "markdown"));

    // 3. Clicking the task checkbox toggles `[ ]` -> `[x]` in a single char edit,
    // preserves the user's caret, and Undo restores without leaving a line selection.
    app.session.model.move_cursor_to(0, 4)?;
    let caret_before = app.session.model.editor()?.selection_offsets();
    app.apply_ui_action(UiAction::ToggleMarkdownTask {
        block_index: 0,
        line: 2,
    })?;
    assert!(app
        .session
        .model
        .editor()?
        .get_content()
        .contains("- [x] Ship table editor"));
    assert_eq!(
        app.session.model.editor()?.selection_offsets(),
        caret_before
    );
    app.run_command(Command::Undo)?;
    assert!(app
        .session
        .model
        .editor()?
        .get_content()
        .contains("- [ ] Ship table editor"));
    assert_eq!(
        app.session.model.editor()?.selection_offsets(),
        caret_before
    );

    // 4. Pressing Enter at the end of a task item continues with `- [ ] `.
    app.session.model.move_cursor_to(2, 23)?;
    app.handle_key_input(
        &Key::Named(NamedKey::Enter),
        PhysicalKey::Code(KeyCode::Enter),
        None,
    )?;
    assert!(app
        .session
        .model
        .editor()?
        .get_content()
        .contains("- [ ] Ship table editor\n- [ ] "));
    // Pressing Enter again on the empty task item exits the list cleanly.
    app.handle_key_input(
        &Key::Named(NamedKey::Enter),
        PhysicalKey::Code(KeyCode::Enter),
        None,
    )?;
    assert!(!app
        .session
        .model
        .editor()?
        .get_content()
        .contains("- [ ] \n"));

    // 5. Inside the GFM table, Tab navigates across cells and appends a new row at the end.
    let content = app.session.model.editor()?.get_content();
    let alice_line = content
        .lines()
        .position(|l| l.contains("Alice"))
        .expect("alice row");
    app.session.model.move_cursor_to(alice_line, 2)?;
    app.handle_key_input(
        &Key::Named(NamedKey::Tab),
        PhysicalKey::Code(KeyCode::Tab),
        None,
    )?;
    // Typing in the selected `Dev` cell replaces it in place, and typing `|` auto-escapes to `\|`.
    app.handle_key_input(
        &Key::Character("|".into()),
        PhysicalKey::Code(KeyCode::Backslash),
        Some("|"),
    )?;
    assert!(app
        .session
        .model
        .editor()?
        .get_content()
        .contains("| Alice | \\| |"));

    // Pressing Enter in the last table row appends a new empty row and lands in the same column.
    let lines_before = app.session.model.editor()?.content.len_lines();
    app.handle_key_input(
        &Key::Named(NamedKey::Enter),
        PhysicalKey::Code(KeyCode::Enter),
        None,
    )?;
    assert_eq!(
        app.session.model.editor()?.content.len_lines(),
        lines_before + 1
    );

    // 6. Cmd+E toggles the block to raw source mode; settings toggle persists default preference.
    app.run_command(Command::ToggleMarkdownPreview)?;
    assert!(!app.shell.is_markdown_preview_active(&block_id, "markdown"));
    app.run_command(Command::ToggleMarkdownPreview)?;
    assert!(app.shell.is_markdown_preview_active(&block_id, "markdown"));

    app.apply_ui_action(UiAction::SetMarkdownLivePreview(false))?;
    assert!(!app.session.config.markdown_live_preview);
    assert!(!app.shell.is_markdown_preview_active(&block_id, "markdown"));

    Ok(())
}

#[test]
fn markdown_table_mutations_and_code_block_copy_undo_cleanly() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let session = PersistentSession::load(Some(directory.path()))?;
    let mut app = WispApp::new(session, SaveWorker::new(|| {})?, FormatWorker::new(|| {})?);
    let initial = "| A | B |\n|---|---|\n| 1 | 2 |\n\n```rust\nlet x = 1;\nprintln!(\"{x}\");\n```";
    app.apply_ui_action(UiAction::SetLanguage("markdown"))?;
    app.session.model.insert_typed(initial)?;

    // Place caret in `1` cell `(2, 2)` and insert a column to the right.
    app.session.model.move_cursor_to(2, 2)?;
    let before_sel = app.session.model.editor()?.selection_offsets();
    app.apply_ui_action(UiAction::MutateMarkdownTable {
        block_index: 0,
        line: 2,
        column: 2,
        mutation: wisp_ui::MarkdownTableMutation::InsertColumnRight,
    })?;
    assert!(app
        .session
        .model
        .editor()?
        .get_content()
        .starts_with("| A |   | B |\n|---| --- |---|\n| 1 |   | 2 |"));

    // Single Undo restores original table AND exact pre-mutation cursor.
    app.run_command(Command::Undo)?;
    assert_eq!(app.session.model.editor()?.get_content(), initial);
    assert_eq!(app.session.model.editor()?.selection_offsets(), before_sel);

    // Insert row below, then delete that row.
    app.apply_ui_action(UiAction::MutateMarkdownTable {
        block_index: 0,
        line: 2,
        column: 2,
        mutation: wisp_ui::MarkdownTableMutation::InsertRowBelow,
    })?;
    assert!(app
        .session
        .model
        .editor()?
        .get_content()
        .starts_with("| A | B |\n|---|---|\n| 1 | 2 |\n|   |   |"));
    app.apply_ui_action(UiAction::MutateMarkdownTable {
        block_index: 0,
        line: 3,
        column: 2,
        mutation: wisp_ui::MarkdownTableMutation::DeleteRow,
    })?;
    assert_eq!(app.session.model.editor()?.get_content(), initial);

    // Block lines extraction for fenced code block copies inner code only (no fence delimiters).
    assert_eq!(
        app.session.model.block_lines_text(0, 5, 2).as_deref(),
        Some("let x = 1;\nprintln!(\"{x}\");")
    );
    app.apply_ui_action(UiAction::CopyMarkdownCodeBlock {
        block_index: 0,
        start_line: 5,
        line_count: 2,
    })?;
    assert!(app.shell.is_markdown_code_copied(0, 5));

    Ok(())
}

#[test]
fn markdown_preview_two_stage_select_all_lock_and_scroll_memory() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let session = PersistentSession::load(Some(dir.path()))?;
    let mut app = WispApp::new(session, SaveWorker::new(|| {})?, FormatWorker::new(|| {})?);
    app.apply_ui_action(UiAction::SetLanguage("markdown"))?;
    let md = "# Title\n\n- [ ] task\n\n```rust\nlet a = 1;\nlet b = 2;\n```\n\n![dot](data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==)";
    app.session.model.insert(md.to_owned())?;

    // Place caret inside fenced code block and trigger SelectAll twice.
    app.session.model.move_cursor_to(5, 2)?;
    app.run_command(Command::SelectAll)?;
    assert_eq!(
        app.session.model.selected_text()?.as_deref(),
        Some("let a = 1;\nlet b = 2;")
    );
    app.run_command(Command::SelectAll)?;
    assert_eq!(app.session.model.selected_text()?.as_deref(), Some(md));

    // Scroll memory across documents and preview/source toggle.
    app.shell.scroll_y = 240.0;
    app.apply_ui_action(UiAction::NewDocument)?;
    assert_eq!(app.shell.scroll_y, 0.0);
    app.apply_ui_action(UiAction::SelectDocument(0))?;
    assert_eq!(app.shell.scroll_y, 240.0);
    app.apply_ui_action(UiAction::ToggleMarkdownPreview(0))?;
    assert_eq!(app.shell.scroll_y, 240.0);
    app.apply_ui_action(UiAction::ToggleMarkdownPreview(0))?;
    assert_eq!(app.shell.scroll_y, 240.0);

    // Lock Markdown preview: text edits are blocked while checkbox toggling still works.
    app.apply_ui_action(UiAction::ToggleMarkdownLock(0))?;
    assert!(app.is_active_block_markdown_locked());
    app.handle_ime_commit("blocked".to_owned())?;
    assert_eq!(app.session.model.editor()?.get_content(), md);
    app.apply_ui_action(UiAction::ToggleMarkdownTask {
        block_index: 0,
        line: 2,
    })?;
    assert!(app
        .session
        .model
        .editor()?
        .get_content()
        .contains("- [x] task"));

    Ok(())
}

#[test]
fn inline_color_picker_replaces_literal_and_undoes_cleanly() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let session = PersistentSession::load(Some(dir.path()))?;
    let mut app = WispApp::new(session, SaveWorker::new(|| {})?, FormatWorker::new(|| {})?);
    app.session.model.insert("color: #3b82f6;".to_owned())?;

    app.apply_ui_action(UiAction::OpenColorPicker {
        block_index: 0,
        line: 0,
        char_start: 7,
        char_end: 14,
        rgba: [0x3b, 0x82, 0xf6, 255],
        is_rgb_fn: false,
    })?;
    assert!(app.shell.color_picker_is_open());

    // Pick preset Red and switch output format to RGB, then apply.
    app.apply_ui_action(UiAction::ColorPickerPreset([239, 68, 68, 255]))?;
    app.apply_ui_action(UiAction::ColorPickerFormat(1))?;
    app.apply_ui_action(UiAction::ApplyColorPicker)?;
    assert!(!app.shell.color_picker_is_open());
    assert_eq!(
        app.session.model.editor()?.get_content(),
        "color: rgb(239, 68, 68);"
    );

    // Single Undo restores original hex literal.
    app.run_command(Command::Undo)?;
    assert_eq!(app.session.model.editor()?.get_content(), "color: #3b82f6;");

    Ok(())
}

#[test]
fn pinned_tabs_search_history_and_markdown_table_sort_work_end_to_end() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let session = PersistentSession::load(Some(dir.path()))?;
    let mut app = WispApp::new(session, SaveWorker::new(|| {})?, FormatWorker::new(|| {})?);
    app.apply_ui_action(UiAction::NewDocument)?;
    app.apply_ui_action(UiAction::NewDocument)?;
    // Pin the third document (index 2); it moves to the left of the tab strip
    // and survives CloseOtherDocuments(1).
    app.apply_ui_action(UiAction::TogglePinDocument(2))?;
    assert!(app.session.model.workspace().documents[2].pinned);
    assert_eq!(app.session.model.open_document_index(0), Some(2));
    app.apply_ui_action(UiAction::CloseOtherDocuments(1))?;
    assert_eq!(app.session.model.open_document_ids().len(), 2);

    // Search history Up/Down cycles recorded queries and restores draft.
    app.shell.record_search_history("alpha");
    app.shell.record_search_history("beta");
    app.shell.search_query = "draft".to_owned();
    assert!(app.shell.search_history_step(true));
    assert_eq!(app.shell.search_query, "beta");
    assert!(app.shell.search_history_step(true));
    assert_eq!(app.shell.search_query, "alpha");
    assert!(app.shell.search_history_step(false));
    assert_eq!(app.shell.search_query, "beta");
    assert!(app.shell.search_history_step(false));
    assert_eq!(app.shell.search_query, "draft");

    // Markdown table numeric column sort (Asc) with single-step Undo.
    app.apply_ui_action(UiAction::SetLanguage("markdown"))?;
    let table = "| Name | Score |\n|---|---|\n| Bob | 10 |\n| Ada | 2 |\n| Zoe | 25 |";
    app.session.model.insert(table.to_owned())?;
    app.apply_ui_action(UiAction::MutateMarkdownTable {
        block_index: 0,
        line: 2,
        column: 9,
        mutation: wisp_ui::MarkdownTableMutation::SortColumnAsc,
    })?;
    assert_eq!(
        app.session.model.editor()?.get_content(),
        "| Name | Score |\n|---|---|\n| Ada | 2 |\n| Bob | 10 |\n| Zoe | 25 |"
    );
    app.run_command(Command::Undo)?;
    assert_eq!(app.session.model.editor()?.get_content(), table);

    Ok(())
}

#[test]
fn switching_between_notes_and_tools_preserves_scroll_positions() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut app = offscreen_app(dir.path())?;
    let long_note = (1..=120)
        .map(|i| format!("note line {i}"))
        .collect::<Vec<_>>()
        .join("\n");
    app.session.model.insert(long_note)?;
    app.redraw()?;

    app.shell.scroll_y = 260.0;
    app.redraw()?;
    let saved_note_scroll = app.shell.scroll_y;
    assert!(saved_note_scroll >= 250.0);

    // Switch to Tools -> Diff, draw, and scroll inside Diff
    app.apply_ui_action(UiAction::ShowTools)?;
    let long_diff = (1..=120)
        .map(|i| format!("diff line {i}"))
        .collect::<Vec<_>>()
        .join("\n");
    app.tools
        .diff
        .set_pane_text(DiffPane::Left, long_diff.clone());
    app.tools.diff.set_pane_text(DiffPane::Right, long_diff);
    app.tools.diff.recompute();
    app.redraw()?;
    app.shell.tool_scroll_y = 180.0;
    app.redraw()?;
    let saved_tool_scroll = app.shell.tool_scroll_y;
    assert!(saved_tool_scroll >= 170.0);

    // Switch back to Notes: previous note scroll position must be preserved
    app.apply_ui_action(UiAction::ShowNotes)?;
    app.redraw()?;
    assert!((app.shell.scroll_y - saved_note_scroll).abs() < 1.0);

    // Switch back to Tools: previous Diff scroll position must also be preserved
    app.apply_ui_action(UiAction::ShowTools)?;
    app.redraw()?;
    assert!((app.shell.tool_scroll_y - saved_tool_scroll).abs() < 1.0);
    Ok(())
}

#[test]
fn dropping_two_files_pairs_left_and_right_and_supports_semantic_json_diff() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut app = offscreen_app(dir.path())?;

    let left_file = dir.path().join("old.json");
    let right_file = dir.path().join("new.json");
    std::fs::write(&left_file, r#"{"b": 2, "a": 1}"#)?;
    std::fs::write(&right_file, r#"{"a": 1, "b": 2}"#)?;

    app.handle_dropped_file(&left_file);
    app.handle_dropped_file(&right_file);
    assert_eq!(app.shell.sidebar_view, SidebarView::Tools);
    assert_eq!(app.shell.active_tool, ToolKind::Diff);
    assert_eq!(app.tools.diff.left_label.as_deref(), Some("old.json"));
    assert_eq!(app.tools.diff.right_label.as_deref(), Some("new.json"));
    assert_eq!(app.tools.diff.result.modified_count, 1);

    // Semantic JSON key sorting eliminates key-order-only noise
    app.apply_ui_action(UiAction::DiffSemanticJson)?;
    assert_eq!(app.tools.diff.result.modified_count, 0);
    assert_eq!(app.tools.diff.result.added_count, 0);
    assert_eq!(app.tools.diff.result.removed_count, 0);
    Ok(())
}

#[test]
fn dropping_two_images_renders_all_three_multimodal_image_diff_modes() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut app = offscreen_app(dir.path())?;

    let left_png = dir.path().join("before.png");
    let right_png = dir.path().join("after.png");
    let img_a = image::RgbaImage::from_pixel(4, 4, image::Rgba([20, 40, 80, 255]));
    let mut img_b = img_a.clone();
    img_b.put_pixel(1, 1, image::Rgba([240, 60, 90, 255]));
    img_a.save(&left_png)?;
    img_b.save(&right_png)?;

    app.handle_dropped_file(&left_png);
    app.handle_dropped_file(&right_png);

    let diff = app
        .tools
        .diff
        .image_diff
        .as_ref()
        .context("image diff should be computed")?;
    assert!(diff.dimensions_match);
    assert_eq!(diff.changed_pixels, 1);
    assert_eq!(diff.total_pixels, 16);

    for mode in [
        wisp_ui::DiffImageMode::SideBySide,
        wisp_ui::DiffImageMode::Slider,
        wisp_ui::DiffImageMode::PixelDiff,
    ] {
        app.apply_ui_action(UiAction::DiffSetImageMode(mode))?;
        assert_eq!(app.shell.diff_image_mode, mode);
        app.redraw()?;
    }

    // Clearing exits image diff cleanly back to text mode
    app.apply_ui_action(UiAction::DiffClearAll)?;
    assert!(app.tools.diff.left_image.is_none());
    assert!(app.tools.diff.right_image.is_none());
    assert!(app.tools.diff.image_diff.is_none());
    Ok(())
}

#[test]
fn dropping_two_folders_supports_diff_list_drilldown_and_return() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut app = offscreen_app(dir.path())?;

    let left_dir = dir.path().join("release_v1");
    let right_dir = dir.path().join("release_v2");
    std::fs::create_dir_all(&left_dir)?;
    std::fs::create_dir_all(&right_dir)?;
    std::fs::write(left_dir.join("app.rs"), "const V: u32 = 1;\n")?;
    std::fs::write(right_dir.join("app.rs"), "const V: u32 = 2;\n")?;
    std::fs::write(left_dir.join("same.txt"), "hello\n")?;
    std::fs::write(right_dir.join("same.txt"), "hello\n")?;

    app.handle_dropped_file(&left_dir);
    app.handle_dropped_file(&right_dir);
    app.redraw()?;

    let folder = app
        .tools
        .diff
        .folder_diff
        .as_ref()
        .context("folder diff should be computed")?;
    assert_eq!(folder.modified, 1);
    assert_eq!(folder.equal, 1);
    assert!(!app.tools.diff.folder_drilldown_active);

    // Drill down into app.rs (index 0 in sorted entries)
    app.apply_ui_action(UiAction::DiffOpenFolderEntry(0))?;
    app.redraw()?;
    assert!(app.tools.diff.folder_drilldown_active);
    assert_eq!(app.tools.diff.result.modified_count, 1);

    // Return to folder comparison list
    app.apply_ui_action(UiAction::DiffReturnToFolder)?;
    app.redraw()?;
    assert!(!app.tools.diff.folder_drilldown_active);
    assert!(app.tools.diff.folder_diff.is_some());
    Ok(())
}

#[test]
fn diff_tool_supports_drag_selection_multi_click_gutter_and_context_menu_actions() -> Result<()> {
    assert_eq!(ToolKind::Diff.title(), "内容对比");
    let dir = tempfile::tempdir()?;
    let mut app = offscreen_app(dir.path())?;
    app.apply_ui_action(UiAction::SelectTool(ToolKind::Diff))?;
    app.tools.diff.set_pane_text(
        DiffPane::Left,
        "alpha beta gamma\nsecond line\nthird line".to_owned(),
    );
    app.tools.diff.set_pane_text(
        DiffPane::Right,
        "alpha delta gamma\nsecond line\nthird line".to_owned(),
    );
    app.tools.diff.recompute();
    app.redraw()?;

    let diff_pos_rect = |app: &WispApp, pane: DiffPane, line: usize, column: usize| -> (f32, f32) {
        app.shell
            .hit_regions()
            .iter()
            .find_map(|(rect, target)| match *target {
                UiAction::DiffPosition {
                    pane: p,
                    line: l,
                    column: c,
                } if p == pane && l == line && c == column => {
                    Some((rect.x + rect.w * 0.5, rect.y + rect.h * 0.5))
                }
                _ => None,
            })
            .expect("expected painted DiffPosition hit")
    };

    // 1. Character drag selection across the first line of the left pane
    let p_start = diff_pos_rect(&app, DiffPane::Left, 0, 6);
    let p_end = diff_pos_rect(&app, DiffPane::Left, 0, 10);

    app.pointer = Some(p_start);
    app.apply_ui_action(UiAction::DiffPosition {
        pane: DiffPane::Left,
        line: 0,
        column: 6,
    })?;
    assert!(app.update_diff_drag(p_end.0, p_end.1));
    app.diff_drag = None;
    assert_eq!(app.tools.diff.selected_text(DiffPane::Left), "beta");

    // 2. Delete selected text via context menu action, then Undo / Redo
    app.shell
        .open_diff_context_menu(DiffPane::Left, p_end.0, p_end.1);
    app.redraw()?;
    assert!(
        app.shell
            .hit_regions()
            .iter()
            .any(|(_, target)| *target == UiAction::DiffDeleteSelection(DiffPane::Left)),
        "diff context menu should paint DiffDeleteSelection item"
    );
    app.apply_ui_action(UiAction::DiffDeleteSelection(DiffPane::Left))?;
    assert_eq!(
        app.tools.diff.editor(DiffPane::Left).get_content(),
        "alpha  gamma\nsecond line\nthird line"
    );
    app.apply_ui_action(UiAction::DiffUndoPane(DiffPane::Left))?;
    assert_eq!(
        app.tools.diff.editor(DiffPane::Left).get_content(),
        "alpha beta gamma\nsecond line\nthird line"
    );
    app.apply_ui_action(UiAction::DiffRedoPane(DiffPane::Left))?;
    assert_eq!(
        app.tools.diff.editor(DiffPane::Left).get_content(),
        "alpha  gamma\nsecond line\nthird line"
    );
    app.apply_ui_action(UiAction::DiffUndoPane(DiffPane::Left))?;

    // 3. Double-click selects word; line-gutter click selects entire line
    app.last_click = None;
    app.pointer = Some(p_start);
    app.apply_ui_action(UiAction::DiffPosition {
        pane: DiffPane::Left,
        line: 0,
        column: 7,
    })?;
    app.apply_ui_action(UiAction::DiffPosition {
        pane: DiffPane::Left,
        line: 0,
        column: 7,
    })?;
    app.diff_drag = None;
    assert_eq!(app.tools.diff.selected_text(DiffPane::Left), "beta");

    app.apply_ui_action(UiAction::DiffGutter {
        pane: DiffPane::Left,
        line: 1,
    })?;
    app.diff_drag = None;
    assert_eq!(
        app.tools.diff.selected_text(DiffPane::Left),
        "second line\n"
    );

    // 4. Cutting with no selection cuts ONLY the current line (never wipes entire pane)
    app.last_click = None;
    app.apply_ui_action(UiAction::DiffPosition {
        pane: DiffPane::Left,
        line: 1,
        column: 2,
    })?;
    app.diff_drag = None;
    let cut = app.tools.diff.cut_selection_or_line(DiffPane::Left);
    assert_eq!(cut.as_deref(), Some("second line\n"));
    assert_eq!(
        app.tools.diff.editor(DiffPane::Left).get_content(),
        "alpha beta gamma\nthird line"
    );

    // 5. Select all selects entire pane
    app.apply_ui_action(UiAction::DiffSelectAllPane(DiffPane::Left))?;
    assert_eq!(
        app.tools.diff.selected_text(DiffPane::Left),
        "alpha beta gamma\nthird line"
    );
    Ok(())
}
