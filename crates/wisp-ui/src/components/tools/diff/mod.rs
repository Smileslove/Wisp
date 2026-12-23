// SPDX-License-Identifier: GPL-3.0-or-later

//! Unified content comparison (Diff) workspace: text/code (split & unified),
//! image comparison, binary Hex, and recursive folder diff.

mod multimodal;
mod split;
mod text;
mod unified;

use crate::backend::{Color, FontKind, Painter, Stroke};
use crate::layout::{Layout, RADIUS_ROW};
use crate::theme::{mix, Palette, BLACK, WHITE};
use crate::{DiffPane, DiffViewMode, HitTarget, Rect, ShellState, UiModel};
use wisp_syntax::Language;

use super::super::common::{centered_baseline, draw_outline, hovered};
use super::super::DrawOutput;

use multimodal::{draw_folder_diff_tool, draw_image_diff_tool};
use split::draw_split_diff;
use text::{draw_diff_find_bar, draw_diff_language_menu, draw_nav_button};
use unified::draw_unified_diff;

pub(super) const TOOLBAR_HEIGHT: f32 = 40.0;
pub(super) const FIND_BAR_HEIGHT: f32 = 34.0;
pub(super) const PANE_HEADER_HEIGHT: f32 = 30.0;
pub(super) const DIFF_ROW_HEIGHT: f32 = 24.0;
pub(super) const GUTTER_WIDTH: f32 = 38.0;
pub(super) const SIGN_COL_WIDTH: f32 = 18.0;
pub(super) const OVERVIEW_RULER_WIDTH: f32 = 12.0;

pub(super) const DIFF_LANGUAGE_CHOICES: [(&str, &str); 16] = [
    ("auto", "自动识别"),
    ("json", "JSON"),
    ("rust", "Rust"),
    ("typescript", "TypeScript"),
    ("javascript", "JavaScript"),
    ("python", "Python"),
    ("go", "Go"),
    ("sql", "SQL"),
    ("yaml", "YAML"),
    ("toml", "TOML"),
    ("html", "HTML"),
    ("css", "CSS"),
    ("bash", "Shell"),
    ("java", "Java"),
    ("markdown", "Markdown"),
    ("text", "Plain Text"),
];

