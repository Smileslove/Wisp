// SPDX-License-Identifier: GPL-3.0-or-later
//
// Layout and tab behavior are adapted from Winc at commit
// d92e169e1ad59ee0512ce444d9adfd29a1ac541d, principally
// crates/winc-app/src/view/workspace/{top_bar,sidebar,panel,search_dialog}.rs.
// Modifications: Winc's file editor/project search were replaced with Wisp's
// document/block model while retaining the segmented sidebar, badge/menu,
// capsule tabs, clipped result rows, status menus, and font-metric geometry.

//! Painting components for the Winc-derived Wisp workspace shell.

#![allow(clippy::too_many_arguments)]

pub(crate) mod color_picker;
pub(crate) mod color_swatch;
mod common;
mod editor;
pub(crate) mod markdown;
mod menus;
mod settings;
mod sidebar;
mod status;
mod tabs;
mod todo_block;
mod tools;
mod update_modal;

use editor::draw_blocks;
use menus::draw_overlays;
use settings::draw_settings;
use sidebar::draw_sidebar;
use status::draw_status;
use tabs::draw_top_bar;
use tools::draw_tools_workspace;
use update_modal::draw_update_modal;

pub(crate) use editor::{active_caret_content_rect, document_content_height};

use crate::backend::Painter;
use crate::layout::{Layout, RADIUS_ISLAND};
use crate::{HitRegion, Rect, ShellState, UiModel};

#[derive(Debug, Default)]
pub(crate) struct DrawOutput {
    pub(crate) hits: Vec<HitRegion>,
    pub(crate) max_scroll_y: f32,
    pub(crate) max_scroll_x: f32,
    pub(crate) max_sidebar_scroll_y: f32,
    pub(crate) max_tool_scroll_y: f32,
    pub(crate) max_tool_scroll_x: f32,
    pub(crate) diff_active_hunk_scroll_y: Option<f32>,
    pub(crate) diff_active_caret_x: Option<(f32, f32)>,
    pub(crate) diff_splitter_rect: Rect,
    pub(crate) diff_body_rect: Rect,
    pub(crate) diff_image_canvas_rect: Rect,
    pub(crate) diff_find_match_count: usize,
    pub(crate) diff_find_active_scroll_y: Option<f32>,
    pub(crate) max_update_scroll_y: f32,
    pub(crate) update_modal_open: bool,
    pub(crate) caret_rect: Option<Rect>,
    pub(crate) todo_input_char_edges: Vec<f32>,
    pub(crate) text_clip: Rect,
    pub(crate) active_caret_x: Option<f32>,
    pub(crate) active_caret_content_y: Option<(f32, f32)>,
    pub(crate) tab_slots: Vec<(Rect, usize)>,
    pub(crate) sidebar_slots: Vec<(Rect, usize)>,
    pub(crate) overlay_hit_start: usize,
    pub(crate) max_settings_scroll_y: f32,
    pub(crate) settings_card: Rect,
    pub(crate) settings_body: Rect,
    pub(crate) language_menu_card: Rect,
    pub(crate) language_menu_visible_rows: usize,
    /// Exact cross-line state has not reached every visible line yet.
    pub(crate) syntax_pending: bool,
}

pub(crate) fn draw_shell(
    frame: &mut Painter<'_, '_>,
    layout: &Layout,
    model: &dyn UiModel,
    state: &ShellState,
    save_status: &str,
) -> DrawOutput {
    let palette = state.theme.palette();
    let mut output = DrawOutput::default();

    frame.rect(layout.window, palette.frame_bg);
    if layout.sidebar_visible {
        frame.rounded(layout.sidebar, palette.sidebar_bg, RADIUS_ISLAND);
    }
    frame.rounded(layout.main_island(), palette.editor_bg, RADIUS_ISLAND);

    draw_sidebar(frame, layout, model, state, palette, &mut output);
    draw_top_bar(frame, layout, model, state, palette, &mut output);
    if state.sidebar_view == crate::SidebarView::Tools {
        draw_tools_workspace(frame, layout, model, state, palette, &mut output);
    } else {
        draw_blocks(frame, layout, model, state, palette, &mut output);
    }
    // Scrolled/current-line rectangles are clipped to a rectangular viewport.
    // Restore the two island silhouettes last, as Winc does for editor cards.
    if layout.sidebar_visible {
        frame.round_corners(layout.sidebar, RADIUS_ISLAND, palette.frame_bg);
    }
    frame.round_corners(layout.main_island(), RADIUS_ISLAND, palette.frame_bg);
    draw_status(
        frame,
        layout,
        model,
        state,
        save_status,
        palette,
        &mut output.hits,
    );
    output.overlay_hit_start = output.hits.len();
    draw_overlays(frame, layout, model, state, palette, &mut output);
    if state.settings.open {
        // Settings is modal: its controls are the only pointer targets in the
        // completed frame, and its search caret supersedes the editor's IME area.
        output.hits.clear();
        output.tab_slots.clear();
        output.sidebar_slots.clear();
        output.overlay_hit_start = 0;
        output.caret_rect = None;
        draw_settings(frame, layout.window, model, state, palette, &mut output);
    }
    if model.update_view().modal_open {
        output.hits.clear();
        output.tab_slots.clear();
        output.sidebar_slots.clear();
        output.overlay_hit_start = 0;
        output.caret_rect = None;
        draw_update_modal(frame, layout.window, model, state, palette, &mut output);
    }

    output
}

#[cfg(test)]
fn stored_line_count(content: &str) -> usize {
    content.split('\n').count().max(1)
}

#[cfg(test)]
mod tests {
    use wisp_syntax::{start_state, Language};

    use super::common::{center, push_clipped_hit};
    use super::editor::{
        block_height, byte_to_char_index, language_label, syntax_language, EditorMetrics,
        SYNTAX_STATE_BUDGET_PER_FRAME,
    };
    use super::menus::{language_choice_selected, language_hint_matches};
    use super::tabs::visible_tab_span;
    use super::*;
    use crate::backend::FontKind;
    use crate::cache::{
        LineVisual, LineVisualCache, LineVisualKey, TextSourceKey, TextSourceKind,
        LINE_OFFSET_CACHE_LIMIT, LINE_VISUAL_CACHE_BYTES,
    };
    use crate::layout::{hit, BLOCK_BOTTOM_PAD, BLOCK_TOP_PAD, LINE_HEIGHT};
    use crate::test_support::{MockBlock, MockDocument, MockModel, MockSearchResult, MockText};
    use crate::{
        EditorOptions, HitTarget, IndentStyle, SettingsPage, ThemeMode, TypographyOptions,
    };

    fn offscreen_output(
        scale: f32,
        model: &dyn UiModel,
        state: &ShellState,
    ) -> (Layout, DrawOutput) {
        offscreen_output_at(900.0, 600.0, scale, model, state)
    }

