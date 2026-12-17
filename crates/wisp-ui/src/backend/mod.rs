// SPDX-License-Identifier: GPL-3.0-or-later
//
// Thin adaptation boundary for `cpui-render` (extracted from WinC's renderer).
// No `cpui_render` type crosses the public Wisp UI API; upgrading the renderer
// stays localized in this module.

//! Concrete `cpui-render` adapter used by Wisp's retained shell.

use std::f32::consts::{FRAC_PI_2, PI};
use std::sync::OnceLock;
use std::time::Instant;

use cpui_render::{Font, FontSet, FontSpec, Frame, Renderer};

use crate::{Rect, ThemeMode, TypographyOptions, Window};

/// One installed font family exposed to the Wisp settings UI.
///
/// This deliberately mirrors only the stable information the UI needs and
/// keeps the vendored renderer's font-file details behind the adapter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FontFamily {
    /// Installed family name accepted by [`UiRenderer::sync_typography`].
    pub name: &'static str,
    /// Whether the regular face reports fixed-width Latin glyphs.
    pub monospace: bool,
}

static FONT_CATALOG: OnceLock<Vec<FontFamily>> = OnceLock::new();

/// Load and cache the installed font catalog.
///
/// The first call may scan system fonts and is therefore intended for a
/// background thread. Later calls return the cached slice immediately.
pub fn load_font_catalog() -> &'static [FontFamily] {
    FONT_CATALOG
        .get_or_init(|| {
            let installed: &'static [cpui_render::FontFamily] = cpui_render::installed_fonts();
            installed
                .iter()
                .map(|family| FontFamily {
                    name: family.name.as_str(),
                    monospace: family.monospaced,
                })
                .collect()
        })
        .as_slice()
}

/// Return the loaded font catalog without initiating or waiting for a scan.
pub fn font_catalog() -> Option<&'static [FontFamily]> {
    FONT_CATALOG.get().map(Vec::as_slice)
}

fn custom_fonts_ready(
    catalog: Option<&[FontFamily]>,
    editor_family: &str,
    ui_family: &str,
) -> bool {
    (editor_family.is_empty() && ui_family.is_empty()) || catalog.is_some()
}

fn requested_font(catalog: &[FontFamily], family: &str) -> Option<FontSpec> {
    let installed = catalog.iter().find(|installed| installed.name == family)?;
    let font = FontSpec::Name(installed.name.to_owned());
    font.check().is_ok().then_some(font)
}

/// UI-owned color value. Winc conversion stays in this module.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Color {
    pub(crate) r: f32,
    pub(crate) g: f32,
    pub(crate) b: f32,
    pub(crate) a: f32,
}

impl Color {
    pub(crate) const fn hex(rgb: u32) -> Self {
        Self {
            r: ((rgb >> 16) & 0xff) as f32 / 255.0,
            g: ((rgb >> 8) & 0xff) as f32 / 255.0,
            b: (rgb & 0xff) as f32 / 255.0,
            a: 1.0,
        }
    }

    pub(crate) const fn alpha(self, a: f32) -> Self {
        Self { a, ..self }
    }

