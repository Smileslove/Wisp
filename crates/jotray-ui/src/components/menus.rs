// SPDX-License-Identifier: Apache-2.0
// Popup geometry follows Winc workspace menus at commit
// d92e169e1ad59ee0512ce444d9adfd29a1ac541d.

//! Menus component painting.

use crate::backend::{FontKind, Painter, Stroke};
use crate::layout::{Layout, ShellMetrics, RADIUS_ROW, RADIUS_TAB};
use crate::state::OpenMenu;
use crate::theme::Palette;
use crate::{HitRegion, HitTarget, IndentStyle, LineEnding, Rect, ShellState, UiModel};

use super::common::{active_block, centered_baseline, draw_elided, draw_outline, hovered};

const POPUP_PAD: f32 = 5.0;

const LANGUAGES: &[(&str, &str)] = &[
    ("Text", "text"),
    ("Markdown", "markdown"),
    ("JavaScript", "javascript"),
    ("TypeScript", "typescript"),
    ("Python", "python"),
    ("Java", "java"),
    ("Go", "go"),
    ("Rust", "rust"),
    ("C", "c"),
    ("C++", "cpp"),
    ("JSON", "json"),
    ("YAML", "yaml"),
    ("TOML", "toml"),
    ("XML", "xml"),
    ("HTML", "html"),
    ("CSS", "css"),
    ("Bash", "bash"),
    ("SQL", "sql"),
];

pub(super) fn language_hint_matches(active: &str, candidate: &str) -> bool {
    let active = active.trim().to_ascii_lowercase();
    if candidate == "markdown" {
        return matches!(active.as_str(), "md" | "markdown");
    }
    let candidate_language = jotray_syntax::Language::detect(candidate);
    if candidate_language == jotray_syntax::Language::Unknown {
        active == candidate
    } else {
        jotray_syntax::Language::detect(&active) == candidate_language
    }
}

pub(super) fn draw_overlays(
    frame: &mut Painter<'_, '_>,
    layout: &Layout,
    model: &dyn UiModel,
    state: &ShellState,
    palette: &Palette,
    hits: &mut Vec<HitRegion>,
) {
    let metrics = layout.metrics;
    let popup_pad = metrics.scale(POPUP_PAD);
    let popup_row_height = metrics.menu_row_height;
    let Some(menu) = state.open_menu else {
        return;
    };
    match menu {
        OpenMenu::Language => {
            let Some(anchor) = action_rect(hits, HitTarget::ToggleLanguageMenu) else {
                return;
            };
            let natural_rows = LANGUAGES.len().div_ceil(2);
            let available_height = (anchor.y - layout.window.y - metrics.scale(12.0))
                .max(popup_row_height + popup_pad * 2.0);
            let rows_that_fit = ((available_height - popup_pad * 2.0) / popup_row_height)
                .floor()
                .max(1.0) as usize;
            let rows = natural_rows.min(rows_that_fit);
            let columns = LANGUAGES.len().div_ceil(rows);
            let width = metrics
                .scale(118.0 * columns as f32)
                .min((layout.width - metrics.scale(12.0)).max(0.0));
            let height = popup_pad * 2.0 + rows as f32 * popup_row_height;
            let card = popup_above(anchor, width, height, layout.window, metrics);
            draw_popup(frame, card, palette, layout.window);
            let active = active_block(model).map(|(_, _, block)| block.language);
            let column_width = (card.w - popup_pad * 2.0) / columns as f32;
            for (index, &(label, hint)) in LANGUAGES.iter().enumerate() {
                let column = index / rows;
                let row_index = index % rows;
                let row = Rect::new(
                    card.x + popup_pad + column as f32 * column_width,
                    card.y + popup_pad + row_index as f32 * popup_row_height,
                    column_width,
                    popup_row_height,
                );
                let selected = active.is_some_and(|active| language_hint_matches(active, hint));
                draw_menu_row(
                    frame, row, label, selected, true, state, palette, card, metrics,
                );
                hits.push((row, HitTarget::SetLanguage(hint)));
            }
        }
        OpenMenu::LineEnding => {
            let Some(anchor) = action_rect(hits, HitTarget::ToggleLineEndingMenu) else {
                return;
            };
            let card = popup_above(
                anchor,
                metrics.scale(132.0),
                popup_pad * 2.0 + popup_row_height * 2.0,
                layout.window,
                metrics,
            );
            draw_popup(frame, card, palette, layout.window);
            let current = model.options().line_ending;
            for (index, (label, value)) in [
                ("LF (Unix)", LineEnding::Lf),
                ("CRLF (Windows)", LineEnding::CrLf),
            ]
            .into_iter()
            .enumerate()
            {
                let row = popup_row(card, index, metrics);
                draw_menu_row(
                    frame,
                    row,
                    label,
                    current == value,
                    true,
                    state,
                    palette,
                    card,
                    metrics,
                );
                hits.push((row, HitTarget::SetLineEnding(value)));
            }
        }
        OpenMenu::Indent => {
            let Some(anchor) = action_rect(hits, HitTarget::ToggleIndentMenu) else {
                return;
            };
            let choices = [
                ("Tabs (4 columns)", IndentStyle::Tabs),
                ("Spaces: 2", IndentStyle::Spaces(2)),
                ("Spaces: 4", IndentStyle::Spaces(4)),
                ("Spaces: 8", IndentStyle::Spaces(8)),
            ];
            let card = popup_above(
                anchor,
                metrics.scale(148.0),
                popup_pad * 2.0 + popup_row_height * choices.len() as f32,
                layout.window,
                metrics,
            );
            draw_popup(frame, card, palette, layout.window);
            let current = model.options().indent;
            for (index, (label, value)) in choices.into_iter().enumerate() {
                let row = popup_row(card, index, metrics);
                draw_menu_row(
                    frame,
                    row,
                    label,
                    current == value,
                    true,
                    state,
                    palette,
                    card,
                    metrics,
                );
                hits.push((row, HitTarget::SetIndent(value)));
            }
        }
    }
}