    fn offscreen_output_at(
        width: f32,
        height: f32,
        scale: f32,
        model: &dyn UiModel,
        state: &ShellState,
    ) -> (Layout, DrawOutput) {
        let mut renderer = crate::UiRenderer::offscreen(width, height, scale, state.theme)
            .expect("offscreen renderer must load the platform fonts");
        let (width, height) = renderer.logical_size();
        let layout = state.layout(width, height);
        let mut output = None;
        assert!(
            renderer.draw(|frame| output = Some(draw_shell(frame, &layout, model, state, "Saved")))
        );
        let Some(output) = output else {
            panic!("offscreen renderer must invoke the paint closure");
        };
        (layout, output)
    }

    #[test]
    fn stored_line_count_keeps_trailing_empty_line() {
        assert_eq!(stored_line_count(""), 1);
        assert_eq!(stored_line_count("one\n"), 2);
        assert_eq!(stored_line_count("one\ntwo\n"), 3);
    }

    #[test]
    fn byte_to_character_index_handles_unicode_and_bad_boundaries() {
        let text = "a界b";
        assert_eq!(byte_to_char_index(text, 1), 1);
        assert_eq!(byte_to_char_index(text, 2), 1);
        assert_eq!(byte_to_char_index(text, 4), 2);
        assert_eq!(byte_to_char_index(text, usize::MAX), 3);
    }

    #[test]
    fn clipped_hits_never_escape_viewport() {
        let clip = Rect::new(10.0, 10.0, 20.0, 20.0);
        let mut hits = Vec::new();
        push_clipped_hit(
            &mut hits,
            Rect::new(0.0, 0.0, 15.0, 15.0),
            clip,
            HitTarget::NewBlock,
        );
        assert_eq!(
            hits,
            vec![(Rect::new(10.0, 10.0, 5.0, 5.0), HitTarget::NewBlock)]
        );
    }

    #[test]
    fn block_height_counts_every_line() {
        assert_eq!(
            block_height(3, EditorMetrics::new(EditorOptions::default())),
            LINE_HEIGHT * 3.0
        );
        assert_eq!(BLOCK_TOP_PAD, 0.0);
        assert_eq!(BLOCK_BOTTOM_PAD, 0.0);
    }

    #[test]
    fn block_height_matches_lines_without_vertical_padding_and_empty_line_positions_win() {
        let mut model = MockModel::mixed();
        model.documents[0].blocks[1].text.clear();
        let state = ShellState::default();
        let (_, output) = offscreen_output(1.0, &model, &state);

        let block_rect = |index| {
            output
                .hits
                .iter()
                .find(|(_, target)| *target == HitTarget::SelectBlock(index))
                .map(|(rect, _)| *rect)
                .expect("visible block must expose its full hit region")
        };
        let first = block_rect(0);
        let second = block_rect(1);
        assert_eq!(first.bottom(), second.y);
        assert!(
            (second.h - LINE_HEIGHT).abs() < 1e-4,
            "single-line block height must equal one line height without vertical padding"
        );
        assert_eq!(
            hit(&output.hits, first.x + 2.0, first.y + 1.0),
            Some(HitTarget::EditorGutter {
                block_index: 0,
                line: 0,
            })
        );
        assert_eq!(
            hit(&output.hits, second.x + 2.0, first.bottom() + 1.0),
            Some(HitTarget::EditorGutter {
                block_index: 1,
                line: 0,
            })
        );

        let (empty_line, empty_target) = output
            .hits
            .iter()
            .find(|(_, target)| {
                *target
                    == HitTarget::EditorPosition {
                        block_index: 1,
                        line: 0,
                        column: 0,
                    }
            })
            .copied()
            .expect("empty block must retain one positionable editor line");
        assert_eq!(empty_line.y, second.y);
        assert_eq!(empty_line.bottom(), second.bottom());
        assert_eq!(
            hit(&output.hits, center(empty_line).0, center(empty_line).1),
            Some(empty_target)
        );
    }

    #[test]
    fn editor_column_reserves_the_document_widest_line_number() {
        let gutter_right = |layout: Layout, output: &DrawOutput, block_index: usize| {
            output
                .hits
                .iter()
                .find_map(|(rect, target)| match *target {
                    HitTarget::EditorGutter {
                        block_index: candidate,
                        ..
                    } if candidate == block_index && rect.x == layout.editor.x => {
                        Some(rect.right())
                    }
                    _ => None,
                })
                .expect("visible block line must expose a gutter hit")
        };

        let short = MockModel::mixed();
        let state = ShellState::default();
        let (short_layout, short_output) = offscreen_output(1.0, &short, &state);
        let short_text_left = gutter_right(short_layout, &short_output, 0);
        assert!((34.0..=36.0).contains(&(short_text_left - short_layout.editor.x)));

        let mut long = MockModel::mixed();
        long.documents[0].blocks[1].text = (0..1_001)
            .map(|line| format!("line {line}"))
            .collect::<Vec<_>>()
            .join("\n");
        long.documents[0].blocks[1].revision = 2;
        let (long_layout, long_output) = offscreen_output(1.0, &long, &state);
        let first_block_text_left = gutter_right(long_layout, &long_output, 0);
        let long_block_text_left = gutter_right(long_layout, &long_output, 1);
        assert_eq!(first_block_text_left, long_block_text_left);
        assert!(first_block_text_left > short_text_left + 12.0);

        let mut scrolled = ShellState::default();
        scrolled.scroll_y = 180.0;
        let (scrolled_layout, scrolled_output) = offscreen_output(1.0, &long, &scrolled);
        assert_eq!(
            gutter_right(scrolled_layout, &scrolled_output, 1),
            long_block_text_left
        );
    }

    #[test]
    fn editor_font_size_drives_rows_hits_caret_scroll_and_visual_cache() {
        let content = (0..80)
            .map(|line| format!("line {line} with wide glyphs 界"))
            .collect::<Vec<_>>()
            .join("\n");
        let mut model = MockModel::mixed();
        model.documents[0].blocks.truncate(1);
        model.documents[0].blocks[0].text.clone_from(&content);
        model.documents[0].blocks[0].revision = 2;
        model.editor_text = MockText(content);
        model.editor_revision = 2;
        model.selection = crate::SelectionView::cursor(crate::TextPosition::new(0, 1));
        model.options.font_size = 10;
        let state = ShellState::default();

        let (_, small) = offscreen_output(1.0, &model, &state);
        let small_hit = small
            .hits
            .iter()
            .find(|(_, target)| {
                *target
                    == HitTarget::EditorPosition {
                        block_index: 0,
                        line: 0,
                        column: 1,
                    }
            })
            .map(|(rect, _)| *rect)
            .expect("small editor must expose scalar hit regions");
        let small_caret = small.caret_rect.expect("small editor caret");

        model.options.font_size = 32;
        let (_, large) = offscreen_output(1.0, &model, &state);
        let large_hit = large
            .hits
            .iter()
            .find(|(_, target)| {
                *target
                    == HitTarget::EditorPosition {
                        block_index: 0,
                        line: 0,
                        column: 1,
                    }
            })
            .map(|(rect, _)| *rect)
            .expect("large editor must expose scalar hit regions");
        let large_caret = large.caret_rect.expect("large editor caret");

        assert!(large_hit.w > small_hit.w * 2.0);
        assert!(large_hit.h > small_hit.h * 2.0);
        assert!(large_caret.h > small_caret.h * 2.0);
        assert!(large.max_scroll_y > small.max_scroll_y * 2.0);
        let caches = state.render_caches.borrow();
        assert!(caches.visuals.entries.keys().any(|key| key.font_size == 10));
        assert!(caches.visuals.entries.keys().any(|key| key.font_size == 32));
    }

