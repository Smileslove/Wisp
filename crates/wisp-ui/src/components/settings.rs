// SPDX-License-Identifier: GPL-3.0-or-later
//
// Adapted from Winc at commit d92e169e1ad59ee0512ce444d9adfd29a1ac541d:
// crates/winc-app/src/layout/settings.rs,
// crates/winc-app/src/layout/settings/{controls,keys,pages}.rs, and
// crates/winc-app/src/view/settings.rs.
// Modifications: reduced Winc's full preferences catalog to Wisp's three
// functional pages and projected application-owned shortcuts through UiModel.

//! Winc-style modal settings panel.

use crate::backend::{Color, FontKind, Painter, Stroke};
use crate::icons::{self, Direction};
use crate::layout::{ShellMetrics, RADIUS_ROW};
use crate::state::{
    font_picker_visible_rows, setting_matches_query, settings_grow, text_matches_settings_query,
    SettingKind, SettingsFocus, ThemeRowMetrics,
};
use crate::theme::Palette;
use crate::{
    font_catalog, AppearanceMode, HitTarget, IndentStyle, Rect, SettingsChoice, SettingsPage,
    ShellState, ShortcutView, ThemeMode, UiModel,
};

use super::common::{
    center, centered_baseline, draw_elided, draw_inline_preedit, draw_outline, hovered,
    push_clipped_hit,
};
use super::DrawOutput;

const CARD_MAX_WIDTH: f32 = 800.0;
const CARD_MAX_HEIGHT: f32 = 560.0;
const CARD_MARGIN: f32 = 32.0;
const CARD_RADIUS: f32 = 12.0;
const NAV_MIN_WIDTH: f32 = 118.0;
const NAV_MAX_WIDTH: f32 = 200.0;
const NAV_ROW: f32 = 32.0;
const NAV_GAP: f32 = 4.0;
const HEADER_HEIGHT: f32 = 52.0;
const SEARCH_HEIGHT: f32 = 28.0;
const BODY_PAD: f32 = 20.0;
const SETTING_INSET: f32 = 14.0;
const SECTION_TITLE: f32 = 26.0;
const SETTING_ROW: f32 = 54.0;
const SECTION_GAP: f32 = 16.0;
const SETTINGS_BOTTOM: f32 = 24.0;
const SHORTCUT_ROW: f32 = 40.0;
const SEARCH_CARET_WIDTH: f32 = 1.5;

#[derive(Debug, Clone, Copy)]
struct SettingsMetrics {
    shell: ShellMetrics,
}

