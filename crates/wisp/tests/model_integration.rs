use anyhow::Result;
use tempfile::TempDir;
use wisp::model::{AppModel, PersistentSession, DEFAULT_WINDOW_SIZE};
use wisp::ui_bridge::AppView;
use wisp_core::{Config, LanguageMode};
use wisp_ui::UiModel;

#[test]
fn first_run_stays_in_memory_until_a_successful_save() -> Result<()> {
    let directory = TempDir::new()?;
    let mut session = PersistentSession::load(Some(directory.path()))?;

    assert_eq!(
        (session.config.window_width, session.config.window_height),
        DEFAULT_WINDOW_SIZE
    );
    assert_eq!(session.model.workspace().document_count(), 1);
    assert!(!directory.path().join("config.toml").exists());
    assert_eq!(
        std::fs::read_dir(directory.path().join("workspaces"))?.count(),
        0
    );

    session.model.insert("first local note")?;
    assert!(session.save()?);
    let workspace_id = session.model.workspace().id.clone();
    assert!(directory.path().join("config.toml").is_file());
    assert!(directory
        .path()
        .join("workspaces")
        .join(workspace_id)
        .is_dir());

    let reloaded = PersistentSession::load(Some(directory.path()))?;
    assert_eq!(reloaded.model.editor()?.get_content(), "first local note");
    Ok(())
}

#[test]
fn malformed_config_is_reported_without_replacement() -> Result<()> {
    let directory = TempDir::new()?;
    let config_path = directory.path().join("config.toml");
    let malformed = b"theme = [ definitely not valid TOML";
    std::fs::write(&config_path, malformed)?;

    let error = PersistentSession::load(Some(directory.path())).err();
    assert!(error.is_some());
    assert_eq!(std::fs::read(&config_path)?, malformed);
    assert_eq!(
        std::fs::read_dir(directory.path().join("workspaces"))?.count(),
        0
    );
    Ok(())
}

#[test]
fn configured_missing_workspace_is_not_silently_replaced() -> Result<()> {
    let directory = TempDir::new()?;
    let config_path = directory.path().join("config.toml");
    let mut config = Config::default();
    config.set_last_workspace("missing-workspace");
    config.save_to_file(&config_path)?;
    let before = std::fs::read(&config_path)?;

    let error = PersistentSession::load(Some(directory.path())).err();
    assert!(error.is_some());
    assert_eq!(std::fs::read(&config_path)?, before);
    assert!(!directory
        .path()
        .join("workspaces")
        .join("missing-workspace")
        .exists());
    Ok(())
}

#[test]
fn partial_save_failure_stays_dirty_and_can_be_retried() -> Result<()> {
    let directory = TempDir::new()?;
    let mut session = PersistentSession::load(Some(directory.path()))?;
    session.model.insert("recover me")?;

    let blocked_config = directory.path().join("config.toml");
    std::fs::create_dir(&blocked_config)?;
    assert!(session.save().is_err());
    assert!(session.needs_save());

    std::fs::remove_dir(&blocked_config)?;
    assert!(session.save()?);
    assert!(!session.needs_save());
    let reloaded = PersistentSession::load(Some(directory.path()))?;
    assert_eq!(reloaded.model.editor()?.get_content(), "recover me");
    Ok(())
}

#[test]
fn manual_filename_like_language_survives_save_until_auto_is_explicitly_enabled() -> Result<()> {
    const MANUAL_HINT: &str = "Dockerfile.py";
    const FIRST_JSON: &str = r#"{"kind":"json","ok":true}"#;
    const SECOND_JSON: &str = r#"{"kind":"json","ok":null}"#;

    assert_eq!(FIRST_JSON.len(), SECOND_JSON.len());
    let directory = TempDir::new()?;
    let mut session = PersistentSession::load(Some(directory.path()))?;
    session.model.set_language(MANUAL_HINT)?;
    session.model.insert(FIRST_JSON)?;
    assert!(session.save()?);

    let mut reloaded = PersistentSession::load(Some(directory.path()))?;
    let block = &reloaded.model.workspace().documents[0].blocks[0];
    assert_eq!(block.language, MANUAL_HINT);
    assert_eq!(block.language_mode, LanguageMode::Manual);
    assert_eq!(block.content, FIRST_JSON);
    {
        let view = AppView::from_config(&reloaded.model, &reloaded.config)?;
        let projected = view.block(0, 0).expect("saved block must be projected");
        assert_eq!(projected.language, MANUAL_HINT);
        assert!(!projected.language_auto);
    }

    reloaded.model.select_all()?;
    reloaded.model.insert(SECOND_JSON)?;
    assert_eq!(reloaded.model.editor()?.get_content(), SECOND_JSON);
    assert!(reloaded.save()?);

    let mut reloaded = PersistentSession::load(Some(directory.path()))?;
    let block = &reloaded.model.workspace().documents[0].blocks[0];
    assert_eq!(block.language, MANUAL_HINT);
    assert_eq!(block.language_mode, LanguageMode::Manual);
    assert_eq!(block.content, SECOND_JSON);
    {
        let view = AppView::from_config(&reloaded.model, &reloaded.config)?;
        let projected = view.block(0, 0).expect("reloaded block must be projected");
        assert_eq!(projected.language, MANUAL_HINT);
        assert!(!projected.language_auto);
    }

    reloaded.model.set_language_auto()?;
    let block = &reloaded.model.workspace().documents[0].blocks[0];
    assert_eq!(block.language, MANUAL_HINT);
    assert_eq!(block.language_mode, LanguageMode::Auto);
    assert!(reloaded.save()?);

    let final_reload = PersistentSession::load(Some(directory.path()))?;
    let block = &final_reload.model.workspace().documents[0].blocks[0];
    assert_eq!(block.language, MANUAL_HINT);
    assert_eq!(block.language_mode, LanguageMode::Auto);
    assert_eq!(block.content, SECOND_JSON);
    Ok(())
}

