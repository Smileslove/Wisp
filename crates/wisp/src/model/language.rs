//! Asynchronous incremental language detection scheduling and manual overrides.

use super::AppModel;
use anyhow::{Context, Result};
use wisp_core::{Block, Document, LanguageMode};
use wisp_editor::Editor;
use wisp_syntax::{detect_content, Language, DETECTION_MAX_BYTES};

impl AppModel {
    /// Whether at least one automatic block is waiting for content detection.
    pub(crate) fn has_pending_language_detection(&self) -> bool {
        !self.pending_language_detections.is_empty()
    }

    /// Resolve a bounded number of queued Auto blocks on the caller's idle tick.
    ///
    /// Detection is derived presentation state: this never marks metadata or body
    /// content dirty. Returns whether an effective language changed.
    pub(crate) fn refresh_language_detections(&mut self, limit: usize) -> bool {
        if limit == 0 {
            return false;
        }
        let active_id = self.active_block_id().ok().map(str::to_owned);
        let mut ids = Vec::with_capacity(limit);
        if let Some(active_id) = active_id
            .as_ref()
            .filter(|id| self.pending_language_detections.remove(*id))
        {
            ids.push(active_id.clone());
        }
        while ids.len() < limit {
            let Some(id) = self.pending_language_detections.pop_first() else {
                break;
            };
            ids.push(id);
        }
        let mut changed = false;

        for id in ids {
            let auto = self
                .block_by_id(&id)
                .is_some_and(|block| block.language_mode == LanguageMode::Auto);
            if !auto {
                self.detected_languages.remove(&id);
                continue;
            }

            let detection = if active_id.as_deref() == Some(id.as_str()) {
                self.editors.get(&id).map_or_else(
                    || {
                        self.block_by_id(&id).map_or_else(
                            || detect_content(""),
                            |block| detect_content(&block.content),
                        )
                    },
                    |editor| detect_content(&language_detection_sample(editor)),
                )
            } else {
                self.block_by_id(&id).map_or_else(
                    || detect_content(""),
                    |block| detect_content(&block.content),
                )
            };
            let previous = self.detected_languages.insert(id, detection);
            let previous_language = previous.map_or(Language::Text, |value| value.language);
            changed |= previous_language != detection.language;
        }

        changed
    }

    /// Select an explicit syntax language without changing or rewriting block text.
    ///
    /// When converting into or out of the structured `"todo"` block mode, existing content is
    /// seamlessly migrated between plain/Markdown text and structured todo storage.
    pub fn set_language(&mut self, language: &str) -> Result<()> {
        let was_todo = self
            .workspace
            .current_document()
            .and_then(Document::current_block)
            .is_some_and(|block| wisp_core::is_todo_language(&block.language));
        let will_be_todo = wisp_core::is_todo_language(language);
        if was_todo != will_be_todo {
            self.sync_active_block()?;
        }

        let mut content_migrated = false;
        let changed_block = {
            let block = self
                .workspace
                .current_document_mut()
                .and_then(Document::current_block_mut)
                .context("no active block")?;
            if block.language == language && block.language_mode == LanguageMode::Manual {
                None
            } else {
                if !was_todo && will_be_todo && !block.content.trim().is_empty() {
                    let converted =
                        wisp_core::TodoList::from_storage_str(&block.content).to_storage_string();
                    block.set_content(converted);
                    content_migrated = true;
                } else if was_todo && !will_be_todo && !block.content.trim().is_empty() {
                    let markdown =
                        wisp_core::TodoList::from_storage_str(&block.content).to_markdown_today();
                    block.set_content(markdown);
                    content_migrated = true;
                }
                block.set_language(language);
                let updated_editor =
                    content_migrated.then(|| wisp_editor::Editor::from_block(block));
                Some((block.id.clone(), updated_editor))
            }
        };
        if let Some((block_id, updated_editor)) = changed_block {
            if let Some(editor) = updated_editor {
                self.editors.insert(block_id.clone(), editor);
                self.active_unsynced = false;
                self.content_revision += 1;
            }
            self.detected_languages.remove(&block_id);
            self.pending_language_detections.remove(&block_id);
            self.mark_metadata_changed();
            self.block_revisions.insert(block_id.clone(), self.revision);
            if content_migrated {
                self.dirty_blocks.insert(block_id, self.revision);
            }
        }
        Ok(())
    }

