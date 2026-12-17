//! Minimal command-line parsing for desktop launch and deterministic visual previews.

use crate::model::DEFAULT_WINDOW_SIZE;
use anyhow::{bail, Context, Result};
use std::ffi::OsString;
use std::path::PathBuf;

/// Deterministic shell state for offscreen visual checks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PreviewScene {
    /// Normal notes layout.
    #[default]
    Notes,
    /// Structured time-grouped todo block.
    Todo,
    /// Search input and matching rows.
    Search,
    /// Language menu.
    LanguageMenu,
    /// Line-ending menu.
    LineEndingMenu,
    /// Indentation menu.
    IndentMenu,
    /// Appearance page in the settings panel.
    SettingsMenu,
    /// Editor page in the settings panel.
    SettingsEditor,
    /// Keyboard shortcut reference in the settings panel.
    SettingsShortcuts,
    /// Settings search with a query in a different category.
    SettingsSearch,
    /// Searchable editor font picker.
    SettingsFonts,
    /// Recoverable empty editor after all tabs close.
    ClosedTabs,
    /// Unified developer tools workspace showing side-by-side Text Diff.
    ToolsDiff,
}

/// Offscreen preview settings.
#[derive(Debug, Clone, PartialEq)]
pub struct PreviewOptions {
    /// Destination PNG.
    pub path: PathBuf,
    /// Logical width.
    pub width: u32,
    /// Logical height.
    pub height: u32,
    /// Physical pixels per logical pixel (1 or 2).
    pub scale: f32,
    /// Render the day theme instead of the default night theme.
    pub light: bool,
    /// UI state to display.
    pub scene: PreviewScene,
    /// Editor font family override for visual QA; empty uses the default.
    pub editor_font: String,
    /// Interface font family override for visual QA; empty uses the default.
    pub ui_font: String,
    /// Editor font size in logical pixels.
    pub editor_size: u32,
    /// Interface font size in logical pixels.
    pub ui_size: u32,
}

/// Parsed Wisp process options.
#[derive(Debug, Clone, PartialEq)]
pub struct CliOptions {
    /// Optional isolated storage root for the desktop application.
    pub data_dir: Option<PathBuf>,
    /// Start silently in the background without showing the main window (used by Launch at Login).
    pub hidden: bool,
    /// Render a deterministic screenshot and exit when present.
    pub preview: Option<PreviewOptions>,
    /// Print usage and exit.
    pub help: bool,
}

