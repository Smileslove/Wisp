//! Offscreen visual QA using the same WinC renderer and shell draw path as the app.

use crate::cli::{PreviewOptions, PreviewScene};
use crate::model::AppModel;
use crate::ui_bridge::AppView;
use anyhow::{bail, Context, Result};
use std::ffi::OsString;
use std::fs::{File, OpenOptions};
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use wisp_core::{Block, Config, Document, TodoList, Workspace, TODO_LANGUAGE_HINT};
use wisp_tools::diff::{compute_diff, DiffOptions};
use wisp_tools::math::{evaluate_math_block, MathBlockCache};
use wisp_ui::{
    DiffPaneSelection, SettingsChoice, SettingsPage, ShellState, TextPosition, ThemeMode, ToolKind,
    UiAction, UiRenderer,
};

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
    if !options.editor_font.is_empty() || !options.ui_font.is_empty() {
        // Previews have no native event loop; finish font discovery before the one frame.
        wisp_ui::load_font_catalog();
    }
    match options.scene {
        PreviewScene::Notes => {}
        PreviewScene::Todo => {
            model.select_document(2)?;
        }
        PreviewScene::Search => {
            shell.focus_search();
            shell.search_insert("notes");
            model.refresh_search("notes")?;
        }
        PreviewScene::LanguageMenu => {
            model.set_language_auto()?;
            model.refresh_language_detections(1);
            shell.apply_local(UiAction::ToggleLanguageMenu);
        }
        PreviewScene::LineEndingMenu => {
            shell.apply_local(UiAction::ToggleLineEndingMenu);
        }
        PreviewScene::IndentMenu => {
            shell.apply_local(UiAction::ToggleIndentMenu);
        }
        PreviewScene::SettingsMenu => {
            shell.apply_local(UiAction::ToggleSettingsMenu);
            shell.apply_local(UiAction::SelectSettingsPage(SettingsPage::Appearance));
        }
        PreviewScene::SettingsEditor => {
            shell.apply_local(UiAction::ToggleSettingsMenu);
            shell.apply_local(UiAction::SelectSettingsPage(SettingsPage::Editor));
        }
        PreviewScene::SettingsShortcuts => {
            shell.apply_local(UiAction::ToggleSettingsMenu);
            shell.apply_local(UiAction::SelectSettingsPage(SettingsPage::Shortcuts));
        }
        PreviewScene::SettingsSearch => {
            shell.apply_local(UiAction::ToggleSettingsMenu);
            shell.apply_local(UiAction::FocusSettingsSearch);
            shell.settings_insert("字号");
        }
        PreviewScene::SettingsFonts => {
            wisp_ui::load_font_catalog();
            shell.apply_local(UiAction::ToggleSettingsMenu);
            shell.apply_local(UiAction::SelectSettingsPage(SettingsPage::Editor));
            shell.apply_local(UiAction::ToggleSettingsChoice(SettingsChoice::EditorFont));
        }
        PreviewScene::ClosedTabs => {
            for index in 0..model.workspace().documents.len() {
                model.close_document(index)?;
            }
            shell.editor_focused = false;
        }
        PreviewScene::ToolsDiff => {
            shell.apply_local(UiAction::SelectTool(ToolKind::Diff));
        }
    }
    let config = Config {
        editor_font_family: options.editor_font.clone(),
        ui_font_family: options.ui_font.clone(),
        font_size: options.editor_size,
        ui_font_size: options.ui_size,
        ..Config::default()
    };
    let mut math_cache = MathBlockCache::new();
    for document in &model.workspace().documents {
        for block in &document.blocks {
            if block.language == "math" {
                math_cache.insert(block.id.clone(), (0, evaluate_math_block(&block.content)));
            }
        }
    }
    let diff_options = DiffOptions::default();
    let diff_result = compute_diff(PREVIEW_DIFF_LEFT, PREVIEW_DIFF_RIGHT, diff_options);

    let mut view = AppView::from_config(&model, &config)?
        .with_math_annotations(&math_cache)
        .with_global_hotkey("⌥Space", None);
    if options.scene == PreviewScene::ToolsDiff {
        let caret = TextPosition {
            line: 2,
            column: 18,
        };
        let sel = DiffPaneSelection {
            anchor: caret,
            caret,
        };
        view = view.with_diff(
            &diff_result,
            diff_options,
            Some(0),
            None,
            None,
            None,
            sel,
            sel,
        );
    }
    if !shell.draw(&mut renderer, &view, "") {
        bail!("WinC did not produce an offscreen frame");
    }
    let image = renderer
        .image()
        .context("offscreen WinC renderer did not retain its frame")?;
    write_png_atomically(&options.path, image.width, image.height, image.argb)
        .with_context(|| format!("failed to write preview to {}", options.path.display()))
}

