use anyhow::Result;
use jotray::model::{AppModel, PersistentSession, DEFAULT_WINDOW_SIZE};
use jotray::ui_bridge::AppView;
use jotray_core::{Config, LanguageMode};
use jotray_ui::UiModel;
use tempfile::TempDir;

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