fn action_rect(hits: &[HitRegion], action: HitTarget) -> Option<Rect> {
    hits.iter()
        .rev()
        .find(|(_, candidate)| *candidate == action)
        .map(|(rect, _)| *rect)
}

fn popup_above(anchor: Rect, width: f32, height: f32, window: Rect, metrics: ShellMetrics) -> Rect {
    let margin = metrics.scale(6.0);
    let x = (anchor.right() - width)
        .min(window.right() - margin - width)
        .max(window.x + margin);
    Rect::new(
        x,
        (anchor.y - height - metrics.scale(3.0)).max(window.y + margin),
        width,
        height,
    )
}

fn popup_row(card: Rect, index: usize, metrics: ShellMetrics) -> Rect {
    let pad = metrics.scale(POPUP_PAD);
    Rect::new(
        card.x + pad,
        card.y + pad + index as f32 * metrics.menu_row_height,
        card.w - pad * 2.0,
        metrics.menu_row_height,
    )
}

fn draw_popup(frame: &mut Painter<'_, '_>, card: Rect, palette: &Palette, clip: Rect) {
    frame.rect_clipped(card, palette.sidebar_bg, RADIUS_TAB, clip);
    draw_outline(frame, card, palette.border, RADIUS_TAB, clip);
}

fn draw_menu_row(
    frame: &mut Painter<'_, '_>,
    row: Rect,
    label: &str,
    selected: bool,
    enabled: bool,
    state: &ShellState,
    palette: &Palette,
    clip: Rect,
    metrics: ShellMetrics,
) {
    if selected {
        frame.rect_clipped(row, palette.selected_unfocused, RADIUS_ROW, clip);
    } else if enabled && hovered(state, row) {
        frame.rect_clipped(row, palette.hover, RADIUS_ROW, clip);
    }
    let text_x = row.x + metrics.scale(if selected { 28.0 } else { 9.0 });
    if selected {
        frame.stroke(
            &[
                Stroke::Line(
                    row.x + metrics.scale(9.0),
                    row.y + row.h / 2.0,
                    row.x + metrics.scale(12.0),
                    row.y + row.h / 2.0 + metrics.scale(3.0),
                ),
                Stroke::Line(
                    row.x + metrics.scale(12.0),
                    row.y + row.h / 2.0 + metrics.scale(3.0),
                    row.x + metrics.scale(18.0),
                    row.y + row.h / 2.0 - metrics.scale(4.0),
                ),
            ],
            1.4,
            palette.accent,
            clip,
        );
    }
    draw_elided(
        frame,
        FontKind::Ui,
        metrics.ui_font_small,
        text_x,
        centered_baseline(frame, FontKind::Ui, metrics.ui_font_small, row),
        label,
        (row.right() - text_x - metrics.scale(7.0)).max(0.0),
        if enabled {
            palette.text
        } else {
            palette.text_muted
        },
        clip,
    );
}
