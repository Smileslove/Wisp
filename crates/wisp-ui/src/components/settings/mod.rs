// SPDX-License-Identifier: GPL-3.0-or-later
//
// Adapted from Winc at commit d92e169e1ad59ee0512ce444d9adfd29a1ac541d:
// crates/winc-app/src/layout/settings.rs,
// crates/winc-app/src/layout/settings/{controls,keys,pages}.rs, and
// crates/winc-app/src/view/settings.rs.
// Modifications: reduced Winc's full preferences catalog to Wisp's three
// functional pages and projected application-owned shortcuts through UiModel.

//! Winc-style modal settings panel.

use crate::backend::{Color, FontKind, Painter};
use crate::icons::{self, Direction};
use crate::layout::{ShellMetrics, RADIUS_ROW};
use crate::state::{setting_matches_query, settings_grow, SettingKind, SettingsFocus};
use crate::theme::Palette;
use crate::{HitTarget, IndentStyle, Rect, SettingsChoice, SettingsPage, ShellState, UiModel};

use super::common::{
    center, centered_baseline, draw_elided, draw_inline_preedit, draw_outline, hovered,
    push_clipped_hit,
};
use super::DrawOutput;

pub(super) const CARD_MAX_WIDTH: f32 = 800.0;
pub(super) const CARD_MAX_HEIGHT: f32 = 560.0;
pub(super) const CARD_MARGIN: f32 = 32.0;
pub(super) const CARD_RADIUS: f32 = 12.0;
pub(super) const NAV_MIN_WIDTH: f32 = 118.0;
pub(super) const NAV_MAX_WIDTH: f32 = 200.0;
pub(super) const NAV_ROW: f32 = 32.0;
pub(super) const NAV_GAP: f32 = 4.0;
pub(super) const HEADER_HEIGHT: f32 = 52.0;
pub(super) const SEARCH_HEIGHT: f32 = 28.0;
pub(super) const BODY_PAD: f32 = 20.0;
pub(super) const SETTING_INSET: f32 = 14.0;
pub(super) const SECTION_TITLE: f32 = 26.0;
pub(super) const SETTING_ROW: f32 = 54.0;
pub(super) const SECTION_GAP: f32 = 16.0;
pub(super) const SETTINGS_BOTTOM: f32 = 24.0;
pub(super) const SHORTCUT_ROW: f32 = 40.0;
pub(super) const SEARCH_CARET_WIDTH: f32 = 1.5;

mod appearance;
mod controls;
mod shortcuts;
#[cfg(test)]
mod tests;

use appearance::{draw_app_icon_row, draw_theme_row};
use controls::{
    draw_font_choices, draw_font_control, draw_font_size_control, draw_indent_choices,
    draw_indent_control, draw_line_height_control, draw_toggle,
};
use shortcuts::{
    draw_global_hotkey_section, draw_shortcuts, global_hotkey_matches, shortcut_matches,
};

#[derive(Debug, Clone, Copy)]
pub(super) struct SettingsMetrics {
    pub(super) shell: ShellMetrics,
}

impl SettingsMetrics {
    pub(super) fn new(ui_font_size: u32) -> Self {
        Self {
            shell: ShellMetrics::new(ui_font_size),
        }
    }

    fn scale(self, value: f32) -> f32 {
        self.shell.scale(value)
    }

    fn grow(self, value: f32) -> f32 {
        settings_grow(self.shell.ui_font_size as u32, value)
    }

    fn font(self) -> f32 {
        self.shell.ui_font_size
    }

    fn small_font(self) -> f32 {
        self.shell.ui_font_small
    }

