// SPDX-License-Identifier: GPL-3.0-or-later

//! Floating HSVA color picker popover anchored to inline color swatches.

use crate::backend::{Color, FontKind, Painter};
use crate::components::color_swatch::{
    format_color_literal, hsv_to_rgba, rgba_to_hsv, ColorFormat,
};
use crate::components::common::{centered_baseline, draw_outline, hovered};
use crate::layout::{Layout, ShellMetrics, RADIUS_ROW};
use crate::theme::{mix, Palette};
use crate::{HitRegion, HitTarget, Rect, ShellState};

const PRESET_COLORS: [[u8; 4]; 8] = [
    [239, 68, 68, 255],  // Red
    [249, 115, 22, 255], // Orange
    [234, 179, 8, 255],  // Yellow
    [34, 197, 94, 255],  // Green
    [6, 182, 212, 255],  // Cyan
    [59, 130, 246, 255], // Blue
    [139, 92, 246, 255], // Violet
    [236, 72, 153, 255], // Pink
];

/// Interactive state for the floating color picker popover.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ColorPickerState {
    pub(crate) block_index: usize,
    pub(crate) line: usize,
    pub(crate) char_start: usize,
    pub(crate) char_end: usize,
    pub(crate) anchor: (f32, f32),
    pub(crate) hue: f32,
    pub(crate) sat: f32,
    pub(crate) val: f32,
    pub(crate) alpha: f32,
    pub(crate) format: ColorFormat,
}

impl ColorPickerState {
    pub(crate) fn new(
        block_index: usize,
        line: usize,
        char_start: usize,
        char_end: usize,
        anchor: (f32, f32),
        rgba: [u8; 4],
        is_rgb_fn: bool,
    ) -> Self {
        let (hue, sat, val) = rgba_to_hsv(rgba);
        let alpha = rgba[3] as f32 / 255.0;
        let format = if is_rgb_fn {
            if rgba[3] < 255 {
                ColorFormat::Rgba
            } else {
                ColorFormat::Rgb
            }
        } else {
            ColorFormat::Hex
        };
        Self {
            block_index,
            line,
            char_start,
            char_end,
            anchor,
            hue,
            sat,
            val,
            alpha,
            format,
        }
    }

    pub(crate) fn rgba(&self) -> [u8; 4] {
        hsv_to_rgba(self.hue, self.sat, self.val, self.alpha)
    }

    pub(crate) fn formatted(&self) -> String {
        format_color_literal(self.rgba(), self.format)
    }

    pub(crate) fn set_rgba(&mut self, rgba: [u8; 4]) {
        let (h, s, v) = rgba_to_hsv(rgba);
        self.hue = h;
        self.sat = s;
        self.val = v;
        self.alpha = rgba[3] as f32 / 255.0;
    }
}

/// Deterministic layout rectangles for the color picker popover, shared by
/// painting and pointer hit mapping.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ColorPickerGeometry {
    pub(crate) card: Rect,
    pub(crate) sv: Rect,
    pub(crate) hue: Rect,
    pub(crate) alpha: Rect,
    pub(crate) presets_y: f32,
    pub(crate) preset_size: f32,
    pub(crate) preset_gap: f32,
    pub(crate) format_y: f32,
    pub(crate) footer_y: f32,
    pub(crate) pad: f32,
}