    fn native(self) -> cpui_render::Color {
        cpui_render::Color {
            r: self.r,
            g: self.g,
            b: self.b,
            a: self.a,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum FontKind {
    Mono,
    Ui,
}

impl FontKind {
    fn font(self, size: f32) -> Font {
        match self {
            Self::Mono => Font::mono(size),
            Self::Ui => Font::ui(size),
        }
    }

    fn font_with(self, size: f32, faux: Faux) -> Font {
        let mut font = self.font(size);
        if faux.bold {
            font = font.bold();
        }
        if faux.italic {
            font = font.italic();
        }
        font
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub(crate) struct Faux {
    pub(crate) bold: bool,
    pub(crate) italic: bool,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Metrics {
    pub(crate) ascent: f32,
    pub(crate) descent: f32,
    pub(crate) x_height: f32,
    pub(crate) cap_height: f32,
}

/// The supplied WinC reference uses monospaced interface text. Configure the
/// UI font slot independently so editor font changes cannot restyle the shell.
/// Native windows and offscreen previews must use the same choice and fallback.
fn shell_font() -> FontSpec {
    #[cfg(target_os = "macos")]
    {
        // Use WinC's system-monospace path directly, avoiding a CoreText scan.
        FontSpec::Path("/System/Library/Fonts/SFNSMono.ttf".into())
    }
    #[cfg(target_os = "windows")]
    {
        FontSpec::Name("Consolas".into())
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        FontSpec::Name("monospace".into())
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Stroke {
    Line(f32, f32, f32, f32),
    Circle(f32, f32, f32),
    Arc(f32, f32, f32, f32, f32),
}

impl Stroke {
    fn native(self) -> cpui_render::Stroke {
        match self {
            Self::Line(x0, y0, x1, y1) => cpui_render::Stroke::Line(x0, y0, x1, y1),
            Self::Circle(x, y, radius) => cpui_render::Stroke::Circle(x, y, radius),
            Self::Arc(x, y, radius, from, to) => cpui_render::Stroke::Arc(x, y, radius, from, to),
        }
    }
}

pub(crate) fn rounded_outline(x: f32, y: f32, width: f32, height: f32, radius: f32) -> [Stroke; 8] {
    let (right, bottom) = (x + width, y + height);
    [
        Stroke::Line(x + radius, y, right - radius, y),
        Stroke::Arc(right - radius, y + radius, radius, -FRAC_PI_2, 0.0),
        Stroke::Line(right, y + radius, right, bottom - radius),
        Stroke::Arc(right - radius, bottom - radius, radius, 0.0, FRAC_PI_2),
        Stroke::Line(right - radius, bottom, x + radius, bottom),
        Stroke::Arc(x + radius, bottom - radius, radius, FRAC_PI_2, PI),
        Stroke::Line(x, bottom - radius, x, y + radius),
        Stroke::Arc(x + radius, y + radius, radius, -PI, -FRAC_PI_2),
    ]
}

fn native_rect(rect: Rect) -> cpui_render::Rect {
    cpui_render::Rect::new(rect.x, rect.y, rect.w, rect.h)
}

fn default_font_set() -> FontSet {
    let mut fonts = FontSet::default();
    fonts.ui = vec![shell_font()];
    fonts
}

/// Borrowed pixels from the most recent offscreen frame.
#[derive(Debug, Clone, Copy)]
pub struct ImageView<'a> {
    /// Physical image width in pixels.
    pub width: u32,
    /// Physical image height in pixels.
    pub height: u32,
    /// Borrowed `0xAARRGGBB` pixels in row-major order.
    pub argb: &'a [u32],
}

/// Wisp-owned concrete renderer facade.
pub struct UiRenderer {
    inner: Renderer,
    editor_font_family: String,
    ui_font_family: String,
    font_revision: u64,
}

impl UiRenderer {
    /// Create a renderer targeting a native Wisp window.
    pub fn new(window: &Window, theme: ThemeMode) -> Result<Self, String> {
        let fonts = default_font_set();
        Renderer::new(window.shared(), theme.background().native(), &fonts)
            .map_err(|err| err.to_string())
            .map(|inner| Self {
                inner,
                editor_font_family: String::new(),
                ui_font_family: String::new(),
                font_revision: 0,
            })
    }

    /// Create an in-memory renderer for tests, previews, and benchmarks.
    pub fn offscreen(
        width: f32,
        height: f32,
        scale: f32,
        theme: ThemeMode,
    ) -> Result<Self, String> {
        let fonts = default_font_set();
        Renderer::offscreen_with(width, height, scale, theme.background().native(), &fonts)
            .map_err(|err| err.to_string())
            .map(|inner| Self {
                inner,
                editor_font_family: String::new(),
                ui_font_family: String::new(),
                font_revision: 0,
            })
    }

    /// Return the current logical target size.
    pub fn logical_size(&self) -> (f32, f32) {
        self.inner.logical_size()
    }

    /// Refresh the native target after a window size or scale change.
    pub fn resize(&mut self) {
        self.inner.resize();
    }

    /// Update the renderer background for a theme change.
    pub fn set_theme(&mut self, theme: ThemeMode) {
        self.inner.set_background(theme.background().native());
    }

    /// Synchronize editor and shell font families with application settings.
    ///
    /// Interface size is layout state and does not reload fonts. Empty family
    /// names preserve the existing WinC choices. A non-empty family is delayed
    /// while the background font catalog is unavailable, returning `Ok(false)`
    /// without changing or recording the request; callers should redraw after
    /// catalog loading completes. Once loaded, names absent from the catalog
    /// safely fall back to the defaults without initiating another font scan.
    /// The return value is true only when a family change rebuilt the fonts.
    pub fn sync_typography(&mut self, options: TypographyOptions<'_>) -> Result<bool, String> {
        let editor_family = options.editor_font_family.trim();
        let ui_family = options.ui_font_family.trim();
        if self.editor_font_family == editor_family && self.ui_font_family == ui_family {
            return Ok(false);
        }

        let catalog = font_catalog();
        if !custom_fonts_ready(catalog, editor_family, ui_family) {
            return Ok(false);
        }
        let catalog = catalog.unwrap_or_default();
        let mono = requested_font(catalog, editor_family)
            .into_iter()
            .collect::<Vec<_>>();
        let shell = shell_font();
        let mut ui = requested_font(catalog, ui_family)
            .into_iter()
            .collect::<Vec<_>>();
        ui.push(shell);
        let mut fonts = FontSet::default();
        fonts.mono = mono;
        fonts.ui = ui;
        self.inner
            .set_fonts(&fonts)
            .map_err(|err| err.to_string())?;
        self.editor_font_family.clear();
        self.editor_font_family.push_str(editor_family);
        self.ui_font_family.clear();
        self.ui_font_family.push_str(ui_family);
        self.font_revision = self.font_revision.wrapping_add(1);
        Ok(true)
    }

    /// Monotonic revision of the successfully loaded editor/UI font set.
    pub(crate) fn font_revision(&self) -> u64 {
        self.font_revision
    }

    /// Tell the native target whether its window is foreground.
    pub fn set_foreground(&mut self, foreground: bool) {
        self.inner.set_foreground(foreground);
    }

    /// Tell the native target whether its window is fully occluded.
    pub fn set_occluded(&mut self, occluded: bool) {
        self.inner.set_occluded(occluded);
    }

    /// Earliest instant at which idle renderer resources may be purged.
    pub fn purgeable_at(&self) -> Option<Instant> {
        self.inner.purgeable_at()
    }

    /// Release renderer resources that are safe to recreate after idling.
    pub fn make_idle_purgeable(&mut self) {
        self.inner.make_idle_purgeable();
    }

    /// Borrow the latest offscreen image, if this renderer is offscreen.
    pub fn image(&self) -> Option<ImageView<'_>> {
        self.inner.snapshot().map(|image| ImageView {
            width: image.width,
            height: image.height,
            argb: &image.pixels,
        })
    }

    pub(crate) fn draw(&mut self, paint: impl FnOnce(&mut Painter<'_, '_>)) -> bool {
        let font_revision = self.font_revision;
        let mut paint = Some(paint);
        self.inner.draw(|frame| {
            if let Some(paint) = paint.take() {
                let mut painter = Painter {
                    frame,
                    font_revision,
                };
                paint(&mut painter);
            }
        })
    }
}

/// Internal concrete drawing facade. Components depend on this small surface,
/// never on `cpui_render::Frame`.
pub(crate) struct Painter<'frame, 'canvas> {
    frame: &'frame mut Frame<'canvas>,
    font_revision: u64,
}

impl Painter<'_, '_> {
    pub fn font_revision(&self) -> u64 {
        self.font_revision
    }

    pub fn scale(&self) -> f32 {
        self.frame.scale()
    }

    pub fn rect(&mut self, rect: Rect, color: Color) {
        self.frame.rect(native_rect(rect), color.native());
    }

    pub fn rounded(&mut self, rect: Rect, color: Color, radius: f32) {
        self.frame
            .rounded(native_rect(rect), radius, color.native());
    }

    /// Draw a soft rounded-rectangle shadow behind an opaque UI card.
    pub fn shadow(&mut self, rect: Rect, radius: f32, blur: f32, offset: f32, color: Color) {
        let rect = native_rect(rect);
        let covered = self.frame.covered(rect, radius);
        self.frame
            .shadow(rect, radius, blur, offset, color.native(), Some(covered));
    }

    pub fn rect_clipped(&mut self, rect: Rect, color: Color, radius: f32, clip: Rect) {
        self.frame
            .rect_clipped(native_rect(rect), radius, color.native(), native_rect(clip));
    }

    pub fn round_corners(&mut self, rect: Rect, radius: f32, color: Color) {
        self.frame
            .round_corners(native_rect(rect), radius, color.native());
    }

    pub fn pixels_scaled(&mut self, rect: Rect, width: u32, height: u32, rgba: &[u8], clip: Rect) {
        self.frame
            .pixels_scaled(native_rect(rect), width, height, rgba, native_rect(clip));
    }

    pub fn checker(&mut self, rect: Rect, cell: f32, first: Color, second: Color, clip: Rect) {
        self.frame.checker(
            native_rect(rect),
            cell,
            (first.native(), second.native()),
            native_rect(clip),
        );
    }

    pub fn stroke(&mut self, shapes: &[Stroke], width: f32, color: Color, clip: Rect) {
        if shapes.len() <= 8 {
            let mut native = [cpui_render::Stroke::Line(0.0, 0.0, 0.0, 0.0); 8];
            for (target, shape) in native.iter_mut().zip(shapes.iter().copied()) {
                *target = shape.native();
            }
            self.frame.stroke(
                &native[..shapes.len()],
                width,
                color.native(),
                native_rect(clip),
            );
        } else {
            let native = shapes
                .iter()
                .copied()
                .map(Stroke::native)
                .collect::<Vec<_>>();
            self.frame
                .stroke(&native, width, color.native(), native_rect(clip));
        }
    }

    // This deliberately mirrors Winc's primitive so component call sites stay
    // explicit about font, geometry, paint, and clip at the adapter boundary.
    #[allow(clippy::too_many_arguments)]
    pub fn text(
        &mut self,
        kind: FontKind,
        size: f32,
        x: f32,
        baseline: f32,
        text: &str,
        color: Color,
        clip: Rect,
    ) {
        self.frame.text(
            kind.font(size),
            (x, baseline),
            text,
            color.native(),
            native_rect(clip),
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub fn text_faux(
        &mut self,
        kind: FontKind,
        faux: Faux,
        size: f32,
        x: f32,
        baseline: f32,
        text: &str,
        color: Color,
        clip: Rect,
    ) {
        self.frame.text(
            kind.font_with(size, faux),
            (x, baseline),
            text,
            color.native(),
            native_rect(clip),
        );
    }

    pub fn measure(&mut self, kind: FontKind, size: f32, text: &str) -> f32 {
        self.frame.measure(kind.font(size), text)
    }

    pub fn measure_faux(&mut self, kind: FontKind, faux: Faux, size: f32, text: &str) -> f32 {
        self.frame.measure(kind.font_with(size, faux), text)
    }

    pub fn advances_faux(
        &mut self,
        kind: FontKind,
        faux: Faux,
        size: f32,
        chars: &[char],
    ) -> Vec<f32> {
        self.frame.advances(kind.font_with(size, faux), chars)
    }

    pub fn metrics(&self, kind: FontKind, size: f32) -> Metrics {
        let metrics = self.frame.metrics(kind.font(size));
        Metrics {
            ascent: metrics.ascent,
            descent: metrics.descent,
            x_height: metrics.x_height,
            cap_height: metrics.cap_height,
        }
    }

    pub fn within<R>(&mut self, clip: Rect, paint: impl FnOnce(&mut Painter<'_, '_>) -> R) -> R {
        let font_revision = self.font_revision;
        self.frame.within(native_rect(clip), |frame| {
            let mut painter = Painter {
                frame,
                font_revision,
            };
            paint(&mut painter)
        })
    }
}

/// Decode a PNG byte slice into `(width, height, rgba_bytes)` with a pixel cap.
pub(crate) fn decode_png(
    data: &[u8],
    max_pixels: usize,
) -> Result<(u32, u32, Vec<u8>), &'static str> {
    cpui_render::png::decode(data, max_pixels)
}

/// Encode an RGBA pixel buffer into a PNG byte vector.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn encode_png(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    cpui_render::png::encode(width, height, rgba)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounded_outline_preserves_winc_radius_semantics() {
        let outline = rounded_outline(0.0, 0.0, 4.0, 2.0, 5.0);
        assert_eq!(outline[0], Stroke::Line(5.0, 0.0, -1.0, 0.0));
        assert_eq!(outline[1], Stroke::Arc(-1.0, 5.0, 5.0, -FRAC_PI_2, 0.0));
    }

    #[test]
    fn offscreen_facade_preserves_exact_dpi_and_argb() {
        for scale in [1.0, 2.0] {
            let mut renderer = UiRenderer::offscreen(7.0, 5.0, scale, ThemeMode::Dark)
                .expect("offscreen renderer must initialize");
            assert_eq!(renderer.logical_size(), (7.0, 5.0));
            assert!(renderer.draw(|painter| {
                painter.rect(Rect::new(0.0, 0.0, 7.0, 5.0), Color::hex(0x123456));
            }));
            let image = renderer.image().expect("offscreen frame image");
            assert_eq!(image.width, (7.0 * scale) as u32);
            assert_eq!(image.height, (5.0 * scale) as u32);
            assert_eq!(
                image.argb.len(),
                image.width as usize * image.height as usize
            );
            assert!(image.argb.iter().all(|&pixel| pixel == 0xff12_3456));
        }
    }

    #[test]
    fn painter_within_clips_and_blends_translucent_rectangles() {
        let mut renderer = UiRenderer::offscreen(7.0, 5.0, 1.0, ThemeMode::Dark)
            .expect("offscreen renderer must initialize");
        assert!(renderer.draw(|painter| {
            painter.rect(Rect::new(0.0, 0.0, 7.0, 5.0), Color::hex(0x0000ff));
            painter.within(Rect::new(2.0, 1.0, 3.0, 2.0), |painter| {
                painter.rect(
                    Rect::new(0.0, 0.0, 7.0, 5.0),
                    Color::hex(0xff0000).alpha(0.5),
                );
            });
        }));
        let image = renderer.image().expect("offscreen frame image");
        let pixel = |x: usize, y: usize| image.argb[y * image.width as usize + x];
        assert_eq!(pixel(0, 0), 0xff00_00ff);
        assert_eq!(pixel(1, 1), 0xff00_00ff);
        assert_eq!(pixel(2, 1), 0xff80_007f);
        assert_eq!(pixel(4, 2), 0xff80_007f);
        assert_eq!(pixel(5, 2), 0xff00_00ff);
    }

    #[test]
    fn set_theme_changes_the_next_empty_frame_background() {
        let mut renderer = UiRenderer::offscreen(4.0, 3.0, 1.0, ThemeMode::Dark)
            .expect("offscreen renderer must initialize");
        assert!(renderer.draw(|_| {}));
        assert!(renderer
            .image()
            .expect("dark frame")
            .argb
            .iter()
            .all(|&pixel| pixel == 0xff15_171c));

        renderer.set_theme(ThemeMode::Light);
        assert!(renderer.draw(|_| {}));
        assert!(renderer
            .image()
            .expect("light frame")
            .argb
            .iter()
            .all(|&pixel| pixel == 0xffe9_ebef));
    }

    #[test]
    fn typography_reload_ignores_size_and_revises_painters_on_family_change() {
        let mut renderer = UiRenderer::offscreen(80.0, 40.0, 1.0, ThemeMode::Dark)
            .expect("offscreen renderer must initialize");
        assert_eq!(renderer.font_revision(), 0);
        assert!(!renderer
            .sync_typography(TypographyOptions {
                ui_font_size: 24,
                ..TypographyOptions::default()
            })
            .expect("size-only typography changes must not reload fonts"));

        let catalog = load_font_catalog();
        let family = catalog
            .iter()
            .find(|family| family.monospace)
            .or_else(|| catalog.first())
            .expect("the platform font catalog must not be empty")
            .name;
        assert!(renderer
            .sync_typography(TypographyOptions {
                editor_font_family: family,
                ..TypographyOptions::default()
            })
            .expect("an available family must reload"));
        assert_eq!(renderer.font_revision(), 1);

        let mut painter_revision = None;
        assert!(renderer.draw(|painter| painter_revision = Some(painter.font_revision())));
        assert_eq!(painter_revision, Some(1));
        assert!(!renderer
            .sync_typography(TypographyOptions {
                editor_font_family: family,
                ui_font_size: 10,
                ..TypographyOptions::default()
            })
            .expect("repeating families must be a no-op"));
    }

    #[test]
    fn missing_configured_families_fall_back_to_drawable_defaults() {
        let _ = load_font_catalog();
        let mut renderer = UiRenderer::offscreen(120.0, 40.0, 1.0, ThemeMode::Dark)
            .expect("offscreen renderer must initialize");
        let missing = "Wisp Definitely Missing Family 3f96d6b8";
        assert!(renderer
            .sync_typography(TypographyOptions {
                editor_font_family: missing,
                ui_font_family: missing,
                ui_font_size: 14,
            })
            .expect("stale family names must use renderer fallbacks"));
        let mut widths = None;
        assert!(renderer.draw(|painter| {
            widths = Some((
                painter.measure(FontKind::Mono, 14.0, "fallback"),
                painter.measure(FontKind::Ui, 14.0, "fallback"),
            ));
        }));
        let (editor, ui) = widths.expect("paint callback must run");
        assert!(editor.is_finite() && editor > 0.0);
        assert!(ui.is_finite() && ui > 0.0);
    }

    #[test]
    fn custom_families_wait_for_a_catalog_without_resolving_unknown_names() {
        assert!(custom_fonts_ready(None, "", ""));
        assert!(!custom_fonts_ready(None, "Persisted Editor", ""));
        assert!(!custom_fonts_ready(None, "", "Persisted UI"));
        assert!(custom_fonts_ready(Some(&[]), "Persisted Editor", ""));
        assert!(requested_font(&[], "Persisted Editor").is_none());
    }
}
