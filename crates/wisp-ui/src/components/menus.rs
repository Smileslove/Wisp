// SPDX-License-Identifier: GPL-3.0-or-later
// Popup geometry follows Winc workspace menus at commit
// d92e169e1ad59ee0512ce444d9adfd29a1ac541d.

//! Menus component painting.

use crate::backend::{FontKind, Painter, Stroke};
use crate::icons;
use crate::layout::{Layout, ShellMetrics, RADIUS_ROW, RADIUS_TAB};
use crate::state::{
    filtered_language_choices, language_hint_matches as state_language_hint_matches, FindFocus,
    OpenMenu, AUTO_LANGUAGE_HINT,
};
use crate::theme::Palette;
use crate::{
    BlockTransformAction, HitRegion, HitTarget, IndentStyle, LineEnding, Rect, ShellState, UiModel,
};

use super::common::{
    active_block, center, centered_baseline, draw_elided, draw_inline_preedit, draw_outline,
    hovered, push_clipped_hit, single_line,
};
use super::DrawOutput;

const POPUP_PAD: f32 = 5.0;
const LANGUAGE_POPUP_WIDTH: f32 = 220.0;
const LANGUAGE_SEARCH_HEIGHT: f32 = 30.0;
const LANGUAGE_MAX_VISIBLE_ROWS: usize = 8;
const LANGUAGE_GAP: f32 = 4.0;

pub(super) fn language_hint_matches(active: &str, candidate: &str) -> bool {
    state_language_hint_matches(active, candidate)
}

pub(super) fn language_choice_selected(block: crate::BlockView<'_>, candidate: &str) -> bool {
    if candidate == AUTO_LANGUAGE_HINT {
        block.language_auto
    } else {
        !block.language_auto && language_hint_matches(block.language, candidate)
    }
}

pub(super) fn draw_overlays(
    frame: &mut Painter<'_, '_>,
    layout: &Layout,
    model: &dyn UiModel,
    state: &ShellState,
    palette: &Palette,
    output: &mut DrawOutput,
) {
    let metrics = layout.metrics;
    let popup_pad = metrics.scale(POPUP_PAD);
    let popup_row_height = metrics.menu_row_height;
    if state.find.open && !state.settings_is_open() {
        draw_find_bar(frame, layout, state, palette, output);
    }
    if state.undo_banner.is_some() && !state.settings_is_open() {
        draw_undo_banner(frame, layout, state, palette, output);
    }
    if state.color_picker.is_some() && !state.settings_is_open() {
        super::color_picker::draw_color_picker(frame, layout, state, palette, &mut output.hits);
    }
    let Some(menu) = state.open_menu else {
        return;
    };
    match menu {
        OpenMenu::Language => {
            draw_language_menu(frame, layout, model, state, palette, output);
        }
        OpenMenu::LineEnding => {
            let Some(anchor) = action_rect(&output.hits, HitTarget::ToggleLineEndingMenu) else {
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
                    false,
                    true,
                    state,
                    palette,
                    card,
                    metrics,
                );
                output.hits.push((row, HitTarget::SetLineEnding(value)));
            }
        }
        OpenMenu::Indent => {
            let Some(anchor) = action_rect(&output.hits, HitTarget::ToggleIndentMenu) else {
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
                    false,
                    true,
                    state,
                    palette,
                    card,
                    metrics,
                );
                output.hits.push((row, HitTarget::SetIndent(value)));
            }
        }
        OpenMenu::EditorContext { x, y } => {
            draw_editor_context_menu(
                frame, layout, model, state, palette, output, x as f32, y as f32,
            );
        }
        OpenMenu::DiffContext { pane, x, y } => {
            draw_diff_context_menu(
                frame, layout, model, state, palette, output, pane, x as f32, y as f32,
            );
        }
        OpenMenu::TabContext {
            document_index,
            x,
            y,
        } => {
            draw_tab_context_menu(
                frame,
                layout,
                model,
                state,
                palette,
                output,
                document_index,
                x as f32,
                y as f32,
            );
        }
        OpenMenu::BlockActions(block_index) => {
            draw_block_actions_menu(frame, layout, model, state, palette, output, block_index);
        }
    }
}

fn is_json_language(lang: &str) -> bool {
    let trimmed = lang.trim();
    trimmed.eq_ignore_ascii_case("json") || trimmed.eq_ignore_ascii_case("jsonc")
}