#[derive(Debug, Clone, Copy)]
pub(super) struct DiffPalette {
    pub(super) add_row_bg: Color,
    pub(super) add_gutter_bg: Color,
    pub(super) add_word_bg: Color,
    pub(super) add_word_border: Color,
    pub(super) add_bar: Color,
    pub(super) add_sign: Color,
    pub(super) del_row_bg: Color,
    pub(super) del_gutter_bg: Color,
    pub(super) del_word_bg: Color,
    pub(super) del_word_border: Color,
    pub(super) del_bar: Color,
    pub(super) del_sign: Color,
    pub(super) mod_accent: Color,
    pub(super) filler_bg: Color,
    pub(super) filler_hatch: Color,
    pub(super) hunk_edge: Color,
    pub(super) ruler_bg: Color,
    pub(super) ruler_viewport: Color,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum CellTone {
    Equal,
    Added,
    Removed,
    Filler,
}

pub(super) fn draw_diff_tool(
    frame: &mut Painter<'_, '_>,
    layout: &Layout,
    model: &dyn UiModel,
    state: &ShellState,
    palette: &Palette,
    output: &mut DrawOutput,
) {
    if let Some(folder) = model.diff_folder_summary() {
        draw_folder_diff_tool(frame, layout, model, folder, state, palette, output);
        return;
    }
    if let Some(img_compare) = model.diff_image_compare() {
        if img_compare.left.is_some() || img_compare.right.is_some() {
            draw_image_diff_tool(frame, layout, model, img_compare, state, palette, output);
            return;
        }
    }
    let viewport = layout.editor_viewport;
    let metrics = layout.metrics;
    let summary = model.diff_summary();
    let dp = diff_palette(palette);
    let toolbar_h = metrics.scale(TOOLBAR_HEIGHT);
    let pane_header_h = metrics.scale(PANE_HEADER_HEIGHT);
    let small_font = metrics.ui_font_small;

    // 1. Top compact Diff toolbar (stats + language badge + hunk nav + toggles + actions)
    let toolbar = Rect::new(viewport.x, viewport.y, viewport.w, toolbar_h);
    frame.rect_clipped(toolbar, palette.editor_bg, 0.0, viewport);
    frame.stroke(
        &[Stroke::Line(
            toolbar.x,
            toolbar.bottom() - 0.5,
            toolbar.right(),
            toolbar.bottom() - 0.5,
        )],
        1.0,
        palette.separator,
        viewport,
    );

    let pad_x = metrics.scale(14.0);
    let mut left_x = toolbar.x + pad_x;
    let base_y = centered_baseline(frame, FontKind::Ui, small_font, toolbar);

    if model.diff_can_return_to_folder() {
        left_x = draw_return_to_folder_btn(
            frame, toolbar, left_x, small_font, state, palette, metrics, output,
        );
    }

    if summary.left_lines == 0 && summary.right_lines == 0 {
        frame.text(
            FontKind::Ui,
            small_font,
            left_x,
            base_y,
            "粘贴文本，或拖入文件 / 图片 / 文件夹实时对比",
            palette.text_dim,
            toolbar,
        );
    } else if summary.added == 0 && summary.removed == 0 && summary.modified == 0 {
        let label = format!("✓ 内容完全一致（{} 行）", summary.left_lines);
        let w = frame.measure(FontKind::Ui, small_font, &label);
        frame.text(
            FontKind::Ui,
            small_font,
            left_x,
            base_y,
            &label,
            dp.add_sign,
            toolbar,
        );
        left_x += w + metrics.scale(12.0);
    } else {
        for (text, color) in [
            (format!("+{} 新增", summary.added), dp.add_sign),
            (format!("-{} 删除", summary.removed), dp.del_sign),
            (format!("~{} 修改", summary.modified), dp.mod_accent),
        ] {
            let w = frame.measure(FontKind::Ui, small_font, &text);
            frame.text(
                FontKind::Ui,
                small_font,
                left_x,
                base_y,
                &text,
                color,
                toolbar,
            );
            left_x += w + metrics.scale(10.0);
        }
    }

    let diff_lang = Language::from_hint(model.diff_language());
    let has_syntax_lang = !matches!(diff_lang, Language::Text | Language::Unknown);
    let lang_is_manual = model.diff_language_is_manual();
    let lang_badge_rect = {
        let lang_name = diff_lang.display_name();
        let lang_label = if lang_is_manual {
            format!("{lang_name} ▾")
        } else {
            format!("自动·{lang_name} ▾")
        };
        let lw = frame.measure(FontKind::Ui, small_font, &lang_label);
        let badge_w = lw + metrics.scale(12.0);
        let badge_h = metrics.scale(22.0);
        let badge = Rect::new(
            left_x,
            toolbar.y + (toolbar.h - badge_h) * 0.5,
            badge_w,
            badge_h,
        );
        let active = state.diff_lang_menu_open || lang_is_manual;
        let fill = if state.diff_lang_menu_open {
            palette.selected
        } else if hovered(state, badge) {
            palette.hover
        } else {
            palette.group_bg
        };
        frame.rect_clipped(badge, fill, RADIUS_ROW, toolbar);
        draw_outline(
            frame,
            badge,
            if active {
                palette.accent
            } else {
                palette.separator
            },
            RADIUS_ROW,
            toolbar,
        );
        let b_base = centered_baseline(frame, FontKind::Ui, small_font, badge);
        frame.text(
            FontKind::Ui,
            small_font,
            badge.x + metrics.scale(6.0),
            b_base,
            &lang_label,
            if active {
                palette.accent
            } else {
                palette.text_muted
            },
            badge,
        );
        output.hits.push((badge, HitTarget::DiffToggleLanguageMenu));
        left_x = badge.right() + metrics.scale(8.0);
        badge
    };

    // Right-aligned toolbar buttons
    let mut right_x = toolbar.right() - pad_x;
    let btn_h = metrics.scale(24.0);
    let btn_y = toolbar.y + (toolbar.h - btn_h) * 0.5;
    let btn_gap = metrics.scale(5.0);

    let view_mode_label = match state.diff_view_mode {
        DiffViewMode::Split => "统一",
        DiffViewMode::Unified => "并排",
    };
    let mut buttons: Vec<(&str, bool, HitTarget)> = vec![
        ("清空", false, HitTarget::DiffClearAll),
        ("交换", false, HitTarget::DiffSwap),
        ("Patch", false, HitTarget::DiffCopyPatch),
        ("格式化", false, HitTarget::DiffFormatBoth),
    ];
    if diff_lang == Language::Json {
        buttons.push(("键排序", false, HitTarget::DiffSemanticJson));
    }
    buttons.extend([
        ("换行", state.diff_word_wrap, HitTarget::DiffToggleWordWrap),
        (
            "忽略空白",
            summary.ignore_whitespace,
            HitTarget::DiffToggleIgnoreWhitespace,
        ),
        (
            "折叠",
            summary.only_changes,
            HitTarget::DiffToggleOnlyChanges,
        ),
        (
            view_mode_label,
            state.diff_view_mode == DiffViewMode::Unified,
            HitTarget::DiffToggleViewMode,
        ),
    ]);
    for (label, active, target) in buttons {
        let text_w = frame.measure(FontKind::Ui, small_font, label);
        let btn_w = text_w + metrics.scale(12.0);
        if right_x - btn_w < left_x + metrics.scale(8.0) {
            break;
        }
        let btn = Rect::new(right_x - btn_w, btn_y, btn_w, btn_h);
        let is_hovered = hovered(state, btn);
        let fill = if active {
            palette.selected
        } else if is_hovered {
            palette.hover
        } else {
            palette.group_bg
        };
        frame.rect_clipped(btn, fill, RADIUS_ROW, toolbar);
        draw_outline(
            frame,
            btn,
            if active {
                palette.accent
            } else {
                palette.separator
            },
            RADIUS_ROW,
            toolbar,
        );
        let btn_base = centered_baseline(frame, FontKind::Ui, small_font, btn);
        frame.text(
            FontKind::Ui,
            small_font,
            btn.x + metrics.scale(6.0),
            btn_base,
            label,
            if active {
                palette.accent
            } else {
                palette.text_muted
            },
            btn,
        );
        output.hits.push((btn, target));
        right_x = btn.x - btn_gap;
    }

    // Hunk navigation group: [ ↑ ] [ 1 / 5 处 ] [ ↓ ]
    if summary.hunk_count > 0 {
        let nav_w = metrics.scale(24.0);
        let counter_label = match summary.active_hunk {
            Some(idx) => format!("{} / {} 处", idx + 1, summary.hunk_count),
            None => format!("{} 处差异", summary.hunk_count),
        };
        let counter_w =
            frame.measure(FontKind::Ui, small_font, &counter_label) + metrics.scale(10.0);
        let total_nav_w = nav_w * 2.0 + counter_w + metrics.scale(4.0);
        if right_x - total_nav_w >= left_x + metrics.scale(8.0) {
            let next_btn = Rect::new(right_x - nav_w, btn_y, nav_w, btn_h);
            draw_nav_button(
                frame,
                next_btn,
                "↓",
                HitTarget::DiffNextHunk,
                small_font,
                state,
                palette,
                toolbar,
                output,
            );
            let counter_rect = Rect::new(next_btn.x - counter_w - 2.0, btn_y, counter_w, btn_h);
            let c_base = centered_baseline(frame, FontKind::Ui, small_font, counter_rect);
            frame.text(
                FontKind::Ui,
                small_font,
                counter_rect.x + metrics.scale(5.0),
                c_base,
                &counter_label,
                palette.text_muted,
                toolbar,
            );
            let prev_btn = Rect::new(counter_rect.x - nav_w - 2.0, btn_y, nav_w, btn_h);
            draw_nav_button(
                frame,
                prev_btn,
                "↑",
                HitTarget::DiffPrevHunk,
                small_font,
                state,
                palette,
                toolbar,
                output,
            );
        }
    }

    // 2. Optional in-Diff Find bar (⌘F) + Column headers + Overview Ruler reserve
    let find_bar_h = if state.diff_find_open {
        metrics.scale(FIND_BAR_HEIGHT)
    } else {
        0.0
    };
    let header_y = toolbar.bottom() + find_bar_h;
    let ruler_w = metrics.scale(OVERVIEW_RULER_WIDTH);
    let content_w = (viewport.w - ruler_w).max(0.0);
    let body_y = header_y + pane_header_h;
    let body = Rect::new(
        viewport.x,
        body_y,
        content_w,
        (viewport.bottom() - body_y).max(0.0),
    );
    let ruler = Rect::new(viewport.x + content_w, body_y, ruler_w, body.h);

    let row_count = model.diff_row_count();
    let options = model.options();
    let mono_font = options.clamped_font_size() as f32;
    let line_h = (mono_font * options.line_height_ratio())
        .round()
        .max(metrics.scale(DIFF_ROW_HEIGHT));
    let word_wrap = state.diff_word_wrap;
    let gutter_w = metrics
        .scale(GUTTER_WIDTH)
        .max((GUTTER_WIDTH * mono_font / 14.0).round());
    let sign_w = metrics
        .scale(SIGN_COL_WIDTH)
        .max((SIGN_COL_WIDTH * mono_font / 14.0).round());
    let left_sel = model.diff_pane_selection(DiffPane::Left);
    let right_sel = model.diff_pane_selection(DiffPane::Right);
    let can_show_caret = !state.settings_is_open()
        && !state.language_menu_is_open()
        && !state.search_focused
        && !state.diff_find_focused
        && !state.diff_lang_menu_open;
    let left_focused = can_show_caret && state.diff_focused_pane == DiffPane::Left;
    let right_focused = can_show_caret && state.diff_focused_pane == DiffPane::Right;
    let syntax_lang = has_syntax_lang.then_some(diff_lang);

    match state.diff_view_mode {
        DiffViewMode::Split => {
            draw_split_diff(
                frame,
                viewport,
                header_y,
                pane_header_h,
                body,
                ruler,
                model,
                summary,
                row_count,
                line_h,
                word_wrap,
                gutter_w,
                sign_w,
                mono_font,
                small_font,
                left_sel,
                right_sel,
                can_show_caret,
                left_focused,
                right_focused,
                syntax_lang,
                state,
                palette,
                &dp,
                metrics,
                output,
            );
        }
        DiffViewMode::Unified => {
            draw_unified_diff(
                frame,
                viewport,
                header_y,
                pane_header_h,
                body,
                ruler,
                model,
                summary,
                row_count,
                line_h,
                word_wrap,
                gutter_w,
                sign_w,
                mono_font,
                small_font,
                left_sel,
                right_sel,
                can_show_caret,
                left_focused,
                right_focused,
                syntax_lang,
                state,
                palette,
                &dp,
                metrics,
                output,
            );
        }
    }

    if state.diff_find_open {
        let find_bar = Rect::new(viewport.x, toolbar.bottom(), viewport.w, find_bar_h);
        draw_diff_find_bar(
            frame,
            find_bar,
            small_font,
            output.diff_find_match_count,
            state,
            palette,
            metrics,
            output,
        );
    }

    if state.diff_drop_hover {
        let overlay = body.inset(metrics.scale(10.0), metrics.scale(10.0));
        if overlay.w > 40.0 && overlay.h > 40.0 {
            frame.rect_clipped(
                overlay,
                mix(palette.accent, palette.editor_bg, 0.14),
                10.0,
                body,
            );
            draw_outline(frame, overlay, palette.accent, 10.0, body);
            let msg =
                "松开鼠标载入对比（支持文本、代码、图片、二进制与文件夹；拖入两个将自动分左右栏）";
            let mw = frame.measure(FontKind::Ui, metrics.ui_font_size, msg);
            let base = centered_baseline(frame, FontKind::Ui, metrics.ui_font_size, overlay);
            frame.text(
                FontKind::Ui,
                metrics.ui_font_size,
                (overlay.x + (overlay.w - mw) * 0.5).max(overlay.x + 12.0),
                base,
                msg,
                palette.accent,
                overlay,
            );
        }
    }

    if state.diff_lang_menu_open {
        draw_diff_language_menu(
            frame,
            lang_badge_rect,
            viewport,
            model.diff_language(),
            lang_is_manual,
            small_font,
            state,
            palette,
            metrics,
            output,
        );
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_return_to_folder_btn(
    frame: &mut Painter<'_, '_>,
    toolbar: Rect,
    left_x: f32,
    small_font: f32,
    state: &ShellState,
    palette: &Palette,
    metrics: crate::ShellMetrics,
    output: &mut DrawOutput,
) -> f32 {
    let label = "← 返回目录";
    let tw = frame.measure(FontKind::Ui, small_font, label);
    let bw = tw + metrics.scale(12.0);
    let bh = metrics.scale(24.0);
    let btn = Rect::new(left_x, toolbar.y + (toolbar.h - bh) * 0.5, bw, bh);
    let is_hovered = hovered(state, btn);
    frame.rect_clipped(
        btn,
        if is_hovered {
            palette.hover
        } else {
            palette.group_bg
        },
        RADIUS_ROW,
        toolbar,
    );
    draw_outline(frame, btn, palette.accent, RADIUS_ROW, toolbar);
    let base = centered_baseline(frame, FontKind::Ui, small_font, btn);
    frame.text(
        FontKind::Ui,
        small_font,
        btn.x + metrics.scale(6.0),
        base,
        label,
        palette.accent,
        btn,
    );
    output.hits.push((btn, HitTarget::DiffReturnToFolder));
    btn.right() + metrics.scale(10.0)
}

pub(super) fn diff_palette(palette: &Palette) -> DiffPalette {
    let base = palette.editor_bg;
    if palette.dark {
        // VS Code / GitHub dark style: calm ~11% row tint + high-contrast ~42% word pill.
        DiffPalette {
            add_row_bg: mix(Color::hex(0x2EA043), base, 0.11),
            add_gutter_bg: mix(Color::hex(0x2EA043), base, 0.18),
            add_word_bg: mix(Color::hex(0x3FB950), base, 0.42),
            add_word_border: mix(Color::hex(0x56D364), base, 0.56),
            add_bar: Color::hex(0x2EA043),
            add_sign: Color::hex(0x56D364),
            del_row_bg: mix(Color::hex(0xF85149), base, 0.12),
            del_gutter_bg: mix(Color::hex(0xF85149), base, 0.19),
            del_word_bg: mix(Color::hex(0xF85149), base, 0.44),
            del_word_border: mix(Color::hex(0xFF7B72), base, 0.58),
            del_bar: Color::hex(0xF85149),
            del_sign: Color::hex(0xFF7B72),
            mod_accent: Color::hex(0xE3B341),
            filler_bg: mix(WHITE, base, 0.025),
            filler_hatch: mix(WHITE, base, 0.065),
            hunk_edge: mix(WHITE, base, 0.08),
            ruler_bg: mix(BLACK, base, 0.18),
            ruler_viewport: mix(WHITE, base, 0.22),
        }
    } else {
        // VS Code / GitHub light style: soft ~9% row tint + crisp ~34% word pill.
        DiffPalette {
            add_row_bg: mix(Color::hex(0x22C55E), base, 0.09),
            add_gutter_bg: mix(Color::hex(0x22C55E), base, 0.16),
            add_word_bg: mix(Color::hex(0x22C55E), base, 0.34),
            add_word_border: mix(Color::hex(0x16A34A), base, 0.48),
            add_bar: Color::hex(0x16A34A),
            add_sign: Color::hex(0x15803D),
            del_row_bg: mix(Color::hex(0xEF4444), base, 0.09),
            del_gutter_bg: mix(Color::hex(0xEF4444), base, 0.16),
            del_word_bg: mix(Color::hex(0xEF4444), base, 0.32),
            del_word_border: mix(Color::hex(0xDC2626), base, 0.48),
            del_bar: Color::hex(0xDC2626),
            del_sign: Color::hex(0xB91C1C),
            mod_accent: Color::hex(0xD97706),
            filler_bg: mix(BLACK, base, 0.025),
            filler_hatch: mix(BLACK, base, 0.07),
            hunk_edge: mix(BLACK, base, 0.07),
            ruler_bg: mix(BLACK, base, 0.04),
            ruler_viewport: mix(BLACK, base, 0.18),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::text::wrap_diff_line;

    fn mono_positions(text: &str, char_w: f32) -> (Vec<char>, Vec<f32>) {
        let chars: Vec<char> = text.chars().collect();
        let mut pos = Vec::with_capacity(chars.len() + 1);
        pos.push(0.0);
        let mut x = 0.0;
        for &ch in &chars {
            x += if ch.is_ascii() { char_w } else { char_w * 2.0 };
            pos.push(x);
        }
        (chars, pos)
    }

    #[test]
    fn wrap_diff_line_disabled_keeps_single_segment() {
        let (chars, pos) = mono_positions("let very_long_variable_name = 1234567890;", 8.0);
        let segs = wrap_diff_line(&chars, &pos, 80.0, false);
        assert_eq!(segs.len(), 1);
        assert_eq!(segs[0].char_start, 0);
        assert_eq!(segs[0].char_end, chars.len());
    }

    #[test]
    fn wrap_diff_line_prefers_word_or_punctuation_boundaries() {
        let text = "fn compute_value(alpha: i32, beta: i32, gamma: i32) -> i32";
        let (chars, pos) = mono_positions(text, 8.0);
        let max_w = 160.0; // 20 ASCII chars
        let segs = wrap_diff_line(&chars, &pos, max_w, true);
        assert!(segs.len() >= 3);
        // Every segment must stay within max_w and cover the entire line contiguously.
        let mut prev_end = 0;
        for seg in &segs {
            assert_eq!(seg.char_start, prev_end);
            let seg_w = pos[seg.char_end] - pos[seg.char_start];
            assert!(
                seg_w <= max_w + f32::EPSILON,
                "segment width {seg_w} > {max_w}"
            );
            prev_end = seg.char_end;
        }
        assert_eq!(prev_end, chars.len());
    }

    #[test]
    fn wrap_diff_line_hard_breaks_unbreakable_token() {
        let text = "a".repeat(50);
        let (chars, pos) = mono_positions(&text, 8.0);
        let max_w = 80.0; // 10 chars
        let segs = wrap_diff_line(&chars, &pos, max_w, true);
        assert_eq!(segs.len(), 5);
        for seg in &segs {
            assert_eq!(seg.char_end - seg.char_start, 10);
        }
    }

    #[test]
    fn wrap_diff_line_handles_cjk_and_ascii_mix() {
        let text = "中文文本对比测试 very_long_identifier_value 结束";
        let (chars, pos) = mono_positions(text, 8.0);
        let max_w = 120.0;
        let segs = wrap_diff_line(&chars, &pos, max_w, true);
        assert!(segs.len() >= 3);
        let mut prev_end = 0;
        for seg in &segs {
            assert_eq!(seg.char_start, prev_end);
            assert!(pos[seg.char_end] - pos[seg.char_start] <= max_w + f32::EPSILON);
            prev_end = seg.char_end;
        }
        assert_eq!(prev_end, chars.len());
    }
}
