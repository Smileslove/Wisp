use anyhow::{Context, Result};
use jotray::model::{AppModel, LineEnding, PersistentSession};
use jotray::ui_bridge::AppView;
use jotray_core::{Block, Document, Workspace};
use jotray_editor::Selection;
use jotray_ui::{
    HitRegion, IndentStyle as UiIndentStyle, LineEnding as UiLineEnding, Rect, ShellState,
    SidebarView, UiAction, UiModel, UiRenderer,
};
use std::path::PathBuf;
use tempfile::TempDir;

fn active_document_id(model: &AppModel) -> Result<&str> {
    model
        .workspace()
        .current_document()
        .map(|document| document.id.as_str())
        .context("workspace has no active document")
}

fn model_with_content(content: &str) -> Result<AppModel> {
    let mut block = Block::new("text");
    block.set_content(content);
    let mut document = Document::new("Note");
    document.add_block(block);
    let mut workspace = Workspace::new("Notes");
    workspace.add_document(document);
    AppModel::from_workspace(workspace)
}

fn block_path(session: &PersistentSession, block_id: &str) -> PathBuf {
    session
        .base_path()
        .join("workspaces")
        .join(&session.model.workspace().id)
        .join(format!("block_{block_id}.txt"))
}

fn offscreen_renderer(width: f32, height: f32, shell: &ShellState) -> Result<UiRenderer> {
    UiRenderer::offscreen(width, height, 1.0, shell.theme).map_err(anyhow::Error::msg)
}

fn render_shell(
    model: &AppModel,
    shell: &mut ShellState,
    renderer: &mut UiRenderer,
    indent_spaces: u8,
) -> Result<Vec<HitRegion>> {
    let view = AppView::new(model, indent_spaces)?;
    if !shell.draw(renderer, &view, "Saved") {
        anyhow::bail!("offscreen shell draw was skipped");
    }
    anyhow::ensure!(renderer.image().is_some(), "renderer is not offscreen");
    Ok(shell.hit_regions().to_vec())
}

fn hit_center(hits: &[HitRegion], target: UiAction) -> Result<(f32, f32)> {
    let rect = hits
        .iter()
        .rev()
        .find(|(_, candidate)| *candidate == target)
        .map(|(rect, _)| *rect)
        .with_context(|| format!("missing rendered hit target {target:?}"))?;
    Ok((rect.x + rect.w / 2.0, rect.y + rect.h / 2.0))
}

fn hit_rect(hits: &[HitRegion], target: UiAction) -> Result<Rect> {
    hits.iter()
        .rev()
        .find(|(_, candidate)| *candidate == target)
        .map(|(rect, _)| *rect)
        .with_context(|| format!("missing rendered hit target {target:?}"))
}

fn editor_row_rect(hits: &[HitRegion], block_index: usize, line: usize) -> Result<Rect> {
    hits.iter()
        .find_map(|(rect, target)| match target {
            UiAction::EditorPosition {
                block_index: candidate_block,
                line: candidate_line,
                ..
            } if *candidate_block == block_index && *candidate_line == line => Some(*rect),
            _ => None,
        })
        .with_context(|| format!("missing editor row for block {block_index}, line {line}"))
}

fn click_target(shell: &mut ShellState, hits: &[HitRegion], target: UiAction) -> Result<UiAction> {
    let (x, y) = hit_center(hits, target)?;
    let action = shell
        .pointer_down(x, y)
        .with_context(|| format!("rendered target {target:?} was not clickable"))?;
    anyhow::ensure!(
        action == target,
        "click on {target:?} resolved to {action:?}"
    );
    Ok(action)
}

#[test]
fn tab_close_reopen_sidebar_restore_and_drag_preserve_document_state() -> Result<()> {
    let mut model = AppModel::empty()?;
    model.insert("dirty first draft")?;
    let first_id = active_document_id(&model)?.to_owned();

    model.new_document()?;
    model.insert("second draft")?;
    let second_id = active_document_id(&model)?.to_owned();

    model.select_document(0)?;
    assert!(model.close_document(0)?);
    assert_eq!(active_document_id(&model)?, second_id);
    assert!(!model.open_document_ids().contains(&first_id));
    assert_eq!(
        model.workspace().documents[0].blocks[0].content,
        "dirty first draft"
    );

    assert!(model.reopen_closed_document()?);
    assert_eq!(active_document_id(&model)?, first_id);
    assert_eq!(model.editor()?.get_content(), "dirty first draft");
    assert!(model.undo()?);
    assert_eq!(model.editor()?.get_content(), "");

    model.insert("restored first draft")?;
    model.new_document()?;
    model.insert("third draft")?;
    let third_id = active_document_id(&model)?.to_owned();
    model.select_document(1)?;
    model.reorder_document(1, 0)?;
    assert_eq!(
        model.open_document_ids(),
        &[first_id, second_id.clone(), third_id]
    );
    assert_eq!(active_document_id(&model)?, second_id);
    assert_eq!(model.editor()?.get_content(), "second draft");

    let mut lone_model = AppModel::empty()?;
    lone_model.insert("last tab survives")?;
    let lone_id = active_document_id(&lone_model)?.to_owned();
    assert!(lone_model.close_document(0)?);
    assert!(!lone_model.has_open_documents());
    assert_eq!(lone_model.workspace().documents.len(), 1);
    assert_eq!(
        lone_model.workspace().documents[0].blocks[0].content,
        "last tab survives"
    );

    assert!(!lone_model.select_document(0)?);
    assert_eq!(lone_model.open_document_ids(), &[lone_id]);
    assert_eq!(lone_model.editor()?.get_content(), "last tab survives");

    assert!(lone_model.close_document(0)?);
    assert!(!lone_model.select_block(0)?);
    assert!(lone_model.has_open_documents());
    assert_eq!(lone_model.editor()?.get_content(), "last tab survives");
    Ok(())
}

