// SPDX-License-Identifier: Apache-2.0
// Popup geometry follows Winc workspace menus at commit
// d92e169e1ad59ee0512ce444d9adfd29a1ac541d.

//! Menus component painting.

use crate::backend::{FontKind, Painter, Stroke};
use crate::icons;
use crate::layout::{Layout, BUTTON_SMALL, RADIUS_ROW, RADIUS_TAB, UI_FONT_SMALL};
use crate::state::OpenMenu;
use crate::theme::Palette;
use crate::{HitRegion, HitTarget, IndentStyle, LineEnding, Rect, ShellState, UiModel};

use super::common::{active_block, centered_baseline, draw_elided, draw_outline, hovered};

const TREE_PAD: f32 = 8.0;
const POPUP_ROW: f32 = 26.0;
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
    let candidate_language = fleek_syntax::Language::detect(candidate);
    if candidate_language == fleek_syntax::Language::Unknown {
        active == candidate
    } else {
        fleek_syntax::Language::detect(&active) == candidate_language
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
    let Some(menu) = state.open_menu else {
        return;
    };
    match menu {
        OpenMenu::Workspace => {
            if !layout.sidebar_visible {
                return;
            }
            let new_document_x = layout.sidebar_header.right() - TREE_PAD - BUTTON_SMALL;
            let width = (new_document_x - layout.sidebar_header.x - 10.0)
                .max(160.0)
                .min(layout.sidebar.w - 12.0);
            let card = Rect::new(
                layout.sidebar_header.x + 6.0,
                layout.sidebar_header.bottom() + 2.0,
                width,
                POPUP_PAD * 2.0 + POPUP_ROW * 4.0,
            );
            draw_popup(frame, card, palette, layout.window);
            let labels = [
                (model.workspace_name(), None),
                ("New note", Some(HitTarget::NewDocument)),
                ("Reopen closed tab", Some(HitTarget::ReopenClosedDocument)),
                ("Show all notes", Some(HitTarget::ShowAllDocuments)),
            ];
            for (index, (label, action)) in labels.into_iter().enumerate() {
                let row = Rect::new(
                    card.x + POPUP_PAD,
                    card.y + POPUP_PAD + index as f32 * POPUP_ROW,
                    card.w - POPUP_PAD * 2.0,
                    POPUP_ROW,
                );
                if index == 0 {
                    icons::files(
                        frame,
                        (row.x + 13.0, row.y + row.h / 2.0),
                        palette.accent,
                        card,
                    );
                }
                draw_menu_row(
                    frame,
                    row,
                    label,
                    index == 0,
                    action.is_some(),
                    state,
                    palette,
                    card,
                );
                if let Some(action) = action {
                    hits.push((row, action));
                }
            }
        }
        OpenMenu::Language => {
            let Some(anchor) = action_rect(hits, HitTarget::ToggleLanguageMenu) else {
                return;
            };
            let columns = 2usize;
            let rows = LANGUAGES.len().div_ceil(columns);
            let width = 236.0f32.min(layout.width - 12.0);
            let height = POPUP_PAD * 2.0 + rows as f32 * POPUP_ROW;
            let card = popup_above(anchor, width, height, layout.window);
            draw_popup(frame, card, palette, layout.window);
            let active = active_block(model).map(|(_, _, block)| block.language);
            let column_width = (card.w - POPUP_PAD * 2.0) / columns as f32;
            for (index, &(label, hint)) in LANGUAGES.iter().enumerate() {
                let column = index / rows;
                let row_index = index % rows;
                let row = Rect::new(
                    card.x + POPUP_PAD + column as f32 * column_width,
                    card.y + POPUP_PAD + row_index as f32 * POPUP_ROW,
                    column_width,
                    POPUP_ROW,
                );
                let selected = active.is_some_and(|active| language_hint_matches(active, hint));
                draw_menu_row(frame, row, label, selected, true, state, palette, card);
                hits.push((row, HitTarget::SetLanguage(hint)));
            }
        }
        OpenMenu::LineEnding => {
            let Some(anchor) = action_rect(hits, HitTarget::ToggleLineEndingMenu) else {
                return;
            };
            let card = popup_above(
                anchor,
                132.0,
                POPUP_PAD * 2.0 + POPUP_ROW * 2.0,
                layout.window,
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
                let row = popup_row(card, index);
                draw_menu_row(
                    frame,
                    row,
                    label,
                    current == value,
                    true,
                    state,
                    palette,
                    card,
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
                148.0,
                POPUP_PAD * 2.0 + POPUP_ROW * choices.len() as f32,
                layout.window,
            );
            draw_popup(frame, card, palette, layout.window);
            let current = model.options().indent;
            for (index, (label, value)) in choices.into_iter().enumerate() {
                let row = popup_row(card, index);
                draw_menu_row(
                    frame,
                    row,
                    label,
                    current == value,
                    true,
                    state,
                    palette,
                    card,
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

fn popup_above(anchor: Rect, width: f32, height: f32, window: Rect) -> Rect {
    let x = (anchor.right() - width)
        .min(window.right() - 6.0 - width)
        .max(window.x + 6.0);
    Rect::new(
        x,
        (anchor.y - height - 3.0).max(window.y + 6.0),
        width,
        height,
    )
}

fn popup_row(card: Rect, index: usize) -> Rect {
    Rect::new(
        card.x + POPUP_PAD,
        card.y + POPUP_PAD + index as f32 * POPUP_ROW,
        card.w - POPUP_PAD * 2.0,
        POPUP_ROW,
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
) {
    if selected {
        frame.rect_clipped(row, palette.selected_unfocused, RADIUS_ROW, clip);
    } else if enabled && hovered(state, row) {
        frame.rect_clipped(row, palette.hover, RADIUS_ROW, clip);
    }
    let text_x = row.x + if selected { 28.0 } else { 9.0 };
    if selected {
        frame.stroke(
            &[
                Stroke::Line(
                    row.x + 9.0,
                    row.y + row.h / 2.0,
                    row.x + 12.0,
                    row.y + row.h / 2.0 + 3.0,
                ),
                Stroke::Line(
                    row.x + 12.0,
                    row.y + row.h / 2.0 + 3.0,
                    row.x + 18.0,
                    row.y + row.h / 2.0 - 4.0,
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
        UI_FONT_SMALL,
        text_x,
        centered_baseline(frame, FontKind::Ui, UI_FONT_SMALL, row),
        label,
        (row.right() - text_x - 7.0).max(0.0),
        if enabled {
            palette.text
        } else {
            palette.text_muted
        },
        clip,
    );
}