fn draw_editor_context_menu(
    frame: &mut Painter<'_, '_>,
    layout: &Layout,
    model: &dyn UiModel,
    state: &ShellState,
    palette: &Palette,
    output: &mut DrawOutput,
    anchor_x: f32,
    anchor_y: f32,
) {
    let mac = cfg!(target_os = "macos");
    let active = active_block(model);
    let active_idx = active.map(|(_, doc, _)| doc.current_block_index);
    let is_json = active.is_some_and(|(_, _, block)| is_json_language(block.language));

    let mut items: Vec<Option<(&'static str, &'static str, HitTarget)>> = vec![
        Some((
            "剪切",
            if mac { "⌘X" } else { "Ctrl+X" },
            HitTarget::EditorCut,
        )),
        Some((
            "复制",
            if mac { "⌘C" } else { "Ctrl+C" },
            HitTarget::EditorCopy,
        )),
        Some((
            "粘贴",
            if mac { "⌘V" } else { "Ctrl+V" },
            HitTarget::EditorPaste,
        )),
        Some((
            "全选",
            if mac { "⌘A" } else { "Ctrl+A" },
            HitTarget::EditorSelectAll,
        )),
        None,
        Some((
            if is_json {
                "格式化 JSON"
            } else {
                "格式化"
            },
            if mac { "⇧⌥F" } else { "Shift+Alt+F" },
            HitTarget::EditorFormat,
        )),
    ];
    if let Some(block_index) = active_idx {
        if is_json {
            items.push(Some((
                "压缩为单行",
                "",
                HitTarget::RunBlockAction {
                    block_index,
                    action: BlockTransformAction::JsonMinify,
                },
            )));
        }
    }
    items.push(None);
    items.push(Some((
        "新建块",
        if mac { "⌘⇧N" } else { "Ctrl+Shift+N" },
        HitTarget::NewBlock,
    )));

    draw_context_menu_card(
        frame,
        layout,
        state,
        palette,
        output,
        &items,
        anchor_x,
        anchor_y,
        layout.metrics.scale(200.0),
        false,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_diff_context_menu(
    frame: &mut Painter<'_, '_>,
    layout: &Layout,
    model: &dyn UiModel,
    state: &ShellState,
    palette: &Palette,
    output: &mut DrawOutput,
    pane: crate::DiffPane,
    anchor_x: f32,
    anchor_y: f32,
) {
    let mac = cfg!(target_os = "macos");
    let sel = model.diff_pane_selection(pane);
    let has_selection = sel.anchor != sel.caret;

    let mut items: Vec<Option<(&'static str, &'static str, HitTarget)>> = vec![
        Some((
            if has_selection {
                "复制选区"
            } else {
                "复制整栏"
            },
            if mac { "⌘C" } else { "Ctrl+C" },
            HitTarget::DiffCopyPane(pane),
        )),
        Some((
            if has_selection {
                "剪切选区"
            } else {
                "剪切当前行"
            },
            if mac { "⌘X" } else { "Ctrl+X" },
            HitTarget::DiffCutPane(pane),
        )),
        Some((
            "粘贴",
            if mac { "⌘V" } else { "Ctrl+V" },
            HitTarget::DiffPasteAtCursor(pane),
        )),
        Some((
            if has_selection {
                "删除选区"
            } else {
                "删除当前行"
            },
            if mac { "⌫" } else { "Del" },
            HitTarget::DiffDeleteSelection(pane),
        )),
        None,
        Some((
            "全选此栏",
            if mac { "⌘A" } else { "Ctrl+A" },
            HitTarget::DiffSelectAllPane(pane),
        )),
    ];
    if has_selection {
        items.push(Some(("复制整栏内容", "", HitTarget::DiffCopyAllPane(pane))));
    }
    items.extend([
        Some(("清空此栏", "", HitTarget::DiffClearPane(pane))),
        None,
        Some((
            "撤销",
            if mac { "⌘Z" } else { "Ctrl+Z" },
            HitTarget::DiffUndoPane(pane),
        )),
        Some((
            "重做",
            if mac { "⌘⇧Z" } else { "Ctrl+Y" },
            HitTarget::DiffRedoPane(pane),
        )),
    ]);

    draw_context_menu_card(
        frame,
        layout,
        state,
        palette,
        output,
        &items,
        anchor_x,
        anchor_y,
        layout.metrics.scale(204.0),
        false,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_tab_context_menu(
    frame: &mut Painter<'_, '_>,
    layout: &Layout,
    model: &dyn UiModel,
    state: &ShellState,
    palette: &Palette,
    output: &mut DrawOutput,
    document_index: usize,
    anchor_x: f32,
    anchor_y: f32,
) {
    let open_docs: Vec<usize> = (0..model.open_tab_count())
        .filter_map(|tab| model.open_tab_document(tab))
        .collect();
    let tab_pos = open_docs.iter().position(|&idx| idx == document_index);
    let has_others = open_docs.len() > 1;
    let has_right = tab_pos.is_some_and(|pos| pos + 1 < open_docs.len());

    let is_pinned = model.document(document_index).is_some_and(|doc| doc.pinned);
    let mut items: Vec<Option<(&'static str, &'static str, HitTarget)>> = vec![
        Some((
            if is_pinned {
                "取消固定标签"
            } else {
                "固定标签页"
            },
            "",
            HitTarget::TogglePinDocument(document_index),
        )),
        Some(("重命名", "", HitTarget::StartRenameTab(document_index))),
        Some(("复制笔记", "", HitTarget::DuplicateDocument(document_index))),
        None,
        Some(("关闭标签", "", HitTarget::CloseDocument(document_index))),
    ];
    if has_others {
        items.push(Some((
            "关闭其他标签",
            "",
            HitTarget::CloseOtherDocuments(document_index),
        )));
    }
    if has_right {
        items.push(Some((
            "关闭右侧标签",
            "",
            HitTarget::CloseDocumentsToRight(document_index),
        )));
    }
    items.push(None);
    items.push(Some((
        "删除笔记",
        "",
        HitTarget::ConfirmDeleteDocument(document_index),
    )));

    draw_context_menu_card(
        frame,
        layout,
        state,
        palette,
        output,
        &items,
        anchor_x,
        anchor_y,
        layout.metrics.scale(172.0),
        false,
    );
}

fn draw_undo_banner(
    frame: &mut Painter<'_, '_>,
    layout: &Layout,
    state: &ShellState,
    palette: &Palette,
    output: &mut DrawOutput,
) {
    let Some(banner) = state.undo_banner.as_ref() else {
        return;
    };
    let metrics = layout.metrics;
    let main = layout.main_island();
    let pad_x = metrics.scale(12.0);
    let gap = metrics.scale(10.0);
    let undo_label = "撤销";
    let undo_text_w = frame.measure(FontKind::Ui, metrics.ui_font_small, undo_label);
    let undo_btn_w = (undo_text_w + metrics.scale(16.0)).ceil();
    let undo_btn_h = metrics.scale(22.0);
    let close_size = metrics.scale(20.0);
    let banner_h = metrics.scale(34.0);
    let max_banner_w = (main.w - metrics.scale(24.0)).max(metrics.scale(180.0));
    let msg_natural_w = frame.measure(FontKind::Ui, metrics.ui_font_small, &banner.message);
    let chrome_w = pad_x * 2.0 + gap * 2.0 + undo_btn_w + close_size;
    let banner_w = (msg_natural_w + chrome_w).min(max_banner_w);
    let banner_x = main.x + ((main.w - banner_w) / 2.0).max(metrics.scale(8.0));
    let banner_y = (layout.status.y - banner_h - metrics.scale(10.0)).max(layout.top_bar.bottom());
    let card = Rect::new(banner_x, banner_y, banner_w, banner_h);

    draw_popup(frame, card, palette, layout.window);

    let msg_x = card.x + pad_x;
    let msg_max_w = (card.w - chrome_w).max(0.0);
    let baseline = centered_baseline(frame, FontKind::Ui, metrics.ui_font_small, card);
    draw_elided(
        frame,
        FontKind::Ui,
        metrics.ui_font_small,
        msg_x,
        baseline,
        &banner.message,
        msg_max_w,
        palette.text,
        card,
    );

    let close_rect = Rect::new(
        card.right() - pad_x + metrics.scale(4.0) - close_size,
        card.y + (card.h - close_size) / 2.0,
        close_size,
        close_size,
    );
    let undo_rect = Rect::new(
        close_rect.x - gap - undo_btn_w,
        card.y + (card.h - undo_btn_h) / 2.0,
        undo_btn_w,
        undo_btn_h,
    );

    let undo_hovered = hovered(state, undo_rect);
    let undo_fill = if undo_hovered {
        palette.accent
    } else {
        palette.selected
    };
    let undo_fg = if undo_hovered {
        palette.editor_bg
    } else {
        palette.accent
    };
    frame.rect_clipped(undo_rect, undo_fill, RADIUS_ROW, card);
    let undo_baseline = centered_baseline(frame, FontKind::Ui, metrics.ui_font_small, undo_rect);
    frame.text(
        FontKind::Ui,
        metrics.ui_font_small,
        undo_rect.x + (undo_rect.w - undo_text_w) / 2.0,
        undo_baseline,
        undo_label,
        undo_fg,
        undo_rect,
    );
    output.hits.push((undo_rect, HitTarget::UndoDeleteDocument));

    let close_hovered = hovered(state, close_rect);
    if close_hovered {
        frame.rect_clipped(close_rect, palette.hover, RADIUS_ROW, card);
    }
    icons::close(
        frame,
        center(close_rect),
        metrics.scale(6.0),
        if close_hovered {
            palette.text
        } else {
            palette.text_muted
        },
        card,
    );
    output.hits.push((close_rect, HitTarget::DismissUndoBanner));
}

fn draw_block_actions_menu(
    frame: &mut Painter<'_, '_>,
    layout: &Layout,
    model: &dyn UiModel,
    state: &ShellState,
    palette: &Palette,
    output: &mut DrawOutput,
    block_index: usize,
) {
    let Some(anchor) = action_rect(&output.hits, HitTarget::ToggleBlockActionMenu(block_index))
    else {
        return;
    };
    let is_json = model
        .active_document_index()
        .and_then(|doc| model.block(doc, block_index))
        .is_some_and(|block| is_json_language(block.language));
    let mac = cfg!(target_os = "macos");
    let run = |action: BlockTransformAction| HitTarget::RunBlockAction {
        block_index,
        action,
    };

    let mut items: Vec<Option<(&'static str, &'static str, HitTarget)>> = Vec::with_capacity(14);
    if is_json {
        items.push(Some((
            "格式化 JSON",
            if mac { "⇧⌥F" } else { "Shift+Alt+F" },
            run(BlockTransformAction::Format),
        )));
        items.push(Some((
            "压缩为单行",
            "",
            run(BlockTransformAction::JsonMinify),
        )));
        items.push(Some((
            "JSON 字符串转义",
            "",
            run(BlockTransformAction::JsonEscape),
        )));
        items.push(Some((
            "JSON 字符串反转义",
            "",
            run(BlockTransformAction::JsonUnescape),
        )));
    } else {
        items.push(Some((
            "格式化代码",
            if mac { "⇧⌥F" } else { "Shift+Alt+F" },
            run(BlockTransformAction::Format),
        )));
    }
    items.push(None);
    items.push(Some((
        "行排序（升序 A→Z）",
        "",
        run(BlockTransformAction::LinesSortAsc),
    )));
    items.push(Some((
        "行排序（降序 Z→A）",
        "",
        run(BlockTransformAction::LinesSortDesc),
    )));
    items.push(Some(("行去重", "", run(BlockTransformAction::LinesDedupe))));
    items.push(Some((
        "移除空行",
        "",
        run(BlockTransformAction::LinesRemoveEmpty),
    )));
    items.push(Some((
        "去除首尾空白",
        "",
        run(BlockTransformAction::LinesTrim),
    )));

    let gap = layout.metrics.scale(4.0);
    draw_context_menu_card(
        frame,
        layout,
        state,
        palette,
        output,
        &items,
        anchor.right(),
        anchor.bottom() + gap,
        layout.metrics.scale(214.0),
        true,
    );
}

fn draw_context_menu_card(
    frame: &mut Painter<'_, '_>,
    layout: &Layout,
    state: &ShellState,
    palette: &Palette,
    output: &mut DrawOutput,
    items: &[Option<(&str, &str, HitTarget)>],
    anchor_x: f32,
    anchor_y: f32,
    width: f32,
    align_right: bool,
) {
    let metrics = layout.metrics;
    let pad = metrics.scale(POPUP_PAD);
    let row_h = metrics.menu_row_height;
    let sep_h = metrics.scale(9.0);
    let body_h: f32 = items
        .iter()
        .map(|item| if item.is_some() { row_h } else { sep_h })
        .sum();
    let total_h = pad * 2.0 + body_h;
    let margin = metrics.scale(8.0);
    let raw_x = if align_right {
        anchor_x - width
    } else {
        anchor_x
    };
    let x = raw_x
        .min((layout.window.right() - width - margin).max(margin))
        .max(margin);
    let y = if anchor_y + total_h <= layout.window.bottom() - margin {
        anchor_y.max(margin)
    } else {
        (anchor_y - total_h - metrics.scale(28.0)).max(margin)
    };
    let card = Rect::new(x, y, width, total_h);
    draw_popup(frame, card, palette, layout.window);

    let mut cursor_y = card.y + pad;
    let text_x = card.x + pad + metrics.scale(10.0);
    let shortcut_right = card.right() - pad - metrics.scale(10.0);
    for item in items {
        let Some((label, shortcut, target)) = *item else {
            let line_y = (cursor_y + sep_h * 0.5).floor();
            frame.rect_clipped(
                Rect::new(
                    card.x + pad + 6.0,
                    line_y,
                    (card.w - pad * 2.0 - 12.0).max(0.0),
                    1.0,
                ),
                palette.border,
                0.0,
                card,
            );
            cursor_y += sep_h;
            continue;
        };
        let row = Rect::new(card.x + pad, cursor_y, (card.w - pad * 2.0).max(0.0), row_h);
        if hovered(state, row) {
            frame.rect_clipped(row, palette.hover, metrics.scale(RADIUS_ROW), card);
        }
        let baseline = centered_baseline(frame, FontKind::Ui, metrics.ui_font_small, row);
        let shortcut_w = frame.measure(FontKind::Ui, metrics.ui_font_small, shortcut);
        let label_max_w = (shortcut_right - shortcut_w - metrics.scale(10.0) - text_x).max(0.0);
        draw_elided(
            frame,
            FontKind::Ui,
            metrics.ui_font_small,
            text_x,
            baseline,
            label,
            label_max_w,
            palette.text,
            card,
        );
        if !shortcut.is_empty() {
            frame.text(
                FontKind::Ui,
                metrics.ui_font_small,
                shortcut_right - shortcut_w,
                baseline,
                shortcut,
                palette.text_muted,
                card,
            );
        }
        output.hits.push((row, target));
        cursor_y += row_h;
    }
}

fn draw_find_bar(
    frame: &mut Painter<'_, '_>,
    layout: &Layout,
    state: &ShellState,
    palette: &Palette,
    output: &mut DrawOutput,
) {
    let vp = layout.editor_viewport;
    if vp.w <= 80.0 || vp.h <= 40.0 {
        return;
    }
    let metrics = layout.metrics;
    let pad = metrics.scale(6.0);
    let gap = metrics.scale(4.0);
    let row_h = metrics.scale(26.0);
    let btn_w = metrics.scale(24.0);
    let count_w = metrics.scale(42.0);
    let card_w = metrics
        .scale(380.0)
        .min((vp.w - metrics.scale(16.0)).max(220.0));
    let rows = if state.find.show_replace { 2.0 } else { 1.0 };
    let card_h = pad * 2.0 + row_h * rows + if state.find.show_replace { gap } else { 0.0 };
    let card = Rect::new(
        (vp.right() - card_w - metrics.scale(10.0)).max(vp.x + 4.0),
        vp.y + metrics.scale(8.0),
        card_w,
        card_h,
    );
    draw_popup(frame, card, palette, layout.window);

    let y0 = card.y + pad;
    let right_edge = card.right() - pad;
    let close_rect = Rect::new(right_edge - btn_w, y0, btn_w, row_h);
    let toggle_rep_rect = Rect::new(close_rect.x - gap - btn_w, y0, btn_w, row_h);
    let next_rect = Rect::new(toggle_rep_rect.x - gap - btn_w, y0, btn_w, row_h);
    let prev_rect = Rect::new(next_rect.x - gap - btn_w, y0, btn_w, row_h);
    let case_rect = Rect::new(prev_rect.x - gap - btn_w, y0, btn_w, row_h);
    let count_rect = Rect::new(case_rect.x - gap - count_w, y0, count_w, row_h);
    let query_rect = Rect::new(
        card.x + pad,
        y0,
        (count_rect.x - gap - (card.x + pad)).max(40.0),
        row_h,
    );

    let query_focused = state.find.focused && state.find.focus == FindFocus::Query;
    draw_find_input(
        frame,
        query_rect,
        &state.find.query,
        "查找...",
        query_focused,
        state.find.query_all_selected,
        state,
        palette,
        card,
        metrics,
        &mut output.caret_rect,
    );
    output.hits.push((query_rect, HitTarget::FindFocusQuery));

    let count_label = if state.find.query.is_empty() {
        String::new()
    } else if state.find.match_count == 0 {
        "0/0".to_owned()
    } else {
        let cur = state.find.current_match.map_or(0, |i| i + 1);
        format!("{cur}/{}", state.find.match_count)
    };
    if !count_label.is_empty() {
        let baseline = centered_baseline(frame, FontKind::Ui, metrics.ui_font_small, count_rect);
        let tw = frame.measure(FontKind::Ui, metrics.ui_font_small, &count_label);
        let color = if state.find.match_count == 0 {
            palette.accent
        } else {
            palette.text_muted
        };
        frame.text(
            FontKind::Ui,
            metrics.ui_font_small,
            (count_rect.right() - tw - 2.0).max(count_rect.x),
            baseline,
            &count_label,
            color,
            card,
        );
    }

    draw_find_btn(
        frame,
        case_rect,
        "Aa",
        state.find.case_sensitive,
        state,
        palette,
        card,
        metrics,
    );
    output.hits.push((case_rect, HitTarget::FindToggleCase));

    draw_find_btn(frame, prev_rect, "↑", false, state, palette, card, metrics);
    output.hits.push((prev_rect, HitTarget::FindPrev));

    draw_find_btn(frame, next_rect, "↓", false, state, palette, card, metrics);
    output.hits.push((next_rect, HitTarget::FindNext));

    draw_find_btn(
        frame,
        toggle_rep_rect,
        "⇄",
        state.find.show_replace,
        state,
        palette,
        card,
        metrics,
    );
    output
        .hits
        .push((toggle_rep_rect, HitTarget::FindToggleReplace));

    draw_find_btn(frame, close_rect, "×", false, state, palette, card, metrics);
    output.hits.push((close_rect, HitTarget::FindClose));

    if state.find.show_replace {
        let y1 = y0 + row_h + gap;
        let all_w = metrics.scale(48.0);
        let one_w = metrics.scale(48.0);
        let all_rect = Rect::new(right_edge - all_w, y1, all_w, row_h);
        let one_rect = Rect::new(all_rect.x - gap - one_w, y1, one_w, row_h);
        let rep_rect = Rect::new(
            card.x + pad,
            y1,
            (one_rect.x - gap - (card.x + pad)).max(40.0),
            row_h,
        );
        let rep_focused = state.find.focused && state.find.focus == FindFocus::Replace;
        draw_find_input(
            frame,
            rep_rect,
            &state.find.replacement,
            "替换为...",
            rep_focused,
            state.find.replace_all_selected,
            state,
            palette,
            card,
            metrics,
            &mut output.caret_rect,
        );
        output.hits.push((rep_rect, HitTarget::FindFocusReplace));

        draw_find_btn(
            frame, one_rect, "替换", false, state, palette, card, metrics,
        );
        output.hits.push((one_rect, HitTarget::FindReplaceOne));

        draw_find_btn(
            frame, all_rect, "全部", false, state, palette, card, metrics,
        );
        output.hits.push((all_rect, HitTarget::FindReplaceAll));
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_find_input(
    frame: &mut Painter<'_, '_>,
    rect: Rect,
    text: &str,
    placeholder: &str,
    focused: bool,
    all_selected: bool,
    state: &ShellState,
    palette: &Palette,
    clip: Rect,
    metrics: ShellMetrics,
    caret_rect: &mut Option<Rect>,
) {
    let radius = metrics.scale(RADIUS_ROW);
    frame.rect_clipped(rect, palette.editor_bg, radius, clip);
    draw_outline(
        frame,
        rect,
        if focused {
            palette.accent
        } else {
            palette.border
        },
        radius,
        clip,
    );
    let inner = Rect::new(
        rect.x + metrics.scale(7.0),
        rect.y,
        (rect.w - metrics.scale(14.0)).max(0.0),
        rect.h,
    );
    let baseline = centered_baseline(frame, FontKind::Ui, metrics.ui_font_small, rect);
    let preedit = focused.then_some(state.preedit.as_ref()).flatten();
    if text.is_empty() && preedit.is_none() {
        frame.text(
            FontKind::Ui,
            metrics.ui_font_small,
            inner.x,
            baseline,
            placeholder,
            palette.text_dim,
            inner,
        );
        if focused && state.caret_visible {
            let caret = Rect::new(inner.x, rect.y + 4.0, 1.5, (rect.h - 8.0).max(1.0));
            frame.rect_clipped(caret, palette.caret, 0.0, inner);
            *caret_rect = Some(caret);
        }
        return;
    }
    let display = display_find_text(text);
    let text_w = frame.measure(FontKind::Ui, metrics.ui_font_small, display.as_ref());
    let preedit_w = preedit.map_or(0.0, |p| {
        frame.measure(
            FontKind::Ui,
            metrics.ui_font_small,
            single_line(&p.text).as_ref(),
        )
    });
    let total_w = text_w + preedit_w;
    let scroll = (total_w - inner.w + 4.0).max(0.0);
    let start_x = inner.x - scroll;
    if focused && all_selected && !display.is_empty() {
        frame.rect_clipped(
            Rect::new(start_x, rect.y + 4.0, text_w, (rect.h - 8.0).max(1.0)),
            palette.selection,
            metrics.scale(3.0),
            inner,
        );
    }
    if !display.is_empty() {
        frame.text(
            FontKind::Ui,
            metrics.ui_font_small,
            start_x,
            baseline,
            display.as_ref(),
            palette.text,
            inner,
        );
    }
    if let Some(preedit) = preedit {
        let caret_x = draw_inline_preedit(
            frame,
            preedit,
            start_x + text_w,
            baseline,
            rect,
            FontKind::Ui,
            metrics.ui_font_small,
            palette,
            inner,
        );
        let caret = Rect::new(caret_x, rect.y + 4.0, 1.5, (rect.h - 8.0).max(1.0));
        if state.caret_visible && preedit.cursor.is_none() {
            frame.rect_clipped(caret, palette.caret, 0.0, inner);
        }
        *caret_rect = Some(caret);
    } else if focused && state.caret_visible {
        let caret = Rect::new(start_x + text_w, rect.y + 4.0, 1.5, (rect.h - 8.0).max(1.0));
        frame.rect_clipped(caret, palette.caret, 0.0, inner);
        *caret_rect = Some(caret);
    }
}

fn display_find_text(text: &str) -> std::borrow::Cow<'_, str> {
    if !text.contains(['\n', '\t']) {
        return std::borrow::Cow::Borrowed(text);
    }
    let mut rendered = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '\n' => rendered.push('↵'),
            '\t' => rendered.push('⇥'),
            other => rendered.push(other),
        }
    }
    std::borrow::Cow::Owned(rendered)
}

#[allow(clippy::too_many_arguments)]
fn draw_find_btn(
    frame: &mut Painter<'_, '_>,
    rect: Rect,
    label: &str,
    active: bool,
    state: &ShellState,
    palette: &Palette,
    clip: Rect,
    metrics: ShellMetrics,
) {
    let radius = metrics.scale(RADIUS_ROW);
    if active {
        frame.rect_clipped(rect, palette.selected, radius, clip);
        draw_outline(frame, rect, palette.accent, radius, clip);
    } else if hovered(state, rect) {
        frame.rect_clipped(rect, palette.hover, radius, clip);
    }
    let baseline = centered_baseline(frame, FontKind::Ui, metrics.ui_font_small, rect);
    let tw = frame.measure(FontKind::Ui, metrics.ui_font_small, label);
    let color = if active { palette.accent } else { palette.text };
    frame.text(
        FontKind::Ui,
        metrics.ui_font_small,
        rect.x + ((rect.w - tw) * 0.5).max(0.0),
        baseline,
        label,
        color,
        clip,
    );
}

fn draw_language_menu(
    frame: &mut Painter<'_, '_>,
    layout: &Layout,
    model: &dyn UiModel,
    state: &ShellState,
    palette: &Palette,
    output: &mut DrawOutput,
) {
    let metrics = layout.metrics;
    let Some(anchor) = action_rect(&output.hits, HitTarget::ToggleLanguageMenu) else {
        return;
    };
    let pad = metrics.scale(POPUP_PAD);
    let gap = metrics.scale(LANGUAGE_GAP);
    let search_height = metrics.scale(LANGUAGE_SEARCH_HEIGHT);
    let row_height = metrics.menu_row_height;
    let width = metrics
        .scale(LANGUAGE_POPUP_WIDTH)
        .min((layout.window.w - metrics.scale(12.0)).max(0.0));
    let available_height = (anchor.y - layout.window.y - metrics.scale(9.0)).max(0.0);
    let desired_height =
        pad * 2.0 + search_height + gap + row_height * LANGUAGE_MAX_VISIBLE_ROWS as f32;
    let height = desired_height.min(available_height);
    if width <= 0.0 || height <= 0.0 {
        return;
    }

    let card = popup_above(anchor, width, height, layout.window, metrics);
    output.language_menu_card = card;
    draw_popup(frame, card, palette, layout.window);

    let inner_height = (card.h - pad * 2.0).max(0.0);
    let search = Rect::new(
        card.x + pad,
        card.y + pad,
        (card.w - pad * 2.0).max(0.0),
        search_height.min(inner_height),
    );
    draw_language_search(frame, search, state, palette, card, metrics, output);

    let list = Rect::new(
        card.x + pad,
        search.bottom() + gap,
        (card.w - pad * 2.0).max(0.0),
        (card.bottom() - pad - search.bottom() - gap).max(0.0),
    );
    let visible_rows = ((list.h / row_height).floor() as usize).min(LANGUAGE_MAX_VISIBLE_ROWS);
    output.language_menu_visible_rows = visible_rows;
    if visible_rows == 0 {
        return;
    }

    let choices = filtered_language_choices(&state.language_menu.query);
    let maximum = choices.len().saturating_sub(visible_rows);
    let start = state.language_menu.scroll_row.min(maximum);
    let active = active_block(model).map(|(_, _, block)| block);
    frame.within(list, |frame| {
        if choices.is_empty() {
            let message = "No matching languages";
            let width = frame.measure(FontKind::Ui, metrics.ui_font_small, message);
            frame.text(
                FontKind::Ui,
                metrics.ui_font_small,
                (list.x + (list.w - width) / 2.0).max(list.x),
                centered_baseline(frame, FontKind::Ui, metrics.ui_font_small, list),
                message,
                palette.text_dim,
                list,
            );
            return;
        }

        for (visible_index, choice) in choices.iter().skip(start).take(visible_rows).enumerate() {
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
            let selected = active.is_some_and(|block| language_choice_selected(block, choice.hint));
            let focused = state.language_menu.selected_hint == Some(choice.hint);
            draw_menu_row(
                frame,
                row,
                choice.label,
                selected,
                focused,
                true,
                state,
                palette,
                list,
                metrics,
            );
            push_clipped_hit(
                &mut output.hits,
                row,
                list,
                HitTarget::SetLanguage(choice.hint),
            );
        }

        if maximum > 0 {
            let track = Rect::new(
                list.right() - metrics.scale(3.0),
                list.y + metrics.scale(2.0),
                metrics.scale(2.0),
                (list.h - metrics.scale(4.0)).max(0.0),
            );
            let thumb_height = (track.h * visible_rows as f32 / choices.len() as f32)
                .max(metrics.scale(12.0))
                .min(track.h);
            let travel = (track.h - thumb_height).max(0.0);
            let thumb_y = track.y + travel * start as f32 / maximum as f32;
            frame.rect_clipped(
                Rect::new(track.x, thumb_y, track.w, thumb_height),
                palette.text_dim,
                metrics.scale(1.0),
                list,
            );
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn draw_language_search(
    frame: &mut Painter<'_, '_>,
    search: Rect,
    state: &ShellState,
    palette: &Palette,
    clip: Rect,
    metrics: ShellMetrics,
    output: &mut DrawOutput,
) {
    if search.w <= 0.0 || search.h <= 0.0 {
        return;
    }
    frame.rect_clipped(search, palette.editor_bg, RADIUS_ROW, clip);
    draw_outline(frame, search, palette.accent, RADIUS_ROW, clip);
    icons::search(
        frame,
        (search.x + metrics.scale(13.0), search.y + search.h / 2.0),
        palette.text_dim,
        search,
    );

    let query = &state.language_menu.query;
    let has_query = !query.is_empty();
    let clear = Rect::new(
        search.right() - metrics.scale(25.0),
        search.y + metrics.scale(3.0),
        metrics.scale(22.0),
        (search.h - metrics.scale(6.0)).max(0.0),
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
    let query_width = frame.measure(FontKind::Ui, metrics.ui_font_small, query);
    let preedit_width = state.preedit.as_ref().map_or(0.0, |preedit| {
        frame.measure(
            FontKind::Ui,
            metrics.ui_font_small,
            single_line(&preedit.text).as_ref(),
        )
    });
    let available = (text_clip.w - metrics.scale(2.0)).max(0.0);
    let text_x = text_clip.x - (query_width + preedit_width - available).max(0.0);
    let baseline = centered_baseline(frame, FontKind::Ui, metrics.ui_font_small, search);
    if query.is_empty() && state.preedit.is_none() {
        frame.text(
            FontKind::Ui,
            metrics.ui_font_small,
            text_clip.x,
            baseline,
            "Search languages",
            palette.text_dim,
            text_clip,
        );
    } else {
        if state.language_menu.query_all_selected && has_query {
            frame.rect_clipped(
                Rect::new(
                    text_x,
                    search.y + metrics.scale(5.0),
                    query_width.max(metrics.scale(2.0)),
                    (search.h - metrics.scale(10.0)).max(1.0),
                ),
                palette.selection,
                metrics.scale(3.0),
                text_clip,
            );
        }
        frame.text(
            FontKind::Ui,
            metrics.ui_font_small,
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
        .filter(|preedit| !preedit.text.is_empty())
    {
        caret_x = draw_inline_preedit(
            frame,
            preedit,
            caret_x,
            baseline,
            search,
            FontKind::Ui,
            metrics.ui_font_small,
            palette,
            text_clip,
        );
    } else if state.caret_visible && !state.language_menu.query_all_selected {
        frame.rect_clipped(
            Rect::new(
                caret_x,
                search.y + metrics.scale(6.0),
                1.5,
                (search.h - metrics.scale(12.0)).max(1.0),
            ),
            palette.caret,
            0.75,
            text_clip,
        );
    }
    output.caret_rect = Some(Rect::new(
        caret_x.clamp(text_clip.x, text_clip.right()),
        search.y + metrics.scale(6.0),
        1.5,
        (search.h - metrics.scale(12.0)).max(1.0),
    ));
    push_clipped_hit(
        &mut output.hits,
        search,
        clip,
        HitTarget::FocusLanguageSearch,
    );

    if has_query {
        if hovered(state, clear) {
            frame.rect_clipped(clear, palette.hover, RADIUS_ROW, search);
        }
        icons::close(
            frame,
            center(clear),
            metrics.scale(7.0),
            palette.text_muted,
            search,
        );
        push_clipped_hit(
            &mut output.hits,
            clear,
            search,
            HitTarget::ClearLanguageSearch,
        );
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
    focused: bool,
    enabled: bool,
    state: &ShellState,
    palette: &Palette,
    clip: Rect,
    metrics: ShellMetrics,
) {
    if focused {
        frame.rect_clipped(row, palette.selected_inactive, RADIUS_ROW, clip);
    } else if selected {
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