#[test]
fn stale_save_completion_keeps_newer_content_and_config_dirty() -> Result<()> {
    let directory = TempDir::new()?;
    let mut session = PersistentSession::load(Some(directory.path()))?;
    session.model.insert("snapshot N")?;
    let stale_save = session
        .prepare_save()?
        .context("initial dirty session did not produce a save")?;

    session.model.insert(" + revision N+1")?;
    session.set_theme("light");

    let stale_completion = stale_save.write();
    assert!(stale_completion.result.is_ok());
    session.complete_save(&stale_completion)?;
    assert!(session.needs_save());

    let stale_disk = PersistentSession::load(Some(directory.path()))?;
    assert_eq!(stale_disk.model.editor()?.get_content(), "snapshot N");
    assert_eq!(stale_disk.config.theme, "dark");

    let latest_save = session
        .prepare_save()?
        .context("newer revisions were incorrectly acknowledged")?;
    let latest_completion = latest_save.write();
    assert!(latest_completion.result.is_ok());
    session.complete_save(&latest_completion)?;
    assert!(!session.needs_save());

    let latest_disk = PersistentSession::load(Some(directory.path()))?;
    assert_eq!(
        latest_disk.model.editor()?.get_content(),
        "snapshot N + revision N+1"
    );
    assert_eq!(latest_disk.config.theme, "light");
    Ok(())
}

#[test]
fn failed_owned_snapshot_stays_dirty_and_can_be_retried() -> Result<()> {
    let directory = TempDir::new()?;
    let mut session = PersistentSession::load(Some(directory.path()))?;
    session.model.insert("retry this snapshot")?;
    let pending = session
        .prepare_save()?
        .context("dirty session did not produce a save")?;

    let blocked_config = directory.path().join("config.toml");
    std::fs::create_dir(&blocked_config)?;
    let failed_completion = pending.write();
    assert!(failed_completion.result.is_err());
    assert!(session.complete_save(&failed_completion).is_err());
    assert!(session.needs_save());

    std::fs::remove_dir(&blocked_config)?;
    let retry = session
        .prepare_save()?
        .context("failed snapshot was incorrectly acknowledged")?;
    let retry_completion = retry.write();
    assert!(retry_completion.result.is_ok());
    session.complete_save(&retry_completion)?;
    assert!(!session.needs_save());
    assert_eq!(
        PersistentSession::load(Some(directory.path()))?
            .model
            .editor()?
            .get_content(),
        "retry this snapshot"
    );
    Ok(())
}

#[test]
fn session_incremental_save_rewrites_only_changed_block_bodies() -> Result<()> {
    let directory = TempDir::new()?;
    let mut session = PersistentSession::load(Some(directory.path()))?;
    session.model.insert("first body")?;
    session.model.new_block()?;
    session.model.insert("second body")?;
    assert!(session.save()?);

    let first_id = session.model.workspace().documents[0].blocks[0].id.clone();
    let second_id = session.model.workspace().documents[0].blocks[1].id.clone();
    let first_path = block_path(&session, &first_id);
    let second_path = block_path(&session, &second_id);
    let second_body_before = std::fs::read(&second_path)?;
    let second_modified_before = std::fs::metadata(&second_path)?.modified()?;

    session.model.select_block(0)?;
    session.model.insert(" updated")?;
    let body_save = session
        .prepare_save()?
        .context("edited block did not produce a save")?;
    let body_completion = body_save.write();
    let body_stats = *body_completion
        .result
        .as_ref()
        .map_err(|error| anyhow::anyhow!(error.clone()))?;
    assert_eq!(body_stats.blocks_written, 1);
    assert_eq!(std::fs::read_to_string(&first_path)?, "first body updated");
    assert_eq!(std::fs::read(&second_path)?, second_body_before);
    assert_eq!(
        std::fs::metadata(&second_path)?.modified()?,
        second_modified_before
    );
    session.complete_save(&body_completion)?;

    let first_body_before_language = std::fs::read(&first_path)?;
    let first_modified_before_language = std::fs::metadata(&first_path)?.modified()?;
    session.model.set_language("rust")?;
    let metadata_save = session
        .prepare_save()?
        .context("language metadata change did not produce a save")?;
    let metadata_completion = metadata_save.write();
    let metadata_stats = *metadata_completion
        .result
        .as_ref()
        .map_err(|error| anyhow::anyhow!(error.clone()))?;
    assert_eq!(metadata_stats.blocks_written, 0);
    assert_eq!(std::fs::read(&first_path)?, first_body_before_language);
    assert_eq!(
        std::fs::metadata(&first_path)?.modified()?,
        first_modified_before_language
    );
    assert_eq!(
        std::fs::metadata(&second_path)?.modified()?,
        second_modified_before
    );
    session.complete_save(&metadata_completion)?;

    let reloaded = PersistentSession::load(Some(directory.path()))?;
    assert_eq!(
        reloaded.model.workspace().documents[0].blocks[0].language,
        "rust"
    );
    assert_eq!(
        reloaded.model.workspace().documents[0].blocks[0].content,
        "first body updated"
    );
    assert_eq!(
        reloaded.model.workspace().documents[0].blocks[1].content,
        "second body"
    );
    Ok(())
}