pub(crate) fn color_picker_geometry(
    anchor: (f32, f32),
    window: Rect,
    metrics: ShellMetrics,
) -> ColorPickerGeometry {
    let pad = metrics.scale(10.0);
    let card_w = metrics.scale(224.0);
    let inner_w = card_w - pad * 2.0;
    let sv_h = metrics.scale(112.0);
    let bar_h = metrics.scale(12.0);
    let gap = metrics.scale(8.0);
    let preset_size = metrics.scale(16.0);
    let preset_gap = ((inner_w - preset_size * 8.0) / 7.0).max(2.0);
    let format_h = metrics.scale(22.0);
    let footer_h = metrics.scale(26.0);
    let card_h = pad
        + sv_h
        + gap
        + bar_h
        + gap
        + bar_h
        + gap
        + preset_size
        + gap
        + format_h
        + gap
        + footer_h
        + pad;

    let margin = metrics.scale(8.0);
    let x = anchor.0.clamp(
        window.x + margin,
        (window.right() - card_w - margin).max(window.x + margin),
    );
    let below_y = anchor.1 + metrics.scale(6.0);
    let y = if below_y + card_h <= window.bottom() - margin {
        below_y
    } else {
        (anchor.1 - card_h - metrics.scale(18.0)).clamp(
            window.y + margin,
            (window.bottom() - card_h - margin).max(window.y + margin),
        )
    };

    let card = Rect::new(x.round(), y.round(), card_w.round(), card_h.round());
    let sv = Rect::new(card.x + pad, card.y + pad, inner_w, sv_h);
    let hue = Rect::new(card.x + pad, sv.bottom() + gap, inner_w, bar_h);
    let alpha = Rect::new(card.x + pad, hue.bottom() + gap, inner_w, bar_h);
    let presets_y = alpha.bottom() + gap;
    let format_y = presets_y + preset_size + gap;
    let footer_y = format_y + format_h + gap;

    ColorPickerGeometry {
        card,
        sv,
        hue,
        alpha,
        presets_y,
        preset_size,
        preset_gap,
        format_y,
        footer_y,
        pad,
    }
}