    #[test]
    fn editor_family_revision_rebuilds_line_widths_and_keeps_caret_hittable() {
        let model = MockModel::mixed();
        let state = ShellState::default();
        let mut renderer = crate::UiRenderer::offscreen(900.0, 600.0, 1.0, state.theme)
            .expect("offscreen renderer must load the platform fonts");
        let (width, height) = renderer.logical_size();
        let layout = Layout::new(width, height, true, 300.0);
        assert!(renderer.draw(|frame| {
            let _ = draw_shell(frame, &layout, &model, &state, "Saved");
        }));
        assert!(state
            .render_caches
            .borrow()
            .visuals
            .entries
            .keys()
            .any(|key| key.font_revision == 0));

        let catalog = crate::load_font_catalog();
        let family = catalog
            .iter()
            .find(|family| family.monospace)
            .or_else(|| catalog.first())
            .expect("the platform font catalog must not be empty")
            .name;
        assert!(renderer
            .sync_typography(TypographyOptions {
                editor_font_family: family,
                ..TypographyOptions::default()
            })
            .expect("font reload must retain a usable fallback"));
        let mut second = None;
        assert!(renderer.draw(|frame| {
            second = Some(draw_shell(frame, &layout, &model, &state, "Saved"));
        }));
        assert!(state
            .render_caches
            .borrow()
            .visuals
            .entries
            .keys()
            .any(|key| key.font_revision == 1));

        let second = second.expect("second frame output");
        let caret = second.caret_rect.expect("active editor caret");
        let caret_hit = second
            .hits
            .iter()
            .find(|(_, target)| {
                *target
                    == HitTarget::EditorPosition {
                        block_index: 0,
                        line: model.selection.end.line,
                        column: model.selection.end.column,
                    }
            })
            .map(|(rect, _)| *rect)
            .expect("caret column must retain a hit region");
        assert!(caret_hit.contains(caret.x, caret.y + caret.h / 2.0));
    }

    #[test]
    fn maximum_ui_font_expands_shell_text_rows_and_hit_targets() {
        let model = MockModel::mixed();
        let state = ShellState::default();
        let mut renderer = crate::UiRenderer::offscreen(520.0, 260.0, 1.0, state.theme)
            .expect("offscreen renderer must load the platform fonts");
        let layout = Layout::with_ui_font_size(520.0, 260.0, true, 300.0, 24);
        let mut output = None;
        assert!(renderer.draw(|frame| {
            output = Some(draw_shell(frame, &layout, &model, &state, "Saved"));
        }));
        let output = output.expect("maximum-size shell output");
        let sidebar_row = output
            .hits
            .iter()
            .find(|(rect, target)| {
                *target == HitTarget::SelectDocument(0)
                    && rect.y >= layout.tree.y
                    && rect.right() <= layout.tree.right()
            })
            .map(|(rect, _)| *rect)
            .expect("sidebar document row");
        assert_eq!(sidebar_row.h, layout.metrics.row_height);
        let new_document = output
            .hits
            .iter()
            .find(|(_, target)| *target == HitTarget::NewDocument)
            .map(|(rect, _)| *rect)
            .expect("new-document button");
        assert_eq!(new_document.h, layout.metrics.button_size);
        let settings = output
            .hits
            .iter()
            .find(|(_, target)| *target == HitTarget::ToggleSettingsMenu)
            .map(|(rect, _)| *rect)
            .expect("settings button");
        assert_eq!(settings.h, layout.metrics.small_button_size);
        assert!(output.hits.iter().all(|(rect, _)| {
            rect.w >= 0.0
                && rect.h >= 0.0
                && rect.x.is_finite()
                && rect.y.is_finite()
                && rect.right().is_finite()
                && rect.bottom().is_finite()
        }));
    }

    #[test]
    fn hiding_line_numbers_removes_gutter_width_and_gutter_hit() {
        let mut model = MockModel::mixed();
        let state = ShellState::default();
        model.options.show_line_numbers = true;
        let (layout, shown) = offscreen_output(1.0, &model, &state);
        let shown_gutter = shown
            .hits
            .iter()
            .find(|(rect, target)| {
                rect.x == layout.editor.x
                    && *target
                        == HitTarget::EditorGutter {
                            block_index: 0,
                            line: 0,
                        }
            })
            .map(|(rect, _)| *rect)
            .expect("visible line numbers must expose a gutter hit");

        model.options.show_line_numbers = false;
        let (_, hidden) = offscreen_output(1.0, &model, &state);
        assert!(!hidden.hits.iter().any(|(rect, target)| {
            rect.x == layout.editor.x
                && matches!(
                    target,
                    HitTarget::EditorGutter {
                        block_index: 0,
                        line: 0,
                    }
                )
        }));
        let y = shown_gutter.y + shown_gutter.h / 2.0;
        assert!(matches!(
            hit(&shown.hits, layout.editor.x + 1.0, y),
            Some(HitTarget::EditorGutter {
                block_index: 0,
                line: 0
            })
        ));
        assert_eq!(
            hit(&hidden.hits, layout.editor.x + 1.0, y),
            Some(HitTarget::SelectBlock(0))
        );
        let hidden_text = hidden
            .hits
            .iter()
            .filter_map(|(rect, target)| {
                matches!(
                    target,
                    HitTarget::EditorPosition {
                        block_index: 0,
                        line: 0,
                        ..
                    }
                )
                .then_some(rect.x)
            })
            .fold(f32::INFINITY, f32::min);
        assert!(hidden_text < shown_gutter.right());
    }