#[test]
fn unicode_newline_conversion_and_crlf_editing_are_atomic() -> Result<()> {
    let mut converted = AppModel::empty()?;
    converted.insert("é🙂\n界")?;
    converted.move_cursor_to(0, 2)?;
    assert!(converted.set_line_ending(LineEnding::CrLf)?);
    assert_eq!(converted.editor()?.get_content(), "é🙂\r\n界");
    assert_eq!(converted.editor()?.selection.start, (0, 2));
    assert_eq!(converted.line_ending(), LineEnding::CrLf);

    assert!(converted.undo()?);
    assert_eq!(converted.editor()?.get_content(), "é🙂\n界");
    assert_eq!(converted.line_ending(), LineEnding::Lf);
    assert!(converted.redo()?);
    assert_eq!(converted.editor()?.get_content(), "é🙂\r\n界");
    assert_eq!(converted.line_ending(), LineEnding::CrLf);

    let mut enter = AppModel::empty()?;
    assert!(!enter.set_line_ending(LineEnding::CrLf)?);
    enter.insert("甲")?;
    enter.insert_newline()?;
    enter.insert("乙")?;
    assert_eq!(enter.editor()?.get_content(), "甲\r\n乙");
    assert!(enter.set_line_ending(LineEnding::Lf)?);
    enter.editor_mut()?.move_to_end();
    enter.insert_newline()?;
    enter.insert("丙")?;
    assert_eq!(enter.editor()?.get_content(), "甲\n乙\n丙");

    let mut crlf = AppModel::empty()?;
    crlf.set_line_ending(LineEnding::CrLf)?;
    crlf.insert("甲\r\n乙")?;
    crlf.move_cursor_to(0, 1)?;
    crlf.editor_mut()?.move_right();
    assert_eq!(crlf.editor()?.selection.start, (1, 0));
    crlf.editor_mut()?.move_left();
    assert_eq!(crlf.editor()?.selection.start, (0, 1));

    assert!(crlf.delete()?);
    assert_eq!(crlf.editor()?.get_content(), "甲乙");
    assert!(crlf.undo()?);
    assert_eq!(crlf.editor()?.get_content(), "甲\r\n乙");
    crlf.move_cursor_to(1, 0)?;
    assert!(crlf.backspace()?);
    assert_eq!(crlf.editor()?.get_content(), "甲乙");

    let mut mixed_delete = model_with_content("a\r\nb\nc")?;
    assert_eq!(mixed_delete.line_ending(), LineEnding::CrLf);
    mixed_delete.move_cursor_to(0, 1)?;
    assert!(mixed_delete.delete()?);
    assert_eq!(mixed_delete.editor()?.get_content(), "ab\nc");
    assert_eq!(mixed_delete.line_ending(), LineEnding::Lf);
    assert_eq!(
        AppView::new(&mixed_delete, 4)?.options().line_ending,
        UiLineEnding::Lf
    );
    mixed_delete.editor_mut()?.move_to_end();
    mixed_delete.insert_newline()?;
    assert_eq!(mixed_delete.editor()?.get_content(), "ab\nc\n");

    let mut mixed_replace = model_with_content("a\r\nb\nc")?;
    mixed_replace.editor_mut()?.selection = Selection::new((0, 1), (1, 0));
    mixed_replace.insert("X")?;
    assert_eq!(mixed_replace.editor()?.get_content(), "aXb\nc");
    assert_eq!(mixed_replace.line_ending(), LineEnding::Lf);
    assert_eq!(
        AppView::new(&mixed_replace, 4)?.options().line_ending,
        UiLineEnding::Lf
    );
    Ok(())
}

