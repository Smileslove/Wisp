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
    /// Search input and matching rows.
    Search,
    /// Workspace badge menu.
    WorkspaceMenu,
    /// Language menu.
    LanguageMenu,
    /// Line-ending menu.
    LineEndingMenu,
    /// Indentation menu.
    IndentMenu,
    /// Recoverable empty editor after all tabs close.
    ClosedTabs,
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
}

/// Parsed Fleek process options.
#[derive(Debug, Clone, PartialEq)]
pub struct CliOptions {
    /// Optional isolated storage root for the desktop application.
    pub data_dir: Option<PathBuf>,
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
        let mut preview_path = None;
        let mut width = DEFAULT_WINDOW_SIZE.0;
        let mut height = DEFAULT_WINDOW_SIZE.1;
        let mut scale = 2.0_f32;
        let mut light = false;
        let mut help = false;
        let mut scene = PreviewScene::Notes;
        let mut scene_requested = false;

        while let Some(argument) = args.next() {
            match argument.to_str() {
                Some("--data-dir") => {
                    data_dir = Some(PathBuf::from(next_value(&mut args, "--data-dir")?));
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
                Some("--scene") => {
                    scene_requested = true;
                    scene = match next_value(&mut args, "--scene")?.to_str() {
                        Some("notes") => PreviewScene::Notes,
                        Some("search") => PreviewScene::Search,
                        Some("workspace-menu") => PreviewScene::WorkspaceMenu,
                        Some("language-menu") => PreviewScene::LanguageMenu,
                        Some("line-ending-menu") => PreviewScene::LineEndingMenu,
                        Some("indent-menu") => PreviewScene::IndentMenu,
                        Some("closed-tabs") => PreviewScene::ClosedTabs,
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
                || width != DEFAULT_WINDOW_SIZE.0
                || height != DEFAULT_WINDOW_SIZE.1
                || scale != 2.0)
        {
            bail!("--light, --width, --height, --scale, and --scene require --preview");
        }
        let preview = preview_path.map(|path| PreviewOptions {
            path,
            width,
            height,
            scale,
            light,
            scene,
        });
        Ok(Self {
            data_dir,
            preview,
            help,
        })
    }
}

/// CLI usage shown by `--help`.
pub const USAGE: &str = "Fleek quick notes\n\n\
Usage:\n\
  fleek [--data-dir PATH]\n\
  fleek --preview PNG [--light] [--scale 1|2] [--width PX] [--height PX]\n\n\
Options:\n\
  --data-dir PATH  Use an isolated note store (desktop mode only)\n\
  --preview PNG    Render the real shell offscreen without opening note storage\n\
  --light          Use the day theme for the preview\n\
  --scene NAME     notes, search, workspace-menu, language-menu, line-ending-menu, indent-menu, closed-tabs\n\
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