    #[test]
    fn settings_search_filters_across_pages_and_owns_the_ime_caret() {
        let model = MockModel::mixed();
        let mut state = ShellState::default();
        assert!(state.apply_local(HitTarget::ToggleSettingsMenu));
        assert!(state.apply_local(HitTarget::FocusSettingsSearch));
        assert!(state.settings_insert("字号"));
        state.set_preedit("界".to_owned(), Some((3, 3)));

        let (_, output) = offscreen_output(1.0, &model, &state);
        assert!(output
            .hits
            .iter()
            .any(|(_, action)| matches!(action, HitTarget::SetEditorFontSize(_))));
        assert!(!output
            .hits
            .iter()
            .any(|(_, action)| matches!(action, HitTarget::SetTheme(_))));
        let caret = output
            .caret_rect
            .expect("settings search must own IME position");
        assert!(output.settings_card.contains(caret.x, caret.y));

        assert!(state.apply_local(HitTarget::SelectSettingsPage(SettingsPage::Appearance)));
        assert!(state.settings_query().is_empty());
        let (_, appearance) = offscreen_output(1.0, &model, &state);
        assert!(appearance
            .hits
            .iter()
            .any(|(_, action)| *action == HitTarget::SetTheme(ThemeMode::Light)));
    }

    #[test]
    fn natural_tab_span_keeps_all_short_tabs_when_they_fit() {
        assert_eq!(visible_tab_span(&[80.0, 92.0, 80.0], 1, 280.0), (0, 3));
    }

    #[test]
    fn overflowing_tab_span_always_keeps_active_document() {
        let widths = [120.0, 120.0, 120.0, 120.0, 120.0];
        let (start, end) = visible_tab_span(&widths, 4, 250.0);
        assert!((start..end).contains(&4));
        assert_eq!((start, end), (3, 5));
    }

    #[test]
    fn empty_open_tab_view_is_recoverable_and_hides_document_status_actions() {
        let mut model = MockModel::mixed();
        model.open_tabs.clear();
        let state = ShellState::default();
        let (_, output) = offscreen_output(1.0, &model, &state);
        assert!(output
            .hits
            .iter()
            .any(|(_, target)| *target == HitTarget::ReopenClosedDocument));
        assert!(output
            .hits
            .iter()
            .any(|(_, target)| *target == HitTarget::ShowAllDocuments));
        assert!(!output.hits.iter().any(|(_, target)| matches!(
            target,
            HitTarget::ToggleLanguageMenu
                | HitTarget::ToggleLineEndingMenu
                | HitTarget::ToggleIndentMenu
        )));
        assert!(output
            .hits
            .iter()
            .any(|(_, target)| *target == HitTarget::ToggleSettingsMenu));
        assert!(output
            .hits
            .iter()
            .any(|(_, target)| *target == HitTarget::ToggleTheme));

        let mut hidden = ShellState::default();
        hidden.sidebar_visible = false;
        let (_, hidden_output) = offscreen_output(1.0, &model, &hidden);
        assert!(hidden_output
            .hits
            .iter()
            .any(|(_, target)| *target == HitTarget::ToggleSettingsMenu));
        assert!(hidden_output
            .hits
            .iter()
            .any(|(_, target)| *target == HitTarget::ToggleTheme));
    }

    #[test]
    fn search_segment_paints_query_results_and_ime_caret() {
        let mut model = MockModel::mixed();
        model.search_results.push(MockSearchResult {
            document_index: 0,
            block_index: 0,
            line: 0,
            column: 2,
            preview: "alpha βeta".to_owned(),
        });
        let mut state = ShellState::default();
        state.focus_search();
        state.search_insert("β");
        state.set_preedit("界".to_owned(), Some((3, 3)));
        let (_, output) = offscreen_output(1.0, &model, &state);
        assert!(output.caret_rect.is_some());
        assert!(output
            .hits
            .iter()
            .any(|(_, target)| *target == HitTarget::SelectSearchResult(0)));
        assert!(output
            .hits
            .iter()
            .any(|(_, target)| *target == HitTarget::ClearSearch));
    }

    #[test]
    fn very_long_line_only_builds_visible_pointer_regions() {
        let mut model = MockModel::mixed();
        model.options.word_wrap = false;
        let text = "x".repeat(20_000);
        model.documents[0].blocks.truncate(1);
        model.documents[0].blocks[0].text.clone_from(&text);
        model.editor_text = MockText(text);
        let state = ShellState::default();
        let (_, output) = offscreen_output(1.0, &model, &state);
        let positions = output
            .hits
            .iter()
            .filter(|(_, target)| matches!(target, HitTarget::EditorPosition { .. }))
            .count();
        assert!(
            positions < 500,
            "offscreen columns produced {positions} hit regions"
        );
        assert!(output.max_scroll_x > 0.0);
    }

    #[test]
    fn word_wrap_increases_block_height_and_disables_horizontal_scroll() {
        let mut model = MockModel::mixed();
        let text = "longword ".repeat(80);
        model.documents[0].blocks.truncate(1);
        model.documents[0].blocks[0].text.clone_from(&text);
        model.editor_text = MockText(text);

        model.options.word_wrap = false;
        let state = ShellState::default();
        let (_, unwrapped) = offscreen_output(1.0, &model, &state);
        assert!(unwrapped.max_scroll_x > 0.0);

        model.options.word_wrap = true;
        let (_, wrapped) = offscreen_output(1.0, &model, &state);
        assert_eq!(wrapped.max_scroll_x, 0.0);
        assert!(wrapped.max_scroll_y >= unwrapped.max_scroll_y);
        let hit_columns: std::collections::HashSet<usize> = wrapped
            .hits
            .iter()
            .filter_map(|(_, target)| match *target {
                HitTarget::EditorPosition {
                    block_index: 0,
                    line: 0,
                    column,
                } => Some(column),
                _ => None,
            })
            .collect();
        assert!(
            hit_columns.len() > 200,
            "wrapped segments should expose hit regions across wrapped rows"
        );
    }

    #[test]
    fn sidebar_hover_exposes_rename_and_delete_controls_and_confirm_state() {
        let model = MockModel::mixed();
        let mut state = ShellState::default();
        let (_, initial) = offscreen_output(1.0, &model, &state);
        let note_row = initial
            .hits
            .iter()
            .find_map(|(rect, target)| (*target == HitTarget::SelectDocument(0)).then_some(*rect))
            .expect("sidebar note row hit");

        state.pointer = Some((note_row.x + 10.0, note_row.y + note_row.h / 2.0));
        let (_, hovered_output) = offscreen_output(1.0, &model, &state);
        assert!(hovered_output
            .hits
            .iter()
            .any(|(_, target)| *target == HitTarget::StartRenameDocument(0)));
        assert!(hovered_output
            .hits
            .iter()
            .any(|(_, target)| *target == HitTarget::RequestDeleteDocument(0)));

        state.request_delete_document(0);
        let (_, confirm_output) = offscreen_output(1.0, &model, &state);
        assert!(confirm_output
            .hits
            .iter()
            .any(|(_, target)| *target == HitTarget::ConfirmDeleteDocument(0)));
        assert!(confirm_output
            .hits
            .iter()
            .any(|(_, target)| *target == HitTarget::CancelDeleteDocument));

        state.start_rename_document(0, "Scratch");
        let (_, rename_output) = offscreen_output(1.0, &model, &state);
        assert!(rename_output
            .hits
            .iter()
            .any(|(_, target)| *target == HitTarget::FocusRenameInput));
        assert!(rename_output.caret_rect.is_some());
    }