#[test]
fn search_covers_closed_and_unsynced_notes_and_invalidates_equal_length_edits() -> Result<()> {
    let mut workspace = Workspace::new("Search workspace");
    let mut active_document = Document::new("Active");
    let mut active_block = Block::new("text");
    active_block.set_content("old active body");
    active_document.add_block(active_block);
    workspace.add_document(active_document);

    let mut closed_document = Document::new("Closed");
    let mut closed_block = Block::new("text");
    closed_block.set_content("closed needle");
    closed_document.add_block(closed_block);
    workspace.add_document(closed_document);

    let mut model = AppModel::from_workspace(workspace)?;
    let closed_id = model.workspace().documents[1].id.clone();
    assert!(model.close_document(1)?);
    assert!(!model.open_document_ids().contains(&closed_id));

    model.select_all()?;
    model.insert("前🙂needle")?;
    assert_eq!(
        model.workspace().documents[0].blocks[0].content,
        "old active body",
        "search setup must remain unsynchronized"
    );

    model.refresh_search("needle")?;
    let search_view = AppView::new(&model, 4)?;
    let initial_results = (0..search_view.search_result_count())
        .map(|index| {
            search_view
                .search_result(index)
                .context("search result count exposed a missing result")
        })
        .collect::<Result<Vec<_>>>()?;
    assert_eq!(initial_results.len(), 2);
    assert_eq!(
        (
            initial_results[0].document_index,
            initial_results[0].line,
            initial_results[0].column
        ),
        (0, 0, 2)
    );
    assert_eq!(
        (
            initial_results[1].document_index,
            initial_results[1].line,
            initial_results[1].column
        ),
        (1, 0, 7)
    );

    model.select_all()?;
    model.insert("前🙂planet")?;
    model.refresh_search("needle")?;
    let search_view = AppView::new(&model, 4)?;
    let updated_results = (0..search_view.search_result_count())
        .map(|index| {
            search_view
                .search_result(index)
                .context("search result count exposed a missing result")
        })
        .collect::<Result<Vec<_>>>()?;
    assert_eq!(updated_results.len(), 1);
    assert_eq!(updated_results[0].document_index, 1);

    model.select_search_result(0)?;
    assert_eq!(model.workspace().current_document_index, 1);
    assert!(model.open_document_ids().contains(&closed_id));
    assert_eq!(model.editor()?.selection.start, (0, 7));
    Ok(())
}

#[test]
fn offscreen_shell_routes_notes_search_and_closed_result_selection() -> Result<()> {
    let mut model = AppModel::empty()?;
    model.insert("ordinary note")?;
    model.new_document()?;
    model.insert("closed needle")?;
    let closed_id = active_document_id(&model)?.to_owned();
    assert!(model.close_document(1)?);

    let mut shell = ShellState::default();
    let mut renderer = offscreen_renderer(1000.0, 650.0, &shell)?;
    let mut hits = render_shell(&model, &mut shell, &mut renderer, 4)?;

    let action = click_target(&mut shell, &hits, UiAction::ShowSearch)?;
    assert!(shell.apply_local(action));
    assert_eq!(shell.sidebar_view, SidebarView::Search);
    assert!(shell.search_focused);
    assert!(shell.search_insert("needle"));
    model.refresh_search(&shell.search_query)?;

    hits = render_shell(&model, &mut shell, &mut renderer, 4)?;
    let result_action = click_target(&mut shell, &hits, UiAction::SelectSearchResult(0))?;
    assert!(!shell.apply_local(result_action));
    let UiAction::SelectSearchResult(result_index) = result_action else {
        anyhow::bail!("search result click returned {result_action:?}");
    };
    model.select_search_result(result_index)?;
    assert_eq!(active_document_id(&model)?, closed_id);
    assert!(model.open_document_ids().contains(&closed_id));

    hits = render_shell(&model, &mut shell, &mut renderer, 4)?;
    let action = click_target(&mut shell, &hits, UiAction::ShowNotes)?;
    assert!(shell.apply_local(action));
    assert_eq!(shell.sidebar_view, SidebarView::Notes);

    hits = render_shell(&model, &mut shell, &mut renderer, 4)?;
    let note_action = click_target(&mut shell, &hits, UiAction::SelectDocument(0))?;
    assert!(!shell.apply_local(note_action));
    let UiAction::SelectDocument(document_index) = note_action else {
        anyhow::bail!("note row click returned {note_action:?}");
    };
    model.select_document(document_index)?;
    assert_eq!(model.workspace().current_document_index, 0);
    Ok(())
}

