// SPDX-License-Identifier: GPL-3.0-or-later
// Status geometry follows Winc workspace controls at commit
// d92e169e1ad59ee0512ce444d9adfd29a1ac541d.

//! Status component painting.

use crate::backend::{FontKind, Painter};
use crate::icons::{self, Direction};
use crate::layout::{Layout, ShellMetrics, RADIUS_ROW};
use crate::theme::Palette;
use crate::{HitRegion, HitTarget, IndentStyle, Rect, ShellState, UiModel};

use super::common::{active_block, center, centered_baseline, draw_elided, draw_hover};
use super::editor::language_label;

const STATUS_INSET: f32 = 5.0;
const STATUS_CONTROL_GAP: f32 = 2.0;
const STATUS_CONTROL_MAX_WIDTH: f32 = 104.0;
const STATUS_POSITION_MAX_WIDTH: f32 = 210.0;
const STATUS_WORD_COUNT_MAX_WIDTH: f32 = 96.0;
const LANGUAGE_STATUS_CONTROL_MAX_WIDTH: f32 = 176.0;
/// Cap line scanning for status-bar word counts so huge/million-line buffers never trigger
/// full-document reads on paint.
const WORD_COUNT_MAX_LINES: usize = 4_000;
const WORD_COUNT_MAX_BYTES: usize = 256 * 1024;