    #[test]
    fn top_tab_inline_rename_hosts_focus_target_and_caret_only_in_top_bar() {
        let model = MockModel::mixed();
        let mut state = ShellState::default();
        state.sidebar_visible = false;
        state.start_rename_tab(0, "Scratch");
        assert!(!state.sidebar_visible);

        let layout = state.layout(960.0, 640.0);
        let (_, hidden_sidebar_output) = offscreen_output(1.0, &model, &state);
        let focus_hits: Vec<Rect> = hidden_sidebar_output
            .hits
            .iter()
            .filter_map(|(rect, target)| (*target == HitTarget::FocusRenameInput).then_some(*rect))
            .collect();
        assert_eq!(focus_hits.len(), 1);
        assert!(
            focus_hits[0].y >= layout.top_bar.y
                && focus_hits[0].bottom() <= layout.top_bar.bottom()
        );
        let caret = hidden_sidebar_output
            .caret_rect
            .expect("top tab rename should publish caret_rect for IME");
        assert!(caret.y >= layout.top_bar.y && caret.bottom() <= layout.top_bar.bottom());

        // Even when the sidebar is visible, TopTab rename should only render the
        // inline input in the top bar, never duplicating it in the sidebar.
        state.sidebar_visible = true;
        let (_, visible_sidebar_output) = offscreen_output(1.0, &model, &state);
        let visible_focus_hits: Vec<Rect> = visible_sidebar_output
            .hits
            .iter()
            .filter_map(|(rect, target)| (*target == HitTarget::FocusRenameInput).then_some(*rect))
            .collect();
        assert_eq!(visible_focus_hits.len(), 1);
        assert!(visible_focus_hits[0].bottom() <= layout.top_bar.bottom());
    }

    #[test]
    fn tab_context_menu_and_undo_delete_banner_expose_expected_hits() {
        let model = MockModel {
            documents: vec![
                MockDocument {
                    id: "doc-0".to_owned(),
                    name: "First".to_owned(),
                    blocks: vec![MockBlock::new("b-0", "text", "a")],
                    current_block: 0,
                    dirty: false,
                },
                MockDocument {
                    id: "doc-1".to_owned(),
                    name: "Second".to_owned(),
                    blocks: vec![MockBlock::new("b-1", "text", "b")],
                    current_block: 0,
                    dirty: false,
                },
            ],
            active_document: Some(0),
            open_tabs: vec![0, 1],
            ..MockModel::default()
        };
        let mut state = ShellState::default();
        state.open_tab_context_menu(0, 240.0, 28.0);
        let (_, menu_output) = offscreen_output(1.0, &model, &state);
        for expected in [
            HitTarget::StartRenameTab(0),
            HitTarget::DuplicateDocument(0),
            HitTarget::CloseDocument(0),
            HitTarget::CloseOtherDocuments(0),
            HitTarget::CloseDocumentsToRight(0),
            HitTarget::ConfirmDeleteDocument(0),
        ] {
            assert!(
                menu_output
                    .hits
                    .iter()
                    .any(|(_, target)| *target == expected),
                "expected tab context menu item {expected:?}"
            );
        }

        state.close_popup_menu();
        state.show_undo_delete_banner("Second");
        assert!(state.has_undo_delete_banner());
        let (_, banner_output) = offscreen_output(1.0, &model, &state);
        assert!(banner_output
            .hits
            .iter()
            .any(|(_, target)| *target == HitTarget::UndoDeleteDocument));
        assert!(banner_output
            .hits
            .iter()
            .any(|(_, target)| *target == HitTarget::DismissUndoBanner));
        let deadline = state.undo_banner_deadline().expect("undo banner deadline");
        assert!(state.expire_undo_banner(deadline));
        assert!(!state.has_undo_delete_banner());
    }

    #[test]
    fn early_inactive_block_stays_visible_past_offset_cache_capacity() {
        let blocks = (0..LINE_OFFSET_CACHE_LIMIT + 2)
            .map(|index| MockBlock::new(format!("block-{index}"), "text", "a界"))
            .collect::<Vec<_>>();
        let active = blocks.len() - 1;
        let model = MockModel {
            documents: vec![MockDocument {
                id: "many".to_owned(),
                name: "Many blocks".to_owned(),
                blocks,
                current_block: active,
                dirty: false,
            }],
            active_document: Some(0),
            open_tabs: vec![0],
            editor_text: MockText("a界".to_owned()),
            editor_revision: 1,
            ..MockModel::default()
        };
        let state = ShellState::default();
        let (_, output) = offscreen_output(1.0, &model, &state);
        assert!(output.hits.iter().any(|(_, target)| {
            *target
                == HitTarget::EditorPosition {
                    block_index: 0,
                    line: 0,
                    column: 2,
                }
        }));
    }

    #[test]
    fn oversized_visual_is_returned_without_entering_cache() {
        let mut cache = LineVisualCache::default();
        let key = LineVisualKey {
            source: TextSourceKey::new("oversized", TextSourceKind::StoredBlock),
            source_revision: 1,
            line: 0,
            line_hash: 1,
            language: Language::Text,
            input_state: start_state(Language::Text),
            indent: IndentStyle::Spaces(4),
            font_size: 14,
            font_revision: 0,
            scale: 1.0f32.to_bits(),
        };
        let visual = cache.get_or_insert_with(key, || LineVisual {
            positions: vec![0.0; LINE_VISUAL_CACHE_BYTES / std::mem::size_of::<f32>() + 1],
            runs: Vec::new(),
            next_state: start_state(Language::Text),
        });
        assert!(visual.estimated_bytes() > LINE_VISUAL_CACHE_BYTES);
        assert!(cache.entries.is_empty());
        assert_eq!(cache.bytes, 0);
    }

    #[test]
    fn markdown_menu_identity_is_not_shared_with_unknown_languages() {
        assert!(language_hint_matches("markdown", "markdown"));
        assert!(language_hint_matches("MD", "markdown"));
        assert!(!language_hint_matches("made-up", "markdown"));
        assert_eq!(syntax_language("markdown"), Language::Markdown);
    }