#[test]
fn offscreen_note_list_stays_stable_when_switching_and_reopening_documents() -> Result<()> {
    let mut workspace = Workspace::new("Notes");
    for (name, count) in [("Inbox", 64), ("Snippets", 1), ("Today", 1)] {
        let mut document = Document::new(name);
        for index in 0..count {
            let mut block = Block::new("text");
            block.set_content(format!("{name} block {index}"));
            document.add_block(block);
        }
        workspace.add_document(document);
    }

    for scale in [1.0, 2.0] {
        let mut model = AppModel::from_workspace(workspace.clone())?;
        model.select_document(0)?;
        model.close_document(2)?;
        let mut shell = ShellState::default();
        let mut renderer =
            UiRenderer::offscreen(1100.0, 650.0, scale, shell.theme).map_err(anyhow::Error::msg)?;
        let layout = shell.layout(1100.0, 650.0);
        let note_rows = |hits: &[HitRegion]| {
            hits.iter()
                .copied()
                .filter(|(rect, target)| {
                    layout
                        .tree
                        .contains(rect.x + rect.w / 2.0, rect.y + rect.h / 2.0)
                        && matches!(target, UiAction::SelectDocument(_))
                })
                .collect::<Vec<_>>()
        };

        let hits = render_shell(&model, &mut shell, &mut renderer, 4)?;
        let original_rows = note_rows(&hits);
        assert_eq!(original_rows.len(), 3);
        assert_eq!(shell.max_sidebar_scroll_y(), 0.0);
        assert!(!hits.iter().any(|(rect, target)| {
            layout
                .tree
                .contains(rect.x + rect.w / 2.0, rect.y + rect.h / 2.0)
                && matches!(target, UiAction::SelectBlock(_))
        }));

        model.select_document(1)?;
        let hits = render_shell(&model, &mut shell, &mut renderer, 4)?;
        assert_eq!(note_rows(&hits), original_rows);
        assert_eq!(shell.max_sidebar_scroll_y(), 0.0);

        let (row, target) = original_rows[2];
        assert_eq!(target, UiAction::SelectDocument(2));
        assert_eq!(
            shell.pointer_down(row.x + row.w / 2.0, row.y + row.h / 2.0),
            Some(target)
        );
        model.select_document(2)?;
        assert_eq!(model.workspace().current_document_index, 2);
        assert!(model
            .open_document_ids()
            .contains(&model.workspace().documents[2].id));
        assert_eq!(model.editor()?.get_content(), "Today block 0");

        let hits = render_shell(&model, &mut shell, &mut renderer, 4)?;
        assert_eq!(note_rows(&hits), original_rows);
        for action in [
            UiAction::ToggleLanguageMenu,
            UiAction::ToggleLineEndingMenu,
            UiAction::ToggleIndentMenu,
        ] {
            let (x, y) = hit_center(&hits, action)?;
            assert!(layout.status.contains(x, y));
        }
    }
    Ok(())
}