    /// Enable automatic content-language detection for the active block.
    ///
    /// When leaving structured `"todo"` mode, migrates the stored payload to clean Markdown
    /// and resets the persisted language hint to `"text"` before queueing detection.
    pub fn set_language_auto(&mut self) -> Result<()> {
        let was_todo = self
            .workspace
            .current_document()
            .and_then(Document::current_block)
            .is_some_and(|block| wisp_core::is_todo_language(&block.language));
        if was_todo {
            self.sync_active_block()?;
        }

        let mut content_migrated = false;
        let changed_block = {
            let block = self
                .workspace
                .current_document_mut()
                .and_then(Document::current_block_mut)
                .context("no active block")?;
            if block.language_mode == LanguageMode::Auto && !was_todo {
                None
            } else {
                if was_todo {
                    if !block.content.trim().is_empty() {
                        let markdown = wisp_core::TodoList::from_storage_str(&block.content)
                            .to_markdown_today();
                        block.set_content(markdown);
                        content_migrated = true;
                    }
                    block.language = "text".to_owned();
                }
                block.enable_auto_language();
                let updated_editor =
                    content_migrated.then(|| wisp_editor::Editor::from_block(block));
                Some((block.id.clone(), updated_editor))
            }
        };
        if let Some((block_id, updated_editor)) = changed_block {
            if let Some(editor) = updated_editor {
                self.editors.insert(block_id.clone(), editor);
                self.active_unsynced = false;
                self.content_revision += 1;
            }
            self.detected_languages.remove(&block_id);
            self.mark_metadata_changed();
            self.block_revisions.insert(block_id.clone(), self.revision);
            if content_migrated {
                self.dirty_blocks.insert(block_id.clone(), self.revision);
            }
            self.pending_language_detections.insert(block_id);
        } else {
            self.queue_active_language_detection();
        }
        Ok(())
    }

    /// Runtime language used to highlight a block without changing its persisted choice.
    pub(crate) fn effective_language<'a>(&'a self, block: &'a Block) -> &'a str {
        if block.language_mode == LanguageMode::Manual {
            &block.language
        } else {
            self.detected_languages
                .get(&block.id)
                .map(|detection| detection.language.canonical_id())
                .unwrap_or(Language::Text.canonical_id())
        }
    }

    pub(super) fn queue_active_language_detection(&mut self) {
        if let Some(block) = self
            .workspace
            .current_document()
            .and_then(Document::current_block)
            .filter(|block| {
                block.language_mode == LanguageMode::Auto
                    && !self.detected_languages.contains_key(&block.id)
            })
        {
            self.pending_language_detections.insert(block.id.clone());
        }
    }

    pub(super) fn queue_current_document_auto_blocks(&mut self) {
        let ids = self
            .workspace
            .current_document()
            .into_iter()
            .flat_map(|document| &document.blocks)
            .filter(|block| {
                block.language_mode == LanguageMode::Auto
                    && !self.detected_languages.contains_key(&block.id)
            })
            .map(|block| block.id.clone())
            .collect::<Vec<_>>();
        self.pending_language_detections.extend(ids);
    }
}

fn language_detection_sample(editor: &Editor) -> String {
    if editor.content.len_bytes() <= DETECTION_MAX_BYTES {
        return editor.content.to_string();
    }

    // Include one complete character beyond the detector budget. This lets the
    // detector know the sample is truncated (important for strict JSON parsing)
    // without materializing the rest of a very large Rope.
    let mut head = String::with_capacity(DETECTION_MAX_BYTES + 4);
    for character in editor.content.chars() {
        head.push(character);
        if head.len() > DETECTION_MAX_BYTES {
            break;
        }
    }
    head
}

#[cfg(test)]
mod tests {
    use super::*;
    use wisp_core::Workspace;

    fn active_block(model: &AppModel) -> &Block {
        model
            .workspace()
            .current_document()
            .and_then(Document::current_block)
            .expect("test model has an active block")
    }