    fn radius(self) -> f32 {
        self.scale(RADIUS_ROW)
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) struct SettingsLayout {
    metrics: SettingsMetrics,
    pub(super) card: Rect,
    nav: Rect,
    search: Rect,
    header: Rect,
    pub(super) body: Rect,
    close: Rect,
    pages: [(SettingsPage, Rect); 4],
}

pub(super) fn settings_layout(window: Rect, ui_font_size: u32) -> SettingsLayout {
    let metrics = SettingsMetrics::new(ui_font_size);
    let width = (window.w - CARD_MARGIN * 2.0).clamp(0.0, metrics.scale(CARD_MAX_WIDTH));
    let height = (window.h - CARD_MARGIN * 2.0).clamp(0.0, metrics.scale(CARD_MAX_HEIGHT));
    let card = Rect::new(
        (window.x + (window.w - width) / 2.0).round(),
        (window.y + (window.h - height) / 2.0).round(),
        width,
        height,
    );
    let desired_nav =
        (card.w * 0.25).clamp(metrics.scale(NAV_MIN_WIDTH), metrics.scale(NAV_MAX_WIDTH));
    let body_floor = metrics.scale(200.0).min(card.w * 0.72);
    let nav_width = desired_nav
        .min((card.w - body_floor).max(0.0))
        .max((card.w * 0.22).min(card.w));
    let nav = Rect::new(card.x, card.y, nav_width, card.h);
    let header_height = metrics.grow(HEADER_HEIGHT);
    let search_height = metrics.grow(SEARCH_HEIGHT);
    let search = Rect::new(
        nav.x + metrics.scale(8.0),
        nav.y + (header_height - search_height) / 2.0,
        (nav.w - metrics.scale(16.0)).max(0.0),
        search_height,
    );
    let page_y = search.bottom() + metrics.scale(8.0);
    let nav_gap = metrics.scale(NAV_GAP);
    let available_nav_h = (nav.bottom() - page_y - metrics.scale(8.0)).max(0.0);
    let nav_row = metrics
        .grow(NAV_ROW)
        .min(((available_nav_h - nav_gap * 3.0) / 4.0).max(16.0));
    let pages = [
        SettingsPage::General,
        SettingsPage::Appearance,
        SettingsPage::Editor,
        SettingsPage::Shortcuts,
    ]
    .map(|page| {
        let index = match page {
            SettingsPage::General => 0,
            SettingsPage::Appearance => 1,
            SettingsPage::Editor => 2,
            SettingsPage::Shortcuts => 3,
        };
        (
            page,
            Rect::new(
                nav.x + metrics.scale(8.0),
                page_y + index as f32 * (nav_row + nav_gap),
                (nav.w - metrics.scale(16.0)).max(0.0),
                nav_row,
            ),
        )
    });
    let header = Rect::new(
        nav.right(),
        card.y,
        (card.right() - nav.right()).max(0.0),
        header_height,
    );
    let body = Rect::new(
        header.x,
        header.bottom(),
        header.w,
        (card.bottom() - header.bottom()).max(0.0),
    );
    let close = Rect::new(
        (header.right() - metrics.scale(40.0)).max(header.x),
        header.y + (header_height - metrics.grow(28.0)) / 2.0,
        metrics.grow(28.0).min(header.w),
        metrics.grow(28.0),
    );
    SettingsLayout {
        metrics,
        card,
        nav,
        search,
        header,
        body,
        close,
        pages,
    }
}

pub(super) fn draw_settings(
    frame: &mut Painter<'_, '_>,
    window: Rect,
    model: &dyn UiModel,
    state: &ShellState,
    palette: &Palette,
    output: &mut DrawOutput,
) {
    let layout = settings_layout(window, state.settings.ui_font_size);
    let metrics = layout.metrics;
    output.settings_card = layout.card;
    output.settings_body = layout.body;

    frame.rect(window, palette.scrim_strong);
    frame.shadow(
        layout.card,
        metrics.scale(CARD_RADIUS),
        metrics.scale(16.0),
        metrics.scale(4.0),
        palette.shadow,
    );
    frame.rounded(layout.card, palette.editor_bg, metrics.scale(CARD_RADIUS));
    frame.rect_clipped(
        layout.nav,
        palette.group_bg,
        metrics.scale(CARD_RADIUS),
        layout.card,
    );
    frame.rect_clipped(
        Rect::new(
            layout.nav.x + metrics.scale(CARD_RADIUS),
            layout.nav.y,
            (layout.nav.w - metrics.scale(CARD_RADIUS)).max(0.0),
            layout.nav.h,
        ),
        palette.group_bg,
        0.0,
        layout.card,
    );
    draw_search(frame, &layout, state, palette, output);
    draw_navigation(frame, &layout, state, palette, &mut output.hits);
    draw_header(frame, &layout, state, palette, &mut output.hits);
    draw_body(frame, &layout, model, state, palette, output);
    draw_outline(
        frame,
        layout.card,
        palette.border,
        metrics.scale(CARD_RADIUS),
        window,
    );
}

fn draw_search(
    frame: &mut Painter<'_, '_>,
    layout: &SettingsLayout,
    state: &ShellState,
    palette: &Palette,
    output: &mut DrawOutput,
) {
    let search = layout.search;
    let metrics = layout.metrics;
    let focused = state.settings.search_focused && state.settings.choice.is_none();
    if focused {
        frame.rounded(
            search.inset(-metrics.scale(1.5), -metrics.scale(1.5)),
            palette.accent,
            metrics.radius() + metrics.scale(1.5),
        );
    }
    frame.rounded(search, palette.editor_bg, metrics.radius());
    if !focused {
        draw_outline(frame, search, palette.border, metrics.radius(), layout.card);
    }
    icons::search(
        frame,
        (search.x + metrics.scale(13.0), search.y + search.h / 2.0),
        palette.text_dim,
        search,
    );

    let has_query = !state.settings.query.is_empty();
    let clear = Rect::new(
        search.right() - metrics.scale(25.0),
        search.y + metrics.scale(3.0),
        metrics.scale(22.0),
        search.h - metrics.scale(6.0),
    );
    let right = if has_query {
        clear.x - metrics.scale(2.0)
    } else {
        search.right() - metrics.scale(7.0)
    };
    let text_clip = Rect::new(
        search.x + metrics.scale(25.0),
        search.y,
        (right - search.x - metrics.scale(25.0)).max(0.0),
        search.h,
    );
    let query_width = frame.measure(FontKind::Ui, metrics.small_font(), &state.settings.query);
    let preedit_width = state
        .preedit
        .as_ref()
        .filter(|_| focused)
        .map_or(0.0, |preedit| {
            frame.measure(
                FontKind::Ui,
                metrics.small_font(),
                &preedit.text.replace(['\n', '\r'], " "),
            )
        });
    let total_width = query_width + preedit_width;
    // Reserve space in text layout, not in the clipping rectangle: the caret
    // must remain inside that rectangle after a long query scrolls to its end.
    let caret_room = if focused {
        metrics.scale(SEARCH_CARET_WIDTH + 0.5)
    } else {
        0.0
    };
    let available = (text_clip.w - caret_room).max(0.0);
    let text_x = text_clip.x - (total_width - available).max(0.0);
    let baseline = centered_baseline(frame, FontKind::Ui, metrics.small_font(), search);
    if state.settings.query.is_empty() && (!focused || state.preedit.is_none()) {
        frame.text(
            FontKind::Ui,
            metrics.small_font(),
            text_clip.x,
            baseline,
            "搜索设置",
            palette.text_dim,
            text_clip,
        );
    } else {
        if state.settings.query_all_selected && has_query {
            frame.rect_clipped(
                Rect::new(
                    text_x,
                    search.y + metrics.scale(5.0),
                    query_width.max(2.0),
                    search.h - metrics.scale(10.0),
                ),
                palette.selection,
                metrics.scale(3.0),
                text_clip,
            );
        }
        frame.text(
            FontKind::Ui,
            metrics.small_font(),
            text_x,
            baseline,
            &state.settings.query,
            palette.text,
            text_clip,
        );
    }

    let mut caret_x = text_x + query_width;
    if focused {
        if let Some(preedit) = state
            .preedit
            .as_ref()
            .filter(|value| !value.text.is_empty())
        {
            caret_x = draw_inline_preedit(
                frame,
                preedit,
                caret_x,
                baseline,
                search,
                FontKind::Ui,
                metrics.small_font(),
                palette,
                text_clip,
            );
        } else if state.caret_visible && !state.settings.query_all_selected {
            frame.rect_clipped(
                Rect::new(
                    caret_x,
                    search.y + metrics.scale(6.0),
                    metrics.scale(SEARCH_CARET_WIDTH),
                    search.h - metrics.scale(12.0),
                ),
                palette.caret,
                0.75,
                text_clip,
            );
        }
        output.caret_rect = Some(Rect::new(
            caret_x.clamp(
                text_clip.x,
                (text_clip.right() - metrics.scale(SEARCH_CARET_WIDTH)).max(text_clip.x),
            ),
            search.y + metrics.scale(6.0),
            metrics.scale(SEARCH_CARET_WIDTH),
            search.h - metrics.scale(12.0),
        ));
    }
    output.hits.push((search, HitTarget::FocusSettingsSearch));
    if has_query {
        if hovered(state, clear) {
            frame.rounded(clear, palette.hover, metrics.radius());
        }
        icons::close(
            frame,
            center(clear),
            metrics.scale(7.0),
            palette.text_muted,
            search,
        );
        output.hits.push((clear, HitTarget::ClearSettingsSearch));
    }
}

fn draw_navigation(
    frame: &mut Painter<'_, '_>,
    layout: &SettingsLayout,
    state: &ShellState,
    palette: &Palette,
    hits: &mut Vec<crate::HitRegion>,
) {
    let metrics = layout.metrics;
    for &(page, row) in &layout.pages {
        let current = state.settings.query.trim().is_empty() && state.settings.selected == page;
        if current {
            frame.rounded(row, palette.selected_inactive, metrics.radius());
        } else if hovered(state, row) {
            frame.rounded(row, palette.hover, metrics.radius());
        }
        if state.settings.keyboard && state.settings.focused == SettingsFocus::Page(page) {
            focus_outline(frame, row, metrics, palette, layout.nav);
        }
        let icon_center = (row.x + metrics.scale(15.0), row.y + row.h / 2.0);
        match page {
            SettingsPage::General => {
                icons::gear(frame, icon_center, palette.text_muted, layout.nav)
            }
            SettingsPage::Appearance => {
                icons::appearance(frame, icon_center, palette.text_muted, layout.nav)
            }
            SettingsPage::Editor => icons::code(frame, icon_center, palette.text_muted, layout.nav),
            SettingsPage::Shortcuts => {
                icons::keyboard(frame, icon_center, palette.text_muted, layout.nav)
            }
        }
        draw_elided(
            frame,
            FontKind::Ui,
            metrics.font(),
            row.x + metrics.scale(29.0),
            centered_baseline(frame, FontKind::Ui, metrics.font(), row),
            page.title(),
            (row.right() - row.x - metrics.scale(35.0)).max(0.0),
            palette.text,
            layout.nav,
        );
        push_clipped_hit(hits, row, layout.nav, HitTarget::SelectSettingsPage(page));
    }
}

fn draw_header(
    frame: &mut Painter<'_, '_>,
    layout: &SettingsLayout,
    state: &ShellState,
    palette: &Palette,
    hits: &mut Vec<crate::HitRegion>,
) {
    let metrics = layout.metrics;
    let x = layout.header.x + metrics.scale(BODY_PAD);
    let baseline = centered_baseline(frame, FontKind::Ui, metrics.font(), layout.header);
    frame.text(
        FontKind::Ui,
        metrics.font(),
        x,
        baseline,
        "设置",
        palette.text_muted,
        layout.header,
    );
    let settings_width = frame.measure(FontKind::Ui, metrics.font(), "设置");
    icons::chevron(
        frame,
        (
            x + settings_width + metrics.scale(11.0),
            layout.header.y + layout.header.h / 2.0,
        ),
        metrics.scale(6.5),
        Direction::Right,
        palette.text_dim,
        layout.header,
    );
    let title = if state.settings.query.trim().is_empty() {
        state.settings.selected.title()
    } else {
        "搜索结果"
    };
    draw_elided(
        frame,
        FontKind::Ui,
        metrics.font(),
        x + settings_width + metrics.scale(22.0),
        baseline,
        title,
        (layout.close.x - x - settings_width - metrics.scale(28.0)).max(0.0),
        palette.text,
        layout.header,
    );
    if hovered(state, layout.close) {
        frame.rounded(layout.close, palette.hover, metrics.radius());
    }
    if state.settings.keyboard && state.settings.focused == SettingsFocus::Close {
        focus_outline(frame, layout.close, metrics, palette, layout.header);
    }
    icons::close(
        frame,
        center(layout.close),
        metrics.scale(8.0),
        palette.text_muted,
        layout.header,
    );
    hits.push((layout.close, HitTarget::CloseSettings));
}

fn draw_body(
    frame: &mut Painter<'_, '_>,
    layout: &SettingsLayout,
    model: &dyn UiModel,
    state: &ShellState,
    palette: &Palette,
    output: &mut DrawOutput,
) {
    let metrics = layout.metrics;
    let scroll = state.settings.scroll_y.max(0.0);
    let start = layout.body.y + metrics.scale(7.0) - scroll;
    let mut end = start;
    let mut choice_anchor = None;
    frame.within(layout.body, |frame| {
        end = if !state.settings.query.trim().is_empty() {
            draw_search_results(
                frame,
                layout.body,
                start,
                model,
                state,
                palette,
                &mut output.hits,
                &mut choice_anchor,
            )
        } else {
            match state.settings.selected {
                SettingsPage::General => draw_settings_section(
                    frame,
                    layout.body,
                    start,
                    "窗口与启动",
                    crate::state::GENERAL_SETTINGS,
                    metrics,
                    state,
                    palette,
                    &mut output.hits,
                    &mut choice_anchor,
                ),
                SettingsPage::Appearance => draw_settings_section(
                    frame,
                    layout.body,
                    start,
                    "界面",
                    &[
                        SettingKind::Theme,
                        SettingKind::Sidebar,
                        SettingKind::UiFont,
                        SettingKind::UiFontSize,
                        SettingKind::AppIcon,
                    ],
                    metrics,
                    state,
                    palette,
                    &mut output.hits,
                    &mut choice_anchor,
                ),
                SettingsPage::Editor => draw_settings_section(
                    frame,
                    layout.body,
                    start,
                    "编辑",
                    &[
                        SettingKind::EditorFont,
                        SettingKind::EditorFontSize,
                        SettingKind::EditorLineHeight,
                        SettingKind::Indent,
                        SettingKind::LineNumbers,
                        SettingKind::WordWrap,
                        SettingKind::ColorSwatches,
                        SettingKind::MarkdownLivePreview,
                        SettingKind::BoundaryWhitespace,
                        SettingKind::ControlCharacters,
                        SettingKind::RainbowBrackets,
                        SettingKind::CaretBlink,
                    ],
                    metrics,
                    state,
                    palette,
                    &mut output.hits,
                    &mut choice_anchor,
                ),
                SettingsPage::Shortcuts => {
                    let next_y = draw_global_hotkey_section(
                        frame,
                        layout.body,
                        start,
                        model,
                        state,
                        metrics,
                        palette,
                        &mut output.hits,
                    ) + metrics.scale(SECTION_GAP);
                    draw_shortcuts(
                        frame,
                        layout.body,
                        next_y,
                        model.shortcuts(),
                        "",
                        metrics,
                        palette,
                    )
                }
            }
        };
    });
    let content_height = (end + metrics.scale(SETTINGS_BOTTOM) - start).max(0.0);
    output.max_settings_scroll_y = (content_height - layout.body.h).max(0.0);

    if output.max_settings_scroll_y > 0.0 {
        draw_scrollbar(
            frame,
            layout.body,
            state.settings.scroll_y,
            output.max_settings_scroll_y,
            content_height,
            metrics,
            palette,
        );
    }

    if let (Some(choice), Some((anchor_choice, anchor))) = (state.settings.choice, choice_anchor) {
        if choice == anchor_choice {
            match choice {
                SettingsChoice::Indent => {
                    draw_indent_choices(frame, layout, anchor, state, palette, &mut output.hits)
                }
                SettingsChoice::EditorFont | SettingsChoice::UiFont => {
                    draw_font_choices(frame, layout, anchor, choice, state, palette, output)
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_search_results(
    frame: &mut Painter<'_, '_>,
    clip: Rect,
    mut y: f32,
    model: &dyn UiModel,
    state: &ShellState,
    palette: &Palette,
    hits: &mut Vec<crate::HitRegion>,
    choice_anchor: &mut Option<(SettingsChoice, Rect)>,
) -> f32 {
    let query = state.settings.query.trim();
    let mut any = false;
    for (page, title, values) in [
        (
            SettingsPage::General,
            "通用",
            crate::state::GENERAL_SETTINGS,
        ),
        (
            SettingsPage::Appearance,
            "外观",
            &[
                SettingKind::Theme,
                SettingKind::Sidebar,
                SettingKind::UiFont,
                SettingKind::UiFontSize,
                SettingKind::AppIcon,
            ][..],
        ),
        (
            SettingsPage::Editor,
            "编辑器",
            &[
                SettingKind::EditorFont,
                SettingKind::EditorFontSize,
                SettingKind::EditorLineHeight,
                SettingKind::Indent,
                SettingKind::LineNumbers,
                SettingKind::WordWrap,
                SettingKind::ColorSwatches,
                SettingKind::MarkdownLivePreview,
                SettingKind::BoundaryWhitespace,
                SettingKind::ControlCharacters,
                SettingKind::RainbowBrackets,
                SettingKind::CaretBlink,
            ][..],
        ),
    ] {
        let matched = values
            .iter()
            .copied()
            .filter(|setting| setting_matches_query(*setting, query))
            .collect::<Vec<_>>();
        if matched.is_empty() {
            continue;
        }
        let _ = page;
        any = true;
        y = draw_settings_section(
            frame,
            clip,
            y,
            title,
            &matched,
            SettingsMetrics::new(state.settings.ui_font_size),
            state,
            palette,
            hits,
            choice_anchor,
        ) + SettingsMetrics::new(state.settings.ui_font_size).scale(SECTION_GAP);
    }
    if global_hotkey_matches(query) {
        any = true;
        let metrics = SettingsMetrics::new(state.settings.ui_font_size);
        y = draw_global_hotkey_section(frame, clip, y, model, state, metrics, palette, hits)
            + metrics.scale(SECTION_GAP);
    }
    let shortcuts = model
        .shortcuts()
        .iter()
        .filter(|shortcut| shortcut_matches(shortcut, query))
        .copied()
        .collect::<Vec<_>>();
    if !shortcuts.is_empty() {
        any = true;
        let metrics = SettingsMetrics::new(state.settings.ui_font_size);
        y = draw_shortcuts(frame, clip, y, &shortcuts, query, metrics, palette)
            + metrics.scale(SECTION_GAP);
    }
    if !any {
        let metrics = SettingsMetrics::new(state.settings.ui_font_size);
        let x = clip.x + metrics.scale(BODY_PAD + SETTING_INSET);
        let row = Rect::new(
            x,
            y + metrics.scale(22.0),
            (clip.right() - metrics.scale(BODY_PAD) - x).max(0.0),
            metrics.grow(30.0),
        );
        draw_centered(
            frame,
            row,
            "没有匹配的设置",
            metrics,
            palette.text_dim,
            clip,
        );
        return row.bottom();
    }
    y - SettingsMetrics::new(state.settings.ui_font_size).scale(SECTION_GAP)
}

#[allow(clippy::too_many_arguments)]
fn draw_settings_section(
    frame: &mut Painter<'_, '_>,
    clip: Rect,
    y: f32,
    title: &str,
    settings: &[SettingKind],
    metrics: SettingsMetrics,
    state: &ShellState,
    palette: &Palette,
    hits: &mut Vec<crate::HitRegion>,
    choice_anchor: &mut Option<(SettingsChoice, Rect)>,
) -> f32 {
    if settings.is_empty() {
        return y;
    }
    let title_row = Rect::new(
        clip.x + metrics.scale(BODY_PAD),
        y,
        (clip.w - metrics.scale(BODY_PAD * 2.0)).max(0.0),
        metrics.grow(SECTION_TITLE),
    );
    frame.text(
        FontKind::Ui,
        metrics.small_font(),
        title_row.x,
        centered_baseline(frame, FontKind::Ui, metrics.small_font(), title_row),
        title,
        palette.text_dim,
        clip,
    );
    let total_height: f32 = settings
        .iter()
        .map(|&setting| setting_row_height(setting, state.settings.ui_font_size))
        .sum();
    let group = Rect::new(
        clip.x + metrics.scale(BODY_PAD),
        title_row.bottom(),
        (clip.w - metrics.scale(BODY_PAD * 2.0)).max(0.0),
        total_height,
    );
    frame.rect_clipped(group, palette.group_bg, metrics.radius(), clip);
    let mut row_y = group.y;
    for (index, &setting) in settings.iter().enumerate() {
        let row_h = setting_row_height(setting, state.settings.ui_font_size);
        let row = Rect::new(group.x, row_y, group.w, row_h);
        row_y += row_h;
        if index > 0 {
            frame.rect_clipped(
                Rect::new(
                    row.x + metrics.scale(SETTING_INSET),
                    row.y,
                    (row.w - metrics.scale(SETTING_INSET * 2.0)).max(0.0),
                    1.0,
                ),
                palette.separator,
                0.0,
                clip,
            );
        }
        draw_setting_row(
            frame,
            row,
            setting,
            metrics,
            state,
            palette,
            clip,
            hits,
            choice_anchor,
        );
    }
    group.bottom()
}

use crate::state::{setting_row_height, THEME_GRID_COLS};

#[allow(clippy::too_many_arguments)]
fn draw_setting_row(
    frame: &mut Painter<'_, '_>,
    row: Rect,
    setting: SettingKind,
    metrics: SettingsMetrics,
    state: &ShellState,
    palette: &Palette,
    clip: Rect,
    hits: &mut Vec<crate::HitRegion>,
    choice_anchor: &mut Option<(SettingsChoice, Rect)>,
) {
    if setting == SettingKind::Theme {
        draw_theme_row(frame, row, metrics, state, palette, clip, hits);
        return;
    }
    if setting == SettingKind::AppIcon {
        draw_app_icon_row(frame, row, metrics, state, palette, clip, hits);
        return;
    }
    let (title, description): (&str, std::borrow::Cow<'static, str>) = match setting {
        SettingKind::Theme | SettingKind::AppIcon => unreachable!("handled above"),
        SettingKind::Sidebar => ("显示侧栏", std::borrow::Cow::Borrowed("显示笔记与搜索区域")),
        SettingKind::AlwaysOnTop => (
            "始终置顶",
            std::borrow::Cow::Borrowed("钉住窗口悬浮在其他应用上方；关闭时按普通窗口层级显示"),
        ),
        SettingKind::FollowCursorScreen => (
            "跟随鼠标屏幕",
            std::borrow::Cow::Borrowed("呼出时自动移至鼠标所在显示器"),
        ),
        SettingKind::LaunchAtLogin => (
            "开机自动启动",
            std::borrow::Cow::Borrowed("登录系统后自动在菜单栏后台启动"),
        ),
        SettingKind::ShowDockIcon => (
            "在程序坞中显示图标",
            std::borrow::Cow::Borrowed("开启后在 Dock 和 ⌘Tab 切换器中显示，即时生效"),
        ),
        SettingKind::AutoCheckUpdates => (
            "自动检查更新",
            std::borrow::Cow::Borrowed("启动后每 24 小时静默检查一次 GitHub 新版本"),
        ),
        SettingKind::CheckUpdates => (
            "软件更新",
            std::borrow::Cow::Borrowed(concat!(
                "当前版本 v",
                env!("CARGO_PKG_VERSION"),
                "，可检查更新或查看更新日志"
            )),
        ),
        SettingKind::UiFont => (
            "界面字体",
            std::borrow::Cow::Borrowed("使用已安装的系统字体"),
        ),
        SettingKind::UiFontSize => ("界面字号", std::borrow::Cow::Borrowed("10–24")),
        SettingKind::EditorFont => ("正文字体", std::borrow::Cow::Borrowed("中文 Aa 0123")),
        SettingKind::EditorFontSize => ("编辑器字号", std::borrow::Cow::Borrowed("10–32")),
        SettingKind::EditorLineHeight => {
            let px = (state.settings.options.clamped_font_size() as f32
                * state.settings.options.line_height_ratio())
            .round() as u32;
            (
                "编辑器行高",
                std::borrow::Cow::Owned(format!("字号的倍数（当前约 {px} px）")),
            )
        }
        SettingKind::Indent => ("缩进", std::borrow::Cow::Borrowed("制表符或空格宽度")),
        SettingKind::LineNumbers => ("显示行号", std::borrow::Cow::Borrowed("显示编辑器行号栏")),
        SettingKind::WordWrap => (
            "自动换行",
            std::borrow::Cow::Borrowed("长行按窗口宽度自动折行显示"),
        ),
        SettingKind::ColorSwatches => (
            "颜色色块预览",
            std::borrow::Cow::Borrowed("在 #hex 和 rgb() 颜色值下方显示色块"),
        ),
        SettingKind::MarkdownLivePreview => (
            "Markdown 实时预览编辑",
            std::borrow::Cow::Borrowed("默认以富文本排版与网格表格渲染 Markdown 块并支持就地编辑"),
        ),
        SettingKind::BoundaryWhitespace => (
            "显示首尾空白",
            std::borrow::Cow::Borrowed("标记行首缩进与行尾多余的空格和制表符"),
        ),
        SettingKind::ControlCharacters => (
            "显示不可见控制字符",
            std::borrow::Cow::Borrowed("高亮标出零宽空格、BOM、NBSP 等隐形控制符"),
        ),
        SettingKind::RainbowBrackets => (
            "彩虹括号",
            std::borrow::Cow::Borrowed("按嵌套层级为配对括号着色，并标红未闭合括号"),
        ),
        SettingKind::CaretBlink => (
            "光标闪烁",
            std::borrow::Cow::Borrowed("关闭后编辑光标保持静态常亮"),
        ),
    };
    let control_width = match setting {
        SettingKind::Theme | SettingKind::AppIcon => metrics.scale(112.0),
        SettingKind::Sidebar
        | SettingKind::AlwaysOnTop
        | SettingKind::FollowCursorScreen
        | SettingKind::LaunchAtLogin
        | SettingKind::ShowDockIcon
        | SettingKind::AutoCheckUpdates
        | SettingKind::LineNumbers
        | SettingKind::WordWrap
        | SettingKind::ColorSwatches
        | SettingKind::MarkdownLivePreview
        | SettingKind::BoundaryWhitespace
        | SettingKind::ControlCharacters
        | SettingKind::RainbowBrackets
        | SettingKind::CaretBlink => metrics.scale(40.0),
        SettingKind::UiFont | SettingKind::EditorFont => metrics.scale(176.0),
        SettingKind::UiFontSize | SettingKind::EditorFontSize => metrics.scale(98.0),
        SettingKind::EditorLineHeight => metrics.scale(106.0),
        SettingKind::Indent => metrics.scale(112.0),
        SettingKind::CheckUpdates => metrics.scale(96.0),
    }
    .min((row.w * 0.62).max(0.0));
    let control_height = metrics.grow(28.0);
    let control = Rect::new(
        row.right() - metrics.scale(SETTING_INSET) - control_width,
        row.y + (row.h - control_height) / 2.0,
        control_width,
        control_height,
    );
    let label_room = (control.x - row.x - metrics.scale(SETTING_INSET + 16.0)).max(0.0);
    let label_x = row.x + metrics.scale(SETTING_INSET);
    let label_pad = metrics.scale(5.0);
    let label_height = ((row.h - label_pad * 2.0) / 2.0).max(0.0);
    let top = Rect::new(label_x, row.y + label_pad, label_room, label_height);
    let bottom = Rect::new(label_x, top.bottom(), label_room, label_height);
    draw_elided(
        frame,
        FontKind::Ui,
        metrics.font(),
        top.x,
        centered_baseline(frame, FontKind::Ui, metrics.font(), top),
        title,
        top.w,
        palette.text,
        clip,
    );
    let description_kind = if setting == SettingKind::EditorFont {
        FontKind::Mono
    } else {
        FontKind::Ui
    };
    draw_elided(
        frame,
        description_kind,
        metrics.small_font(),
        bottom.x,
        centered_baseline(frame, description_kind, metrics.small_font(), bottom),
        description.as_ref(),
        bottom.w,
        palette.text_muted,
        clip,
    );

    match setting {
        SettingKind::Theme => unreachable!("handled above"),
        SettingKind::Sidebar => draw_toggle(
            frame,
            control,
            metrics,
            state.sidebar_visible,
            state.settings.keyboard && state.settings.focused == SettingsFocus::Sidebar,
            HitTarget::ToggleSidebar,
            palette,
            clip,
            hits,
        ),
        SettingKind::AppIcon => unreachable!("handled above"),
        SettingKind::AlwaysOnTop => draw_toggle(
            frame,
            control,
            metrics,
            state.settings.window_options.always_on_top,
            state.settings.keyboard && state.settings.focused == SettingsFocus::AlwaysOnTop,
            HitTarget::SetAlwaysOnTop(!state.settings.window_options.always_on_top),
            palette,
            clip,
            hits,
        ),
        SettingKind::FollowCursorScreen => draw_toggle(
            frame,
            control,
            metrics,
            state.settings.window_options.follow_cursor_screen,
            state.settings.keyboard && state.settings.focused == SettingsFocus::FollowCursorScreen,
            HitTarget::SetFollowCursorScreen(!state.settings.window_options.follow_cursor_screen),
            palette,
            clip,
            hits,
        ),
        SettingKind::LaunchAtLogin => draw_toggle(
            frame,
            control,
            metrics,
            state.settings.window_options.launch_at_login,
            state.settings.keyboard && state.settings.focused == SettingsFocus::LaunchAtLogin,
            HitTarget::SetLaunchAtLogin(!state.settings.window_options.launch_at_login),
            palette,
            clip,
            hits,
        ),
        SettingKind::ShowDockIcon => draw_toggle(
            frame,
            control,
            metrics,
            state.settings.window_options.show_dock_icon,
            state.settings.keyboard && state.settings.focused == SettingsFocus::ShowDockIcon,
            HitTarget::SetShowDockIcon(!state.settings.window_options.show_dock_icon),
            palette,
            clip,
            hits,
        ),
        SettingKind::AutoCheckUpdates => draw_toggle(
            frame,
            control,
            metrics,
            state.settings.window_options.auto_check_updates,
            state.settings.keyboard && state.settings.focused == SettingsFocus::AutoCheckUpdates,
            HitTarget::SetAutoCheckUpdates(!state.settings.window_options.auto_check_updates),
            palette,
            clip,
            hits,
        ),
        SettingKind::CheckUpdates => {
            let focused =
                state.settings.keyboard && state.settings.focused == SettingsFocus::CheckUpdates;
            let is_hovered = hovered(state, control.intersect(clip));
            let bg = if is_hovered {
                palette.hover
            } else {
                palette.group_bg
            };
            let border = if focused {
                palette.accent
            } else {
                palette.border
            };
            frame.rect_clipped(control, bg, metrics.radius(), clip);
            draw_outline(frame, control, border, metrics.radius(), clip);
            let label = "检查更新";
            let label_w = frame.measure(FontKind::Ui, metrics.small_font(), label);
            let baseline = centered_baseline(frame, FontKind::Ui, metrics.small_font(), control);
            frame.text(
                FontKind::Ui,
                metrics.small_font(),
                control.x + (control.w - label_w) * 0.5,
                baseline,
                label,
                palette.text,
                clip,
            );
            push_clipped_hit(
                hits,
                control,
                clip,
                HitTarget::Update(crate::UpdateAction::OpenUpdates),
            );
        }
        SettingKind::UiFont => {
            draw_font_control(
                frame,
                control,
                metrics,
                SettingsChoice::UiFont,
                state,
                palette,
                clip,
                hits,
            );
            if state.settings.choice == Some(SettingsChoice::UiFont) {
                *choice_anchor = Some((SettingsChoice::UiFont, control));
            }
        }
        SettingKind::UiFontSize => {
            draw_font_size_control(frame, control, metrics, false, state, palette, clip, hits)
        }
        SettingKind::EditorFont => {
            draw_font_control(
                frame,
                control,
                metrics,
                SettingsChoice::EditorFont,
                state,
                palette,
                clip,
                hits,
            );
            if state.settings.choice == Some(SettingsChoice::EditorFont) {
                *choice_anchor = Some((SettingsChoice::EditorFont, control));
            }
        }
        SettingKind::EditorFontSize => {
            draw_font_size_control(frame, control, metrics, true, state, palette, clip, hits)
        }
        SettingKind::EditorLineHeight => {
            draw_line_height_control(frame, control, metrics, state, palette, clip, hits)
        }
        SettingKind::Indent => {
            draw_indent_control(frame, control, metrics, state, palette, clip, hits);
            if state.settings.choice == Some(SettingsChoice::Indent) {
                *choice_anchor = Some((SettingsChoice::Indent, control));
            }
        }
        SettingKind::LineNumbers => draw_toggle(
            frame,
            control,
            metrics,
            state.settings.options.show_line_numbers,
            state.settings.keyboard && state.settings.focused == SettingsFocus::LineNumbers,
            HitTarget::SetLineNumbers(!state.settings.options.show_line_numbers),
            palette,
            clip,
            hits,
        ),
        SettingKind::WordWrap => draw_toggle(
            frame,
            control,
            metrics,
            state.settings.options.word_wrap,
            state.settings.keyboard && state.settings.focused == SettingsFocus::WordWrap,
            HitTarget::SetWordWrap(!state.settings.options.word_wrap),
            palette,
            clip,
            hits,
        ),
        SettingKind::ColorSwatches => draw_toggle(
            frame,
            control,
            metrics,
            state.settings.options.show_color_swatches,
            state.settings.keyboard && state.settings.focused == SettingsFocus::ColorSwatches,
            HitTarget::SetColorSwatches(!state.settings.options.show_color_swatches),
            palette,
            clip,
            hits,
        ),
        SettingKind::MarkdownLivePreview => draw_toggle(
            frame,
            control,
            metrics,
            state.settings.options.markdown_live_preview,
            state.settings.keyboard && state.settings.focused == SettingsFocus::MarkdownLivePreview,
            HitTarget::SetMarkdownLivePreview(!state.settings.options.markdown_live_preview),
            palette,
            clip,
            hits,
        ),
        SettingKind::BoundaryWhitespace => draw_toggle(
            frame,
            control,
            metrics,
            state.settings.options.show_boundary_whitespace,
            state.settings.keyboard && state.settings.focused == SettingsFocus::BoundaryWhitespace,
            HitTarget::SetBoundaryWhitespace(!state.settings.options.show_boundary_whitespace),
            palette,
            clip,
            hits,
        ),
        SettingKind::ControlCharacters => draw_toggle(
            frame,
            control,
            metrics,
            state.settings.options.show_control_characters,
            state.settings.keyboard && state.settings.focused == SettingsFocus::ControlCharacters,
            HitTarget::SetControlCharacters(!state.settings.options.show_control_characters),
            palette,
            clip,
            hits,
        ),
        SettingKind::RainbowBrackets => draw_toggle(
            frame,
            control,
            metrics,
            state.settings.options.rainbow_brackets,
            state.settings.keyboard && state.settings.focused == SettingsFocus::RainbowBrackets,
            HitTarget::SetRainbowBrackets(!state.settings.options.rainbow_brackets),
            palette,
            clip,
            hits,
        ),
        SettingKind::CaretBlink => draw_toggle(
            frame,
            control,
            metrics,
            state.settings.options.caret_blink,
            state.settings.keyboard && state.settings.focused == SettingsFocus::CaretBlink,
            HitTarget::SetCaretBlink(!state.settings.options.caret_blink),
            palette,
            clip,
            hits,
        ),
    }
}

pub(super) fn draw_scrollbar(
    frame: &mut Painter<'_, '_>,
    body: Rect,
    scroll: f32,
    maximum: f32,
    content_height: f32,
    metrics: SettingsMetrics,
    palette: &Palette,
) {
    let track_height = (body.h - metrics.scale(8.0)).max(0.0);
    if track_height <= 0.0 || content_height <= 0.0 || maximum <= 0.0 {
        return;
    }
    let thumb_height = (track_height * body.h / content_height)
        .clamp(metrics.scale(24.0).min(track_height), track_height);
    let travel = (track_height - thumb_height).max(0.0);
    let y = body.y + metrics.scale(4.0) + travel * (scroll / maximum).clamp(0.0, 1.0);
    frame.rounded(
        Rect::new(
            body.right() - metrics.scale(5.0),
            y,
            metrics.scale(3.0),
            thumb_height,
        ),
        palette.text_dim.alpha(0.55),
        metrics.scale(1.5),
    );
}

pub(super) fn indent_label(indent: IndentStyle) -> String {
    match indent {
        IndentStyle::Tabs => "制表符".to_owned(),
        IndentStyle::Spaces(columns) => format!("空格：{}", columns.max(1)),
    }
}

pub(super) fn focus_outline(
    frame: &mut Painter<'_, '_>,
    rect: Rect,
    metrics: SettingsMetrics,
    palette: &Palette,
    clip: Rect,
) {
    draw_outline(
        frame,
        rect.inset(-metrics.scale(1.0), -metrics.scale(1.0)),
        palette.accent,
        metrics.radius() + metrics.scale(1.0),
        clip,
    );
}

pub(super) fn draw_centered(
    frame: &mut Painter<'_, '_>,
    rect: Rect,
    text: &str,
    metrics: SettingsMetrics,
    color: Color,
    clip: Rect,
) {
    let width = frame.measure(FontKind::Ui, metrics.small_font(), text);
    frame.text(
        FontKind::Ui,
        metrics.small_font(),
        (rect.x + (rect.w - width) / 2.0).max(rect.x),
        centered_baseline(frame, FontKind::Ui, metrics.small_font(), rect),
        text,
        color,
        clip,
    );
}