#[test]
fn offscreen_blocks_route_padding_empty_rows_boundaries_and_caret_after_scroll() -> Result<()> {
    let mut document = Document::new("Blocks");
    for content in [
        "stored first",
        "",
        "",
        "middle",
        "filler 4",
        "filler 5",
        "filler 6",
        "filler 7",
        "filler 8",
        "filler 9",
        "filler 10",
        "filler 11",
        "filler 12",
        "tail",
    ] {
        let mut block = Block::new("text");
        block.set_content(content);
        document.add_block(block);
    }
    let tail_index = document.blocks.len() - 1;
    let mut workspace = Workspace::new("Block geometry");
    workspace.add_document(document);

    for scale in [1.0_f32, 2.0] {
        let mut model = AppModel::from_workspace(workspace.clone())?;
        model.select_all()?;
        model.insert("active\nunsynced\nlines")?;
        assert_eq!(
            model.workspace().documents[0].blocks[0].content,
            "stored first",
            "active editor setup must remain unsynchronized"
        );

        let (width, height) = (820.0, 360.0);
        let mut shell = ShellState::default();
        let mut renderer =
            UiRenderer::offscreen(width, height, scale, shell.theme).map_err(anyhow::Error::msg)?;
        let hits = render_shell(&model, &mut shell, &mut renderer, 4)?;
        let layout = shell.layout(width, height);
        assert!(shell.max_scroll_y() > 0.0);

        let first_block = hit_rect(&hits, UiAction::SelectBlock(0))?;
        let first_row = editor_row_rect(&hits, 0, 0)?;
        let first_last_row = editor_row_rect(&hits, 0, 2)?;
        assert!(first_row.y > first_block.y);
        assert!(first_last_row.bottom() < first_block.bottom());
        assert_eq!(
            click_target(
                &mut shell,
                &hits,
                UiAction::EditorPosition {
                    block_index: 0,
                    line: 0,
                    column: 0,
                },
            )?,
            UiAction::EditorPosition {
                block_index: 0,
                line: 0,
                column: 0,
            }
        );
        let first_x = first_block.x + first_block.w * 0.75;
        assert_eq!(
            shell.pointer_down(first_x, (first_block.y + first_row.y) / 2.0),
            Some(UiAction::SelectBlock(0))
        );
        assert_eq!(
            shell.pointer_down(
                first_x,
                (first_last_row.bottom() + first_block.bottom()) / 2.0,
            ),
            Some(UiAction::SelectBlock(0))
        );

        let first_empty = hit_rect(&hits, UiAction::SelectBlock(1))?;
        let first_empty_row = editor_row_rect(&hits, 1, 0)?;
        let second_empty = hit_rect(&hits, UiAction::SelectBlock(2))?;
        let second_empty_row = editor_row_rect(&hits, 2, 0)?;
        assert!(first_empty_row.h > 0.0);
        assert!((first_empty_row.h - second_empty_row.h).abs() < 0.01);
        assert!(first_empty.h > first_empty_row.h);
        assert!((first_empty.h - second_empty.h).abs() < 0.01);
        assert!((first_empty.bottom() - second_empty.y).abs() < 0.01);

        let empty_x = first_empty.x + first_empty.w * 0.75;
        let first_empty_padding = shell
            .pointer_down(empty_x, (first_empty.y + first_empty_row.y) / 2.0)
            .context("empty-block top padding was not clickable")?;
        assert_eq!(first_empty_padding, UiAction::SelectBlock(1));
        assert_eq!(
            shell.pointer_down(
                empty_x,
                (first_empty_row.bottom() + first_empty.bottom()) / 2.0,
            ),
            Some(UiAction::SelectBlock(1))
        );
        let second_empty_body = click_target(
            &mut shell,
            &hits,
            UiAction::EditorPosition {
                block_index: 2,
                line: 0,
                column: 0,
            },
        )?;

        let boundary_x = first_empty.x + first_empty.w * 0.75;
        assert_eq!(
            shell.pointer_down(boundary_x, second_empty.y - 0.25),
            Some(UiAction::SelectBlock(1))
        );
        assert_eq!(
            shell.pointer_down(boundary_x, second_empty.y),
            Some(UiAction::SelectBlock(2))
        );

        let bottom_pad = first_block.bottom() - first_last_row.bottom();
        assert!(bottom_pad > 0.0);
        shell.scroll_y = first_last_row.bottom() - layout.editor_viewport.y + bottom_pad / 2.0;
        let padding_hits = render_shell(&model, &mut shell, &mut renderer, 4)?;
        let clipped_padding = hit_rect(&padding_hits, UiAction::SelectBlock(0))?;
        assert!(clipped_padding.h > 0.0);
        assert!(!padding_hits
            .iter()
            .any(|(_, target)| matches!(target, UiAction::EditorPosition { block_index: 0, .. })));
        assert_eq!(
            shell.pointer_down(
                clipped_padding.x + clipped_padding.w * 0.75,
                clipped_padding.y + clipped_padding.h / 2.0,
            ),
            Some(UiAction::SelectBlock(0))
        );

        shell.scroll_y = 0.0;
        let UiAction::SelectBlock(block_index) = first_empty_padding else {
            anyhow::bail!("empty padding returned {first_empty_padding:?}");
        };
        model.select_block(block_index)?;
        assert_eq!(model.editor()?.get_content(), "");
        model.insert("padding edit")?;

        let UiAction::EditorPosition {
            block_index,
            line,
            column,
        } = second_empty_body
        else {
            anyhow::bail!("empty body returned {second_empty_body:?}");
        };
        model.select_block(block_index)?;
        model.move_cursor_to(line, column)?;
        model.insert("body edit")?;
        assert_eq!(model.editor()?.get_content(), "body edit");
        assert_eq!(
            model.workspace().documents[0].blocks[0].content,
            "active\nunsynced\nlines"
        );

        let _ = render_shell(&model, &mut shell, &mut renderer, 4)?;
        shell.scroll_y = shell.max_scroll_y();
        let bottom_hits = render_shell(&model, &mut shell, &mut renderer, 4)?;
        let tail_action = click_target(
            &mut shell,
            &bottom_hits,
            UiAction::EditorPosition {
                block_index: tail_index,
                line: 0,
                column: 0,
            },
        )?;
        let UiAction::EditorPosition {
            block_index,
            line,
            column,
        } = tail_action
        else {
            anyhow::bail!("tail body returned {tail_action:?}");
        };
        model.select_block(block_index)?;
        model.move_cursor_to(line, column)?;
        model.insert("x")?;
        assert_eq!(model.editor()?.get_content(), "xtail");
        assert_eq!(
            model.workspace().documents[0].blocks[1].content,
            "padding edit"
        );
        assert_eq!(
            model.workspace().documents[0].blocks[2].content,
            "body edit"
        );

        shell.scroll_y = 0.0;
        shell.request_reveal_caret();
        let revealed_hits = render_shell(&model, &mut shell, &mut renderer, 4)?;
        assert!(shell.scroll_y > 0.0);
        assert!(shell.scroll_y <= shell.max_scroll_y());
        let caret = shell.caret_rect().context("paint did not retain a caret")?;
        let viewport = shell.layout(width, height).editor_viewport;
        assert!(viewport.contains(caret.x, caret.y));
        assert!(caret.bottom() <= viewport.bottom());
        let tail_row = editor_row_rect(&revealed_hits, tail_index, 0)?;
        assert!(caret.y >= tail_row.y);
        assert!(caret.bottom() <= tail_row.bottom());
        assert!(matches!(
            shell.pointer_down(caret.x, caret.y + caret.h / 2.0),
            Some(UiAction::EditorPosition {
                block_index,
                line: 0,
                ..
            }) if block_index == tail_index
        ));
    }
    Ok(())
}

