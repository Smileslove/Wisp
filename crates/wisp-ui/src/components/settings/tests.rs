// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;
use crate::state::filtered_font_choices;
use crate::state::font_picker_visible_rows;
use crate::test_support::MockModel;
use crate::UiRenderer;
use crate::{ShortcutView, ThemeMode};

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
    assert!(state
        .hit_regions()
        .iter()
        .any(|(_, action)| *action == HitTarget::SetAppIcon(crate::AppIconStyle::ObsidianMint)));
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