    #[test]
    fn auto_language_is_the_only_selected_choice_and_labels_effective_language() {
        let mut model = MockModel::mixed();
        let block = &mut model.documents[0].blocks[0];
        block.language = "json".to_owned();

        let manual = model.block(0, 0).expect("manual block");
        assert!(!language_choice_selected(manual, "auto"));
        assert!(language_choice_selected(manual, "json"));
        assert_eq!(language_label(manual), "JSON");

        model.documents[0].blocks[0].language_auto = true;
        let automatic = model.block(0, 0).expect("automatic block");
        assert!(language_choice_selected(automatic, "auto"));
        assert!(!language_choice_selected(automatic, "json"));
        assert_eq!(language_label(automatic), "Auto · JSON");

        model.documents[0].blocks[0].language = "text".to_owned();
        let automatic_text = model.block(0, 0).expect("automatic text block");
        assert_eq!(language_label(automatic_text), "Auto · Text");

        model.documents[0].blocks[0].language = "  MyDSL  ".to_owned();
        model.documents[0].blocks[0].language_auto = false;
        let custom = model.block(0, 0).expect("custom manual block");
        assert_eq!(language_label(custom), "  MyDSL  ");
        assert!(!language_choice_selected(custom, "auto"));
        assert!(!language_choice_selected(custom, "markdown"));

        model.documents[0].blocks[0].language_auto = true;
        let automatic_custom = model.block(0, 0).expect("custom automatic block");
        assert_eq!(language_label(automatic_custom), "Auto ·   MyDSL  ");

        model.documents[0].blocks[0].language = "   ".to_owned();
        model.documents[0].blocks[0].language_auto = false;
        let blank = model.block(0, 0).expect("blank manual block");
        assert_eq!(language_label(blank), "Unknown");

        model.documents[0].blocks[0].language = "Dockerfile.py".to_owned();
        let filename_like = model.block(0, 0).expect("filename-like manual block");
        assert_eq!(language_label(filename_like), "Dockerfile.py");
        assert!(!language_choice_selected(filename_like, "dockerfile"));
    }

    #[test]
    fn language_menu_emits_auto_first_and_stays_inside_a_narrow_window() {
        let mut model = MockModel::mixed();
        model.documents[0].blocks[0].language = "typescript".to_owned();
        model.documents[0].blocks[0].language_auto = true;
        let mut state = ShellState::default();
        assert!(state.apply_local(HitTarget::ToggleLanguageMenu));

        let (layout, output) = offscreen_output_at(520.0, 260.0, 1.0, &model, &state);
        assert!(output.language_menu_card.w <= layout.metrics.scale(220.0));
        let menu_hits = &output.hits[output.overlay_hit_start..];
        assert_eq!(
            menu_hits.first().map(|(_, target)| *target),
            Some(HitTarget::FocusLanguageSearch)
        );
        let language_rows = menu_hits
            .iter()
            .filter(|(_, target)| matches!(target, HitTarget::SetLanguage(_)))
            .collect::<Vec<_>>();
        assert_eq!(
            language_rows.first().map(|(_, target)| *target),
            Some(HitTarget::SetLanguage("auto"))
        );
        assert!(language_rows
            .iter()
            .any(|(_, target)| *target == HitTarget::SetLanguage("typescript")));
        assert!(language_rows.windows(2).all(|rows| {
            rows[0].0.x == rows[1].0.x && rows[0].0.w == rows[1].0.w && rows[0].0.y < rows[1].0.y
        }));
        assert!(menu_hits.iter().all(|(rect, _)| {
            rect.w >= 0.0
                && rect.h >= 0.0
                && rect.x.is_finite()
                && rect.y.is_finite()
                && layout.window.contains(rect.x, rect.y)
                && layout.window.contains(rect.right(), rect.bottom())
        }));
    }

