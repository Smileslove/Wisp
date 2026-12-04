use anyhow::{Context, Result};
use tempfile::TempDir;
use wisp::model::PersistentSession;

#[test]
fn settings_only_save_preserves_note_files_and_ignores_unchanged_values() -> Result<()> {
    let directory = TempDir::new()?;
    let mut session = PersistentSession::load(Some(directory.path()))?;
    session.model.insert("stable note")?;
    assert!(session.save()?);

    let workspace_id = session.model.workspace().id.clone();
    let block_id = session.model.workspace().documents[0].blocks[0].id.clone();
    let block_path = directory
        .path()
        .join("workspaces")
        .join(workspace_id)
        .join(format!("block_{block_id}.txt"));
    let note_before = std::fs::read(&block_path)?;

    session.set_editor_font_size(18);
    session.set_editor_line_height_percent(200);
    session.set_editor_font_family("Menlo");
    session.set_ui_font_family("PingFang SC");
    session.set_ui_font_size(16);
    session.set_line_numbers(false);
    session.set_sidebar_visible(false);
    assert!(session.needs_save());

    let pending = session
        .prepare_save()?
        .context("changed settings did not produce a save")?;
    let completion = pending.write();
    let stats = completion
        .result
        .as_ref()
        .map_err(|error| anyhow::anyhow!(error.clone()))?;
    assert_eq!(stats.blocks_written, 0);
    assert_eq!(stats.bytes_written, 0);
    assert_eq!(std::fs::read(&block_path)?, note_before);

    session.complete_save(&completion)?;
    assert!(!session.needs_save());

    let mut reloaded = PersistentSession::load(Some(directory.path()))?;
    assert_eq!(reloaded.config.font_size, 18);
    assert_eq!(reloaded.config.line_height_percent, 200);
    assert_eq!(reloaded.config.editor_font_family, "Menlo");
    assert_eq!(reloaded.config.ui_font_family, "PingFang SC");
    assert_eq!(reloaded.config.ui_font_size, 16);
    assert!(!reloaded.config.show_line_numbers);
    assert!(!reloaded.config.sidebar_visible);
    assert_eq!(reloaded.model.editor()?.get_content(), "stable note");
    assert!(!reloaded.needs_save());

    reloaded.set_editor_font_size(18);
    reloaded.set_editor_line_height_percent(200);
    reloaded.set_editor_font_family(" Menlo ");
    reloaded.set_ui_font_family("PingFang SC");
    reloaded.set_ui_font_size(16);
    reloaded.set_line_numbers(false);
    reloaded.set_sidebar_visible(false);
    assert!(!reloaded.needs_save());
    assert!(reloaded.prepare_save()?.is_none());
    Ok(())
}

#[test]
fn stale_initial_config_completion_keeps_newer_editor_settings_dirty() -> Result<()> {
    let directory = TempDir::new()?;
    let mut session = PersistentSession::load(Some(directory.path()))?;
    let initial = session
        .prepare_save()?
        .context("first-run session did not produce its initial save")?;
    let initial_completion = initial.write();
    initial_completion
        .result
        .as_ref()
        .map_err(|error| anyhow::anyhow!(error.clone()))?;

    session.set_editor_font_size(20);
    session.set_editor_font_family("Menlo");
    session.set_ui_font_family("PingFang SC");
    session.set_ui_font_size(24);
    session.set_line_numbers(false);
    session.complete_save(&initial_completion)?;
    assert!(session.needs_save());

    let stale_disk = PersistentSession::load(Some(directory.path()))?;
    assert_eq!(stale_disk.config.font_size, 14);
    assert!(stale_disk.config.editor_font_family.is_empty());
    assert!(stale_disk.config.ui_font_family.is_empty());
    assert_eq!(stale_disk.config.ui_font_size, 14);
    assert!(stale_disk.config.show_line_numbers);

    let latest = session
        .prepare_save()?
        .context("newer editor settings were incorrectly acknowledged")?;
    let latest_completion = latest.write();
    latest_completion
        .result
        .as_ref()
        .map_err(|error| anyhow::anyhow!(error.clone()))?;
    session.complete_save(&latest_completion)?;
    assert!(!session.needs_save());

    let latest_disk = PersistentSession::load(Some(directory.path()))?;
    assert_eq!(latest_disk.config.font_size, 20);
    assert_eq!(latest_disk.config.editor_font_family, "Menlo");
    assert_eq!(latest_disk.config.ui_font_family, "PingFang SC");
    assert_eq!(latest_disk.config.ui_font_size, 24);
    assert!(!latest_disk.config.show_line_numbers);
    session.set_editor_font_family("");
    session.set_ui_font_family("");
    session.set_ui_font_size(14);
    session.save()?;
    let reset = PersistentSession::load(Some(directory.path()))?;
    assert!(reset.config.editor_font_family.is_empty());
    assert!(reset.config.ui_font_family.is_empty());
    assert_eq!(reset.config.ui_font_size, 14);
    assert_eq!(reset.config.font_size, 20);
    Ok(())
}