    #[test]
    fn first_run_and_new_blocks_default_to_auto_without_inheriting_manual_language() -> Result<()> {
        let mut model = AppModel::empty()?;
        assert_eq!(active_block(&model).language_mode, LanguageMode::Auto);

        model.set_language("rust")?;
        assert_eq!(active_block(&model).language_mode, LanguageMode::Manual);
        model.new_block()?;

        assert_eq!(active_block(&model).language, "text");
        assert_eq!(active_block(&model).language_mode, LanguageMode::Auto);
        Ok(())
    }

    #[test]
    fn auto_detection_changes_only_the_effective_runtime_language() -> Result<()> {
        let mut workspace = Workspace::new("Notes");
        let mut document = Document::new("Detected");
        let mut block = Block::new_auto();
        block.set_content("fn main() { println!(\"hello\"); }");
        document.add_block(block);
        workspace.add_document(document);
        let mut model = AppModel::from_workspace(workspace)?;

        assert!(!model.is_dirty());
        assert!(model.refresh_language_detections(1));
        let block = active_block(&model);
        assert_eq!(model.effective_language(block), "rust");
        assert_eq!(block.language, "text");
        assert_eq!(block.language_mode, LanguageMode::Auto);
        assert!(!model.is_dirty());
        Ok(())
    }

    #[test]
    fn first_text_detection_does_not_request_a_redundant_redraw() -> Result<()> {
        let mut model = AppModel::empty()?;

        assert!(model.has_pending_language_detection());
        assert!(!model.refresh_language_detections(1));
        assert_eq!(model.effective_language(active_block(&model)), "text");
        assert!(!model.has_pending_language_detection());
        Ok(())
    }

    #[test]
    fn manual_text_overrides_detection_until_auto_is_selected_again() -> Result<()> {
        let mut model = AppModel::empty()?;
        model.set_language("text")?;
        model.insert("fn main() { println!(\"hello\"); }")?;

        assert!(!model.has_pending_language_detection());
        assert_eq!(model.effective_language(active_block(&model)), "text");

        model.set_language_auto()?;
        assert!(model.has_pending_language_detection());
        assert!(model.refresh_language_detections(1));
        assert_eq!(model.effective_language(active_block(&model)), "rust");
        Ok(())
    }

    #[test]
    fn active_rope_detection_sample_is_bounded_without_splitting_unicode() {
        let mut editor = Editor::new();
        editor.insert("你".repeat(DETECTION_MAX_BYTES));

        let sample = language_detection_sample(&editor);

        assert!(sample.len() > DETECTION_MAX_BYTES);
        assert!(sample.is_char_boundary(sample.len()));
        assert!(sample.len() <= DETECTION_MAX_BYTES + 4);
    }

    #[test]
    fn manual_edits_do_not_delay_another_auto_blocks_pending_detection() -> Result<()> {
        let mut workspace = Workspace::new("Notes");
        let mut document = Document::new("Mixed");
        let mut automatic = Block::new_auto();
        automatic.set_content("fn main() { println!(\"hello\"); }");
        document.add_block(automatic);
        document.add_block(Block::new("text"));
        document.set_current_block(1)?;
        workspace.add_document(document);
        let mut model = AppModel::from_workspace(workspace)?;
        let before = model.language_detection_revision();

        model.insert("manual prose")?;

        assert_eq!(model.language_detection_revision(), before);
        assert!(model.has_pending_language_detection());
        Ok(())
    }

    #[test]
    fn detection_prioritizes_active_block_and_does_not_requeue_cached_document() -> Result<()> {
        let mut workspace = Workspace::new("Notes");
        let mut document = Document::new("Auto");
        let mut rust = Block::new_auto();
        rust.set_content("fn main() { println!(\"hello\"); }");
        document.add_block(rust);
        let mut json = Block::new_auto();
        json.set_content("{\"mode\":\"quick-note\",\"local\":true}");
        document.add_block(json);
        document.set_current_block(1)?;
        workspace.add_document(document);
        let mut model = AppModel::from_workspace(workspace)?;

        assert!(model.refresh_language_detections(1));
        assert_eq!(model.effective_language(active_block(&model)), "json");
        assert!(model.has_pending_language_detection());
        assert!(model.refresh_language_detections(8));
        assert!(!model.has_pending_language_detection());

        assert!(!model.select_document(0)?);
        assert!(!model.has_pending_language_detection());
        Ok(())
    }
}