const PREVIEW_DIFF_LEFT: &str = "\
{
  \"app\": \"Wisp\",
  \"theme\": \"night\",
  \"window\": {
    \"always_on_top\": true,
    \"width\": 960,
    \"height\": 680
  },
  \"editor\": {
    \"tab_size\": 2,
    \"word_wrap\": false
  }
}";

const PREVIEW_DIFF_RIGHT: &str = "\
{
  \"app\": \"Wisp\",
  \"theme\": \"day\",
  \"window\": {
    \"always_on_top\": false,
    \"hide_on_blur\": true,
    \"width\": 1100,
    \"height\": 740
  },
  \"editor\": {
    \"tab_size\": 4,
    \"word_wrap\": true
  }
}";

fn preview_model() -> Result<AppModel> {
    let mut workspace = Workspace::new("Preview");

    let mut inbox = Document::new("Wisp 工作台");
    inbox.add_block(text_block(
        "markdown",
        "## Wisp v0.2 · 随叫随到的开发者浮窗\n\n快捷键一键呼出，点击其他应用自动隐去；右上角图钉可随时固定置顶。\n• 多块混合语言笔记 · 70+ 语言原生语法高亮 · 彩虹括号与同词高亮\n• 15 语言零依赖离线格式化 · 结构化时间分组待办块 · 开发者工具箱",
    ));
    inbox.add_block(text_block(
        "math",
        "# 发布预算 & 带宽估算\nrequests_per_sec = 420\npayload_kb = 18.5\ndaily_gb = requests_per_sec * payload_kb * 86400 / 1024 / 1024\nmonthly_tb = daily_gb * 30 / 1024",
    ));
    inbox.add_block(text_block(
        "json",
        "{\n  \"app\": \"Wisp\",\n  \"version\": \"0.2.0\",\n  \"local_first\": true,\n  \"hotkey\": \"Option+Space\"\n}",
    ));

    let mut snippets = Document::new("Rust 片段");
    snippets.add_block(text_block(
        "rust",
        "fn main() {\n    println!(\"Wisp — light as mist, sharp as a blade\");\n}",
    ));
    snippets.add_block(text_block(
        "sql",
        "select title, updated_at\nfrom notes\norder by updated_at desc;",
    ));

    let mut today = Document::new("今日待办");
    let mut todos = TodoList::default();
    todos.add_item_at_local_offset("接口字段对比与联调（订单回调签名校验）", 0, 9, 30, false);
    todos.add_item_at_local_offset("性能压测与内存采样，确认大文件流畅度", 0, 14, 15, false);
    todos.add_item_at_local_offset("更新 v0.2.0 变更日志与双语文档", 0, 11, 20, true);
    todos.add_item_at_local_offset("排查 Cron 表达式在月末日期的边界展示", 1, 16, 40, false);
    todos.add_item_at_local_offset("核对 SQL 建表多列对齐格式化用例", 1, 10, 5, true);
    todos.add_item_at_local_offset("整理三端自动发包 SHA256 校验脚本", 4, 15, 0, true);
    today.add_block(text_block(TODO_LANGUAGE_HINT, &todos.to_storage_string()));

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
        .map_or_else(|| OsString::from("wisp-preview"), OsString::from);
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