#[test]
fn adaptive_gutter_uses_offscreen_and_unsynced_line_counts_without_horizontal_jumps() -> Result<()>
{
    let mut document = Document::new("Adaptive gutter");
    let mut short = Block::new("text");
    short.set_content("short");
    document.add_block(short);
    for index in 0..12 {
        let mut filler = Block::new("text");
        filler.set_content(format!("filler {index}"));
        document.add_block(filler);
    }
    let long_index = document.blocks.len();
    let mut long = Block::new("text");
    long.set_content(format!("{}last", "long\n".repeat(1000)));
    document.add_block(long);
    let mut workspace = Workspace::new("Gutter geometry");
    workspace.add_document(document);

    let mut logical_text_x: Option<f32> = None;
    for scale in [1.0_f32, 2.0] {
        let (width, height) = (820.0, 360.0);

        let compact_model = model_with_content("short")?;
        let mut compact_shell = ShellState::default();
        let mut compact_renderer = UiRenderer::offscreen(width, height, scale, compact_shell.theme)
            .map_err(anyhow::Error::msg)?;
        let compact_hits =
            render_shell(&compact_model, &mut compact_shell, &mut compact_renderer, 4)?;
        let compact_text = hit_rect(
            &compact_hits,
            UiAction::EditorPosition {
                block_index: 0,
                line: 0,
                column: 0,
            },
        )?;

        let mut model = AppModel::from_workspace(workspace.clone())?;
        model.move_cursor_to(0, 0)?;
        let mut shell = ShellState::default();
        let mut renderer =
            UiRenderer::offscreen(width, height, scale, shell.theme).map_err(anyhow::Error::msg)?;
        let initial_hits = render_shell(&model, &mut shell, &mut renderer, 4)?;
        assert!(!initial_hits.iter().any(|(_, action)| matches!(
            action,
            UiAction::EditorPosition { block_index, .. } if *block_index == long_index
        )));
        let initial_text = hit_rect(
            &initial_hits,
            UiAction::EditorPosition {
                block_index: 0,
                line: 0,
                column: 0,
            },
        )?;
        assert!(
            initial_text.x > compact_text.x,
            "an offscreen 1,001-line block must reserve a wider gutter"
        );
        let initial_caret = shell
            .caret_rect()
            .context("initial caret was not painted")?;
        assert!((initial_caret.x - initial_text.x).abs() < 0.51);
        click_target(
            &mut shell,
            &initial_hits,
            UiAction::EditorPosition {
                block_index: 0,
                line: 0,
                column: 0,
            },
        )?;

        if let Some(previous_x) = logical_text_x {
            assert!(
                (initial_text.x - previous_x).abs() < 0.51,
                "logical text x changed between 1x and 2x renderers"
            );
        } else {
            logical_text_x = Some(initial_text.x);
        }

        assert!(model.select_block(long_index)?);
        model.move_cursor_to(1000, 0)?;
        shell.request_reveal_caret();
        let scrolled_hits = render_shell(&model, &mut shell, &mut renderer, 4)?;
        assert!(shell.scroll_y > 0.0);
        let long_text = hit_rect(
            &scrolled_hits,
            UiAction::EditorPosition {
                block_index: long_index,
                line: 1000,
                column: 0,
            },
        )?;
        let long_caret = shell
            .caret_rect()
            .context("scrolled caret was not painted")?;
        assert!((long_text.x - initial_text.x).abs() < 0.01);
        assert!((long_caret.x - long_text.x).abs() < 0.51);
        assert_eq!(
            shell.pointer_down(long_caret.x, long_caret.y + long_caret.h / 2.0),
            Some(UiAction::EditorPosition {
                block_index: long_index,
                line: 1000,
                column: 0,
            })
        );

        assert!(model.select_block(0)?);
        model.move_cursor_to(0, 0)?;
        shell.request_reveal_caret();
        let returned_hits = render_shell(&model, &mut shell, &mut renderer, 4)?;
        let returned_text = hit_rect(
            &returned_hits,
            UiAction::EditorPosition {
                block_index: 0,
                line: 0,
                column: 0,
            },
        )?;
        assert!((returned_text.x - initial_text.x).abs() < 0.01);

        let mut threshold_model = model_with_content(&format!("{}stored", "stored\n".repeat(98)))?;
        let mut threshold_shell = ShellState::default();
        let mut threshold_renderer =
            UiRenderer::offscreen(width, height, scale, threshold_shell.theme)
                .map_err(anyhow::Error::msg)?;
        let before_hits = render_shell(
            &threshold_model,
            &mut threshold_shell,
            &mut threshold_renderer,
            4,
        )?;
        let before_text = hit_rect(
            &before_hits,
            UiAction::EditorPosition {
                block_index: 0,
                line: 0,
                column: 0,
            },
        )?;
        threshold_model.select_all()?;
        threshold_model.insert(format!("{}edited", "edited\n".repeat(99)))?;
        assert_eq!(
            threshold_model.workspace().documents[0].blocks[0]
                .content
                .lines()
                .count(),
            99,
            "the threshold setup must remain unsynchronized"
        );
        let after_hits = render_shell(
            &threshold_model,
            &mut threshold_shell,
            &mut threshold_renderer,
            4,
        )?;
        let after_text = hit_rect(
            &after_hits,
            UiAction::EditorPosition {
                block_index: 0,
                line: 0,
                column: 0,
            },
        )?;
        assert!(
            after_text.x > before_text.x,
            "unsynchronized active-editor line count must widen the gutter"
        );
    }
    Ok(())
}

