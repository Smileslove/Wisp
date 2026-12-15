// SPDX-License-Identifier: Apache-2.0

//! Procedural high-resolution application icons (Default, macOS Liquid Glass,
//! and Midnight) shared by runtime Dock/window icon switching and Settings previews.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

/// Selectable application icon style.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum AppIconStyle {
    /// Classic warm-amber Wisp emblem on a deep espresso squircle.
    #[default]
    Default,
    /// macOS Liquid Glass translucent specular squircle with frosted inner rim.
    LiquidGlass,
    /// Minimalist matte obsidian squircle with crisp silver emblem.
    Midnight,
}

impl AppIconStyle {
    /// All selectable styles in display order.
    pub const ALL: [Self; 3] = [Self::Default, Self::LiquidGlass, Self::Midnight];

    /// Stable serialized configuration identifier.
    pub const fn as_id(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::LiquidGlass => "liquid_glass",
            Self::Midnight => "midnight",
        }
    }

    /// Human-readable label shown in Settings.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Default => "默认",
            Self::LiquidGlass => "液态玻璃",
            Self::Midnight => "墨夜",
        }
    }

    /// Parse from a persisted configuration string (defaults to [`Self::Default`]).
    pub fn from_id(id: &str) -> Self {
        match id.trim().to_ascii_lowercase().as_str() {
            "liquid_glass" | "liquid-glass" | "glass" => Self::LiquidGlass,
            "midnight" | "mono" | "dark" => Self::Midnight,
            _ => Self::Default,
        }
    }
}

type PreviewCache = HashMap<(AppIconStyle, u32), Arc<Vec<u8>>>;

thread_local! {
    static PREVIEW_CACHE: RefCell<PreviewCache> = RefCell::new(HashMap::new());
}

/// Return a cached `size × size` RGBA bitmap for Settings previews.
pub(crate) fn cached_preview_rgba(style: AppIconStyle, size: u32) -> Arc<Vec<u8>> {
    PREVIEW_CACHE.with(|cache| {
        let mut map = cache.borrow_mut();
        if let Some(existing) = map.get(&(style, size)) {
            return Arc::clone(existing);
        }
        let rgba = Arc::new(render_app_icon_rgba(style, size));
        map.insert((style, size), Arc::clone(&rgba));
        rgba
    })
}

/// Render a `size × size` anti-aliased RGBA icon for `style`.
pub fn render_app_icon_rgba(style: AppIconStyle, size: u32) -> Vec<u8> {
    let size = size.max(16);
    let mut out = vec![0u8; (size * size * 4) as usize];
    let inv = 1.0 / (size as f32);

    for py in 0..size {
        for px in 0..size {
            let u = (px as f32 + 0.5) * inv;
            let v = (py as f32 + 0.5) * inv;
            let pixel = sample_icon_pixel(style, u, v, inv);
            let off = ((py * size + px) * 4) as usize;
            out[off..off + 4].copy_from_slice(&pixel);
        }
    }
    out
}

/// Encode a `size × size` PNG icon for `style` (used by macOS `NSImage`).
pub(crate) fn render_app_icon_png(style: AppIconStyle, size: u32) -> Vec<u8> {
    let rgba = render_app_icon_rgba(style, size);
    crate::backend::encode_png(size, size, &rgba)
}

