// SPDX-License-Identifier: GPL-3.0-or-later

//! Original Wisp procedural high-resolution application icons:
//! Built directly from Wisp's signature sweeping satin-ribbon gradient `W`
//! (`assets/wisp-icon.svg`), rendered in 6 curated colorways with ambient
//! aurora backlights, radial fold depth shadows, and crisp top bevel rims.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

/// Selectable application icon style.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum AppIconStyle {
    /// Original Wisp midnight navy squircle with Sky Blue -> Violet -> Sakura Pink satin `W`.
    #[default]
    Default,
    /// macOS Liquid Glass translucent crystal-blue squircle with frosted dome and cyan-mint `W`.
    LiquidGlass,
    /// Warm espresso squircle with Champagne Gold -> Warm Amber -> Sunset Coral satin `W`.
    Azure,
    /// Warm ivory cloud squircle with Sunset Peach -> Coral Rose -> Soft Violet satin `W`.
    PaperAmber,
    /// Deep cosmic plum-indigo squircle with Lavender -> Orchid Magenta -> Blush Peach satin `W`.
    PaperBlue,
    /// Deep Nordic petrol-teal squircle with Glacier Aqua -> Emerald Mint -> Pale Gold satin `W`.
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
            Self::Default => "极光夜",
            Self::LiquidGlass => "液态玻璃",
            Self::Azure => "落日熔金",
            Self::PaperAmber => "晨雾白",
            Self::PaperBlue => "星云紫",
            Self::ObsidianMint => "北境极光",
        }
    }

    /// Parse from a persisted configuration string (defaults to [`Self::Default`]).
    pub fn from_id(id: &str) -> Self {
        match id.trim().to_ascii_lowercase().as_str() {
            "liquid_glass" | "liquid-glass" | "glass" => Self::LiquidGlass,
            "azure" | "amber" | "gold" | "blue" => Self::Azure,
            "paper_amber" | "paper-amber" | "white_amber" | "paper_aurora" => Self::PaperAmber,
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
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn render_app_icon_png(style: AppIconStyle, size: u32) -> Vec<u8> {
    let rgba = render_app_icon_rgba(style, size);
    crate::backend::encode_png(size, size, &rgba)
}

#[derive(Clone, Copy)]
struct IconPalette {
    bg_top: [f32; 3],
    bg_mid: [f32; 3],
    bg_bottom: [f32; 3],
    rim_top: [f32; 3],
    rim_strength: f32,
    glow_left: [f32; 3],
    glow_mid: [f32; 3],
    glow_right: [f32; 3],
    glow_strength: f32,
    /// Continuous 4-leg satin ribbon gradient stops:
    /// leg1 (front-left down), leg2 (back-left up), leg3 (inner-right down), leg4 (front-right up).
    leg1: ([f32; 3], [f32; 3], [f32; 3]),
    leg2: ([f32; 3], [f32; 3], [f32; 3]),
    leg3: ([f32; 3], [f32; 3], [f32; 3]),
    leg4: ([f32; 3], [f32; 3], [f32; 3]),
    bend_shadow_l: [f32; 3],
    bend_shadow_m: [f32; 3],
    bend_shadow_r: [f32; 3],
    glass_effect: bool,
    light_bg: bool,
}

fn palette_for(style: AppIconStyle) -> IconPalette {
    match style {
        // 1:1 faithful to Wisp's original `assets/wisp-icon.svg` (Midnight Navy + Blue->Violet->Pink)
        AppIconStyle::Default => IconPalette {
            bg_top: [23.0, 30.0, 52.0],
            bg_mid: [14.0, 19.0, 34.0],
            bg_bottom: [8.0, 11.0, 20.0],
            rim_top: [156.0, 180.0, 232.0],
            rim_strength: 0.36,
            glow_left: [56.0, 189.0, 248.0],
            glow_mid: [139.0, 92.0, 246.0],
            glow_right: [244.0, 114.0, 182.0],
            glow_strength: 0.30,
            leg1: (
                [186.0, 230.0, 253.0],
                [72.0, 174.0, 255.0],
                [66.0, 158.0, 255.0],
            ),
            leg2: (
                [29.0, 99.0, 237.0],
                [62.0, 120.0, 250.0],
                [143.0, 164.0, 255.0],
            ),
            leg3: (
                [142.0, 165.0, 255.0],
                [160.0, 114.0, 248.0],
                [223.0, 106.0, 212.0],
            ),
            leg4: (
                [220.0, 116.0, 230.0],
                [244.0, 126.0, 197.0],
                [255.0, 212.0, 232.0],
            ),
            bend_shadow_l: [10.0, 26.0, 79.0],
            bend_shadow_m: [30.0, 17.0, 72.0],
            bend_shadow_r: [59.0, 10.0, 53.0],
            glass_effect: false,
            light_bg: false,
        },
        // Liquid Glass crystal-blue squircle + Frost White -> Sky Cyan -> Emerald Mint satin W
        AppIconStyle::LiquidGlass => IconPalette {
            bg_top: [92.0, 184.0, 255.0],
            bg_mid: [48.0, 134.0, 248.0],
            bg_bottom: [20.0, 88.0, 232.0],
            rim_top: [255.0, 255.0, 255.0],
            rim_strength: 0.72,
            glow_left: [190.0, 242.0, 255.0],
            glow_mid: [148.0, 224.0, 255.0],
            glow_right: [124.0, 252.0, 220.0],
            glow_strength: 0.24,
            leg1: (
                [255.0, 255.0, 255.0],
                [234.0, 247.0, 255.0],
                [210.0, 238.0, 255.0],
            ),
            leg2: (
                [166.0, 214.0, 255.0],
                [198.0, 234.0, 255.0],
                [232.0, 248.0, 255.0],
            ),
            leg3: (
                [224.0, 248.0, 255.0],
                [186.0, 246.0, 238.0],
                [120.0, 242.0, 214.0],
            ),
            leg4: (
                [94.0, 236.0, 204.0],
                [146.0, 250.0, 222.0],
                [232.0, 255.0, 246.0],
            ),
            bend_shadow_l: [14.0, 62.0, 148.0],
            bend_shadow_m: [18.0, 78.0, 152.0],
            bend_shadow_r: [12.0, 96.0, 118.0],
            glass_effect: true,
            light_bg: false,
        },
        // Warm Espresso Obsidian + Champagne Gold -> Warm Amber -> Sunset Coral satin W
        AppIconStyle::Azure => IconPalette {
            bg_top: [48.0, 38.0, 30.0],
            bg_mid: [30.0, 24.0, 19.0],
            bg_bottom: [16.0, 13.0, 11.0],
            rim_top: [248.0, 204.0, 148.0],
            rim_strength: 0.30,
            glow_left: [255.0, 206.0, 108.0],
            glow_mid: [248.0, 148.0, 56.0],
            glow_right: [244.0, 102.0, 82.0],
            glow_strength: 0.28,
            leg1: (
                [255.0, 240.0, 196.0],
                [255.0, 198.0, 92.0],
                [248.0, 162.0, 54.0],
            ),
            leg2: (
                [212.0, 114.0, 32.0],
                [238.0, 144.0, 44.0],
                [252.0, 184.0, 88.0],
            ),
            leg3: (
                [252.0, 178.0, 84.0],
                [246.0, 132.0, 58.0],
                [234.0, 92.0, 66.0],
            ),
            leg4: (
                [232.0, 94.0, 68.0],
                [248.0, 128.0, 96.0],
                [255.0, 214.0, 188.0],
            ),
            bend_shadow_l: [86.0, 38.0, 8.0],
            bend_shadow_m: [96.0, 34.0, 12.0],
            bend_shadow_r: [98.0, 24.0, 22.0],
            glass_effect: false,
            light_bg: false,
        },
        // Warm Ivory Cloud (echoing Wisp's Warm Paper theme) + Peach -> Coral Rose -> Violet W
        AppIconStyle::PaperAmber => IconPalette {
            bg_top: [255.0, 252.0, 247.0],
            bg_mid: [250.0, 245.0, 238.0],
            bg_bottom: [241.0, 234.0, 226.0],
            rim_top: [204.0, 194.0, 182.0],
            rim_strength: 0.50,
            glow_left: [255.0, 184.0, 122.0],
            glow_mid: [244.0, 114.0, 152.0],
            glow_right: [158.0, 112.0, 248.0],
            glow_strength: 0.11,
            leg1: (
                [255.0, 198.0, 112.0],
                [252.0, 138.0, 88.0],
                [242.0, 108.0, 96.0],
            ),
            leg2: (
                [218.0, 74.0, 96.0],
                [238.0, 92.0, 124.0],
                [244.0, 126.0, 168.0],
            ),
            leg3: (
                [238.0, 118.0, 174.0],
                [196.0, 96.0, 214.0],
                [142.0, 86.0, 236.0],
            ),
            leg4: (
                [136.0, 88.0, 234.0],
                [162.0, 118.0, 248.0],
                [212.0, 182.0, 255.0],
            ),
            bend_shadow_l: [118.0, 32.0, 42.0],
            bend_shadow_m: [112.0, 28.0, 86.0],
            bend_shadow_r: [64.0, 26.0, 116.0],
            glass_effect: false,
            light_bg: true,
        },
        // Deep Cosmic Plum-Indigo + Electric Lavender -> Orchid Magenta -> Warm Blush Peach W
        AppIconStyle::PaperBlue => IconPalette {
            bg_top: [44.0, 26.0, 74.0],
            bg_mid: [28.0, 16.0, 50.0],
            bg_bottom: [15.0, 9.0, 28.0],
            rim_top: [212.0, 174.0, 255.0],
            rim_strength: 0.34,
            glow_left: [168.0, 124.0, 255.0],
            glow_mid: [236.0, 88.0, 196.0],
            glow_right: [255.0, 164.0, 132.0],
            glow_strength: 0.32,
            leg1: (
                [220.0, 204.0, 255.0],
                [164.0, 122.0, 255.0],
                [140.0, 96.0, 248.0],
            ),
            leg2: (
                [112.0, 58.0, 218.0],
                [158.0, 78.0, 234.0],
                [214.0, 108.0, 236.0],
            ),
            leg3: (
                [218.0, 106.0, 232.0],
                [238.0, 96.0, 182.0],
                [248.0, 118.0, 142.0],
            ),
            leg4: (
                [248.0, 120.0, 138.0],
                [255.0, 160.0, 134.0],
                [255.0, 224.0, 198.0],
            ),
            bend_shadow_l: [42.0, 14.0, 96.0],
            bend_shadow_m: [68.0, 16.0, 92.0],
            bend_shadow_r: [96.0, 22.0, 58.0],
            glass_effect: false,
            light_bg: false,
        },
        // Deep Nordic Petrol-Teal + Glacier Aqua -> Emerald Mint -> Warm Aurora Gold W
        AppIconStyle::ObsidianMint => IconPalette {
            bg_top: [18.0, 46.0, 52.0],
            bg_mid: [11.0, 30.0, 36.0],
            bg_bottom: [6.0, 17.0, 22.0],
            rim_top: [144.0, 234.0, 222.0],
            rim_strength: 0.32,
            glow_left: [52.0, 212.0, 248.0],
            glow_mid: [42.0, 226.0, 172.0],
            glow_right: [248.0, 224.0, 128.0],
            glow_strength: 0.30,
            leg1: (
                [188.0, 246.0, 255.0],
                [64.0, 212.0, 244.0],
                [36.0, 184.0, 218.0],
            ),
            leg2: (
                [16.0, 136.0, 162.0],
                [26.0, 182.0, 174.0],
                [74.0, 226.0, 188.0],
            ),
            leg3: (
                [76.0, 228.0, 184.0],
                [122.0, 234.0, 152.0],
                [192.0, 232.0, 118.0],
            ),
            leg4: (
                [198.0, 232.0, 116.0],
                [242.0, 234.0, 134.0],
                [255.0, 248.0, 206.0],
            ),
            bend_shadow_l: [6.0, 52.0, 72.0],
            bend_shadow_m: [10.0, 68.0, 58.0],
            bend_shadow_r: [46.0, 74.0, 28.0],
            glass_effect: false,
            light_bg: false,
        },
    }
}

fn sample_icon_pixel(style: AppIconStyle, u: f32, v: f32, px: f32) -> [u8; 4] {
    let pal = palette_for(style);
    // Work directly in the `assets/wisp-icon.svg` 1024x1024 coordinate system.
    let x = u * 1024.0;
    let y = v * 1024.0;
    let aa = (px * 1024.0 * 1.15).max(1.2);

    // 1. Tile mask: centered 824x824 rounded squircle (rx = 186).
    let tile_sd = rounded_box_sdf(x - 512.0, y - 512.0, 412.0, 412.0, 186.0);
    let mask = smoothstep(aa, -aa, tile_sd);
    if mask <= 0.001 {
        return [0, 0, 0, 0];
    }

    // 2. Background vertical 3-stop gradient + top sheen + aurora backlights.
    let bg_t = ((y - 100.0) / 824.0).clamp(0.0, 1.0);
    let mut rgb = sample_grad3(pal.bg_top, pal.bg_mid, pal.bg_bottom, bg_t);

    if !pal.light_bg {
        let top_sheen = (1.0 - ((x - 512.0).hypot(y - 120.0) / 560.0)).clamp(0.0, 1.0);
        let sheen_boost = if pal.glass_effect { 0.36 } else { 0.16 };
        rgb = lerp3(
            rgb,
            [255.0, 255.0, 255.0],
            top_sheen * top_sheen * sheen_boost,
        );
    }
    if pal.glass_effect {
        let cx = (u - 0.5) * 2.0;
        let dome = smoothstep(0.50, 0.06, v) * (1.0 - (cx * cx * 0.55).clamp(0.0, 1.0));
        rgb = lerp3(rgb, [255.0, 255.0, 255.0], dome * 0.30);
        let bounce = smoothstep(0.68, 0.94, v) * (1.0 - (cx * cx * 0.65).clamp(0.0, 1.0));
        rgb = lerp3(rgb, [160.0, 232.0, 255.0], bounce * 0.24);
    }

    // Three-point aurora backlights matching `assets/wisp-icon.svg`.
    if pal.glow_strength > 0.001 {
        let g_l = radial_falloff(x, y, 356.0, 586.0, 290.0);
        let g_m = radial_falloff(x, y, 512.0, 444.0, 240.0);
        let g_r = radial_falloff(x, y, 672.0, 572.0, 295.0);
        rgb = lerp3(rgb, pal.glow_left, g_l * pal.glow_strength);
        rgb = lerp3(rgb, pal.glow_mid, g_m * pal.glow_strength * 0.72);
        rgb = lerp3(rgb, pal.glow_right, g_r * pal.glow_strength);
    }

    // 3. Exact 4-leg Satin-Ribbon `W` SDFs matching `assets/wisp-icon.svg`:
    //    - Left valley:  (380, 666), r = 62
    //    - Center peak:  (512, 368), r = 62
    //    - Right valley: (644, 666), r = 62
    //    - Outer top shoulders sweep cleanly into the flat horizontal plane `y = 306`.
    let r = 62.0;
    let d_leg2 = segment_sdf(x, y, 380.0, 666.0, 512.0, 368.0) - r;
    let d_leg3 = segment_sdf(x, y, 512.0, 368.0, 644.0, 666.0) - r;

    // Outer legs: capsules extended through y=306 and smoothly clipped by `y >= 306`,
    // reproducing the iconic sculpted flat-top outer wings of `assets/wisp-icon.svg`.
    let d_leg1_raw = segment_sdf(x, y, 224.0, 306.0, 380.0, 666.0) - r;
    let d_leg1 = smooth_max(d_leg1_raw, 306.0 - y, 10.0);

    let d_leg4_raw = segment_sdf(x, y, 800.0, 306.0, 644.0, 666.0) - r;
    let d_leg4 = smooth_max(d_leg4_raw, 306.0 - y, 10.0);

    // Subtle drop shadow under the entire ribbon on light backgrounds.
    if pal.light_bg {
        let sy = y - 22.0;
        let sd_all = (segment_sdf(x, sy, 380.0, 666.0, 512.0, 368.0) - r)
            .min(segment_sdf(x, sy, 512.0, 368.0, 644.0, 666.0) - r)
            .min(smooth_max(
                segment_sdf(x, sy, 224.0, 306.0, 380.0, 666.0) - r,
                306.0 - sy,
                10.0,
            ))
            .min(smooth_max(
                segment_sdf(x, sy, 800.0, 306.0, 644.0, 666.0) - r,
                306.0 - sy,
                10.0,
            ));
        let sh = smoothstep(54.0, -8.0, sd_all) * 0.14;
        rgb = lerp3(rgb, [16.0, 24.0, 48.0], sh);
    }

    // Leg 2 (back-left ascending) + radial fold shadows at left valley & center peak.
    let a2 = smoothstep(aa, -aa, d_leg2);
    if a2 > 0.001 {
        let t2 = project_t(x, y, 362.0, 718.0, 520.0, 306.0);
        let mut col = sample_grad3(pal.leg2.0, pal.leg2.1, pal.leg2.2, t2);
        let sh_l = radial_falloff(x, y, 436.0, 548.0, 128.0) * 0.32;
        let sh_m = radial_falloff(x, y, 512.0, 462.0, 120.0) * 0.28;
        col = lerp3(col, pal.bend_shadow_l, sh_l);
        col = lerp3(col, pal.bend_shadow_m, sh_m);
        rgb = lerp3(rgb, col, a2);
    }

    // Leg 3 (inner-right descending) + radial fold shadow at right valley.
    let a3 = smoothstep(aa, -aa, d_leg3);
    if a3 > 0.001 {
        let t3 = project_t(x, y, 504.0, 306.0, 660.0, 718.0);
        let mut col = sample_grad3(pal.leg3.0, pal.leg3.1, pal.leg3.2, t3);
        let sh_r = radial_falloff(x, y, 588.0, 548.0, 128.0) * 0.30;
        col = lerp3(col, pal.bend_shadow_r, sh_r);
        rgb = lerp3(rgb, col, a3 * 0.96);
    }

    // Leg 1 (front-left descending sweeping ribbon) + subtle top-edge sheen.
    let a1 = smoothstep(aa, -aa, d_leg1);
    if a1 > 0.001 {
        let t1 = project_t(x, y, 196.0, 306.0, 418.0, 722.0);
        let mut col = sample_grad3(pal.leg1.0, pal.leg1.1, pal.leg1.2, t1);
        let top_sheen = smoothstep(26.0, 0.0, (y - 306.0).max(0.0)) * 0.22;
        col = lerp3(col, [255.0, 255.0, 255.0], top_sheen);
        rgb = lerp3(rgb, col, a1 * 0.97);
    }

    // Leg 4 (front-right uplifting sweeping ribbon) + subtle top-edge sheen.
    let a4 = smoothstep(aa, -aa, d_leg4);
    if a4 > 0.001 {
        let t4 = project_t(x, y, 606.0, 722.0, 828.0, 306.0);
        let mut col = sample_grad3(pal.leg4.0, pal.leg4.1, pal.leg4.2, t4);
        let top_sheen = smoothstep(26.0, 0.0, (y - 306.0).max(0.0)) * 0.24;
        col = lerp3(col, [255.0, 255.0, 255.0], top_sheen);
        rgb = lerp3(rgb, col, a4 * 0.97);
    }

    // 4. Whisper-thin squircle inner bevel rim.
    let rim = smoothstep(-20.0, -3.0, tile_sd);
    let rim_mod = if pal.glass_effect {
        (0.92 - v * 0.44 + (0.5 - u) * 0.20).clamp(0.28, 1.0)
    } else {
        (0.95 - v * 0.65).clamp(0.18, 1.0)
    };
    rgb = lerp3(rgb, pal.rim_top, rim * rim_mod * pal.rim_strength);

    let final_alpha = if pal.glass_effect { 248.0 } else { 255.0 };
    [
        rgb[0].round().clamp(0.0, 255.0) as u8,
        rgb[1].round().clamp(0.0, 255.0) as u8,
        rgb[2].round().clamp(0.0, 255.0) as u8,
        (final_alpha * mask).round().clamp(0.0, 255.0) as u8,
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

/// Smooth polynomial maximum (soft intersection of two SDFs).
fn smooth_max(a: f32, b: f32, k: f32) -> f32 {
    let h = (k - (a - b).abs()).max(0.0) / k;
    a.max(b) + h * h * k * 0.25
}

fn project_t(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let bax = bx - ax;
    let bay = by - ay;
    let denom = bax * bax + bay * bay;
    if denom > 1e-6 {
        (((px - ax) * bax + (py - ay) * bay) / denom).clamp(0.0, 1.0)
    } else {
        0.0
    }
}

fn radial_falloff(x: f32, y: f32, cx: f32, cy: f32, radius: f32) -> f32 {
    let d = (x - cx).hypot(y - cy) / radius;
    let t = (1.0 - d).clamp(0.0, 1.0);
    t * t
}

fn sample_grad3(c0: [f32; 3], c1: [f32; 3], c2: [f32; 3], t: f32) -> [f32; 3] {
    if t <= 0.5 {
        lerp3(c0, c1, t * 2.0)
    } else {
        lerp3(c1, c2, (t - 0.5) * 2.0)
    }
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