pub(super) fn draw_status(
    frame: &mut Painter<'_, '_>,
    layout: &Layout,
    model: &dyn UiModel,
    state: &ShellState,
    save_status: &str,
    palette: &Palette,
    hits: &mut Vec<HitRegion>,
) {
    let metrics = layout.metrics;
    let status_inset = metrics.scale(STATUS_INSET);
    let status_gap = metrics.scale(STATUS_CONTROL_GAP);
    let settings = Rect::new(
        layout.status.x + status_inset,
        layout.status.y + (layout.status.h - metrics.small_button_size) / 2.0,
        metrics.small_button_size,
        metrics.small_button_size,
    );
    draw_hover(frame, settings, state, palette, RADIUS_ROW);
    icons::gear(frame, center(settings), palette.text_muted, layout.status);
    hits.push((settings, HitTarget::ToggleSettingsMenu));

    let theme_x = settings.right() + status_gap;
    let available_theme_width = (layout.status.right() - status_inset - theme_x).max(0.0);
    let mut left = settings.right() + metrics.scale(8.0);
    if available_theme_width >= metrics.small_button_size {
        let theme = Rect::new(
            theme_x,
            layout.status.y + (layout.status.h - metrics.small_button_size) / 2.0,
            metrics.small_button_size,
            metrics.small_button_size,
        );
        draw_hover(frame, theme, state, palette, RADIUS_ROW);
        icons::appearance(frame, center(theme), palette.text_muted, layout.status);
        hits.push((theme, HitTarget::ToggleTheme));
        left = theme.right() + metrics.scale(8.0);
    }

    let update = model.update_view();
    if update.show_status_badge {
        let (badge_label, target) = match update.status {
            crate::UpdateStatusKind::ReadyToRestart => (
                "重启完成更新".to_owned(),
                HitTarget::Update(crate::UpdateAction::RestartToApply),
            ),
            _ => (
                update
                    .latest_version
                    .map(|ver| format!("新版本 v{ver}"))
                    .unwrap_or_else(|| "发现新版本".to_owned()),
                HitTarget::Update(crate::UpdateAction::OpenUpdates),
            ),
        };
        let pad_x = metrics.scale(7.0);
        let text_w = frame.measure(FontKind::Ui, metrics.ui_font_small, &badge_label);
        let badge_w = text_w + pad_x * 2.0;
        let badge_h = (layout.status.h - metrics.scale(6.0)).max(16.0);
        if left + badge_w + metrics.scale(8.0) < layout.status.right() - metrics.scale(80.0) {
            let badge = Rect::new(
                left,
                layout.status.y + (layout.status.h - badge_h) * 0.5,
                badge_w,
                badge_h,
            );
            frame.rect_clipped(badge, palette.selected, metrics.scale(4.0), layout.status);
            let baseline = centered_baseline(frame, FontKind::Ui, metrics.ui_font_small, badge);
            frame.text(
                FontKind::Ui,
                metrics.ui_font_small,
                badge.x + pad_x,
                baseline,
                &badge_label,
                palette.accent,
                layout.status,
            );
            hits.push((badge, target));
            left = badge.right() + metrics.scale(8.0);
        }
    }

    let status_baseline =
        centered_baseline(frame, FontKind::Ui, metrics.ui_font_small, layout.status);
    let mut right = layout.status.right() - metrics.scale(6.0);

    if let Some((_, _, block)) = active_block(model) {
        let options = model.options();
        let indent = options.indent;
        let indent_label = match indent {
            IndentStyle::Tabs => "Tabs".to_owned(),
            IndentStyle::Spaces(columns) => format!("Spaces: {}", columns.max(1)),
        };
        if let Some(rect) = status_control_rect(
            frame,
            metrics,
            layout.status,
            right,
            left,
            &indent_label,
            true,
            STATUS_CONTROL_MAX_WIDTH,
        ) {
            draw_status_control(
                frame,
                rect,
                &indent_label,
                state,
                palette,
                layout.status,
                true,
                metrics,
            );
            hits.push((rect, HitTarget::ToggleIndentMenu));
            right = rect.x - metrics.scale(2.0);
        }

        let line_ending = options.line_ending;
        if let Some(rect) = status_control_rect(
            frame,
            metrics,
            layout.status,
            right,
            left,
            line_ending.label(),
            true,
            STATUS_CONTROL_MAX_WIDTH,
        ) {
            draw_status_control(
                frame,
                rect,
                line_ending.label(),
                state,
                palette,
                layout.status,
                true,
                metrics,
            );
            hits.push((rect, HitTarget::ToggleLineEndingMenu));
            right = rect.x - metrics.scale(2.0);
        }

        let language = language_label(block);
        if let Some(rect) = status_control_rect(
            frame,
            metrics,
            layout.status,
            right,
            left,
            language.as_ref(),
            true,
            LANGUAGE_STATUS_CONTROL_MAX_WIDTH,
        ) {
            draw_status_control(
                frame,
                rect,
                language.as_ref(),
                state,
                palette,
                layout.status,
                true,
                metrics,
            );
            hits.push((rect, HitTarget::ToggleLanguageMenu));
            right = rect.x - metrics.scale(2.0);
        }

        if let Some(editor) = model.active_editor() {
            let position = format_editor_position(editor.selection);
            if let Some(rect) = status_control_rect(
                frame,
                metrics,
                layout.status,
                right,
                left,
                &position,
                false,
                STATUS_POSITION_MAX_WIDTH,
            ) {
                frame.text(
                    FontKind::Ui,
                    metrics.ui_font_small,
                    rect.x + metrics.scale(6.0),
                    status_baseline,
                    &position,
                    palette.text_muted,
                    layout.status,
                );
                right = rect.x - metrics.scale(4.0);
            }

            if is_prose_language(block.language) {
                if let Some(words) = count_editor_words(editor.text) {
                    let word_label = format!("{words} 字");
                    if let Some(rect) = status_control_rect(
                        frame,
                        metrics,
                        layout.status,
                        right,
                        left,
                        &word_label,
                        false,
                        STATUS_WORD_COUNT_MAX_WIDTH,
                    ) {
                        frame.text(
                            FontKind::Ui,
                            metrics.ui_font_small,
                            rect.x + metrics.scale(6.0),
                            status_baseline,
                            &word_label,
                            palette.text_muted,
                            layout.status,
                        );
                        right = rect.x - metrics.scale(4.0);
                    }
                }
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
        metrics.ui_font_small,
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
    metrics: ShellMetrics,
    status: Rect,
    right: f32,
    left: f32,
    label: &str,
    chevron: bool,
    max_width: f32,
) -> Option<Rect> {
    let width = frame.measure(FontKind::Ui, metrics.ui_font_small, label)
        + metrics.scale(if chevron { 22.0 } else { 12.0 });
    let width = width
        .ceil()
        .clamp(metrics.scale(36.0), metrics.scale(max_width));
    let rect = Rect::new(
        right - width,
        status.y + metrics.scale(2.0),
        width,
        (status.h - metrics.scale(4.0)).max(0.0),
    );
    (rect.x >= left + metrics.scale(72.0)).then_some(rect)
}

fn draw_status_control(
    frame: &mut Painter<'_, '_>,
    rect: Rect,
    label: &str,
    state: &ShellState,
    palette: &Palette,
    clip: Rect,
    chevron: bool,
    metrics: ShellMetrics,
) {
    draw_hover(frame, rect, state, palette, RADIUS_ROW);
    draw_elided(
        frame,
        FontKind::Ui,
        metrics.ui_font_small,
        rect.x + metrics.scale(6.0),
        centered_baseline(frame, FontKind::Ui, metrics.ui_font_small, rect),
        label,
        (rect.w - metrics.scale(if chevron { 18.0 } else { 10.0 })).max(0.0),
        palette.text_muted,
        clip,
    );
    if chevron {
        icons::chevron(
            frame,
            (rect.right() - metrics.scale(8.0), rect.y + rect.h / 2.0),
            metrics.scale(5.0),
            Direction::Down,
            palette.text_dim,
            clip,
        );
    }
}

fn format_editor_position(selection: crate::SelectionView) -> String {
    let line = selection.end.line + 1;
    let col = selection.end.column + 1;
    if selection.is_cursor() {
        return format!("Ln {line}  Col {col}");
    }
    let (start, end) = selection.range();
    if start.line == end.line {
        let chars = end.column.saturating_sub(start.column);
        format!("Ln {line}  Col {col}  ({chars} chars)")
    } else {
        let lines = if end.column == 0 {
            end.line.saturating_sub(start.line)
        } else {
            end.line.saturating_sub(start.line) + 1
        };
        format!("Ln {line}  Col {col}  ({lines} lines)")
    }
}

fn is_prose_language(language: &str) -> bool {
    matches!(
        wisp_syntax::Language::from_hint(language),
        wisp_syntax::Language::Text
            | wisp_syntax::Language::Unknown
            | wisp_syntax::Language::Markdown
    )
}

fn count_editor_words(text: &dyn crate::TextLines) -> Option<usize> {
    let line_count = text.line_count();
    if line_count > WORD_COUNT_MAX_LINES {
        return None;
    }
    let mut words = 0usize;
    let mut scanned_bytes = 0usize;
    for line_idx in 0..line_count {
        let Some(line) = text.line(line_idx) else {
            continue;
        };
        scanned_bytes += line.len();
        if scanned_bytes > WORD_COUNT_MAX_BYTES {
            return None;
        }
        words += count_prose_words(line.as_ref());
    }
    Some(words)
}

fn is_cjk_char(ch: char) -> bool {
    matches!(
        ch,
        '\u{3400}'..='\u{4DBF}'
            | '\u{4E00}'..='\u{9FFF}'
            | '\u{F900}'..='\u{FAFF}'
            | '\u{3040}'..='\u{30FF}'
            | '\u{AC00}'..='\u{D7AF}'
    )
}

pub(crate) fn count_prose_words(text: &str) -> usize {
    let mut words = 0usize;
    let mut in_word = false;
    for ch in text.chars() {
        if is_cjk_char(ch) {
            words += 1;
            in_word = false;
        } else if ch.is_alphanumeric() {
            if !in_word {
                words += 1;
                in_word = true;
            }
        } else if in_word && matches!(ch, '\'' | '’' | '-') {
            // Keep contractions and hyphenated words as a single word.
        } else {
            in_word = false;
        }
    }
    words
}

#[cfg(test)]
mod tests {
    use super::{count_prose_words, format_editor_position, is_prose_language};
    use crate::{SelectionView, TextPosition};

    #[test]
    fn count_prose_words_handles_mixed_cjk_and_latin() {
        assert_eq!(count_prose_words(""), 0);
        assert_eq!(count_prose_words("   \t\n "), 0);
        assert_eq!(count_prose_words("Hello, world!"), 2);
        assert_eq!(count_prose_words("don't over-engineer"), 2);
        assert_eq!(count_prose_words("你好世界"), 4);
        assert_eq!(count_prose_words("Wisp 支持中英文混排 123 统计。"), 11);
        assert!(is_prose_language("text"));
        assert!(is_prose_language("markdown"));
        assert!(!is_prose_language("rust"));
    }

    #[test]
    fn format_editor_position_reports_cursor_chars_and_lines() {
        assert_eq!(
            format_editor_position(SelectionView::cursor(TextPosition::new(2, 4))),
            "Ln 3  Col 5"
        );
        assert_eq!(
            format_editor_position(SelectionView::new(
                TextPosition::new(1, 2),
                TextPosition::new(1, 9),
            )),
            "Ln 2  Col 10  (7 chars)"
        );
        assert_eq!(
            format_editor_position(SelectionView::new(
                TextPosition::new(0, 0),
                TextPosition::new(3, 5),
            )),
            "Ln 4  Col 6  (4 lines)"
        );
        assert_eq!(
            format_editor_position(SelectionView::new(
                TextPosition::new(0, 0),
                TextPosition::new(3, 0),
            )),
            "Ln 4  Col 1  (3 lines)"
        );
    }
}
