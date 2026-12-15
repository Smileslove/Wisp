// SPDX-License-Identifier: GPL-3.0-or-later
// Shared geometry follows Winc workspace painting at commit
// d92e169e1ad59ee0512ce444d9adfd29a1ac541d.

//! Shared paint and hit-test primitives for shell components.

use std::borrow::Cow;

use crate::backend::{rounded_outline, Color, Faux, FontKind, Painter, Stroke};
use crate::theme::Palette;
use crate::{BlockView, DocumentView, HitRegion, HitTarget, Preedit, Rect, ShellState, UiModel};

use super::editor::byte_to_char_index;
use super::tabs::document_is_open;

pub(super) fn centered_baseline(
    frame: &Painter<'_, '_>,
    kind: FontKind,
    size: f32,
    rect: Rect,
) -> f32 {
    let metrics = frame.metrics(kind, size);
    match kind {
        // Winc centers UI labels by their visible letter heights, then snaps
        // the baseline to a logical pixel. Font ascenders alone sit too low.
        FontKind::Ui => {
            (rect.y + rect.h / 2.0 + (metrics.x_height + metrics.cap_height) / 4.0).round()
        }
        FontKind::Mono => rect.y + (rect.h + metrics.ascent - metrics.descent) / 2.0,
    }
}

/// Align a UI icon with the label's optical center, snapped to half a pixel.
pub(super) fn ui_icon_center_y(frame: &Painter<'_, '_>, size: f32, rect: Rect) -> f32 {
    let metrics = frame.metrics(FontKind::Ui, size);
    let optical_center = (metrics.x_height + metrics.cap_height) / 4.0;
    let center = centered_baseline(frame, FontKind::Ui, size, rect) - optical_center;
    (center * 2.0).round() / 2.0
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_elided(
    frame: &mut Painter<'_, '_>,
    kind: FontKind,
    size: f32,
    x: f32,
    baseline: f32,
    text: &str,
    max_width: f32,
    color: Color,
    clip: Rect,
) {
    if max_width <= 0.0 {
        return;
    }
    let label = elide(frame, kind, size, text, max_width);
    frame.text(kind, size, x, baseline, &label, color, clip);
}

fn elide(
    frame: &mut Painter<'_, '_>,
    kind: FontKind,
    size: f32,
    text: &str,
    max_width: f32,
) -> String {
    if frame.measure(kind, size, text) <= max_width {
        return text.to_owned();
    }
    let ellipsis = "…";
    let ellipsis_width = frame.measure(kind, size, ellipsis);
    if ellipsis_width > max_width {
        return String::new();
    }
    let mut result = String::new();
    for character in text.chars() {
        result.push(character);
        if frame.measure(kind, size, &result) + ellipsis_width > max_width {
            result.pop();
            break;
        }
    }
    result.push('…');
    result
}

pub(super) fn draw_hover(
    frame: &mut Painter<'_, '_>,
    rect: Rect,
    state: &ShellState,
    palette: &Palette,
    radius: f32,
) {
    if hovered(state, rect) {
        frame.rounded(rect, palette.hover, radius);
    }
}

pub(super) fn hovered(state: &ShellState, rect: Rect) -> bool {
    state.pointer.is_some_and(|(x, y)| rect.contains(x, y))
}

pub(super) fn push_clipped_hit(
    hits: &mut Vec<HitRegion>,
    rect: Rect,
    clip: Rect,
    target: HitTarget,
) {
    let visible = rect.intersect(clip);
    if visible.w > 0.0 && visible.h > 0.0 {
        hits.push((visible, target));
    }
}

pub(super) fn center(rect: Rect) -> (f32, f32) {
    (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0)
}

pub(super) fn active_block(
    model: &dyn UiModel,
) -> Option<(usize, DocumentView<'_>, BlockView<'_>)> {
    let document_index = model.active_document_index()?;
    if !document_is_open(model, document_index) {
        return None;
    }
    let document = model.document(document_index)?;
    let block = model.block(document_index, document.current_block_index)?;
    Some((document_index, document, block))
}

pub(super) fn draw_outline(
    frame: &mut Painter<'_, '_>,
    rect: Rect,
    color: Color,
    radius: f32,
    clip: Rect,
) {
    if rect.w <= 1.0 || rect.h <= 1.0 {
        return;
    }
    frame.stroke(
        &rounded_outline(
            rect.x + 0.5,
            rect.y + 0.5,
            rect.w - 1.0,
            rect.h - 1.0,
            radius.max(0.5),
        ),
        1.0,
        color,
        clip,
    );
}

pub(super) fn first_line(text: &str) -> &str {
    text.split(['\n', '\r']).next().unwrap_or("")
}

pub(super) fn single_line(text: &str) -> Cow<'_, str> {
    if text.contains(['\n', '\r']) {
        Cow::Owned(text.replace(['\n', '\r'], " "))
    } else {
        Cow::Borrowed(text)
    }
}

pub(super) fn draw_inline_preedit(
    frame: &mut Painter<'_, '_>,
    preedit: &Preedit,
    x: f32,
    baseline: f32,
    row: Rect,
    kind: FontKind,
    size: f32,
    palette: &Palette,
    clip: Rect,
) -> f32 {
    let text = single_line(&preedit.text);
    let positions = inline_positions(frame, kind, size, text.as_ref());
    let width = *positions.last().unwrap_or(&0.0);
    if let Some((start, end)) = preedit.cursor {
        let start = byte_to_char_index(text.as_ref(), start).min(positions.len().saturating_sub(1));
        let end = byte_to_char_index(text.as_ref(), end).min(positions.len().saturating_sub(1));
        let (start, end) = if start <= end {
            (start, end)
        } else {
            (end, start)
        };
        if start != end {
            frame.rect_clipped(
                Rect::new(
                    x + positions[start],
                    row.y + 5.0,
                    (positions[end] - positions[start]).max(2.0),
                    (row.h - 10.0).max(1.0),
                ),
                palette.selection,
                3.0,
                clip,
            );
        }
    }
    frame.text(kind, size, x, baseline, text.as_ref(), palette.text, clip);
    frame.stroke(
        &[Stroke::Line(x, baseline + 2.0, x + width, baseline + 2.0)],
        1.25,
        palette.accent,
        clip,
    );
    if let Some((_, cursor_byte)) = preedit.cursor {
        let cursor =
            byte_to_char_index(text.as_ref(), cursor_byte).min(positions.len().saturating_sub(1));
        let caret_x = x + positions[cursor];
        frame.rect_clipped(
            Rect::new(caret_x, row.y + 5.0, 1.5, (row.h - 10.0).max(1.0)),
            palette.caret,
            0.75,
            clip,
        );
        caret_x
    } else {
        x + width
    }
}

pub(super) fn inline_positions(
    frame: &mut Painter<'_, '_>,
    kind: FontKind,
    size: f32,
    text: &str,
) -> Vec<f32> {
    let chars: Vec<char> = text.chars().collect();
    let raw = frame.advances_faux(kind, Faux::default(), size, &chars);
    let fallback = frame.measure(kind, size, " ").max(1.0);
    let mut positions = Vec::with_capacity(chars.len() + 1);
    positions.push(0.0);
    let mut x = 0.0;
    for (index, _) in chars.iter().enumerate() {
        x += raw.get(index).copied().unwrap_or(fallback).max(0.0);
        positions.push(x);
    }
    positions
}
