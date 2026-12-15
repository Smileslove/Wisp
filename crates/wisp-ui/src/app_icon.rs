// SPDX-License-Identifier: GPL-3.0-or-later

//! Original Wisp procedural high-resolution application icons:
//! Apple-style superellipse squircle framing a sculptural dog-eared note page
//! with tactile fold shadow, crisp note lines, and Wisp's signature 4-point
//! luminous spark emblem.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

/// Selectable application icon style.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum AppIconStyle {
    /// Warm espresso squircle with ivory folded note card and amber spark.
    #[default]
    Default,
    /// macOS Liquid Glass translucent crystal-blue squircle with frosted rim and mint spark.
    LiquidGlass,
    /// Saturated azure gradient with crisp white note card and sky-blue spark.
    Azure,
    /// Clean ceramic paper white squircle with charcoal note card and warm orange spark.
    PaperAmber,
    /// Clean ceramic paper white squircle with deep indigo note card and cobalt spark.
    PaperBlue,
    /// Matte obsidian squircle with silver-white note card and emerald mint spark.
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
            Self::Default => "琥珀夜",
            Self::LiquidGlass => "液态玻璃",
            Self::Azure => "晴空蓝",
            Self::PaperAmber => "纸白 · 暖橙",
            Self::PaperBlue => "纸白 · 靛蓝",
            Self::ObsidianMint => "墨夜 · 翡翠",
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
    card_top: [f32; 3],
    card_bot: [f32; 3],
    fold_color: [f32; 3],
    line_primary: [f32; 3],
    line_secondary: [f32; 3],
    spark_top: [f32; 3],
    spark_bot: [f32; 3],
    glass_effect: bool,
    light_bg: bool,
}

fn palette_for(style: AppIconStyle) -> IconPalette {
    match style {
        AppIconStyle::Default => IconPalette {
            bg_top: [54.0, 44.0, 36.0],
            bg_bottom: [22.0, 18.0, 16.0],
            rim_color: [248.0, 200.0, 146.0],
            rim_strength: 0.22,
            card_top: [255.0, 250.0, 242.0],
            card_bot: [236.0, 224.0, 208.0],
            fold_color: [212.0, 194.0, 172.0],
            line_primary: [76.0, 58.0, 44.0],
            line_secondary: [148.0, 126.0, 106.0],
            spark_top: [255.0, 166.0, 62.0],
            spark_bot: [228.0, 96.0, 28.0],
            glass_effect: false,
            light_bg: false,
        },
        AppIconStyle::LiquidGlass => IconPalette {
            bg_top: [92.0, 184.0, 255.0],
            bg_bottom: [26.0, 102.0, 240.0],
            rim_color: [255.0, 255.0, 255.0],
            rim_strength: 0.68,
            card_top: [255.0, 255.0, 255.0],
            card_bot: [226.0, 242.0, 255.0],
            fold_color: [182.0, 216.0, 252.0],
            line_primary: [42.0, 114.0, 222.0],
            line_secondary: [116.0, 168.0, 236.0],
            spark_top: [110.0, 248.0, 212.0],
            spark_bot: [20.0, 194.0, 150.0],
            glass_effect: true,
            light_bg: false,
        },
        AppIconStyle::Azure => IconPalette {
            bg_top: [44.0, 140.0, 255.0],
            bg_bottom: [16.0, 74.0, 220.0],
            rim_color: [192.0, 226.0, 255.0],
            rim_strength: 0.26,
            card_top: [255.0, 255.0, 255.0],
            card_bot: [236.0, 244.0, 255.0],
            fold_color: [196.0, 216.0, 248.0],
            line_primary: [34.0, 96.0, 214.0],
            line_secondary: [122.0, 164.0, 232.0],
            spark_top: [255.0, 214.0, 92.0],
            spark_bot: [246.0, 144.0, 42.0],
            glass_effect: false,
            light_bg: false,
        },
        AppIconStyle::PaperAmber => IconPalette {
            bg_top: [255.0, 255.0, 255.0],
            bg_bottom: [242.0, 241.0, 238.0],
            rim_color: [188.0, 186.0, 182.0],
            rim_strength: 0.55,
            card_top: [52.0, 48.0, 46.0],
            card_bot: [30.0, 28.0, 27.0],
            fold_color: [86.0, 80.0, 76.0],
            line_primary: [242.0, 236.0, 228.0],
            line_secondary: [152.0, 144.0, 136.0],
            spark_top: [255.0, 162.0, 58.0],
            spark_bot: [234.0, 94.0, 30.0],
            glass_effect: false,
            light_bg: true,
        },
        AppIconStyle::PaperBlue => IconPalette {
            bg_top: [255.0, 255.0, 255.0],
            bg_bottom: [240.0, 244.0, 250.0],
            rim_color: [184.0, 192.0, 206.0],
            rim_strength: 0.55,
            card_top: [44.0, 62.0, 114.0],
            card_bot: [26.0, 38.0, 76.0],
            fold_color: [76.0, 102.0, 168.0],
            line_primary: [238.0, 244.0, 255.0],
            line_secondary: [148.0, 170.0, 216.0],
            spark_top: [102.0, 186.0, 255.0],
            spark_bot: [38.0, 118.0, 246.0],
            glass_effect: false,
            light_bg: true,
        },
        AppIconStyle::ObsidianMint => IconPalette {
            bg_top: [32.0, 36.0, 42.0],
            bg_bottom: [12.0, 14.0, 18.0],
            rim_color: [196.0, 224.0, 222.0],
            rim_strength: 0.18,
            card_top: [246.0, 252.0, 250.0],
            card_bot: [220.0, 232.0, 230.0],
            fold_color: [176.0, 198.0, 196.0],
            line_primary: [30.0, 44.0, 48.0],
            line_secondary: [102.0, 128.0, 132.0],
            spark_top: [92.0, 240.0, 188.0],
            spark_bot: [18.0, 182.0, 132.0],
            glass_effect: false,
            light_bg: false,
        },
    }
}