#[test]
fn switching_notes_and_blocks_synchronizes_text_and_keeps_undo_per_block() -> Result<()> {
    let mut model = AppModel::empty()?;
    model.insert("alpha")?;
    model.new_document()?;
    assert_eq!(model.workspace().documents[0].blocks[0].content, "alpha");

    model.insert("beta")?;
    model.select_document(0)?;
    assert_eq!(model.editor()?.get_content(), "alpha");
    model.insert("!")?;
    model.new_block()?;
    assert_eq!(model.workspace().documents[0].blocks[0].content, "alpha!");

    model.insert("second block")?;
    model.select_block(0)?;
    assert!(model.undo()?);
    assert_eq!(model.editor()?.get_content(), "alpha");
    assert!(!model.select_block(0)?);

    model.select_block(1)?;
    assert_eq!(model.editor()?.get_content(), "second block");
    model.select_document(1)?;
    assert_eq!(model.editor()?.get_content(), "beta");
    Ok(())
}

#[test]
fn cross_block_cursor_navigation_moves_seamlessly_between_adjacent_blocks() -> Result<()> {
    let mut model = AppModel::empty()?;
    model.insert("first line\nsecond line")?;
    model.new_block()?;
    model.insert("block2 line1\nblock2 line2")?;

    // Start at block 1, line 0, col 3 -> ArrowUp crosses to block 0 last line, col 3.
    model.move_cursor_to(0, 3)?;
    assert!(model.move_up_across_blocks()?);
    assert_eq!(
        model
            .workspace()
            .current_document()
            .unwrap()
            .current_block_index,
        0
    );
    assert_eq!(model.editor()?.selection.end, (1, 3));

    // ArrowUp inside block 0 stays in block 0.
    assert!(!model.move_up_across_blocks()?);
    assert_eq!(model.editor()?.selection.end, (0, 3));

    // ArrowDown twice: first stays in block 0, second crosses to block 1 line 0.
    assert!(!model.move_down_across_blocks()?);
    assert!(model.move_down_across_blocks()?);
    assert_eq!(
        model
            .workspace()
            .current_document()
            .unwrap()
            .current_block_index,
        1
    );
    assert_eq!(model.editor()?.selection.end, (0, 3));

    // ArrowLeft at (0, 0) crosses to end of previous block; ArrowRight at end crosses back.
    model.move_cursor_to(0, 0)?;
    assert!(model.move_left_across_blocks()?);
    assert_eq!(
        model
            .workspace()
            .current_document()
            .unwrap()
            .current_block_index,
        0
    );
    assert!(model.move_right_across_blocks()?);
    assert_eq!(
        model
            .workspace()
            .current_document()
            .unwrap()
            .current_block_index,
        1
    );
    assert_eq!(model.editor()?.selection.end, (0, 0));
    Ok(())
}

#[test]
fn delete_block_rename_and_delete_document_persist_and_clean_up_files() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let mut session = PersistentSession::load(Some(directory.path()))?;
    session.model.insert("block zero")?;
    session.model.new_block()?;
    session.model.insert("block one")?;
    let removed_block_id = session.model.workspace().documents[0].blocks[1].id.clone();
    session.set_word_wrap(false);
    assert!(session.save()?);

    let ws_id = session.model.workspace().id.clone();
    let removed_block_path = directory
        .path()
        .join("workspaces")
        .join(&ws_id)
        .join(format!("block_{removed_block_id}.txt"));
    assert!(removed_block_path.exists());

    // Delete second block and verify file cleanup on save.
    assert!(session.model.delete_block(1)?);
    assert_eq!(session.model.workspace().documents[0].blocks.len(), 1);
    assert!(session.save()?);
    assert!(!removed_block_path.exists());

    // Deleting the sole remaining block clears its content with undo preserved.
    assert!(session.model.delete_current_block()?);
    assert_eq!(session.model.editor()?.get_content(), "");
    assert!(session.model.undo()?);
    assert_eq!(session.model.editor()?.get_content(), "block zero");

    // Rename note and reject blank names.
    assert!(!session.model.rename_document(0, "   ")?);
    assert!(session.model.rename_document(0, "  Daily Scratch  ")?);
    assert!(session.save()?);

    let mut reloaded = PersistentSession::load(Some(directory.path()))?;
    assert_eq!(
        reloaded.model.workspace().documents[0].name,
        "Daily Scratch"
    );
    assert!(!reloaded.config.word_wrap);

    // Delete the last document and ensure AppView projects an empty state safely.
    let doc0_block_id = reloaded.model.workspace().documents[0].blocks[0].id.clone();
    assert!(reloaded.model.delete_document(0)?.is_some());
    assert!(reloaded.model.workspace().documents.is_empty());
    let view = AppView::from_config(&reloaded.model, &reloaded.config)?;
    assert_eq!(view.document_count(), 0);
    assert!(view.active_editor().is_none());
    assert!(reloaded.save()?);
    let doc0_block_path = directory
        .path()
        .join("workspaces")
        .join(&ws_id)
        .join(format!("block_{doc0_block_id}.txt"));
    assert!(!doc0_block_path.exists());

    // Creating a new note after deleting all notes works cleanly.
    reloaded.model.new_document()?;
    reloaded.model.insert("fresh")?;
    assert_eq!(reloaded.model.editor()?.get_content(), "fresh");
    Ok(())
}