#[test]
fn offscreen_status_menus_route_language_newline_and_indent_at_multiple_sizes() -> Result<()> {
    let mut model = AppModel::empty()?;
    model.insert("line one\nline two")?;
    let mut indent_spaces = 4;
    let cases: [(f32, f32, &'static str, UiLineEnding, u8); 2] = [
        (720.0, 480.0, "rust", UiLineEnding::CrLf, 2),
        (1180.0, 760.0, "python", UiLineEnding::Lf, 8),
    ];

    for (width, height, language, ending, indent) in cases {
        let mut shell = ShellState::default();
        let mut renderer = offscreen_renderer(width, height, &shell)?;
        let mut hits = render_shell(&model, &mut shell, &mut renderer, indent_spaces)?;

        let toggle = click_target(&mut shell, &hits, UiAction::ToggleLanguageMenu)?;
        assert!(shell.apply_local(toggle));
        assert!(shell.language_menu_insert(language));
        hits = render_shell(&model, &mut shell, &mut renderer, indent_spaces)?;
        let language_action = click_target(&mut shell, &hits, UiAction::SetLanguage(language))?;
        assert!(!shell.apply_local(language_action));
        let UiAction::SetLanguage(selected_language) = language_action else {
            anyhow::bail!("language menu returned {language_action:?}");
        };
        model.set_language(selected_language)?;

        hits = render_shell(&model, &mut shell, &mut renderer, indent_spaces)?;
        let toggle = click_target(&mut shell, &hits, UiAction::ToggleLineEndingMenu)?;
        assert!(shell.apply_local(toggle));
        hits = render_shell(&model, &mut shell, &mut renderer, indent_spaces)?;
        let ending_action = click_target(&mut shell, &hits, UiAction::SetLineEnding(ending))?;
        assert!(!shell.apply_local(ending_action));
        let UiAction::SetLineEnding(selected_ending) = ending_action else {
            anyhow::bail!("line-ending menu returned {ending_action:?}");
        };
        model.set_line_ending(match selected_ending {
            UiLineEnding::Lf => LineEnding::Lf,
            UiLineEnding::CrLf => LineEnding::CrLf,
        })?;

        hits = render_shell(&model, &mut shell, &mut renderer, indent_spaces)?;
        let toggle = click_target(&mut shell, &hits, UiAction::ToggleIndentMenu)?;
        assert!(shell.apply_local(toggle));
        hits = render_shell(&model, &mut shell, &mut renderer, indent_spaces)?;
        let indent_action = click_target(
            &mut shell,
            &hits,
            UiAction::SetIndent(UiIndentStyle::Spaces(indent)),
        )?;
        assert!(!shell.apply_local(indent_action));
        let UiAction::SetIndent(UiIndentStyle::Spaces(selected_indent)) = indent_action else {
            anyhow::bail!("indent menu returned {indent_action:?}");
        };
        indent_spaces = selected_indent;

        let view = AppView::new(&model, indent_spaces)?;
        assert_eq!(
            model
                .workspace()
                .current_document()
                .and_then(Document::current_block)
                .context("active block disappeared")?
                .language,
            language
        );
        assert_eq!(view.options().line_ending, ending);
        assert_eq!(view.options().indent, UiIndentStyle::Spaces(indent));
    }
    Ok(())
}

#[test]
fn offscreen_tab_close_and_drag_emit_stable_workspace_actions() -> Result<()> {
    let mut model = AppModel::empty()?;
    model.insert("first")?;
    let first_id = active_document_id(&model)?.to_owned();
    model.new_document()?;
    model.insert("second")?;
    let second_id = active_document_id(&model)?.to_owned();
    model.new_document()?;
    model.insert("third")?;
    let third_id = active_document_id(&model)?.to_owned();
    model.select_document(1)?;

    let mut shell = ShellState::default();
    let mut renderer = offscreen_renderer(1200.0, 700.0, &shell)?;
    let mut hits = render_shell(&model, &mut shell, &mut renderer, 4)?;
    let source = hit_center(&hits, UiAction::SelectDocument(1))?;
    let target = hit_center(&hits, UiAction::SelectDocument(0))?;

    assert_eq!(
        shell.pointer_down(source.0, source.1),
        Some(UiAction::SelectDocument(1))
    );
    assert!(shell.pointer_moved(target.0, target.1));
    let drag_action = shell
        .pointer_up(target.0, target.1)
        .context("tab drag did not produce a reorder action")?;
    assert_eq!(drag_action, UiAction::ReorderDocument { from: 1, to: 0 });
    let UiAction::ReorderDocument { from, to } = drag_action else {
        anyhow::bail!("tab drag returned {drag_action:?}");
    };
    model.reorder_document(from, to)?;
    assert_eq!(
        model.open_document_ids(),
        &[second_id.clone(), first_id, third_id.clone()]
    );
    assert_eq!(active_document_id(&model)?, second_id);

    hits = render_shell(&model, &mut shell, &mut renderer, 4)?;
    let close_action = click_target(&mut shell, &hits, UiAction::CloseDocument(2))?;
    assert!(!shell.apply_local(close_action));
    let UiAction::CloseDocument(document_index) = close_action else {
        anyhow::bail!("tab close returned {close_action:?}");
    };
    model.close_document(document_index)?;
    assert!(!model.open_document_ids().contains(&third_id));
    assert_eq!(model.workspace().documents[2].blocks[0].content, "third");
    assert_eq!(active_document_id(&model)?, second_id);
    Ok(())
}
