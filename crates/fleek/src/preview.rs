//! Offscreen visual QA using the same WinC renderer and shell draw path as the app.

use crate::cli::{PreviewOptions, PreviewScene};
use crate::model::AppModel;
use crate::ui_bridge::AppView;
use anyhow::{bail, Context, Result};
use fleek_core::{Block, Document, Workspace};
use fleek_ui::{ShellState, ThemeMode, UiAction, UiRenderer};
use std::ffi::OsString;
use std::fs::{File, OpenOptions};
use std::io::BufWriter;
use std::path::{Path, PathBuf};

/// Render a deterministic demo workspace without opening or saving any note store.
pub fn render_preview(options: &PreviewOptions) -> Result<()> {
    let theme = if options.light {
        ThemeMode::Light
    } else {
        ThemeMode::Dark
    };
    let mut renderer = UiRenderer::offscreen(
        options.width as f32,
        options.height as f32,
        options.scale,
        theme,
    )
    .map_err(anyhow::Error::msg)
    .context("failed to initialize the offscreen WinC renderer")?;
    let mut model = preview_model()?;
    let mut shell = ShellState::new(theme);
    match options.scene {
        PreviewScene::Notes => {}
        PreviewScene::Search => {
            shell.focus_search();
            shell.search_insert("notes");
            model.refresh_search("notes")?;
        }
        PreviewScene::WorkspaceMenu => {
            shell.apply_local(UiAction::ToggleWorkspaceMenu);
        }
        PreviewScene::LanguageMenu => {
            shell.apply_local(UiAction::ToggleLanguageMenu);
        }
        PreviewScene::LineEndingMenu => {
            shell.apply_local(UiAction::ToggleLineEndingMenu);
        }
        PreviewScene::IndentMenu => {
            shell.apply_local(UiAction::ToggleIndentMenu);
        }
        PreviewScene::ClosedTabs => {
            for index in 0..model.workspace().documents.len() {
                model.close_document(index)?;
            }
            shell.editor_focused = false;
        }
    }
    let view = AppView::new(&model, 4)?;
    if !shell.draw(&mut renderer, &view, "Saved locally") {
        bail!("WinC did not produce an offscreen frame");
    }
    let image = renderer
        .image()
        .context("offscreen WinC renderer did not retain its frame")?;
    write_png_atomically(&options.path, image.width, image.height, image.argb)
        .with_context(|| format!("failed to write preview to {}", options.path.display()))
}

fn preview_model() -> Result<AppModel> {
    let mut workspace = Workspace::new("Preview");

    let mut inbox = Document::new("Inbox");
    inbox.add_block(text_block(
        "text",
        "随手记下想法，稍后再整理。 ✨\n\nShip the fast idea before it gets buried.\n\n• Review the renderer migration\n• Capture the API notes\n• Keep the first release focused",
    ));
    inbox.add_block(text_block(
        "json",
        "{\n  \"mode\": \"quick-note\",\n  \"local\": true\n}",
    ));
    inbox.add_block(text_block(
        "markdown",
        "## Later\n\nTry global summon after the native shell is stable.",
    ));

    let mut snippets = Document::new("Snippets");
    snippets.add_block(text_block(
        "rust",
        "fn main() {\n    println!(\"small tools, sharp edges\");\n}",
    ));
    snippets.add_block(text_block(
        "sql",
        "select title, updated_at\nfrom notes\norder by updated_at desc;",
    ));

    let mut today = Document::new("Today");
    today.add_block(text_block(
        "text",
        "09:30  Design review\n11:00  Pair on persistence\n15:00  Visual QA at 1× and 2×",
    ));

    workspace.add_document(inbox);
    workspace.add_document(snippets);
    workspace.add_document(today);
    AppModel::from_workspace(workspace)
}

fn text_block(language: &str, content: &str) -> Block {
    let mut block = Block::new(language);
    block.set_content(content);
    block
}

fn write_png_atomically(path: &Path, width: u32, height: u32, argb: &[u32]) -> Result<()> {
    let pixel_count = (width as usize)
        .checked_mul(height as usize)
        .context("preview dimensions overflow")?;
    if argb.len() != pixel_count {
        bail!(
            "WinC returned {} pixels for a {width}×{height} image",
            argb.len()
        );
    }
    let mut rgba = Vec::with_capacity(pixel_count.saturating_mul(4));
    for pixel in argb {
        rgba.extend_from_slice(&[
            (pixel >> 16) as u8,
            (pixel >> 8) as u8,
            *pixel as u8,
            (pixel >> 24) as u8,
        ]);
    }

    let (temporary, file) = temporary_file(path)?;
    let result = (|| -> Result<()> {
        let mut encoder = png::Encoder::new(BufWriter::new(file), width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header()?;
        writer.write_image_data(&rgba)?;
        writer.finish()?;
        std::fs::rename(&temporary, path)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
    result
}

fn temporary_file(destination: &Path) -> Result<(PathBuf, File)> {
    let parent = destination.parent().unwrap_or_else(|| Path::new("."));
    let base = destination
        .file_name()
        .map_or_else(|| OsString::from("fleek-preview"), OsString::from);
    for attempt in 0..100_u8 {
        let mut name = base.clone();
        name.push(format!(".{}.{}.tmp", std::process::id(), attempt));
        let path = parent.join(name);
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => return Ok((path, file)),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error.into()),
        }
    }
    bail!("could not reserve a temporary preview file")
}