fn sample_icon_pixel(style: AppIconStyle, u: f32, v: f32, px: f32) -> [u8; 4] {
    // Centered coordinates in [-1, 1] inside a macOS-proportioned squircle.
    let cx = (u - 0.5) * 2.0;
    let cy = (v - 0.5) * 2.0;
    let half = 0.86;
    let radius = 0.36;
    let sd = rounded_box_sdf(cx, cy, half, half, radius);
    let aa = (px * 2.4).max(0.012);
    let mask = smoothstep(aa, -aa, sd);
    if mask <= 0.001 {
        return [0, 0, 0, 0];
    }

    let (mut r, mut g, mut b, mut a) = match style {
        AppIconStyle::Default => {
            // Warm deep espresso gradient + subtle top-left amber glow.
            let t = (u * 0.4 + v * 0.85).clamp(0.0, 1.0);
            let mut r = lerp(42.0, 22.0, t);
            let mut g = lerp(34.0, 19.0, t);
            let mut b = lerp(28.0, 17.0, t);
            let glow = (1.0 - ((u - 0.32).hypot(v - 0.26) / 0.72)).clamp(0.0, 1.0);
            let glow2 = glow * glow;
            r += glow2 * 64.0;
            g += glow2 * 36.0;
            b += glow2 * 10.0;
            // Subtle warm inner border rim.
            let rim = smoothstep(-0.07, -0.015, sd) * (1.0 - smoothstep(-0.015, 0.01, sd));
            r = lerp(r, 214.0, rim * 0.28);
            g = lerp(g, 152.0, rim * 0.28);
            b = lerp(b, 88.0, rim * 0.28);
            (r, g, b, 255.0)
        }
        AppIconStyle::LiquidGlass => {
            // Cool translucent crystal glass gradient (ice-sky to periwinkle-indigo).
            let t = (u * 0.35 + v * 0.85).clamp(0.0, 1.0);
            let mut r = lerp(175.0, 58.0, t);
            let mut g = lerp(224.0, 118.0, t);
            let mut b = lerp(255.0, 228.0, t);
            // Soft diagonal refractive caustic highlight.
            let caustic = (1.0 - ((u - 0.28).hypot(v - 0.22) / 0.65)).clamp(0.0, 1.0);
            let caustic2 = caustic * caustic;
            r = lerp(r, 255.0, caustic2 * 0.62);
            g = lerp(g, 255.0, caustic2 * 0.62);
            b = lerp(b, 255.0, caustic2 * 0.65);
            // Upper glass specular crescent.
            let top_arc = smoothstep(0.46, 0.14, v) * (1.0 - (cx * cx * 0.65).clamp(0.0, 1.0));
            r = lerp(r, 255.0, top_arc * 0.32);
            g = lerp(g, 255.0, top_arc * 0.35);
            b = lerp(b, 255.0, top_arc * 0.40);
            // Luminous frosted Liquid Glass edge rim (brighter at top-left, subtle at bottom).
            let rim = smoothstep(-0.09, -0.02, sd);
            let rim_angle = (0.65 - v * 0.45 + (0.5 - u) * 0.25).clamp(0.25, 1.0);
            r = lerp(r, 255.0, rim * rim_angle * 0.78);
            g = lerp(g, 255.0, rim * rim_angle * 0.80);
            b = lerp(b, 255.0, rim * rim_angle * 0.85);
            (r, g, b, 240.0)
        }
        AppIconStyle::Midnight => {
            // Matte obsidian slate gradient with crisp metallic rim.
            let t = v.clamp(0.0, 1.0);
            let mut r = lerp(34.0, 16.0, t);
            let mut g = lerp(37.0, 18.0, t);
            let mut b = lerp(44.0, 23.0, t);
            let rim = smoothstep(-0.07, -0.015, sd);
            r = lerp(r, 170.0, rim * 0.28);
            g = lerp(g, 180.0, rim * 0.28);
            b = lerp(b, 198.0, rim * 0.32);
            (r, g, b, 255.0)
        }
    };

    // Draw the stylized "W" / Wisp feather-stroke emblem in the center.
    let emblem_d = wisp_emblem_sdf(cx, cy);
    let stroke_w = 0.095;
    let emblem_alpha = smoothstep(stroke_w + aa, stroke_w - aa, emblem_d);
    if emblem_alpha > 0.001 {
        let (er, eg, eb) = match style {
            AppIconStyle::Default => (246.0, 184.0, 108.0),
            AppIconStyle::LiquidGlass => (255.0, 255.0, 255.0),
            AppIconStyle::Midnight => (232.0, 238.0, 246.0),
        };
        r = lerp(r, er, emblem_alpha);
        g = lerp(g, eg, emblem_alpha);
        b = lerp(b, eb, emblem_alpha);
        a = lerp(a, 255.0, emblem_alpha);
    }

    [
        r.round().clamp(0.0, 255.0) as u8,
        g.round().clamp(0.0, 255.0) as u8,
        b.round().clamp(0.0, 255.0) as u8,
        (a * mask).round().clamp(0.0, 255.0) as u8,
    ]
}

fn rounded_box_sdf(x: f32, y: f32, bx: f32, by: f32, r: f32) -> f32 {
    let qx = x.abs() - bx + r;
    let qy = y.abs() - by + r;
    qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r
}

fn segment_sdf(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let pax = px - ax;
    let pay = py - ay;
    let bax = bx - ax;
    let bay = by - ay;
    let denom = bax * bax + bay * bay;
    let h = if denom > 1e-6 {
        ((pax * bax + pay * bay) / denom).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (pax - bax * h).hypot(pay - bay * h)
}

/// Four connected strokes forming a crisp geometric "W" emblem.
fn wisp_emblem_sdf(x: f32, y: f32) -> f32 {
    let d1 = segment_sdf(x, y, -0.44, -0.32, -0.22, 0.34);
    let d2 = segment_sdf(x, y, -0.22, 0.34, 0.0, -0.10);
    let d3 = segment_sdf(x, y, 0.0, -0.10, 0.22, 0.34);
    let d4 = segment_sdf(x, y, 0.22, 0.34, 0.44, -0.32);
    d1.min(d2).min(d3).min(d4)
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_icon_styles_roundtrip_and_render_distinct_bitmaps() {
        for style in AppIconStyle::ALL {
            assert_eq!(AppIconStyle::from_id(style.as_id()), style);
        }
        let default_px = render_app_icon_rgba(AppIconStyle::Default, 32);
        let glass_px = render_app_icon_rgba(AppIconStyle::LiquidGlass, 32);
        let midnight_px = render_app_icon_rgba(AppIconStyle::Midnight, 32);
        assert_eq!(default_px.len(), 32 * 32 * 4);
        assert_ne!(default_px, glass_px);
        assert_ne!(glass_px, midnight_px);
        // Corner pixel is transparent outside the squircle mask; center is opaque.
        assert_eq!(default_px[3], 0);
        let center = (16 * 32 + 16) * 4;
        assert!(glass_px[center + 3] > 200);
    }
}
