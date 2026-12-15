// SPDX-License-Identifier: Apache-2.0

//! Procedural high-resolution application icons with Apple-style squircle
//! silhouettes, layered ribbon shading, and six curated color palettes.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

/// Selectable application icon style.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum AppIconStyle {
    /// Graphite matte squircle with crisp white layered ribbon and warm amber spark.
    #[default]
    Default,
    /// macOS Liquid Glass translucent crystal-blue squircle with specular rim and mint spark.
    LiquidGlass,
    /// Saturated Apple-style azure gradient with pure white layered ribbon and bright spark.
    Azure,
    /// Clean ceramic white squircle with charcoal ribbon and warm amber spark.
    PaperAmber,
    /// Clean ceramic white squircle with charcoal ribbon and cobalt blue spark.
    PaperBlue,
    /// Deep obsidian squircle with crisp white ribbon and emerald mint spark.
    ObsidianMint,
}

impl AppIconStyle {
    /// All selectable styles in 3×2 grid display order.
    pub const ALL: [Self; 6] = [
        Self::Default,
        Self::LiquidGlass,
        Self::Azure,
        Self::PaperAmber,
        Self::PaperBlue,
        Self::ObsidianMint,
    ];

    /// Stable serialized configuration identifier.
    pub const fn as_id(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::LiquidGlass => "liquid_glass",
            Self::Azure => "azure",
            Self::PaperAmber => "paper_amber",
            Self::PaperBlue => "paper_blue",
            Self::ObsidianMint => "obsidian_mint",
        }
    }

    /// Human-readable label shown under each icon tile in Settings.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Default => "石墨 · 琥珀",
            Self::LiquidGlass => "液态玻璃",
            Self::Azure => "蔚蓝",
            Self::PaperAmber => "纯白 · 琥珀",
            Self::PaperBlue => "纯白 · 蔚蓝",
            Self::ObsidianMint => "墨夜 · 青绿",
        }
    }

    /// Parse from a persisted configuration string (defaults to [`Self::Default`]).
    pub fn from_id(id: &str) -> Self {
        match id.trim().to_ascii_lowercase().as_str() {
            "liquid_glass" | "liquid-glass" | "glass" => Self::LiquidGlass,
            "azure" | "blue" => Self::Azure,
            "paper_amber" | "paper-amber" | "white_amber" => Self::PaperAmber,
            "paper_blue" | "paper-blue" | "white_blue" => Self::PaperBlue,
            "obsidian_mint" | "obsidian-mint" | "midnight" | "mono" | "dark" => Self::ObsidianMint,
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

#[derive(Clone, Copy)]
struct IconPalette {
    bg_top: [f32; 3],
    bg_bottom: [f32; 3],
    rim_color: [f32; 3],
    rim_strength: f32,
    ribbon_front: [f32; 3],
    ribbon_back_top: [f32; 3],
    ribbon_back_bot: [f32; 3],
    spark_top: [f32; 3],
    spark_bot: [f32; 3],
    glass_effect: bool,
    light_bg: bool,
}

fn palette_for(style: AppIconStyle) -> IconPalette {
    match style {
        AppIconStyle::Default => IconPalette {
            bg_top: [44.0, 44.0, 48.0],
            bg_bottom: [18.0, 18.0, 21.0],
            rim_color: [255.0, 255.0, 255.0],
            rim_strength: 0.14,
            ribbon_front: [250.0, 250.0, 252.0],
            ribbon_back_top: [204.0, 206.0, 214.0],
            ribbon_back_bot: [152.0, 156.0, 166.0],
            spark_top: [255.0, 164.0, 66.0],
            spark_bot: [238.0, 104.0, 34.0],
            glass_effect: false,
            light_bg: false,
        },
        AppIconStyle::LiquidGlass => IconPalette {
            bg_top: [88.0, 178.0, 255.0],
            bg_bottom: [22.0, 96.0, 238.0],
            rim_color: [255.0, 255.0, 255.0],
            rim_strength: 0.65,
            ribbon_front: [255.0, 255.0, 255.0],
            ribbon_back_top: [210.0, 234.0, 255.0],
            ribbon_back_bot: [164.0, 206.0, 252.0],
            spark_top: [128.0, 248.0, 214.0],
            spark_bot: [28.0, 198.0, 152.0],
            glass_effect: true,
            light_bg: false,
        },
        AppIconStyle::Azure => IconPalette {
            bg_top: [38.0, 134.0, 255.0],
            bg_bottom: [14.0, 74.0, 224.0],
            rim_color: [185.0, 222.0, 255.0],
            rim_strength: 0.24,
            ribbon_front: [255.0, 255.0, 255.0],
            ribbon_back_top: [206.0, 226.0, 255.0],
            ribbon_back_bot: [164.0, 198.0, 252.0],
            spark_top: [255.0, 255.0, 255.0],
            spark_bot: [214.0, 234.0, 255.0],
            glass_effect: false,
            light_bg: false,
        },
        AppIconStyle::PaperAmber => IconPalette {
            bg_top: [255.0, 255.0, 255.0],
            bg_bottom: [242.0, 243.0, 247.0],
            rim_color: [186.0, 190.0, 200.0],
            rim_strength: 0.52,
            ribbon_front: [34.0, 36.0, 42.0],
            ribbon_back_top: [72.0, 76.0, 88.0],
            ribbon_back_bot: [48.0, 50.0, 60.0],
            spark_top: [255.0, 156.0, 58.0],
            spark_bot: [236.0, 96.0, 32.0],
            glass_effect: false,
            light_bg: true,
        },
        AppIconStyle::PaperBlue => IconPalette {
            bg_top: [255.0, 255.0, 255.0],
            bg_bottom: [242.0, 244.0, 249.0],
            rim_color: [186.0, 190.0, 200.0],
            rim_strength: 0.52,
            ribbon_front: [34.0, 36.0, 42.0],
            ribbon_back_top: [72.0, 76.0, 88.0],
            ribbon_back_bot: [48.0, 50.0, 60.0],
            spark_top: [88.0, 156.0, 255.0],
            spark_bot: [34.0, 104.0, 240.0],
            glass_effect: false,
            light_bg: true,
        },
        AppIconStyle::ObsidianMint => IconPalette {
            bg_top: [32.0, 35.0, 40.0],
            bg_bottom: [12.0, 14.0, 17.0],
            rim_color: [210.0, 224.0, 236.0],
            rim_strength: 0.16,
            ribbon_front: [248.0, 252.0, 252.0],
            ribbon_back_top: [194.0, 208.0, 214.0],
            ribbon_back_bot: [142.0, 158.0, 166.0],
            spark_top: [92.0, 236.0, 188.0],
            spark_bot: [20.0, 184.0, 136.0],
            glass_effect: false,
            light_bg: false,
        },
    }
}

fn sample_icon_pixel(style: AppIconStyle, u: f32, v: f32, px: f32) -> [u8; 4] {
    let pal = palette_for(style);
    // Centered coordinates in [-1, 1] inside an Apple-style superellipse squircle.
    let cx = (u - 0.5) * 2.0;
    let cy = (v - 0.5) * 2.0;
    let sd = squircle_sdf(cx, cy, 0.88, 4.6);
    let aa = (px * 2.6).max(0.012);
    let mask = smoothstep(aa, -aa, sd);
    if mask <= 0.001 {
        return [0, 0, 0, 0];
    }

    // Smooth vertical-diagonal background gradient.
    let grad_t = (v * 0.88 + u * 0.12).clamp(0.0, 1.0);
    let mut rgb = lerp3(pal.bg_top, pal.bg_bottom, grad_t);

    // Subtle ambient top-left illumination.
    if !pal.light_bg {
        let glow = (1.0 - ((u - 0.30).hypot(v - 0.20) / 0.85)).clamp(0.0, 1.0);
        let boost = if pal.glass_effect { 0.42 } else { 0.12 };
        rgb = lerp3(rgb, [255.0, 255.0, 255.0], glow * glow * boost);
    }

    // Extra Liquid Glass specular top dome & translucent caustic highlight.
    if pal.glass_effect {
        let dome = smoothstep(0.50, 0.06, v) * (1.0 - (cx * cx * 0.55).clamp(0.0, 1.0));
        rgb = lerp3(rgb, [255.0, 255.0, 255.0], dome * 0.30);
        let bottom_bounce = smoothstep(0.68, 0.96, v) * (1.0 - (cx * cx * 0.7).clamp(0.0, 1.0));
        rgb = lerp3(rgb, [160.0, 232.0, 255.0], bottom_bounce * 0.24);
    }

    // Crisp inner squircle rim (stronger on top-left for Liquid Glass).
    let rim = smoothstep(-0.075, -0.015, sd);
    let rim_mod = if pal.glass_effect {
        (0.85 - v * 0.45 + (0.5 - u) * 0.25).clamp(0.28, 1.0)
    } else {
        1.0
    };
    rgb = lerp3(rgb, pal.rim_color, rim * rim_mod * pal.rim_strength);

    // --- Layered 3D Ribbon "W" + Floating Spark Emblem ---
    // Three thick rounded capsule strokes forming a sculptural ribbon "W":
    //   Back stroke (middle-up):  (-0.18,  0.26) -> ( 0.02, -0.14)
    //   Front stroke 1 (left):    (-0.46, -0.14) -> (-0.18,  0.26)
    //   Front stroke 2 (right):   ( 0.02, -0.14) -> ( 0.26,  0.26)
    //   Right spark stroke (up):  ( 0.26,  0.26) -> ( 0.45, -0.06)
    //   Floating spark dot:       ( 0.49, -0.32), r = 0.125
    let r_stroke = 0.138;

    let d_back = segment_sdf(cx, cy, -0.18, 0.26, 0.02, -0.14) - r_stroke;
    let d_left = segment_sdf(cx, cy, -0.46, -0.14, -0.18, 0.26) - r_stroke;
    let d_mid_right = segment_sdf(cx, cy, 0.02, -0.14, 0.26, 0.26) - r_stroke;
    let d_right_up = segment_sdf(cx, cy, 0.26, 0.26, 0.44, -0.04) - r_stroke;
    let d_spark = (cx - 0.48).hypot(cy + 0.30) - 0.125;

    // Soft drop shadow behind the entire emblem for depth.
    let d_all_shadow = {
        let sx = cx;
        let sy = cy - 0.05;
        let s1 = segment_sdf(sx, sy, -0.46, -0.14, -0.18, 0.26) - r_stroke;
        let s2 = segment_sdf(sx, sy, -0.18, 0.26, 0.02, -0.14) - r_stroke;
        let s3 = segment_sdf(sx, sy, 0.02, -0.14, 0.26, 0.26) - r_stroke;
        let s4 = segment_sdf(sx, sy, 0.26, 0.26, 0.44, -0.04) - r_stroke;
        let s5 = (sx - 0.48).hypot(sy + 0.30) - 0.125;
        s1.min(s2).min(s3).min(s4).min(s5)
    };
    let shadow_alpha =
        smoothstep(0.11, -0.02, d_all_shadow) * if pal.light_bg { 0.12 } else { 0.28 };
    rgb = lerp3(rgb, [0.0, 0.0, 0.0], shadow_alpha);

    // Layer 1: Back diagonal strokes (middle-up and right-up) with subtle fold shading.
    let back_t = ((cy + 0.22) / 0.52).clamp(0.0, 1.0);
    let back_col = lerp3(pal.ribbon_back_top, pal.ribbon_back_bot, back_t);

    let a_back = smoothstep(aa, -aa, d_back);
    if a_back > 0.001 {
        // Darken where the left front stroke casts a fold shadow onto the back stroke.
        let fold_sh = smoothstep(0.16, -0.04, d_left) * 0.32;
        let shaded = lerp3(back_col, [0.0, 0.0, 0.0], fold_sh);
        rgb = lerp3(rgb, shaded, a_back);
    }

    let a_right_up = smoothstep(aa, -aa, d_right_up);
    if a_right_up > 0.001 {
        let fold_sh = smoothstep(0.16, -0.04, d_mid_right) * 0.30;
        let shaded = lerp3(back_col, [0.0, 0.0, 0.0], fold_sh);
        rgb = lerp3(rgb, shaded, a_right_up);
    }

    // Layer 2: Front diagonal strokes (left-down and mid-right-down) — bright foreground.
    let a_front = smoothstep(aa, -aa, d_left.min(d_mid_right));
    if a_front > 0.001 {
        let sheen = smoothstep(0.28, -0.20, cy) * 0.08;
        let front_col = lerp3(pal.ribbon_front, [255.0, 255.0, 255.0], sheen);
        rgb = lerp3(rgb, front_col, a_front);
    }

    // Layer 3: Luminous floating spark dot at top-right with radial highlight.
    let a_spark = smoothstep(aa, -aa, d_spark);
    if a_spark > 0.001 {
        let spark_t = ((cy + 0.42) / 0.25).clamp(0.0, 1.0);
        let mut spark_col = lerp3(pal.spark_top, pal.spark_bot, spark_t);
        let spec = (1.0 - ((cx - 0.44).hypot(cy + 0.34) / 0.10)).clamp(0.0, 1.0);
        spark_col = lerp3(spark_col, [255.0, 255.0, 255.0], spec * spec * 0.45);
        rgb = lerp3(rgb, spark_col, a_spark);
    }

    let final_alpha = if pal.glass_effect { 248.0 } else { 255.0 };
    [
        rgb[0].round().clamp(0.0, 255.0) as u8,
        rgb[1].round().clamp(0.0, 255.0) as u8,
        rgb[2].round().clamp(0.0, 255.0) as u8,
        (final_alpha * mask).round().clamp(0.0, 255.0) as u8,
    ]
}

/// Signed distance approximation to an Apple-style superellipse squircle.
fn squircle_sdf(x: f32, y: f32, radius: f32, power: f32) -> f32 {
    let ax = (x.abs() / radius).max(1e-6);
    let ay = (y.abs() / radius).max(1e-6);
    let norm = (ax.powf(power) + ay.powf(power)).powf(1.0 / power);
    (norm - 1.0) * radius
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

fn lerp3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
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
        assert_eq!(
            AppIconStyle::from_id("midnight"),
            AppIconStyle::ObsidianMint
        );

        let default_px = render_app_icon_rgba(AppIconStyle::Default, 32);
        let glass_px = render_app_icon_rgba(AppIconStyle::LiquidGlass, 32);
        let paper_px = render_app_icon_rgba(AppIconStyle::PaperAmber, 32);
        assert_eq!(default_px.len(), 32 * 32 * 4);
        assert_ne!(default_px, glass_px);
        assert_ne!(glass_px, paper_px);
        // Corner pixel is transparent outside the squircle mask; center is opaque.
        assert_eq!(default_px[3], 0);
        let center = (16 * 32 + 16) * 4;
        assert!(glass_px[center + 3] > 200);
    }
}