impl SettingsMetrics {
    fn new(ui_font_size: u32) -> Self {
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

fn draw_theme_row(
    frame: &mut Painter<'_, '_>,
    row: Rect,
    metrics: SettingsMetrics,
    state: &ShellState,
    palette: &Palette,
    clip: Rect,
    hits: &mut Vec<crate::HitRegion>,
) {
    let inset = metrics.scale(SETTING_INSET);
    let content_x = row.x + inset;
    let content_w = (row.w - inset * 2.0).max(0.0);
    let layout = ThemeRowMetrics::new(state.settings.ui_font_size);

    // 1. Mode row: "模式" + segmented control [跟随系统 | 浅色 | 深色]
    let mode_row = Rect::new(content_x, row.y, content_w, layout.mode_row_h);
    let seg_pad = metrics.scale(2.0);
    let seg_h = metrics
        .grow(24.0)
        .min((mode_row.h - metrics.scale(8.0)).max(16.0));
    let item_h_pad = metrics.scale(10.0);
    let raw_widths: [f32; 3] = [
        frame.measure(
            FontKind::Ui,
            metrics.small_font(),
            AppearanceMode::System.label(),
        ) + item_h_pad * 2.0,
        frame.measure(
            FontKind::Ui,
            metrics.small_font(),
            AppearanceMode::Light.label(),
        ) + item_h_pad * 2.0,
        frame.measure(
            FontKind::Ui,
            metrics.small_font(),
            AppearanceMode::Dark.label(),
        ) + item_h_pad * 2.0,
    ];
    let raw_total: f32 = raw_widths.iter().sum::<f32>() + seg_pad * 2.0;
    let max_seg_w = (content_w - metrics.scale(36.0)).max(content_w * 0.72);
    let seg_w = raw_total.min(max_seg_w).max(0.0);
    let scale_x = if raw_total > seg_pad * 2.0 && raw_total > seg_w {
        ((seg_w - seg_pad * 2.0).max(0.0)) / (raw_total - seg_pad * 2.0)
    } else {
        1.0
    };
    let seg_rect = Rect::new(
        mode_row.right() - seg_w,
        mode_row.y + (mode_row.h - seg_h) / 2.0,
        seg_w,
        seg_h,
    );
    let label_w = (seg_rect.x - mode_row.x - metrics.scale(8.0)).max(0.0);
    draw_elided(
        frame,
        FontKind::Ui,
        metrics.font(),
        mode_row.x,
        centered_baseline(frame, FontKind::Ui, metrics.font(), mode_row),
        "模式",
        label_w,
        palette.text,
        clip,
    );

    if seg_rect.w > seg_pad * 2.0 {
        let seg_radius = metrics.scale(6.0);
        frame.rect_clipped(seg_rect, palette.editor_bg, seg_radius, clip);
        draw_outline(frame, seg_rect, palette.border, seg_radius, clip);

        let mut cursor_x = seg_rect.x + seg_pad;
        let inner_h = (seg_rect.h - seg_pad * 2.0).max(0.0);
        let item_radius = metrics.scale(4.0);
        for (idx, &mode) in AppearanceMode::ALL.iter().enumerate() {
            let item_w = if idx + 1 == AppearanceMode::ALL.len() {
                (seg_rect.right() - seg_pad - cursor_x).max(0.0)
            } else {
                raw_widths[idx] * scale_x
            };
            let item = Rect::new(cursor_x, seg_rect.y + seg_pad, item_w, inner_h);
            let selected = state.appearance_mode == mode;
            if selected {
                frame.rect_clipped(item, palette.selected_inactive, item_radius, clip);
            } else if hovered(state, item) {
                frame.rect_clipped(item, palette.hover, item_radius, clip);
            }
            if state.settings.keyboard
                && state.settings.focused == SettingsFocus::AppearanceMode(mode)
            {
                focus_outline(
                    frame,
                    item.inset(metrics.scale(0.5), metrics.scale(0.5)),
                    metrics,
                    palette,
                    clip,
                );
            }
            let text_w = frame
                .measure(FontKind::Ui, metrics.small_font(), mode.label())
                .min((item.w - metrics.scale(4.0)).max(0.0));
            let text_x = item.x + ((item.w - text_w) / 2.0).max(0.0);
            draw_elided(
                frame,
                FontKind::Ui,
                metrics.small_font(),
                text_x,
                centered_baseline(frame, FontKind::Ui, metrics.small_font(), item),
                mode.label(),
                (item.w - metrics.scale(4.0)).max(0.0),
                if selected {
                    palette.text
                } else {
                    palette.text_muted
                },
                clip,
            );
            push_clipped_hit(hits, item, clip, HitTarget::SetAppearanceMode(mode));
            cursor_x += item_w;
        }
    }

    frame.rect_clipped(
        Rect::new(content_x, mode_row.bottom() - 1.0, content_w, 1.0),
        palette.separator,
        0.0,
        clip,
    );

    // 2. Light themes group & Dark themes group
    let card_h = layout.card_height();
    let light_y = mode_row.bottom() + layout.group_gap_top;
    draw_theme_group(
        frame,
        Rect::new(content_x, light_y, content_w, layout.group_title_h + card_h),
        "浅色主题",
        ThemeMode::LIGHT_THEMES,
        layout,
        metrics,
        state,
        palette,
        clip,
        hits,
    );

    let dark_y = light_y + layout.group_title_h + card_h + layout.group_gap_mid;
    draw_theme_group(
        frame,
        Rect::new(content_x, dark_y, content_w, layout.group_title_h + card_h),
        "深色主题",
        ThemeMode::DARK_THEMES,
        layout,
        metrics,
        state,
        palette,
        clip,
        hits,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_theme_group(
    frame: &mut Painter<'_, '_>,
    area: Rect,
    title: &str,
    themes: &[ThemeMode],
    layout: ThemeRowMetrics,
    metrics: SettingsMetrics,
    state: &ShellState,
    palette: &Palette,
    clip: Rect,
    hits: &mut Vec<crate::HitRegion>,
) {
    let title_rect = Rect::new(area.x, area.y, area.w, layout.group_title_h);
    draw_elided(
        frame,
        FontKind::Ui,
        metrics.small_font(),
        title_rect.x,
        centered_baseline(frame, FontKind::Ui, metrics.small_font(), title_rect),
        title,
        title_rect.w,
        palette.text_muted,
        clip,
    );

    let cols = THEME_GRID_COLS.max(1);
    let gap = metrics.scale(10.0);
    let cell_w = ((area.w - gap * (cols.saturating_sub(1) as f32)) / cols as f32).max(0.0);
    let grid_y = title_rect.bottom();
    let card_h = layout.card_height();

    for (index, &mode) in themes.iter().enumerate() {
        let col = index % cols;
        let item = Rect::new(area.x + col as f32 * (cell_w + gap), grid_y, cell_w, card_h);
        let selected = if mode.is_dark() {
            state.dark_theme == mode
        } else {
            state.light_theme == mode
        };
        let focused =
            state.settings.keyboard && state.settings.focused == SettingsFocus::Theme(mode);
        let preview_rect = Rect::new(item.x, item.y, item.w, layout.card_preview_h);
        let label_rect = Rect::new(
            item.x,
            preview_rect.bottom() + layout.card_label_gap,
            item.w,
            layout.card_label_h,
        );

        draw_theme_preview_card(
            frame,
            preview_rect,
            mode.palette(),
            selected,
            hovered(state, item),
            focused,
            metrics,
            palette,
            clip,
        );

        let label = mode.label();
        let text_w = frame
            .measure(FontKind::Ui, metrics.small_font(), label)
            .min(label_rect.w);
        let text_x = label_rect.x + ((label_rect.w - text_w) / 2.0).max(0.0);
        draw_elided(
            frame,
            FontKind::Ui,
            metrics.small_font(),
            text_x,
            centered_baseline(frame, FontKind::Ui, metrics.small_font(), label_rect),
            label,
            label_rect.w,
            if selected {
                palette.text
            } else {
                palette.text_muted
            },
            clip,
        );
        push_clipped_hit(hits, item, clip, HitTarget::SetTheme(mode));
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_theme_preview_card(
    frame: &mut Painter<'_, '_>,
    rect: Rect,
    preview: &Palette,
    selected: bool,
    is_hovered: bool,
    focused: bool,
    metrics: SettingsMetrics,
    chrome: &Palette,
    clip: Rect,
) {
    if rect.w <= 4.0 || rect.h <= 4.0 {
        return;
    }
    let radius = metrics.scale(6.0);
    frame.rect_clipped(rect, preview.frame_bg, radius, clip);

    let pad = metrics.scale(4.0).min(rect.w * 0.08);
    let top_bar_h = metrics.scale(6.0).min(rect.h * 0.16);
    let dot_size = metrics.scale(2.4).max(1.5);
    let dot_gap = metrics.scale(2.2);
    let dot_y = rect.y + (pad + top_bar_h - dot_size) * 0.45;
    for i in 0..3 {
        let dot = Rect::new(
            rect.x + pad + i as f32 * (dot_size + dot_gap),
            dot_y,
            dot_size,
            dot_size,
        );
        frame.rect_clipped(dot, preview.text_dim.alpha(0.55), dot_size * 0.5, clip);
    }

    let body_y = rect.y + pad + top_bar_h;
    let body_h = (rect.bottom() - pad - body_y).max(0.0);
    let body_w = (rect.w - pad * 2.0).max(0.0);
    if body_w > 8.0 && body_h > 8.0 {
        let island_gap = metrics.scale(3.0);
        let island_radius = metrics.scale(3.0);
        let sidebar_w = (body_w * 0.27).max(6.0);
        let sidebar = Rect::new(rect.x + pad, body_y, sidebar_w, body_h);
        frame.rect_clipped(sidebar, preview.sidebar_bg, island_radius, clip);

        // Mini sidebar list items.
        let sb_pad = metrics.scale(2.5);
        let sb_line_h = metrics.scale(2.4).max(1.5);
        let sb_step = ((sidebar.h - sb_pad * 2.0) / 4.0).max(sb_line_h + 1.5);
        let sb_inner_w = (sidebar.w - sb_pad * 2.0).max(0.0);
        let sb_widths = [0.68, 0.82, 0.55, 0.72];
        for (i, ratio) in sb_widths.iter().enumerate() {
            let ly = sidebar.y + sb_pad + i as f32 * sb_step;
            if ly + sb_line_h > sidebar.bottom() - 1.0 {
                break;
            }
            if i == 1 {
                let sel_bar = Rect::new(
                    sidebar.x + 1.5,
                    (ly - 1.5).max(sidebar.y + 1.0),
                    (sidebar.w - 3.0).max(0.0),
                    sb_line_h + 3.0,
                );
                frame.rect_clipped(sel_bar, preview.selected, metrics.scale(1.5), clip);
            }
            let bar = Rect::new(
                sidebar.x + sb_pad,
                ly,
                (sb_inner_w * *ratio).max(2.0),
                sb_line_h,
            );
            let bar_color = if i == 1 {
                preview.accent
            } else {
                preview.text_dim.alpha(0.65)
            };
            frame.rect_clipped(bar, bar_color, sb_line_h * 0.5, clip);
        }

        // Mini editor island with two Wisp blocks (primary + alt block) and syntax bars.
        let editor_x = sidebar.right() + island_gap;
        let editor_w = (rect.right() - pad - editor_x).max(0.0);
        let editor = Rect::new(editor_x, body_y, editor_w, body_h);
        frame.rect_clipped(editor, preview.editor_bg, island_radius, clip);

        let split_y = editor.y + (editor.h * 0.58).round();
        let alt_block = Rect::new(
            editor.x,
            split_y,
            editor.w,
            (editor.bottom() - split_y).max(0.0),
        );
        frame.rect_clipped(alt_block, preview.block_alt_bg, island_radius, clip);
        frame.rect_clipped(
            Rect::new(editor.x, split_y, editor.w, 1.0),
            preview.block_separator,
            0.0,
            clip,
        );

        let ed_pad = metrics.scale(3.0);
        let gutter_w = metrics.scale(4.5);
        let code_x = editor.x + ed_pad + gutter_w;
        let code_w = (editor.right() - ed_pad - code_x).max(0.0);
        let line_h = metrics.scale(2.4).max(1.5);
        let line_step = ((editor.h - ed_pad * 2.0) / 5.0).max(line_h + 2.0);
        let token_gap = metrics.scale(2.0);

        let syntax_rows: [&[(f32, Color)]; 5] = [
            &[(0.22, preview.syntax[1]), (0.34, preview.syntax[6])],
            &[
                (0.16, preview.syntax[2]),
                (0.32, preview.syntax[3]),
                (0.16, preview.syntax[4]),
            ],
            &[(0.28, preview.syntax[8]), (0.26, preview.syntax[3])],
            &[(0.24, preview.syntax[1]), (0.36, preview.syntax[6])],
            &[(0.48, preview.syntax[5])],
        ];

        for (row_idx, tokens) in syntax_rows.iter().enumerate() {
            let ly = editor.y + ed_pad + row_idx as f32 * line_step;
            if ly + line_h > editor.bottom() - 1.5 {
                break;
            }
            // Active selection highlight on row 3 (first line of second block).
            if row_idx == 3 {
                let sel = Rect::new(
                    code_x - 1.0,
                    ly - 1.0,
                    (code_w * 0.72).max(4.0),
                    line_h + 2.0,
                );
                frame.rect_clipped(sel, preview.selection, metrics.scale(1.5), clip);
            }
            // Mini line-number dot.
            let num_dot = Rect::new(
                editor.x + ed_pad,
                ly + line_h * 0.15,
                (gutter_w - metrics.scale(2.0)).max(1.5),
                line_h * 0.7,
            );
            frame.rect_clipped(num_dot, preview.gutter_text.alpha(0.7), 0.75, clip);

            // Mini syntax-colored code tokens.
            let mut tx = code_x;
            for &(ratio, color) in *tokens {
                let tw = (code_w * ratio).max(2.0);
                if tx + tw > editor.right() - ed_pad {
                    break;
                }
                frame.rect_clipped(Rect::new(tx, ly, tw, line_h), color, line_h * 0.5, clip);
                tx += tw + token_gap;
            }
        }
    }

    if selected {
        draw_outline(frame, rect, chrome.accent, radius, clip);
        draw_outline(
            frame,
            rect.inset(-metrics.scale(0.8), -metrics.scale(0.8)),
            chrome.accent,
            radius + metrics.scale(0.8),
            clip,
        );
    } else if is_hovered {
        draw_outline(frame, rect, chrome.text_dim, radius, clip);
    } else {
        draw_outline(frame, rect, chrome.border, radius, clip);
    }
    if focused {
        focus_outline(
            frame,
            rect.inset(metrics.scale(1.5), metrics.scale(1.5)),
            metrics,
            chrome,
            clip,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_app_icon_row(
    frame: &mut Painter<'_, '_>,
    row: Rect,
    metrics: SettingsMetrics,
    state: &ShellState,
    palette: &Palette,
    clip: Rect,
    hits: &mut Vec<crate::HitRegion>,
) {
    let inset = metrics.scale(SETTING_INSET);
    let title_y = row.y + metrics.scale(12.0);
    let title_h = metrics.scale(18.0);
    let title_rect = Rect::new(
        row.x + inset,
        title_y,
        (row.w - inset * 2.0).max(0.0),
        title_h,
    );
    frame.text(
        FontKind::Ui,
        metrics.shell.ui_font_size,
        title_rect.x,
        centered_baseline(frame, FontKind::Ui, metrics.shell.ui_font_size, title_rect),
        "应用图标",
        palette.text,
        clip,
    );
    let desc_rect = Rect::new(
        title_rect.x,
        title_rect.bottom() + metrics.scale(2.0),
        title_rect.w,
        metrics.scale(14.0),
    );
    frame.text(
        FontKind::Ui,
        metrics.small_font(),
        desc_rect.x,
        centered_baseline(frame, FontKind::Ui, metrics.small_font(), desc_rect),
        "点击切换 Dock 与任务切换器中的应用图标",
        palette.text_dim,
        clip,
    );

    let cols = 3usize;
    let styles = crate::AppIconStyle::ALL;
    let grid_top = desc_rect.bottom() + metrics.scale(10.0);
    let grid_w = (row.w - inset * 2.0).max(0.0);
    let col_gap = metrics.scale(12.0);
    let row_gap = metrics.scale(10.0);
    let tile_w = ((grid_w - col_gap * (cols as f32 - 1.0)) / cols as f32).max(56.0);
    let icon_size = metrics.scale(48.0).round().clamp(36.0, 56.0);
    let label_h = metrics.scale(18.0);
    let tile_h = icon_size + metrics.scale(8.0) + label_h;
    let label_font = metrics.small_font();
    let active_style = state.settings.window_options.app_icon;

    for (idx, style) in styles.into_iter().enumerate() {
        let col = idx % cols;
        let grid_row = idx / cols;
        let tile_x = row.x + inset + col as f32 * (tile_w + col_gap);
        let tile_y = grid_top + grid_row as f32 * (tile_h + row_gap);
        let tile = Rect::new(tile_x, tile_y, tile_w, tile_h);

        let selected = active_style == style;
        let focused =
            state.settings.keyboard && state.settings.focused == SettingsFocus::AppIcon(style);
        let is_hov = hovered(state, tile.intersect(clip));

        let img_rect = Rect::new(
            (tile.x + (tile.w - icon_size) * 0.5).round(),
            tile.y + metrics.scale(2.0),
            icon_size,
            icon_size,
        );

        // Selection / hover outer halo frame tightly hugging the squircle icon.
        if selected || focused || is_hov {
            let pad = metrics.scale(3.0);
            let ring = Rect::new(
                img_rect.x - pad,
                img_rect.y - pad,
                img_rect.w + pad * 2.0,
                img_rect.h + pad * 2.0,
            );
            let ring_radius = (icon_size * 0.28).round();
            if is_hov && !selected {
                frame.rect_clipped(ring, palette.hover, ring_radius, clip);
            }
            if selected || focused {
                draw_outline(frame, ring, palette.accent, ring_radius, clip);
                let outer = Rect::new(ring.x - 1.0, ring.y - 1.0, ring.w + 2.0, ring.h + 2.0);
                draw_outline(
                    frame,
                    outer,
                    palette.accent.alpha(0.55),
                    ring_radius + 1.0,
                    clip,
                );
            }
        }

        let preview = crate::app_icon::cached_preview_rgba(style, 96);
        frame.pixels_scaled(img_rect, 96, 96, &preview, clip);

        let label = style.label();
        let label_w = frame.measure(FontKind::Ui, label_font, label);
        let label_rect = Rect::new(
            tile.x,
            img_rect.bottom() + metrics.scale(5.0),
            tile.w,
            label_h,
        );
        let base = centered_baseline(frame, FontKind::Ui, label_font, label_rect);
        frame.text(
            FontKind::Ui,
            label_font,
            (tile.x + (tile.w - label_w) * 0.5).max(tile.x),
            base,
            label,
            if selected {
                palette.text
            } else {
                palette.text_muted
            },
            tile.intersect(clip),
        );
        push_clipped_hit(hits, tile, clip, HitTarget::SetAppIcon(style));
    }
}

fn draw_toggle(
    frame: &mut Painter<'_, '_>,
    control: Rect,
    metrics: SettingsMetrics,
    selected: bool,
    focused: bool,
    action: HitTarget,
    palette: &Palette,
    clip: Rect,
    hits: &mut Vec<crate::HitRegion>,
) {
    let toggle_width = metrics.scale(38.0);
    let toggle_height = metrics.grow(22.0);
    let toggle = Rect::new(
        control.right() - toggle_width,
        control.y + (control.h - toggle_height) / 2.0,
        toggle_width,
        toggle_height,
    );
    let track = if selected {
        palette.accent_fill
    } else {
        palette.switch_off
    };
    frame.rect_clipped(toggle, track, toggle.h / 2.0, clip);
    let knob_size = (toggle.h - metrics.scale(6.0)).max(metrics.scale(10.0));
    let knob = Rect::new(
        if selected {
            toggle.right() - metrics.scale(3.0) - knob_size
        } else {
            toggle.x + metrics.scale(3.0)
        },
        toggle.y + (toggle.h - knob_size) / 2.0,
        knob_size,
        knob_size,
    );
    frame.rect_clipped(knob, palette.switch_knob, knob_size / 2.0, clip);
    if focused {
        focus_outline(
            frame,
            toggle.inset(-metrics.scale(1.0), -metrics.scale(1.0)),
            metrics,
            palette,
            clip,
        );
    }
    push_clipped_hit(hits, toggle, clip, action);
}

fn draw_font_size_control(
    frame: &mut Painter<'_, '_>,
    control: Rect,
    metrics: SettingsMetrics,
    editor: bool,
    state: &ShellState,
    palette: &Palette,
    clip: Rect,
    hits: &mut Vec<crate::HitRegion>,
) {
    let (value, maximum) = if editor {
        (state.settings.options.clamped_font_size(), 32)
    } else {
        (state.settings.ui_font_size.clamp(10, 24), 24)
    };
    frame.rect_clipped(control, palette.editor_bg, metrics.radius(), clip);
    draw_outline(frame, control, palette.border, metrics.radius(), clip);
    let button = control.h;
    let minus = Rect::new(control.x, control.y, button, button);
    let plus = Rect::new(control.right() - button, control.y, button, button);
    for (rect, enabled, focused) in [
        (
            minus,
            value > 10,
            state.settings.keyboard
                && state.settings.focused
                    == if editor {
                        SettingsFocus::EditorFontSizeDecrease
                    } else {
                        SettingsFocus::UiFontSizeDecrease
                    },
        ),
        (
            plus,
            value < maximum,
            state.settings.keyboard
                && state.settings.focused
                    == if editor {
                        SettingsFocus::EditorFontSizeIncrease
                    } else {
                        SettingsFocus::UiFontSizeIncrease
                    },
        ),
    ] {
        if enabled && hovered(state, rect) {
            frame.rect_clipped(
                rect.inset(metrics.scale(2.0), metrics.scale(2.0)),
                palette.hover,
                metrics.scale(4.0),
                clip,
            );
        }
        if focused {
            focus_outline(
                frame,
                rect.inset(metrics.scale(1.0), metrics.scale(1.0)),
                metrics,
                palette,
                clip,
            );
        }
    }
    let cy = control.y + control.h / 2.0;
    frame.stroke(
        &[Stroke::Line(
            minus.x + metrics.scale(9.0),
            cy,
            minus.right() - metrics.scale(9.0),
            cy,
        )],
        metrics.scale(1.25),
        if value > 10 {
            palette.text
        } else {
            palette.text_dim
        },
        clip,
    );
    icons::plus(
        frame,
        center(plus),
        metrics.scale(10.0),
        if value < maximum {
            palette.text
        } else {
            palette.text_dim
        },
        clip,
    );
    draw_centered(
        frame,
        Rect::new(
            minus.right(),
            control.y,
            (plus.x - minus.right()).max(0.0),
            control.h,
        ),
        &value.to_string(),
        metrics,
        palette.text,
        clip,
    );
    if value > 10 {
        push_clipped_hit(
            hits,
            minus,
            clip,
            if editor {
                HitTarget::SetEditorFontSize(value - 1)
            } else {
                HitTarget::SetUiFontSize(value - 1)
            },
        );
    }
    if value < maximum {
        push_clipped_hit(
            hits,
            plus,
            clip,
            if editor {
                HitTarget::SetEditorFontSize(value + 1)
            } else {
                HitTarget::SetUiFontSize(value + 1)
            },
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_line_height_control(
    frame: &mut Painter<'_, '_>,
    control: Rect,
    metrics: SettingsMetrics,
    state: &ShellState,
    palette: &Palette,
    clip: Rect,
    hits: &mut Vec<crate::HitRegion>,
) {
    let value = state.settings.options.clamped_line_height_percent();
    let minimum = crate::layout::MIN_LINE_HEIGHT_PERCENT;
    let maximum = crate::layout::MAX_LINE_HEIGHT_PERCENT;
    let step = crate::layout::LINE_HEIGHT_PERCENT_STEP;
    frame.rect_clipped(control, palette.editor_bg, metrics.radius(), clip);
    draw_outline(frame, control, palette.border, metrics.radius(), clip);
    let button = control.h;
    let minus = Rect::new(control.x, control.y, button, button);
    let plus = Rect::new(control.right() - button, control.y, button, button);
    for (rect, enabled, focused) in [
        (
            minus,
            value > minimum,
            state.settings.keyboard
                && state.settings.focused == SettingsFocus::EditorLineHeightDecrease,
        ),
        (
            plus,
            value < maximum,
            state.settings.keyboard
                && state.settings.focused == SettingsFocus::EditorLineHeightIncrease,
        ),
    ] {
        if enabled && hovered(state, rect) {
            frame.rect_clipped(
                rect.inset(metrics.scale(2.0), metrics.scale(2.0)),
                palette.hover,
                metrics.scale(4.0),
                clip,
            );
        }
        if focused {
            focus_outline(
                frame,
                rect.inset(metrics.scale(1.0), metrics.scale(1.0)),
                metrics,
                palette,
                clip,
            );
        }
    }
    let cy = control.y + control.h / 2.0;
    frame.stroke(
        &[Stroke::Line(
            minus.x + metrics.scale(9.0),
            cy,
            minus.right() - metrics.scale(9.0),
            cy,
        )],
        metrics.scale(1.25),
        if value > minimum {
            palette.text
        } else {
            palette.text_dim
        },
        clip,
    );
    icons::plus(
        frame,
        center(plus),
        metrics.scale(10.0),
        if value < maximum {
            palette.text
        } else {
            palette.text_dim
        },
        clip,
    );
    let label = format!("{:.1}x", value as f32 / 100.0);
    draw_centered(
        frame,
        Rect::new(
            minus.right(),
            control.y,
            (plus.x - minus.right()).max(0.0),
            control.h,
        ),
        &label,
        metrics,
        palette.text,
        clip,
    );
    if value > minimum {
        push_clipped_hit(
            hits,
            minus,
            clip,
            HitTarget::SetEditorLineHeight(value.saturating_sub(step).max(minimum)),
        );
    }
    if value < maximum {
        push_clipped_hit(
            hits,
            plus,
            clip,
            HitTarget::SetEditorLineHeight((value + step).min(maximum)),
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_font_control(
    frame: &mut Painter<'_, '_>,
    control: Rect,
    metrics: SettingsMetrics,
    choice: SettingsChoice,
    state: &ShellState,
    palette: &Palette,
    clip: Rect,
    hits: &mut Vec<crate::HitRegion>,
) {
    if hovered(state, control) || state.settings.choice == Some(choice) {
        frame.rect_clipped(control, palette.hover, metrics.radius(), clip);
    } else {
        frame.rect_clipped(control, palette.editor_bg, metrics.radius(), clip);
    }
    draw_outline(frame, control, palette.border, metrics.radius(), clip);
    let focused = match choice {
        SettingsChoice::EditorFont => SettingsFocus::EditorFont,
        SettingsChoice::UiFont => SettingsFocus::UiFont,
        SettingsChoice::Indent => return,
    };
    if state.settings.keyboard && state.settings.focused == focused {
        focus_outline(frame, control, metrics, palette, clip);
    }
    let family = match choice {
        SettingsChoice::EditorFont => state.settings.editor_font_family.as_str(),
        SettingsChoice::UiFont => state.settings.ui_font_family.as_str(),
        SettingsChoice::Indent => "",
    };
    let label = if family.trim().is_empty() {
        if choice == SettingsChoice::EditorFont {
            "默认等宽字体"
        } else {
            "默认界面字体"
        }
    } else {
        family
    };
    let unavailable = !family.trim().is_empty()
        && font_catalog()
            .is_some_and(|catalog| !catalog.iter().any(|installed| installed.name == family));
    let unavailable_label = "不可用";
    let unavailable_width = if unavailable {
        frame.measure(FontKind::Ui, metrics.small_font(), unavailable_label) + metrics.scale(10.0)
    } else {
        0.0
    };
    let kind = if choice == SettingsChoice::EditorFont {
        FontKind::Mono
    } else {
        FontKind::Ui
    };
    draw_elided(
        frame,
        kind,
        metrics.small_font(),
        control.x + metrics.scale(9.0),
        centered_baseline(frame, kind, metrics.small_font(), control),
        label,
        (control.w - metrics.scale(31.0) - unavailable_width).max(0.0),
        palette.text,
        clip,
    );
    if unavailable {
        draw_centered(
            frame,
            Rect::new(
                control.right() - metrics.scale(24.0) - unavailable_width,
                control.y,
                unavailable_width,
                control.h,
            ),
            unavailable_label,
            metrics,
            palette.text_dim,
            clip,
        );
    }
    icons::chevron(
        frame,
        (
            control.right() - metrics.scale(13.0),
            control.y + control.h / 2.0,
        ),
        metrics.scale(6.0),
        Direction::Down,
        palette.text_muted,
        clip,
    );
    push_clipped_hit(hits, control, clip, HitTarget::ToggleSettingsChoice(choice));
}

fn draw_indent_control(
    frame: &mut Painter<'_, '_>,
    control: Rect,
    metrics: SettingsMetrics,
    state: &ShellState,
    palette: &Palette,
    clip: Rect,
    hits: &mut Vec<crate::HitRegion>,
) {
    if hovered(state, control) || state.settings.choice == Some(SettingsChoice::Indent) {
        frame.rect_clipped(control, palette.hover, metrics.radius(), clip);
    } else {
        frame.rect_clipped(control, palette.editor_bg, metrics.radius(), clip);
    }
    draw_outline(frame, control, palette.border, metrics.radius(), clip);
    if state.settings.keyboard && state.settings.focused == SettingsFocus::Indent {
        focus_outline(frame, control, metrics, palette, clip);
    }
    let label = indent_label(state.settings.options.indent);
    draw_elided(
        frame,
        FontKind::Ui,
        metrics.small_font(),
        control.x + metrics.scale(9.0),
        centered_baseline(frame, FontKind::Ui, metrics.small_font(), control),
        &label,
        (control.w - metrics.scale(27.0)).max(0.0),
        palette.text,
        clip,
    );
    icons::chevron(
        frame,
        (
            control.right() - metrics.scale(12.0),
            control.y + control.h / 2.0,
        ),
        metrics.scale(6.0),
        Direction::Down,
        palette.text_muted,
        clip,
    );
    push_clipped_hit(
        hits,
        control,
        clip,
        HitTarget::ToggleSettingsChoice(SettingsChoice::Indent),
    );
}

fn draw_indent_choices(
    frame: &mut Painter<'_, '_>,
    layout: &SettingsLayout,
    anchor: Rect,
    state: &ShellState,
    palette: &Palette,
    hits: &mut Vec<crate::HitRegion>,
) {
    let metrics = layout.metrics;
    let choices = [
        IndentStyle::Tabs,
        IndentStyle::Spaces(2),
        IndentStyle::Spaces(4),
        IndentStyle::Spaces(8),
    ];
    let row_height = metrics.grow(30.0);
    let height = choices.len() as f32 * row_height + metrics.scale(8.0);
    let below = anchor.bottom() + metrics.scale(4.0);
    let y = if below + height <= layout.card.bottom() - metrics.scale(6.0) {
        below
    } else {
        (anchor.y - height - metrics.scale(4.0)).max(layout.card.y + metrics.scale(6.0))
    };
    let width = metrics
        .scale(128.0)
        .min((layout.card.w - metrics.scale(12.0)).max(0.0));
    let popup = Rect::new(
        (anchor.right() - width).clamp(
            layout.card.x + metrics.scale(6.0),
            layout.card.right() - metrics.scale(6.0) - width,
        ),
        y,
        width,
        height,
    );
    frame.rect_clipped(popup, palette.editor_bg, metrics.radius(), layout.card);
    draw_outline(frame, popup, palette.border, metrics.radius(), layout.card);
    for (index, value) in choices.into_iter().enumerate() {
        let row = Rect::new(
            popup.x + metrics.scale(4.0),
            popup.y + metrics.scale(4.0) + index as f32 * row_height,
            popup.w - metrics.scale(8.0),
            row_height,
        );
        if (state.settings.keyboard && state.settings.focused == SettingsFocus::IndentChoice(value))
            || state.settings.options.indent == value
        {
            frame.rect_clipped(row, palette.selected_inactive, metrics.radius(), popup);
        } else if hovered(state, row) {
            frame.rect_clipped(row, palette.hover, metrics.radius(), popup);
        }
        frame.text(
            FontKind::Ui,
            metrics.small_font(),
            row.x + metrics.scale(9.0),
            centered_baseline(frame, FontKind::Ui, metrics.small_font(), row),
            &indent_label(value),
            palette.text,
            popup,
        );
        hits.push((row, HitTarget::SetIndent(value)));
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_font_choices(
    frame: &mut Painter<'_, '_>,
    layout: &SettingsLayout,
    anchor: Rect,
    choice: SettingsChoice,
    state: &ShellState,
    palette: &Palette,
    output: &mut DrawOutput,
) {
    let metrics = layout.metrics;
    let pad = metrics.scale(6.0);
    let gap = metrics.scale(4.0);
    let search_height = metrics.grow(30.0);
    let row_height = metrics.grow(30.0);
    let width = metrics
        .scale(360.0)
        .min((layout.card.w - pad * 2.0).max(0.0));
    let desired_height = pad * 2.0 + search_height + gap + row_height * 8.0;
    let height = desired_height.min((layout.card.h - pad * 2.0).max(search_height));
    let min_x = layout.card.x + pad;
    let max_x = layout.card.right() - pad - width;
    let x = (anchor.right() - width).clamp(min_x, max_x.max(min_x));
    let below = anchor.bottom() + gap;
    let min_y = layout.card.y + pad;
    let max_y = layout.card.bottom() - pad - height;
    let y = if below <= max_y {
        below
    } else {
        (anchor.y - gap - height).clamp(min_y, max_y.max(min_y))
    };
    let popup = Rect::new(x, y, width, height);
    frame.shadow(
        popup,
        metrics.radius(),
        metrics.scale(10.0),
        metrics.scale(2.0),
        palette.shadow,
    );
    frame.rect_clipped(popup, palette.editor_bg, metrics.radius(), layout.card);
    draw_outline(frame, popup, palette.border, metrics.radius(), layout.card);
    output.hits.push((popup, HitTarget::FocusSettingsSearch));

    let search = Rect::new(
        popup.x + pad,
        popup.y + pad,
        (popup.w - pad * 2.0).max(0.0),
        search_height,
    );
    draw_font_picker_search(frame, search, metrics, state, palette, popup, output);

    let list = Rect::new(
        popup.x + pad,
        search.bottom() + gap,
        (popup.w - pad * 2.0).max(0.0),
        (popup.bottom() - pad - search.bottom() - gap).max(0.0),
    );
    let visible_rows = font_picker_visible_rows(layout.card.h, state.settings.ui_font_size);
    let values = &state.settings.font_picker.items;
    let maximum = values.len().saturating_sub(visible_rows);
    let start = state.settings.font_picker.scroll_row.min(maximum);
    let current = match choice {
        SettingsChoice::EditorFont => state.settings.editor_font_family.as_str(),
        SettingsChoice::UiFont => state.settings.ui_font_family.as_str(),
        SettingsChoice::Indent => "",
    };
    let effective_current = if current.trim().is_empty() {
        Some("")
    } else {
        font_catalog().and_then(|catalog| {
            catalog
                .iter()
                .find(|family| family.name == current)
                .map(|family| family.name)
                .or(Some(""))
        })
    };

    if values.is_empty() {
        let message = if font_catalog().is_none() {
            "正在加载系统字体…"
        } else {
            "没有匹配的字体"
        };
        draw_centered(frame, list, message, metrics, palette.text_dim, popup);
    } else {
        for (visible_index, item) in values.iter().skip(start).take(visible_rows).enumerate() {
            let row = Rect::new(
                list.x,
                list.y + visible_index as f32 * row_height,
                list.w,
                row_height
                    .min((list.bottom() - list.y - visible_index as f32 * row_height).max(0.0)),
            );
            if row.h <= 0.0 {
                continue;
            }
            let selected = Some(item.name) == state.settings.font_picker.selected_name;
            if selected {
                frame.rect_clipped(row, palette.selected_inactive, metrics.radius(), list);
            } else if hovered(state, row) {
                frame.rect_clipped(row, palette.hover, metrics.radius(), list);
            }
            let label = if item.is_default {
                if choice == SettingsChoice::EditorFont {
                    "默认等宽字体"
                } else {
                    "默认界面字体"
                }
            } else {
                item.name
            };
            let active = effective_current == Some(item.name);
            let badge = if !item.is_default && item.monospace {
                "等宽"
            } else {
                ""
            };
            let badge_width = if badge.is_empty() {
                0.0
            } else {
                frame.measure(FontKind::Ui, metrics.small_font(), badge) + metrics.scale(14.0)
            };
            let active_width = if active { metrics.scale(16.0) } else { 0.0 };
            draw_elided(
                frame,
                FontKind::Ui,
                metrics.small_font(),
                row.x + metrics.scale(9.0),
                centered_baseline(frame, FontKind::Ui, metrics.small_font(), row),
                label,
                (row.w - metrics.scale(18.0) - badge_width - active_width).max(0.0),
                if active { palette.accent } else { palette.text },
                list,
            );
            if !badge.is_empty() {
                let badge_rect = Rect::new(
                    row.right() - metrics.scale(8.0) - active_width - badge_width,
                    row.y,
                    badge_width,
                    row.h,
                );
                draw_centered(frame, badge_rect, badge, metrics, palette.text_dim, list);
            }
            if active {
                draw_centered(
                    frame,
                    Rect::new(
                        row.right() - metrics.scale(22.0),
                        row.y,
                        metrics.scale(16.0),
                        row.h,
                    ),
                    "•",
                    metrics,
                    palette.accent,
                    list,
                );
            }
            output.hits.push((
                row,
                if choice == SettingsChoice::EditorFont {
                    HitTarget::SetEditorFontFamily(item.name)
                } else {
                    HitTarget::SetUiFontFamily(item.name)
                },
            ));
        }
        if font_catalog().is_none() {
            let loading_index = values.len().saturating_sub(start).min(visible_rows);
            if loading_index < visible_rows {
                let loading = Rect::new(
                    list.x,
                    list.y + loading_index as f32 * row_height,
                    list.w,
                    row_height
                        .min((list.bottom() - list.y - loading_index as f32 * row_height).max(0.0)),
                );
                draw_centered(
                    frame,
                    loading,
                    "正在加载系统字体…",
                    metrics,
                    palette.text_dim,
                    list,
                );
            }
        }
        if maximum > 0 {
            draw_scrollbar(
                frame,
                list,
                start as f32 * row_height,
                maximum as f32 * row_height,
                values.len() as f32 * row_height,
                metrics,
                palette,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_font_picker_search(
    frame: &mut Painter<'_, '_>,
    search: Rect,
    metrics: SettingsMetrics,
    state: &ShellState,
    palette: &Palette,
    clip: Rect,
    output: &mut DrawOutput,
) {
    frame.rect_clipped(
        search.inset(-metrics.scale(1.0), -metrics.scale(1.0)),
        palette.accent,
        metrics.radius() + metrics.scale(1.0),
        clip,
    );
    frame.rect_clipped(search, palette.editor_bg, metrics.radius(), clip);
    icons::search(
        frame,
        (search.x + metrics.scale(13.0), search.y + search.h / 2.0),
        palette.text_dim,
        search,
    );
    let query = &state.settings.font_picker.query;
    let has_query = !query.is_empty();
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
    let query_width = frame.measure(FontKind::Ui, metrics.small_font(), query);
    let preedit_width = state.preedit.as_ref().map_or(0.0, |preedit| {
        frame.measure(
            FontKind::Ui,
            metrics.small_font(),
            &preedit.text.replace(['\n', '\r'], " "),
        )
    });
    let caret_width = metrics.scale(SEARCH_CARET_WIDTH);
    let available = (text_clip.w - caret_width - metrics.scale(0.5)).max(0.0);
    let text_x = text_clip.x - (query_width + preedit_width - available).max(0.0);
    let baseline = centered_baseline(frame, FontKind::Ui, metrics.small_font(), search);
    if query.is_empty() && state.preedit.is_none() {
        frame.text(
            FontKind::Ui,
            metrics.small_font(),
            text_clip.x,
            baseline,
            "搜索系统字体",
            palette.text_dim,
            text_clip,
        );
    } else {
        if state.settings.font_picker.query_all_selected && has_query {
            frame.rect_clipped(
                Rect::new(
                    text_x,
                    search.y + metrics.scale(5.0),
                    query_width.max(metrics.scale(2.0)),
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
            query,
            palette.text,
            text_clip,
        );
    }
    let mut caret_x = text_x + query_width;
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
    } else if state.caret_visible && !state.settings.font_picker.query_all_selected {
        frame.rect_clipped(
            Rect::new(
                caret_x,
                search.y + metrics.scale(6.0),
                caret_width,
                search.h - metrics.scale(12.0),
            ),
            palette.caret,
            caret_width / 2.0,
            text_clip,
        );
    }
    output.caret_rect = Some(Rect::new(
        caret_x.clamp(
            text_clip.x,
            (text_clip.right() - caret_width).max(text_clip.x),
        ),
        search.y + metrics.scale(6.0),
        caret_width,
        search.h - metrics.scale(12.0),
    ));
    output.hits.push((search, HitTarget::FocusSettingsSearch));
    if has_query {
        if hovered(state, clear) {
            frame.rect_clipped(clear, palette.hover, metrics.radius(), search);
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

fn draw_shortcuts(
    frame: &mut Painter<'_, '_>,
    clip: Rect,
    mut y: f32,
    shortcuts: &[ShortcutView<'static>],
    query: &str,
    metrics: SettingsMetrics,
    palette: &Palette,
) -> f32 {
    let shown = shortcuts
        .iter()
        .filter(|shortcut| query.is_empty() || shortcut_matches(shortcut, query))
        .collect::<Vec<_>>();
    if shown.is_empty() {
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
            "没有可用的快捷键",
            metrics,
            palette.text_dim,
            clip,
        );
        return row.bottom();
    }

    let mut index = 0;
    while index < shown.len() {
        let category = shown[index].category;
        let end = shown[index..]
            .iter()
            .position(|shortcut| shortcut.category != category)
            .map_or(shown.len(), |offset| index + offset);
        let title = Rect::new(
            clip.x + metrics.scale(BODY_PAD + SETTING_INSET),
            y,
            (clip.w - metrics.scale(BODY_PAD * 2.0 + SETTING_INSET)).max(0.0),
            metrics.grow(SECTION_TITLE),
        );
        frame.text(
            FontKind::Ui,
            metrics.small_font(),
            title.x,
            centered_baseline(frame, FontKind::Ui, metrics.small_font(), title),
            category,
            palette.text_dim,
            clip,
        );
        let group = Rect::new(
            clip.x + metrics.scale(BODY_PAD),
            title.bottom(),
            (clip.w - metrics.scale(BODY_PAD * 2.0)).max(0.0),
            (end - index) as f32 * metrics.grow(SHORTCUT_ROW),
        );
        frame.rect_clipped(group, palette.group_bg, metrics.radius(), clip);
        for (row_index, shortcut) in shown[index..end].iter().enumerate() {
            let row = Rect::new(
                group.x,
                group.y + row_index as f32 * metrics.grow(SHORTCUT_ROW),
                group.w,
                metrics.grow(SHORTCUT_ROW),
            );
            if row_index > 0 {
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
            let key_width = (frame.measure(FontKind::Ui, metrics.small_font(), shortcut.keys)
                + metrics.scale(16.0))
            .min(row.w * 0.46)
            .max(metrics.scale(30.0));
            let key = Rect::new(
                row.right() - metrics.scale(9.0) - key_width,
                row.y + metrics.scale(8.0),
                key_width,
                row.h - metrics.scale(16.0),
            );
            frame.rect_clipped(key, palette.selected_inactive, metrics.scale(5.0), clip);
            draw_elided(
                frame,
                FontKind::Ui,
                metrics.small_font(),
                row.x + metrics.scale(SETTING_INSET),
                centered_baseline(frame, FontKind::Ui, metrics.small_font(), row),
                shortcut.label,
                (key.x - row.x - metrics.scale(SETTING_INSET + 7.0)).max(0.0),
                palette.text,
                clip,
            );
            draw_elided(
                frame,
                FontKind::Ui,
                metrics.small_font(),
                key.x + metrics.scale(8.0),
                centered_baseline(frame, FontKind::Ui, metrics.small_font(), key),
                shortcut.keys,
                (key.w - metrics.scale(16.0)).max(0.0),
                palette.text_muted,
                clip,
            );
        }
        y = group.bottom() + metrics.scale(SECTION_GAP);
        index = end;
    }
    y - metrics.scale(SECTION_GAP)
}

fn global_hotkey_matches(query: &str) -> bool {
    text_matches_settings_query(
        query,
        &[
            "全局",
            "热键",
            "呼出",
            "隐藏",
            "快捷键",
            "自定义",
            "global",
            "hotkey",
            "shortcut",
            "toggle",
        ],
    )
}

#[allow(clippy::too_many_arguments)]
fn draw_global_hotkey_section(
    frame: &mut Painter<'_, '_>,
    clip: Rect,
    y: f32,
    model: &dyn UiModel,
    state: &ShellState,
    metrics: SettingsMetrics,
    palette: &Palette,
    hits: &mut Vec<crate::HitRegion>,
) -> f32 {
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
        "全局热键",
        palette.text_dim,
        clip,
    );
    let group = Rect::new(
        clip.x + metrics.scale(BODY_PAD),
        title_row.bottom(),
        (clip.w - metrics.scale(BODY_PAD * 2.0)).max(0.0),
        metrics.grow(SETTING_ROW),
    );
    frame.rect_clipped(group, palette.group_bg, metrics.radius(), clip);

    let recording = state.settings.recording_hotkey;
    let display = model.global_hotkey_display();
    let key_label = if recording {
        "请按下组合键…"
    } else if display.trim().is_empty() {
        "未设置"
    } else {
        display
    };
    let status = model.global_hotkey_status();
    let description = if recording {
        "需包含 ⌘ / Ctrl / ⌥，按 ⌫ 清除，按 Esc 取消"
    } else {
        status.unwrap_or("在任意应用中一键呼出或隐藏窗口（点击右侧自定义）")
    };
    let desc_color = if recording || status.is_some() {
        palette.accent
    } else {
        palette.text_muted
    };

    let control_height = metrics.grow(28.0);
    let reset_width = metrics.scale(48.0);
    let gap = metrics.scale(6.0);
    let key_btn_width =
        (frame.measure(FontKind::Ui, metrics.small_font(), key_label) + metrics.scale(22.0)).clamp(
            metrics.scale(84.0),
            (group.w * 0.36).max(metrics.scale(84.0)),
        );
    let reset_rect = Rect::new(
        group.right() - metrics.scale(SETTING_INSET) - reset_width,
        group.y + (group.h - control_height) / 2.0,
        reset_width,
        control_height,
    );
    let key_rect = Rect::new(
        reset_rect.x - gap - key_btn_width,
        reset_rect.y,
        key_btn_width,
        control_height,
    );

    let label_x = group.x + metrics.scale(SETTING_INSET);
    let label_room = (key_rect.x - label_x - metrics.scale(14.0)).max(0.0);
    let label_pad = metrics.scale(5.0);
    let label_height = ((group.h - label_pad * 2.0) / 2.0).max(0.0);
    let top = Rect::new(label_x, group.y + label_pad, label_room, label_height);
    let bottom = Rect::new(label_x, top.bottom(), label_room, label_height);
    draw_elided(
        frame,
        FontKind::Ui,
        metrics.font(),
        top.x,
        centered_baseline(frame, FontKind::Ui, metrics.font(), top),
        "呼出 / 隐藏 Wisp",
        top.w,
        palette.text,
        clip,
    );
    draw_elided(
        frame,
        FontKind::Ui,
        metrics.small_font(),
        bottom.x,
        centered_baseline(frame, FontKind::Ui, metrics.small_font(), bottom),
        description,
        bottom.w,
        desc_color,
        clip,
    );

    let key_bg = if recording {
        palette.selected
    } else if hovered(state, key_rect) {
        palette.hover
    } else {
        palette.editor_bg
    };
    frame.rect_clipped(key_rect, key_bg, metrics.radius(), clip);
    draw_outline(
        frame,
        key_rect,
        if recording {
            palette.accent
        } else {
            palette.border
        },
        metrics.radius(),
        clip,
    );
    draw_centered(
        frame,
        key_rect,
        key_label,
        metrics,
        if recording {
            palette.accent
        } else {
            palette.text
        },
        clip,
    );
    push_clipped_hit(hits, key_rect, clip, HitTarget::StartRecordGlobalHotkey);

    let reset_bg = if hovered(state, reset_rect) {
        palette.hover
    } else {
        palette.editor_bg
    };
    frame.rect_clipped(reset_rect, reset_bg, metrics.radius(), clip);
    draw_outline(frame, reset_rect, palette.border, metrics.radius(), clip);
    draw_centered(frame, reset_rect, "重置", metrics, palette.text_muted, clip);
    push_clipped_hit(hits, reset_rect, clip, HitTarget::ResetGlobalHotkey);

    group.bottom()
}

fn shortcut_matches(shortcut: &ShortcutView<'_>, query: &str) -> bool {
    text_matches_settings_query(
        query,
        &[
            shortcut.category,
            shortcut.label,
            shortcut.keys,
            "快捷键",
            "shortcut",
        ],
    )
}

fn draw_scrollbar(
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

fn indent_label(indent: IndentStyle) -> String {
    match indent {
        IndentStyle::Tabs => "制表符".to_owned(),
        IndentStyle::Spaces(columns) => format!("空格：{}", columns.max(1)),
    }
}

fn focus_outline(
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

fn draw_centered(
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::filtered_font_choices;
    use crate::test_support::MockModel;
    use crate::UiRenderer;

    const SHORTCUT: ShortcutView<'static> = ShortcutView {
        category: "编辑",
        label: "查找笔记",
        keys: "⌘F",
    };

    #[test]
    fn shortcut_filter_uses_category_label_and_runtime_keys() {
        assert!(shortcut_matches(&SHORTCUT, "编辑"));
        assert!(shortcut_matches(&SHORTCUT, "查找"));
        assert!(shortcut_matches(&SHORTCUT, "⌘f"));
        assert!(!shortcut_matches(&SHORTCUT, "外观"));
    }

    #[test]
    fn narrow_settings_card_keeps_both_columns_usable() {
        let layout = settings_layout(Rect::new(0.0, 0.0, 400.0, 300.0), 14);
        assert_eq!(layout.card, Rect::new(32.0, 32.0, 336.0, 236.0));
        assert!(layout.nav.w >= NAV_MIN_WIDTH);
        assert!(layout.body.w >= 200.0);
        assert!(layout.body.h >= 180.0);
        assert!(layout.search.y >= 44.0);
    }

    #[test]
    fn maximum_ui_font_keeps_narrow_settings_scrollable_and_hittable() {
        let mut model = MockModel::mixed();
        model.typography.ui_font_size = 24;
        let mut renderer = UiRenderer::offscreen(400.0, 300.0, 1.0, ThemeMode::Dark)
            .expect("offscreen renderer must load the platform fonts");
        let mut state = ShellState::new(ThemeMode::Dark);
        assert!(state.apply_local(HitTarget::ToggleSettingsMenu));
        assert!(state.apply_local(HitTarget::SelectSettingsPage(SettingsPage::Appearance)));
        assert!(state.draw(&mut renderer, &model, ""));

        let layout = settings_layout(Rect::new(0.0, 0.0, 400.0, 300.0), 24);
        assert!(layout.nav.w > 0.0);
        assert!(layout.body.w > 0.0);
        assert!(layout.body.h > 0.0);
        assert!(state.settings.max_scroll_y > 0.0);
        state.pointer = Some((layout.body.x + 1.0, layout.body.y + 1.0));
        assert!(state.wheel(-10_000.0));
        assert!(state.settings.scroll_y > 0.0);
        assert!(state.draw(&mut renderer, &model, ""));
        assert!(
            state
                .hit_regions()
                .iter()
                .any(|(_, action)| *action
                    == HitTarget::SetAppIcon(crate::AppIconStyle::ObsidianMint))
        );
        let outside = state
            .hit_regions()
            .iter()
            .filter(|(rect, _)| {
                rect.x + 0.01 < layout.card.x
                    || rect.y + 0.01 < layout.card.y
                    || rect.right() > layout.card.right() + 0.01
                    || rect.bottom() > layout.card.bottom() + 0.01
            })
            .collect::<Vec<_>>();
        assert!(
            outside.is_empty(),
            "settings hits escaped card: {outside:?}"
        );
    }

    #[test]
    fn narrow_font_picker_keeps_arrow_selected_family_painted() {
        crate::load_font_catalog();
        let model = MockModel::mixed();
        let mut renderer = UiRenderer::offscreen(400.0, 300.0, 1.0, ThemeMode::Dark)
            .expect("offscreen renderer must load the platform fonts");
        let mut state = ShellState::new(ThemeMode::Dark);
        assert!(state.apply_local(HitTarget::ToggleSettingsMenu));
        assert!(state.apply_local(HitTarget::SelectSettingsPage(SettingsPage::Appearance)));
        assert!(state.draw(&mut renderer, &model, ""));
        assert!(state.apply_local(HitTarget::ToggleSettingsChoice(SettingsChoice::UiFont,)));

        let choices = filtered_font_choices(SettingsChoice::UiFont, "");
        let visible = font_picker_visible_rows(state.settings.last_card.h, 14);
        let steps = visible
            .saturating_add(1)
            .min(choices.len().saturating_sub(1));
        for _ in 0..steps {
            assert!(state.settings_choice_move(false));
        }
        if choices.len() > visible {
            assert!(state.settings.font_picker.scroll_row > 0);
        }
        let selected = state.settings.font_picker.selected_name;
        assert!(state.draw(&mut renderer, &model, ""));
        let selected = selected.expect("arrow navigation must select a font family");
        assert!(state
            .hit_regions()
            .iter()
            .any(|(_, action)| *action == HitTarget::SetUiFontFamily(selected)));
    }

    #[test]
    fn long_query_caret_is_painted_inside_its_ime_rectangle() {
        let model = MockModel::mixed();
        for theme in [ThemeMode::Light, ThemeMode::Dark] {
            for scale in [1.0, 2.0] {
                let mut renderer = UiRenderer::offscreen(640.0, 420.0, scale, theme)
                    .expect("offscreen renderer must load the platform fonts");
                let mut state = ShellState::new(theme);
                state.apply_local(HitTarget::ToggleSettingsMenu);
                state.apply_local(HitTarget::FocusSettingsSearch);
                state.settings_insert(&"很长的设置查询".repeat(20));
                assert!(state.draw(&mut renderer, &model, ""));
                let caret = state
                    .caret_rect()
                    .expect("settings search must own the IME caret");
                let visible = renderer.image().expect("offscreen frame must be available");
                let width = visible.width as usize;
                let visible_pixels = visible.argb.to_vec();
                state.caret_visible = false;
                assert!(state.draw(&mut renderer, &model, ""));
                let hidden = renderer.image().expect("second frame must be available");
                let x_start = (caret.x * scale).floor() as usize;
                let x_end = ((caret.right() * scale).ceil() as usize).min(width);
                let y_start = (caret.y * scale).floor() as usize;
                let y_end = ((caret.bottom() * scale).ceil() as usize).min(hidden.height as usize);
                assert!(
                    (y_start..y_end).any(|y| {
                        (x_start..x_end)
                            .any(|x| visible_pixels[y * width + x] != hidden.argb[y * width + x])
                    }),
                    "long query must retain a visible blinking caret at {scale}× in {theme:?}"
                );
            }
        }
    }
}
