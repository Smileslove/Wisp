// SPDX-License-Identifier: Apache-2.0
// Status geometry follows Winc workspace controls at commit
// d92e169e1ad59ee0512ce444d9adfd29a1ac541d.

//! Status component painting.

use crate::backend::{FontKind, Painter};
use crate::icons::{self, Direction};
use crate::layout::{Layout, RADIUS_ROW, UI_FONT_SMALL};
use crate::theme::Palette;
use crate::{HitRegion, HitTarget, IndentStyle, Rect, ShellState, UiModel};

use super::common::{active_block, center, centered_baseline, draw_elided, draw_hover};
use super::editor::language_label;

const STATUS_BUTTON: f32 = 24.0;
const STATUS_INSET: f32 = 5.0;
const STATUS_CONTROL_GAP: f32 = 2.0;

pub(super) fn draw_status(
    frame: &mut Painter<'_, '_>,
    layout: &Layout,
    model: &dyn UiModel,
    state: &ShellState,
    save_status: &str,
    palette: &Palette,
    hits: &mut Vec<HitRegion>,
) {
    let settings = Rect::new(
        layout.status.x + STATUS_INSET,
        layout.status.y + 1.0,
        STATUS_BUTTON,
        STATUS_BUTTON,
    );
    draw_hover(frame, settings, state, palette, RADIUS_ROW);
    icons::gear(frame, center(settings), palette.text_muted, layout.status);
    hits.push((settings, HitTarget::ToggleSettingsMenu));

    let theme_x = settings.right() + STATUS_CONTROL_GAP;
    let available_theme_width = (layout.status.right() - STATUS_INSET - theme_x).max(0.0);
    let mut left = settings.right() + 8.0;
    if available_theme_width >= STATUS_BUTTON {
        let theme = Rect::new(theme_x, layout.status.y + 1.0, STATUS_BUTTON, STATUS_BUTTON);
        draw_hover(frame, theme, state, palette, RADIUS_ROW);
        icons::appearance(frame, center(theme), palette.text_muted, layout.status);
        hits.push((theme, HitTarget::ToggleTheme));
        left = theme.right() + 8.0;
    }

    let status_baseline = centered_baseline(frame, FontKind::Ui, UI_FONT_SMALL, layout.status);
    let mut right = layout.status.right() - 6.0;

    if let Some((_, _, block)) = active_block(model) {
        let options = model.options();
        let indent = options.indent;
        let indent_label = match indent {
            IndentStyle::Tabs => "Tabs".to_owned(),
            IndentStyle::Spaces(columns) => format!("Spaces: {}", columns.max(1)),
        };
        if let Some(rect) =
            status_control_rect(frame, layout.status, right, left, &indent_label, true)
        {
            draw_status_control(
                frame,
                rect,
                &indent_label,
                state,
                palette,
                layout.status,
                true,
            );
            hits.push((rect, HitTarget::ToggleIndentMenu));
            right = rect.x - 2.0;
        }

        let line_ending = options.line_ending;
        if let Some(rect) =
            status_control_rect(frame, layout.status, right, left, line_ending.label(), true)
        {
            draw_status_control(
                frame,
                rect,
                line_ending.label(),
                state,
                palette,
                layout.status,
                true,
            );
            hits.push((rect, HitTarget::ToggleLineEndingMenu));
            right = rect.x - 2.0;
        }

        let language = language_label(block);
        if let Some(rect) =
            status_control_rect(frame, layout.status, right, left, language.as_ref(), true)
        {
            draw_status_control(
                frame,
                rect,
                language.as_ref(),
                state,
                palette,
                layout.status,
                true,
            );
            hits.push((rect, HitTarget::ToggleLanguageMenu));
            right = rect.x - 2.0;
        }

        if let Some(editor) = model.active_editor() {
            let position = format!(
                "Ln {}  Col {}",
                editor.selection.end.line + 1,
                editor.selection.end.column + 1
            );
            if let Some(rect) =
                status_control_rect(frame, layout.status, right, left, &position, false)
            {
                frame.text(
                    FontKind::Ui,
                    UI_FONT_SMALL,
                    rect.x + 6.0,
                    status_baseline,
                    &position,
                    palette.text_muted,
                    layout.status,
                );
                right = rect.x - 4.0;
            }
        }
    }

    let status_right = right.max(left);
    let status_color = if save_status.to_ascii_lowercase().contains("error") {
        palette.error
    } else {
        palette.text_muted
    };
    draw_elided(
        frame,
        FontKind::Ui,
        UI_FONT_SMALL,
        left,
        status_baseline,
        save_status,
        (status_right - left).max(0.0),
        status_color,
        layout.status,
    );
}

fn status_control_rect(
    frame: &mut Painter<'_, '_>,
    status: Rect,
    right: f32,
    left: f32,
    label: &str,
    chevron: bool,
) -> Option<Rect> {
    let width =
        frame.measure(FontKind::Ui, UI_FONT_SMALL, label) + if chevron { 22.0 } else { 12.0 };
    let width = width.ceil().clamp(36.0, 104.0);
    let rect = Rect::new(
        right - width,
        status.y + 2.0,
        width,
        (status.h - 4.0).max(0.0),
    );
    (rect.x >= left + 72.0).then_some(rect)
}

fn draw_status_control(
    frame: &mut Painter<'_, '_>,
    rect: Rect,
    label: &str,
    state: &ShellState,
    palette: &Palette,
    clip: Rect,
    chevron: bool,
) {
    draw_hover(frame, rect, state, palette, RADIUS_ROW);
    draw_elided(
        frame,
        FontKind::Ui,
        UI_FONT_SMALL,
        rect.x + 6.0,
        centered_baseline(frame, FontKind::Ui, UI_FONT_SMALL, rect),
        label,
        (rect.w - if chevron { 18.0 } else { 10.0 }).max(0.0),
        palette.text_muted,
        clip,
    );
    if chevron {
        icons::chevron(
            frame,
            (rect.right() - 8.0, rect.y + rect.h / 2.0),
            5.0,
            Direction::Down,
            palette.text_dim,
            clip,
        );
    }
}