fn sample_icon_pixel(style: AppIconStyle, u: f32, v: f32, px: f32) -> [u8; 4] {
    let pal = palette_for(style);
    let cx = (u - 0.5) * 2.0;
    let cy = (v - 0.5) * 2.0;
    let sd = squircle_sdf(cx, cy, 0.88, 4.6);
    let aa = (px * 2.6).max(0.012);
    let mask = smoothstep(aa, -aa, sd);
    if mask <= 0.001 {
        return [0, 0, 0, 0];
    }

    // 1. Background gradient + subtle ambient glow.
    let grad_t = (v * 0.86 + u * 0.14).clamp(0.0, 1.0);
    let mut rgb = lerp3(pal.bg_top, pal.bg_bottom, grad_t);
    if !pal.light_bg {
        let glow = (1.0 - ((u - 0.30).hypot(v - 0.20) / 0.88)).clamp(0.0, 1.0);
        let boost = if pal.glass_effect { 0.44 } else { 0.14 };
        rgb = lerp3(rgb, [255.0, 255.0, 255.0], glow * glow * boost);
    }
    if pal.glass_effect {
        let dome = smoothstep(0.50, 0.05, v) * (1.0 - (cx * cx * 0.55).clamp(0.0, 1.0));
        rgb = lerp3(rgb, [255.0, 255.0, 255.0], dome * 0.32);
        let bounce = smoothstep(0.66, 0.96, v) * (1.0 - (cx * cx * 0.65).clamp(0.0, 1.0));
        rgb = lerp3(rgb, [160.0, 232.0, 255.0], bounce * 0.26);
    }

    // Crisp inner squircle rim.
    let rim = smoothstep(-0.075, -0.015, sd);
    let rim_mod = if pal.glass_effect {
        (0.86 - v * 0.44 + (0.5 - u) * 0.24).clamp(0.28, 1.0)
    } else {
        1.0
    };
    rgb = lerp3(rgb, pal.rim_color, rim * rim_mod * pal.rim_strength);

    // 2. Sculptural dog-eared note page (centered, slightly taller than wide).
    // Page bounds: x in [-0.46, 0.46], y in [-0.54, 0.54], corner radius 0.13.
    // Top-right dog-ear cut plane: (x - 0.16) + (-y - 0.24) = 0  =>  x - y = 0.40
    let page_box = rounded_box_sdf(cx, cy, 0.46, 0.54, 0.13);
    let cut_plane = (cx - cy - 0.40) * std::f32::consts::FRAC_1_SQRT_2;
    let page_sdf = page_box.max(cut_plane);

    // Soft drop shadow beneath the note page.
    let shadow_box = rounded_box_sdf(cx, cy - 0.06, 0.46, 0.54, 0.13);
    let shadow_cut = (cx - (cy - 0.06) - 0.40) * std::f32::consts::FRAC_1_SQRT_2;
    let page_shadow_sdf = shadow_box.max(shadow_cut);
    let shadow_a =
        smoothstep(0.14, -0.02, page_shadow_sdf) * if pal.light_bg { 0.16 } else { 0.34 };
    rgb = lerp3(rgb, [0.0, 0.0, 0.0], shadow_a);

    // Fill the note page.
    let page_a = smoothstep(aa, -aa, page_sdf);
    if page_a > 0.001 {
        let pt = ((cy + 0.54) / 1.08).clamp(0.0, 1.0);
        let mut page_col = lerp3(pal.card_top, pal.card_bot, pt);

        // Subtle fold shadow cast below the folded corner onto the page body.
        let fold_sh_box = rounded_box_sdf(cx - 0.31, cy + 0.35, 0.16, 0.16, 0.05);
        let fold_sh_a = smoothstep(0.08, -0.02, fold_sh_box) * 0.18;
        page_col = lerp3(page_col, [0.0, 0.0, 0.0], fold_sh_a);

        // Minimalist rounded note lines inside the page.
        let line1 = segment_sdf(cx, cy, -0.28, -0.20, 0.06, -0.20) - 0.046;
        let line2 = segment_sdf(cx, cy, -0.28, 0.02, 0.24, 0.02) - 0.042;
        let line3 = segment_sdf(cx, cy, -0.28, 0.24, 0.02, 0.24) - 0.042;

        let a_l1 = smoothstep(aa, -aa, line1);
        let a_l2 = smoothstep(aa, -aa, line2.min(line3));
        page_col = lerp3(page_col, pal.line_primary, a_l1);
        page_col = lerp3(page_col, pal.line_secondary, a_l2);

        rgb = lerp3(rgb, page_col, page_a);
    }

    // 3. Folded top-right dog-ear flap: sits in x in [0.16, 0.46], y in [-0.54, -0.24],
    //    below/left of the diagonal cut `x - y <= 0.40`.
    let flap_box = rounded_box_sdf(cx - 0.31, cy + 0.39, 0.15, 0.15, 0.045);
    let flap_diag = (cx - cy - 0.40) * std::f32::consts::FRAC_1_SQRT_2;
    let flap_sdf = flap_box.max(flap_diag);
    let flap_a = smoothstep(aa, -aa, flap_sdf);
    if flap_a > 0.001 {
        let flap_t = ((cx - 0.16) / 0.30).clamp(0.0, 1.0);
        let flap_col = lerp3(pal.fold_color, pal.card_top, flap_t * 0.35);
        rgb = lerp3(rgb, flap_col, flap_a);
    }

    // 4. Wisp signature 4-point luminous spark badge floating at bottom-right of the note.
    let sx = cx - 0.28;
    let sy = cy - 0.28;
    let spark_sdf = four_point_star_sdf(sx, sy, 0.26, 0.30);
    // Soft ambient halo behind the spark.
    let spark_halo = smoothstep(0.16, -0.02, spark_sdf) * 0.28;
    rgb = lerp3(rgb, pal.spark_top, spark_halo);

    let spark_a = smoothstep(aa, -aa, spark_sdf);
    if spark_a > 0.001 {
        let st = ((sy + 0.26) / 0.52).clamp(0.0, 1.0);
        let mut spark_col = lerp3(pal.spark_top, pal.spark_bot, st);
        let core = (1.0 - (sx.hypot(sy) / 0.14)).clamp(0.0, 1.0);
        spark_col = lerp3(spark_col, [255.0, 255.0, 255.0], core * core * 0.55);
        rgb = lerp3(rgb, spark_col, spark_a);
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

fn rounded_box_sdf(x: f32, y: f32, bx: f32, by: f32, r: f32) -> f32 {
    let qx = x.abs() - bx + r;
    let qy = y.abs() - by + r;
    qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r
}

/// Smooth concave 4-point spark/star SDF (astroid-like silhouette).
fn four_point_star_sdf(x: f32, y: f32, radius: f32, sharpness: f32) -> f32 {
    let ax = (x.abs() / radius).max(1e-6);
    let ay = (y.abs() / radius).max(1e-6);
    let p = sharpness.clamp(0.35, 0.85);
    let d = (ax.powf(p) + ay.powf(p)).powf(1.0 / p);
    (d - 1.0) * radius * 0.55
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