    #[test]
    fn language_menu_search_filters_auto_and_languages_and_owns_the_ime_caret() {
        let model = MockModel::mixed();
        let mut state = ShellState::default();
        assert!(state.apply_local(HitTarget::ToggleLanguageMenu));
        assert!(state.language_menu_insert("type"));
        state.set_preedit("脚本".to_owned(), Some((0, 3)));

        let (_, output) = offscreen_output(1.0, &model, &state);
        let choices = output
            .hits
            .iter()
            .filter_map(|(_, target)| match target {
                HitTarget::SetLanguage(hint) => Some(*hint),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(choices, vec!["typescript"]);
        assert!(output
            .hits
            .iter()
            .any(|(_, target)| *target == HitTarget::ClearLanguageSearch));
        let caret = output.caret_rect.expect("language search IME caret");
        assert!(output
            .language_menu_card
            .contains(caret.x, caret.y + caret.h / 2.0));

        assert!(state.language_menu_clear_search());
        assert!(state.language_menu_insert("aut"));
        let (_, automatic) = offscreen_output(1.0, &model, &state);
        assert_eq!(
            automatic
                .hits
                .iter()
                .filter_map(|(_, target)| match target {
                    HitTarget::SetLanguage(hint) => Some(*hint),
                    _ => None,
                })
                .collect::<Vec<_>>(),
            vec!["auto", "autohotkey"]
        );
    }

    #[test]
    fn auto_language_status_uses_its_own_complete_natural_width() {
        let mut model = MockModel::mixed();
        model.documents[0].blocks[0].language = "typescript".to_owned();
        model.documents[0].blocks[0].language_auto = true;
        let state = ShellState::default();
        let mut renderer = crate::UiRenderer::offscreen(1100.0, 740.0, 1.0, state.theme)
            .expect("offscreen renderer must load the platform fonts");
        let (width, height) = renderer.logical_size();
        let layout = state.layout(width, height);
        let mut natural_width = 0.0;
        let mut output = None;
        assert!(renderer.draw(|frame| {
            natural_width = (frame.measure(
                FontKind::Ui,
                layout.metrics.ui_font_small,
                "Auto · TypeScript",
            ) + layout.metrics.scale(22.0))
            .ceil();
            output = Some(draw_shell(frame, &layout, &model, &state, "Saved"));
        }));
        let output = output.expect("offscreen renderer must invoke the paint closure");
        let language = output
            .hits
            .iter()
            .find(|(_, target)| *target == HitTarget::ToggleLanguageMenu)
            .map(|(rect, _)| *rect)
            .expect("wide status bar must expose the language control");

        assert!(natural_width > layout.metrics.scale(104.0));
        assert!(
            natural_width <= layout.metrics.scale(176.0),
            "Auto · TypeScript requires {natural_width}px"
        );
        assert!((language.w - natural_width).abs() < f32::EPSILON);
        for target in [HitTarget::ToggleIndentMenu, HitTarget::ToggleLineEndingMenu] {
            let control = output
                .hits
                .iter()
                .find(|(_, candidate)| *candidate == target)
                .map(|(rect, _)| *rect)
                .expect("wide status bar must expose all status controls");
            assert!(control.w <= layout.metrics.scale(104.0));
        }
    }

    #[test]
    fn line_visual_cache_keys_auto_blocks_by_effective_language() {
        let mut model = MockModel::mixed();
        model.documents[0].blocks.truncate(1);
        model.documents[0].blocks[0].language_auto = true;
        model.documents[0].blocks[0].language = "text".to_owned();
        let state = ShellState::default();

        let _ = offscreen_output(1.0, &model, &state);
        model.documents[0].blocks[0].language = "json".to_owned();
        let _ = offscreen_output(1.0, &model, &state);

        let caches = state.render_caches.borrow();
        assert!(caches
            .visuals
            .entries
            .keys()
            .any(|key| key.language == Language::Text));
        assert!(caches
            .visuals
            .entries
            .keys()
            .any(|key| key.language == Language::Json));
    }

    #[test]
    fn theme_switch_reuses_semantic_line_visuals() {
        let model = MockModel::mixed();
        let mut state = ShellState::new(ThemeMode::Dark);

        let _ = offscreen_output(1.0, &model, &state);
        let before = state.render_caches.borrow().visuals.entries.len();
        assert!(before > 0);

        state.theme = ThemeMode::Light;
        let _ = offscreen_output(1.0, &model, &state);
        let after = state.render_caches.borrow().visuals.entries.len();

        assert_eq!(after, before);
    }

    #[test]
    fn deep_visible_state_uses_bounded_frames_and_converges_exactly() {
        let content = std::iter::once("```rust".to_owned())
            .chain((1..400).map(|line| format!("let value_{line} = {line};")))
            .collect::<Vec<_>>()
            .join("\n");
        let mut model = MockModel::mixed();
        model.documents[0].blocks.truncate(1);
        model.documents[0].blocks[0].language = "markdown".to_owned();
        model.documents[0].blocks[0].text.clone_from(&content);
        model.documents[0].blocks[0].revision = 2;
        model.editor_text = MockText(content);
        model.editor_revision = 2;
        let mut state = ShellState::default();
        state.set_markdown_live_preview_default(false);
        state.scroll_y = LINE_HEIGHT * 250.0;

        let (_, first) = offscreen_output_at(900.0, 320.0, 1.0, &model, &state);
        assert!(
            !first.syntax_pending,
            "whole-block Markdown highlight should resolve embedded Rust in one frame"
        );

        let mut renderer = crate::UiRenderer::offscreen(900.0, 320.0, 1.0, state.theme)
            .expect("offscreen renderer must load the platform fonts");
        assert!(state.draw(&mut renderer, &model, ""));
        assert!(state
            .render_caches
            .borrow()
            .visuals
            .entries
            .keys()
            .any(|key| {
                key.source.kind == TextSourceKind::ActiveEditor
                    && key.line > SYNTAX_STATE_BUDGET_PER_FRAME
            }));
    }

    #[test]
    fn block_highlight_resolves_deep_rust_comment_on_first_frame() {
        let content = std::iter::once("/* open".to_owned())
            .chain((1..400).map(|line| format!("comment line {line}")))
            .collect::<Vec<_>>()
            .join("\n");
        let mut model = MockModel::mixed();
        model.documents[0].blocks.truncate(1);
        model.documents[0].blocks[0].language = "rust".to_owned();
        model.documents[0].blocks[0].text.clone_from(&content);
        model.documents[0].blocks[0].revision = 2;
        model.editor_text = MockText(content);
        model.editor_revision = 2;
        let mut state = ShellState::default();
        state.set_markdown_live_preview_default(false);
        state.scroll_y = LINE_HEIGHT * 250.0;

        let (_, first) = offscreen_output_at(900.0, 320.0, 1.0, &model, &state);
        assert!(
            !first.syntax_pending,
            "whole-block highlighting must settle on the first frame"
        );
        assert!(state
            .render_caches
            .borrow()
            .visuals
            .entries
            .iter()
            .any(|(key, visual)| {
                key.source.kind == TextSourceKind::ActiveEditor
                    && key.line > SYNTAX_STATE_BUDGET_PER_FRAME
                    && visual
                        .runs
                        .iter()
                        .any(|run| run.kind == wisp_syntax::TokenKind::Comment)
            }));
    }

    #[test]
    fn inactive_unicode_block_hits_keep_block_and_scalar_column() {
        let model = MockModel::mixed();
        let state = ShellState::default();
        let (_, output) = offscreen_output(1.0, &model, &state);
        let columns: std::collections::BTreeSet<usize> = output
            .hits
            .iter()
            .filter_map(|(_, target)| match *target {
                HitTarget::EditorPosition {
                    block_index: 1,
                    line: 0,
                    column,
                } => Some(column),
                _ => None,
            })
            .collect();
        assert_eq!(columns, (0..=4).collect());

        let Some((rect, target)) = output.hits.iter().find(|(_, target)| {
            matches!(
                target,
                HitTarget::EditorPosition {
                    block_index: 1,
                    line: 0,
                    column: 2
                }
            )
        }) else {
            panic!("visible emoji boundary must have a hit region");
        };
        assert_eq!(
            hit(&output.hits, center(*rect).0, center(*rect).1),
            Some(*target)
        );
    }

    #[test]
    fn scrolled_editor_hits_are_strictly_clipped_to_viewport() {
        let content = (0..60)
            .map(|line| format!("line {line} 界"))
            .collect::<Vec<_>>()
            .join("\n");
        let mut model = MockModel::mixed();
        model.documents[0].blocks.truncate(1);
        model.documents[0].blocks[0].text.clone_from(&content);
        model.editor_text = MockText(content);
        let mut state = ShellState::default();
        state.scroll_y = 180.0;
        let (layout, output) = offscreen_output(1.0, &model, &state);
        let editor_hits: Vec<HitRegion> = output
            .hits
            .iter()
            .copied()
            .filter(|(_, target)| matches!(target, HitTarget::EditorPosition { .. }))
            .collect();
        assert!(!editor_hits.is_empty());
        for (rect, _) in &editor_hits {
            assert!(rect.x >= layout.editor_viewport.x);
            assert!(rect.y >= layout.editor_viewport.y);
            assert!(rect.right() <= layout.editor_viewport.right());
            assert!(rect.bottom() <= layout.editor_viewport.bottom());
        }
        assert!(hit(
            &editor_hits,
            layout.editor_viewport.x + 80.0,
            layout.editor_viewport.y - 0.5,
        )
        .is_none());
        assert!(hit(
            &editor_hits,
            layout.editor_viewport.x + 80.0,
            layout.editor_viewport.bottom() + 0.5,
        )
        .is_none());
    }

    #[test]
    fn offscreen_scale_does_not_change_logical_control_geometry() {
        let model = MockModel::mixed();
        let state = ShellState::default();
        let (one_layout, one) = offscreen_output(1.0, &model, &state);
        let (two_layout, two) = offscreen_output(2.0, &model, &state);
        assert_eq!(one_layout, two_layout);
        for target in [
            HitTarget::ToggleSettingsMenu,
            HitTarget::ToggleSidebar,
            HitTarget::SelectDocument(0),
            HitTarget::NewBlock,
            HitTarget::ToggleTheme,
        ] {
            let one_rect = one
                .hits
                .iter()
                .find(|(_, candidate)| *candidate == target)
                .map(|(rect, _)| *rect);
            let two_rect = two
                .hits
                .iter()
                .find(|(_, candidate)| *candidate == target)
                .map(|(rect, _)| *rect);
            assert_eq!(
                one_rect, two_rect,
                "logical geometry changed for {target:?}"
            );
        }
    }

    #[test]
    fn new_block_row_matches_single_line_block_height_and_viewport_width() {
        let model = MockModel::mixed();
        let state = ShellState::default();
        let (layout, output) = offscreen_output(1.0, &model, &state);
        let new_block_rect = output
            .hits
            .iter()
            .find(|(_, candidate)| *candidate == HitTarget::NewBlock)
            .map(|(rect, _)| *rect)
            .expect("new block row should be hittable");
        let metrics = EditorMetrics::new(model.options());
        assert_eq!(new_block_rect.x, layout.editor_viewport.x);
        assert_eq!(new_block_rect.w, layout.editor_viewport.w);
        assert!((new_block_rect.h - block_height(1, metrics)).abs() < 0.01);
    }

    #[test]
    fn markdown_live_preview_renders_variable_heights_table_hits_and_task_checkbox() {
        let md = "\
# Big Heading

Paragraph with **bold** text.

- [ ] Task one

| Col A | Col B |
| :--- | ---: |
| alpha | beta |";
        let mut model = MockModel::mixed();
        model.documents[0].blocks.truncate(1);
        model.documents[0].blocks[0].language = "markdown".to_owned();
        model.documents[0].blocks[0].text = md.to_owned();
        model.editor_text = MockText(md.to_owned());
        model.selection = crate::SelectionView::cursor(crate::TextPosition::new(0, 4));

        let mut state = ShellState::default();
        let (_, preview_out) = offscreen_output_at(960.0, 620.0, 1.0, &model, &state);

        // Task checkbox must produce a dedicated ToggleMarkdownTask hit.
        assert!(preview_out.hits.iter().any(|(_, target)| matches!(
            target,
            HitTarget::ToggleMarkdownTask {
                block_index: 0,
                line: 4
            }
        )));
        // Table cell text must produce EditorPosition hits on line 8 (`| alpha | beta |`).
        assert!(preview_out.hits.iter().any(|(_, target)| matches!(
            target,
            HitTarget::EditorPosition {
                block_index: 0,
                line: 8,
                ..
            }
        )));
        // Shared gutter line numbers must appear for both heading and table rows when enabled.
        assert!(preview_out.hits.iter().any(|(_, target)| matches!(
            target,
            HitTarget::EditorGutter {
                block_index: 0,
                line: 0
            }
        )));
        assert!(preview_out.hits.iter().any(|(_, target)| matches!(
            target,
            HitTarget::EditorGutter {
                block_index: 0,
                line: 8
            }
        )));
        // Caret inside H1 heading follows the uniform editor line height (badge-based heading).
        let caret = preview_out
            .caret_rect
            .expect("active heading caret should be painted");
        let metrics = EditorMetrics::new(model.options());
        assert!(
            caret.h <= metrics.line_height,
            "heading caret height {} should stay within uniform editor line height {}",
            caret.h,
            metrics.line_height
        );

        // Switching the block to source mode removes ToggleMarkdownTask hits.
        let block_id = model.documents[0].blocks[0].id.clone();
        assert!(!state.toggle_markdown_preview(&block_id));
        let (_, source_out) = offscreen_output_at(960.0, 620.0, 1.0, &model, &state);
        assert!(!source_out
            .hits
            .iter()
            .any(|(_, target)| matches!(target, HitTarget::ToggleMarkdownTask { .. })));
    }

    #[test]
    fn markdown_utf8_code_block_and_empty_fence_render_without_panic() {
        let md = "\
```rust
// 中文注释 🚀
let 名字 = \"你好世界\";
```

```rust
```";
        let mut model = MockModel::mixed();
        model.documents[0].blocks.truncate(1);
        model.documents[0].blocks[0].language = "markdown".to_owned();
        model.documents[0].blocks[0].text = md.to_owned();
        model.editor_text = MockText(md.to_owned());
        model.selection = crate::SelectionView::cursor(crate::TextPosition::new(2, 4));

        let state = ShellState::default();
        let (_, out) = offscreen_output_at(960.0, 620.0, 1.0, &model, &state);
        assert!(out.caret_rect.is_some());
        assert!(out.hits.iter().any(|(_, target)| matches!(
            target,
            HitTarget::EditorPosition {
                block_index: 0,
                line: 2,
                ..
            }
        )));
        assert!(out.hits.iter().any(|(_, target)| matches!(
            target,
            HitTarget::CopyMarkdownCodeBlock {
                block_index: 0,
                start_line: 1,
                line_count: 2
            }
        )));
    }

    #[test]
    fn markdown_table_overlay_and_find_highlight_render_cleanly() {
        let md = "| Key | Val |\n|---|---|\n| alpha | beta |\n| gamma | alpha |";
        let mut model = MockModel::mixed();
        model.documents[0].blocks.truncate(1);
        model.documents[0].blocks[0].language = "markdown".to_owned();
        model.documents[0].blocks[0].text = md.to_owned();
        model.editor_text = MockText(md.to_owned());
        // Caret inside body row (`| alpha | beta |`) enables all 4 table mutations.
        model.selection = crate::SelectionView::cursor(crate::TextPosition::new(2, 3));

        let mut state = ShellState::default();
        state.open_find(false, Some("alpha"));
        let (_, out) = offscreen_output_at(960.0, 480.0, 1.0, &model, &state);
        assert!(out.hits.iter().any(|(_, target)| matches!(
            target,
            HitTarget::MutateMarkdownTable {
                block_index: 0,
                mutation: crate::MarkdownTableMutation::InsertRowBelow,
                ..
            }
        )));
        assert!(out.hits.iter().any(|(_, target)| matches!(
            target,
            HitTarget::MutateMarkdownTable {
                block_index: 0,
                mutation: crate::MarkdownTableMutation::DeleteRow,
                ..
            }
        )));
        assert!(out.hits.iter().any(|(_, target)| matches!(
            target,
            HitTarget::MutateMarkdownTable {
                block_index: 0,
                mutation: crate::MarkdownTableMutation::InsertColumnRight,
                ..
            }
        )));
        assert!(out.hits.iter().any(|(_, target)| matches!(
            target,
            HitTarget::MutateMarkdownTable {
                block_index: 0,
                mutation: crate::MarkdownTableMutation::DeleteColumn,
                ..
            }
        )));

        // Caret on header row disables DeleteRow.
        model.selection = crate::SelectionView::cursor(crate::TextPosition::new(0, 3));
        let (_, hdr_out) = offscreen_output_at(960.0, 480.0, 1.0, &model, &state);
        assert!(!hdr_out.hits.iter().any(|(_, target)| matches!(
            target,
            HitTarget::MutateMarkdownTable {
                mutation: crate::MarkdownTableMutation::DeleteRow,
                ..
            }
        )));
    }
}