impl CliOptions {
    /// Parse process-style arguments, including the executable name at index zero.
    pub fn parse_from(args: impl IntoIterator<Item = OsString>) -> Result<Self> {
        let mut args = args.into_iter();
        let _program = args.next();
        let mut data_dir = None;
        let mut hidden = false;
        let mut preview_path = None;
        let mut width = DEFAULT_WINDOW_SIZE.0;
        let mut height = DEFAULT_WINDOW_SIZE.1;
        let mut scale = 2.0_f32;
        let mut light = false;
        let mut help = false;
        let mut scene = PreviewScene::Notes;
        let mut scene_requested = false;
        let mut typography_requested = false;
        let mut editor_font = String::new();
        let mut ui_font = String::new();
        let mut editor_size = 14;
        let mut ui_size = 14;

        while let Some(argument) = args.next() {
            match argument.to_str() {
                Some("--data-dir") => {
                    data_dir = Some(PathBuf::from(next_value(&mut args, "--data-dir")?));
                }
                Some("--hidden") => {
                    hidden = true;
                }
                Some("--preview") => {
                    preview_path = Some(PathBuf::from(next_value(&mut args, "--preview")?));
                }
                Some("--width") => {
                    width = parse_dimension(next_value(&mut args, "--width")?, "width", 400, 4096)?;
                }
                Some("--height") => {
                    height =
                        parse_dimension(next_value(&mut args, "--height")?, "height", 300, 2160)?;
                }
                Some("--scale") => {
                    let raw = next_value(&mut args, "--scale")?;
                    scale = raw
                        .to_str()
                        .context("--scale must be valid UTF-8")?
                        .parse::<f32>()
                        .context("--scale must be 1 or 2")?;
                    if scale != 1.0 && scale != 2.0 {
                        bail!("--scale must be 1 or 2");
                    }
                }
                Some(flag @ ("--editor-font" | "--ui-font")) => {
                    typography_requested = true;
                    let value = next_value(&mut args, flag)?
                        .into_string()
                        .map_err(|_| anyhow::anyhow!("{flag} must be valid UTF-8"))?;
                    if flag == "--editor-font" {
                        editor_font = value;
                    } else {
                        ui_font = value;
                    }
                }
                Some(flag @ ("--editor-size" | "--ui-size")) => {
                    typography_requested = true;
                    let is_editor = flag == "--editor-size";
                    let value = parse_dimension(
                        next_value(&mut args, flag)?,
                        flag.trim_start_matches("--"),
                        10,
                        if is_editor { 32 } else { 24 },
                    )?;
                    if is_editor {
                        editor_size = value;
                    } else {
                        ui_size = value;
                    }
                }
                Some("--scene") => {
                    scene_requested = true;
                    scene = match next_value(&mut args, "--scene")?.to_str() {
                        Some("notes") => PreviewScene::Notes,
                        Some("todo") => PreviewScene::Todo,
                        Some("search") => PreviewScene::Search,
                        Some("language-menu") => PreviewScene::LanguageMenu,
                        Some("line-ending-menu") => PreviewScene::LineEndingMenu,
                        Some("indent-menu") => PreviewScene::IndentMenu,
                        Some("settings-menu" | "settings-appearance") => PreviewScene::SettingsMenu,
                        Some("settings-editor") => PreviewScene::SettingsEditor,
                        Some("settings-shortcuts") => PreviewScene::SettingsShortcuts,
                        Some("settings-search") => PreviewScene::SettingsSearch,
                        Some("settings-fonts") => PreviewScene::SettingsFonts,
                        Some("closed-tabs") => PreviewScene::ClosedTabs,
                        Some("tools-diff") => PreviewScene::ToolsDiff,
                        _ => bail!("unknown preview scene"),
                    };
                }
                Some("--light") => light = true,
                Some("--help" | "-h") => help = true,
                Some(flag) => bail!("unknown option: {flag}"),
                None => bail!("option names must be valid UTF-8"),
            }
        }

        if preview_path.is_none()
            && (light
                || scene_requested
                || typography_requested
                || width != DEFAULT_WINDOW_SIZE.0
                || height != DEFAULT_WINDOW_SIZE.1
                || scale != 2.0)
        {
            bail!("preview appearance and scene options require --preview");
        }
        let preview = preview_path.map(|path| PreviewOptions {
            path,
            width,
            height,
            scale,
            light,
            scene,
            editor_font,
            ui_font,
            editor_size,
            ui_size,
        });
        Ok(Self {
            data_dir,
            hidden,
            preview,
            help,
        })
    }
}

/// CLI usage shown by `--help`.
pub const USAGE: &str = "Wisp — instant developer scratchpad & workbench\n\n\
Usage:\n\
  wisp [--data-dir PATH] [--hidden]\n\
  wisp --preview PNG [--light] [--scale 1|2] [--width PX] [--height PX]\n\n\
Options:\n\
  --data-dir PATH  Use an isolated note store (desktop mode only)\n\
  --hidden         Start silently in the background until summoned via hotkey or tray\n\
  --preview PNG    Render the real shell offscreen without opening note storage\n\
  --light          Use the day theme for the preview\n\
  --scene NAME     notes, todo, search, tools-diff, language-menu, line-ending-menu,\n\
                   indent-menu, settings-appearance, settings-editor, settings-shortcuts,\n\
                   settings-search, settings-fonts, closed-tabs\n\
  --editor-font NAME  Preview editor font family\n\
  --ui-font NAME      Preview interface font family\n\
  --editor-size PX    Preview editor font size (10–32, default: 14)\n\
  --ui-size PX        Preview interface font size (10–24, default: 14)\n\
  --scale 1|2      Preview pixel density (default: 2)\n\
  --width PX       Preview logical width (default: 1100)\n\
  --height PX      Preview logical height (default: 740)\n\
  -h, --help       Show this help\n";

fn next_value(args: &mut impl Iterator<Item = OsString>, option: &str) -> Result<OsString> {
    args.next()
        .with_context(|| format!("{option} requires a value"))
}

fn parse_dimension(raw: OsString, name: &str, min: u32, max: u32) -> Result<u32> {
    let value = raw
        .to_str()
        .with_context(|| format!("--{name} must be valid UTF-8"))?
        .parse::<u32>()
        .with_context(|| format!("--{name} must be an integer"))?;
    if !(min..=max).contains(&value) {
        bail!("--{name} must be between {min} and {max}");
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hidden_flag_for_silent_autostart() {
        let opts = CliOptions::parse_from([OsString::from("wisp"), OsString::from("--hidden")])
            .expect("parse --hidden");
        assert!(opts.hidden);
        assert!(opts.preview.is_none());
        assert!(!opts.help);
    }
}