pub(super) fn draw_color_picker(
    frame: &mut Painter<'_, '_>,
    layout: &Layout,
    state: &ShellState,
    palette: &Palette,
    hits: &mut Vec<HitRegion>,
) {
    let Some(picker) = state.color_picker.as_ref() else {
        return;
    };
    let metrics = layout.metrics;
    let geom = color_picker_geometry(picker.anchor, layout.window, metrics);
    let card_radius = metrics.scale(10.0);
    frame.shadow(
        geom.card,
        card_radius,
        metrics.scale(14.0),
        metrics.scale(4.0),
        Color::hex(0x000000).alpha(0.28),
    );
    frame.rect_clipped(geom.card, palette.sidebar_bg, card_radius, layout.window);
    draw_outline(frame, geom.card, palette.border, card_radius, layout.window);

    // 1. SV gradient pad (64x40 RGBA bitmap scaled cleanly).
    const SV_W: u32 = 64;
    const SV_H: u32 = 40;
    let mut sv_rgba = vec![0u8; (SV_W * SV_H * 4) as usize];
    for py in 0..SV_H {
        let v = 1.0 - (py as f32 / (SV_H - 1) as f32);
        for px in 0..SV_W {
            let s = px as f32 / (SV_W - 1) as f32;
            let c = hsv_to_rgba(picker.hue, s, v, 1.0);
            let off = ((py * SV_W + px) * 4) as usize;
            sv_rgba[off..off + 4].copy_from_slice(&c);
        }
    }
    frame.pixels_scaled(geom.sv, SV_W, SV_H, &sv_rgba, layout.window);
    draw_outline(frame, geom.sv, palette.border, 3.0, layout.window);
    let sv_kx = geom.sv.x + picker.sat * geom.sv.w;
    let sv_ky = geom.sv.y + (1.0 - picker.val) * geom.sv.h;
    draw_knob(frame, sv_kx, sv_ky, 5.0, layout.window);
    hits.push((geom.sv, HitTarget::ColorPickerSv));

    // 2. Hue rainbow slider (96x1 RGBA bitmap).
    const HUE_W: u32 = 96;
    let mut hue_rgba = vec![0u8; (HUE_W * 4) as usize];
    for px in 0..HUE_W {
        let h = (px as f32 / (HUE_W - 1) as f32) * 360.0;
        let c = hsv_to_rgba(h, 1.0, 1.0, 1.0);
        let off = (px * 4) as usize;
        hue_rgba[off..off + 4].copy_from_slice(&c);
    }
    frame.pixels_scaled(geom.hue, HUE_W, 1, &hue_rgba, layout.window);
    draw_outline(frame, geom.hue, palette.border, 3.0, layout.window);
    let hue_kx = geom.hue.x + (picker.hue / 360.0).clamp(0.0, 1.0) * geom.hue.w;
    draw_knob(
        frame,
        hue_kx,
        geom.hue.y + geom.hue.h * 0.5,
        5.0,
        layout.window,
    );
    hits.push((geom.hue, HitTarget::ColorPickerHue));

    // 3. Alpha slider over checkerboard.
    let checker_a = mix(palette.group_bg, palette.editor_bg, 0.55);
    let checker_b = mix(palette.border, palette.editor_bg, 0.25);
    frame.checker(geom.alpha, 4.0, checker_a, checker_b, layout.window);
    const ALPHA_W: u32 = 64;
    let base_rgb = hsv_to_rgba(picker.hue, picker.sat, picker.val, 1.0);
    let mut alpha_rgba = vec![0u8; (ALPHA_W * 4) as usize];
    for px in 0..ALPHA_W {
        let a = ((px as f32 / (ALPHA_W - 1) as f32) * 255.0).round() as u8;
        let off = (px * 4) as usize;
        alpha_rgba[off] = base_rgb[0];
        alpha_rgba[off + 1] = base_rgb[1];
        alpha_rgba[off + 2] = base_rgb[2];
        alpha_rgba[off + 3] = a;
    }
    frame.pixels_scaled(geom.alpha, ALPHA_W, 1, &alpha_rgba, layout.window);
    draw_outline(frame, geom.alpha, palette.border, 3.0, layout.window);
    let alpha_kx = geom.alpha.x + picker.alpha.clamp(0.0, 1.0) * geom.alpha.w;
    draw_knob(
        frame,
        alpha_kx,
        geom.alpha.y + geom.alpha.h * 0.5,
        5.0,
        layout.window,
    );
    hits.push((geom.alpha, HitTarget::ColorPickerAlpha));

    // 4. Quick preset swatches row.
    for (idx, rgba) in PRESET_COLORS.into_iter().enumerate() {
        let x = geom.card.x + geom.pad + idx as f32 * (geom.preset_size + geom.preset_gap);
        let swatch_rect = Rect::new(x, geom.presets_y, geom.preset_size, geom.preset_size);
        let rgb = ((rgba[0] as u32) << 16) | ((rgba[1] as u32) << 8) | (rgba[2] as u32);
        frame.rect_clipped(swatch_rect, Color::hex(rgb), 4.0, layout.window);
        let border = if hovered(state, swatch_rect) {
            palette.text
        } else {
            palette.border
        };
        draw_outline(frame, swatch_rect, border, 4.0, layout.window);
        hits.push((swatch_rect, HitTarget::ColorPickerPreset(rgba)));
    }

    // 5. Output format pills: HEX / RGB / RGBA.
    let fmt_h = metrics.scale(22.0);
    let fmt_gap = metrics.scale(4.0);
    let inner_w = geom.card.w - geom.pad * 2.0;
    let fmt_w = (inner_w - fmt_gap * 2.0) / 3.0;
    let fmt_font = metrics.scale(10.5).max(9.5);
    for (idx, (label, fmt)) in [
        ("HEX", ColorFormat::Hex),
        ("RGB", ColorFormat::Rgb),
        ("RGBA", ColorFormat::Rgba),
    ]
    .into_iter()
    .enumerate()
    {
        let pill = Rect::new(
            geom.card.x + geom.pad + idx as f32 * (fmt_w + fmt_gap),
            geom.format_y,
            fmt_w,
            fmt_h,
        );
        let selected = picker.format == fmt;
        let is_hov = hovered(state, pill);
        let bg = if selected {
            mix(palette.accent, palette.group_bg, 0.20)
        } else if is_hov {
            palette.hover
        } else {
            mix(palette.group_bg, palette.editor_bg, 0.5)
        };
        frame.rect_clipped(pill, bg, RADIUS_ROW, layout.window);
        if selected {
            draw_outline(
                frame,
                pill,
                palette.accent.alpha(0.65),
                RADIUS_ROW,
                layout.window,
            );
        }
        let tw = frame.measure(FontKind::Ui, fmt_font, label);
        let base = centered_baseline(frame, FontKind::Ui, fmt_font, pill);
        frame.text(
            FontKind::Ui,
            fmt_font,
            pill.x + (pill.w - tw) * 0.5,
            base,
            label,
            if selected {
                palette.accent
            } else {
                palette.text_muted
            },
            layout.window,
        );
        hits.push((pill, HitTarget::ColorPickerFormat(idx as u8)));
    }

    // 6. Footer: preview swatch + literal readout + Apply button.
    let footer_h = metrics.scale(26.0);
    let preview = Rect::new(geom.card.x + geom.pad, geom.footer_y + 3.0, 20.0, 20.0);
    frame.checker(preview, 4.0, checker_a, checker_b, layout.window);
    let rgba = picker.rgba();
    let rgb_u32 = ((rgba[0] as u32) << 16) | ((rgba[1] as u32) << 8) | (rgba[2] as u32);
    frame.rect_clipped(
        preview,
        Color::hex(rgb_u32).alpha(rgba[3] as f32 / 255.0),
        4.0,
        layout.window,
    );
    draw_outline(frame, preview, palette.border, 4.0, layout.window);

    let apply_w = metrics.scale(52.0);
    let apply_rect = Rect::new(
        geom.card.right() - geom.pad - apply_w,
        geom.footer_y,
        apply_w,
        footer_h,
    );
    let apply_hov = hovered(state, apply_rect);
    let apply_bg = if apply_hov {
        palette.accent
    } else {
        mix(palette.accent, palette.group_bg, 0.24)
    };
    frame.rect_clipped(apply_rect, apply_bg, RADIUS_ROW, layout.window);
    draw_outline(
        frame,
        apply_rect,
        palette.accent.alpha(0.7),
        RADIUS_ROW,
        layout.window,
    );
    let apply_font = metrics.scale(11.5).max(10.0);
    let apply_label = "应用";
    let aw = frame.measure(FontKind::Ui, apply_font, apply_label);
    let abase = centered_baseline(frame, FontKind::Ui, apply_font, apply_rect);
    frame.text(
        FontKind::Ui,
        apply_font,
        apply_rect.x + (apply_rect.w - aw) * 0.5,
        abase,
        apply_label,
        if apply_hov {
            palette.editor_bg
        } else {
            palette.accent
        },
        layout.window,
    );
    hits.push((apply_rect, HitTarget::ApplyColorPicker));

    let literal = picker.formatted();
    let lit_clip = Rect::new(
        preview.right() + 6.0,
        geom.footer_y,
        (apply_rect.x - preview.right() - 10.0).max(0.0),
        footer_h,
    );
    let lit_font = metrics.scale(10.5).max(9.5);
    let lbase = centered_baseline(frame, FontKind::Mono, lit_font, lit_clip);
    frame.text(
        FontKind::Mono,
        lit_font,
        lit_clip.x,
        lbase,
        &literal,
        palette.text,
        lit_clip.intersect(layout.window),
    );
}

fn draw_knob(frame: &mut Painter<'_, '_>, cx: f32, cy: f32, radius: f32, clip: Rect) {
    let outer = Rect::new(cx - radius, cy - radius, radius * 2.0, radius * 2.0);
    frame.rect_clipped(outer, Color::hex(0x000000).alpha(0.65), radius, clip);
    let inner = Rect::new(
        cx - (radius - 1.5),
        cy - (radius - 1.5),
        (radius - 1.5) * 2.0,
        (radius - 1.5) * 2.0,
    );
    frame.rect_clipped(inner, Color::hex(0xffffff), radius - 1.5, clip);
}
