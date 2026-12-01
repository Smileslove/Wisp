// SPDX-License-Identifier: Apache-2.0

//! Retained interaction state for the shell.

use std::cell::RefCell;

use crate::layout::{Layout, DEFAULT_SIDEBAR_WIDTH};
use crate::renderer::{
    active_caret_content_rect, document_content_height, draw_shell, DrawOutput, RenderCaches,
};
use crate::theme::ThemeMode;
use crate::{HitRegion, HitTarget, Rect, UiModel, UiRenderer};

/// Sidebar's two top-level views.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SidebarView {
    /// Flat list of all notes in the application-managed library.
    #[default]
    Notes,
    /// Query field and application-provided matches.
    Search,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum OpenMenu {
    Settings,
    Language,
    LineEnding,
    Indent,
}

#[derive(Debug, Clone, Copy)]
struct TabDrag {
    from: usize,
    target: usize,
    start_x: f32,
    start_y: f32,
    started: bool,
}

/// Active IME composition rendered at the editor caret.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preedit {
    /// Composition text not yet committed to the editor.
    pub text: String,
    /// Optional byte range supplied by Winit for the IME cursor/selection.
    pub cursor: Option<(usize, usize)>,
}

/// Retained UI state independent of the native event loop.
#[derive(Debug, Clone)]
pub struct ShellState {
    /// Current Winc theme.
    pub theme: ThemeMode,
    /// Whether the complete sidebar island is visible.
    pub sidebar_visible: bool,
    /// Requested logical sidebar width.
    pub sidebar_width: f32,
    /// Latest logical pointer position, or `None` outside the window.
    pub pointer: Option<(f32, f32)>,
    /// Main block viewport scroll in logical pixels.
    pub scroll_y: f32,
    /// Sidebar note-list or search scroll in logical pixels.
    pub sidebar_scroll_y: f32,
    /// Whether keyboard input currently belongs to the editor.
    pub editor_focused: bool,
    /// Whether the blinking caret is in its visible phase.
    pub caret_visible: bool,
    /// Current IME composition, if any.
    pub preedit: Option<Preedit>,
    /// Current sidebar segment.
    pub sidebar_view: SidebarView,
    /// Search query edited by keyboard and IME routing in the application.
    pub search_query: String,
    /// Whether keyboard/IME input currently belongs to the search field.
    pub search_focused: bool,
    search_all_selected: bool,
    hits: Vec<HitRegion>,
    tab_slots: Vec<(Rect, usize)>,
    tab_drag: Option<TabDrag>,
    pub(crate) open_menu: Option<OpenMenu>,
    overlay_hit_start: usize,
    pub(crate) render_caches: RefCell<RenderCaches>,
    max_scroll_y: f32,
    max_sidebar_scroll_y: f32,
    last_tree: Rect,
    caret_rect: Option<Rect>,
    reveal_caret: bool,
}

impl ShellState {
    /// Construct initialized UI state without exposing internal hit caches.
    pub fn new(theme: ThemeMode) -> Self {
        Self {
            theme,
            sidebar_visible: true,
            sidebar_width: DEFAULT_SIDEBAR_WIDTH,
            pointer: None,
            scroll_y: 0.0,
            sidebar_scroll_y: 0.0,
            editor_focused: true,
            caret_visible: true,
            preedit: None,
            sidebar_view: SidebarView::Notes,
            search_query: String::new(),
            search_focused: false,
            search_all_selected: false,
            hits: Vec::new(),
            tab_slots: Vec::new(),
            tab_drag: None,
            open_menu: None,
            overlay_hit_start: 0,
            render_caches: RefCell::new(RenderCaches::default()),
            max_scroll_y: 0.0,
            max_sidebar_scroll_y: 0.0,
            last_tree: Rect::default(),
            caret_rect: None,
            reveal_caret: false,
        }
    }

    /// Compute the current logical layout.
    pub fn layout(&self, width: f32, height: f32) -> Layout {
        Layout::new(width, height, self.sidebar_visible, self.sidebar_width)
    }

    /// Update the pointer and return whether hover state changed.
    pub fn pointer_moved(&mut self, x: f32, y: f32) -> bool {
        let next = Some((x, y));
        let pointer_changed = self.pointer != next;
        self.pointer = next;

        let target = self
            .closest_tab(x)
            .map(|(_, document_index)| document_index);
        let mut drag_changed = false;
        if let Some(drag) = &mut self.tab_drag {
            let started =
                drag.started || (x - drag.start_x).abs().max((y - drag.start_y).abs()) >= 4.0;
            if drag.started != started {
                drag.started = started;
                drag_changed = true;
            }
            if started {
                if let Some(target) = target {
                    if drag.target != target {
                        drag.target = target;
                        drag_changed = true;
                    }
                }
            }
        }
        pointer_changed || drag_changed
    }

    /// Clear the pointer when it leaves the window.
    pub fn pointer_left(&mut self) -> bool {
        let changed = self.pointer.take().is_some() || self.tab_drag.is_some();
        self.tab_drag = None;
        changed
    }

    /// Scroll the region under the pointer.
    ///
    /// Pass Winit's raw logical Y delta: positive values scroll toward the
    /// beginning, so this method subtracts the delta. Returns whether the
    /// retained scroll position changed.
    pub fn wheel(&mut self, delta_y: f32) -> bool {
        let sidebar = self
            .pointer
            .is_some_and(|(x, y)| self.last_tree.contains(x, y));
        let (scroll, maximum) = if sidebar {
            (&mut self.sidebar_scroll_y, self.max_sidebar_scroll_y)
        } else {
            (&mut self.scroll_y, self.max_scroll_y)
        };
        let next = (*scroll - delta_y).clamp(0.0, maximum);
        if (next - *scroll).abs() <= f32::EPSILON {
            return false;
        }
        *scroll = next;
        true
    }

    /// Resolve a pointer press into a semantic application action.
    pub fn pointer_down(&mut self, x: f32, y: f32) -> Option<HitTarget> {
        self.pointer = Some((x, y));
        let hit = self
            .hits
            .iter()
            .enumerate()
            .rev()
            .find(|(_, (rect, _))| rect.contains(x, y));
        let action = hit.map(|(_, (_, target))| *target);
        let settings_selection = self.open_menu == Some(OpenMenu::Settings)
            && hit.is_some_and(|(index, (_, target))| {
                index >= self.overlay_hit_start && is_settings_selection(*target)
            });
        let action_stays_in_open_menu = match self.open_menu {
            Some(OpenMenu::Settings) => settings_selection || action.is_some_and(is_menu_toggle),
            Some(_) => action.is_some_and(is_overlay_action),
            None => true,
        };

        if !action_stays_in_open_menu {
            self.open_menu = None;
            return None;
        }

        if let Some(HitTarget::SelectDocument(document_index)) = action {
            if self
                .tab_slots
                .iter()
                .any(|(rect, index)| *index == document_index && rect.contains(x, y))
            {
                self.tab_drag = Some(TabDrag {
                    from: document_index,
                    target: document_index,
                    start_x: x,
                    start_y: y,
                    started: false,
                });
            }
        } else {
            self.tab_drag = None;
        }

        if action.is_some_and(is_editor_action) {
            self.editor_focused = true;
            self.search_focused = false;
            self.search_all_selected = false;
        }
        if settings_selection || action.is_some_and(is_menu_selection) {
            self.open_menu = None;
        }
        action
    }

    /// Finish a possible tab drag and return a stable workspace-index action.
    pub fn pointer_up(&mut self, x: f32, y: f32) -> Option<HitTarget> {
        let _ = self.pointer_moved(x, y);
        let drag = self.tab_drag.take()?;
        (drag.started && drag.from != drag.target).then_some(HitTarget::ReorderDocument {
            from: drag.from,
            to: drag.target,
        })
    }

    /// Apply an action fully owned by the shell.
    ///
    /// Returns `true` for consumed local actions. Domain actions are left for
    /// the integration layer and return `false`.
    pub fn apply_local(&mut self, action: HitTarget) -> bool {
        match action {
            HitTarget::ToggleSidebar => {
                self.sidebar_visible = !self.sidebar_visible;
                true
            }
            HitTarget::ToggleTheme => {
                self.theme.toggle();
                true
            }
            HitTarget::ToggleSettingsMenu => {
                self.toggle_menu(OpenMenu::Settings);
                true
            }
            HitTarget::ShowNotes => {
                self.sidebar_view = SidebarView::Notes;
                self.search_focused = false;
                self.search_all_selected = false;
                self.open_menu = None;
                self.clear_preedit();
                true
            }
            HitTarget::ShowSearch => {
                self.focus_search();
                true
            }
            HitTarget::FocusSearch => {
                self.focus_search();
                true
            }
            HitTarget::ClearSearch => {
                self.clear_search();
                true
            }
            HitTarget::ToggleLanguageMenu => {
                self.toggle_menu(OpenMenu::Language);
                true
            }
            HitTarget::ToggleLineEndingMenu => {
                self.toggle_menu(OpenMenu::LineEnding);
                true
            }
            HitTarget::ToggleIndentMenu => {
                self.toggle_menu(OpenMenu::Indent);
                true
            }
            _ => false,
        }
    }

    /// Insert committed Unicode text into the search query.
    pub fn search_insert(&mut self, text: &str) -> bool {
        if text.is_empty() {
            return false;
        }
        if self.search_all_selected {
            self.search_query.clear();
        }
        self.search_query.push_str(text);
        self.search_all_selected = false;
        self.clear_preedit();
        true
    }

    /// Remove the last Unicode scalar from the search query.
    pub fn search_backspace(&mut self) -> bool {
        let changed = if self.search_all_selected && !self.search_query.is_empty() {
            self.search_query.clear();
            true
        } else {
            self.search_query.pop().is_some()
        };
        self.search_all_selected = false;
        if changed {
            self.clear_preedit();
        }
        changed
    }

    /// Clear the search query and active composition.
    pub fn clear_search(&mut self) -> bool {
        let changed = !self.search_query.is_empty() || self.preedit.is_some();
        self.search_query.clear();
        self.search_all_selected = false;
        self.clear_preedit();
        changed
    }

    /// Switch to Search and route keyboard/IME input to its query field.
    pub fn focus_search(&mut self) {
        self.sidebar_visible = true;
        self.sidebar_view = SidebarView::Search;
        self.search_focused = true;
        self.search_all_selected = false;
        self.editor_focused = false;
        self.open_menu = None;
        self.clear_preedit();
    }

    /// Select the whole search query for replacement by the next edit.
    pub fn search_select_all(&mut self) -> bool {
        if !self.search_focused || self.search_query.is_empty() {
            return false;
        }
        let changed = !self.search_all_selected;
        self.search_all_selected = true;
        changed
    }

    pub(crate) const fn search_all_selected(&self) -> bool {
        self.search_all_selected
    }

    /// Dismiss the active popup, or release search focus when no popup is open.
    pub fn dismiss_overlays(&mut self) -> bool {
        if self.open_menu.take().is_some() {
            return true;
        }
        if self.search_focused {
            self.search_focused = false;
            self.search_all_selected = false;
            self.clear_preedit();
            return true;
        }
        false
    }

    fn toggle_menu(&mut self, menu: OpenMenu) {
        self.open_menu = (self.open_menu != Some(menu)).then_some(menu);
        self.search_focused = false;
        self.search_all_selected = false;
        self.clear_preedit();
    }

    fn closest_tab(&self, x: f32) -> Option<(Rect, usize)> {
        self.tab_slots.iter().copied().min_by(|(a, _), (b, _)| {
            let a_distance = (x - (a.x + a.w / 2.0)).abs();
            let b_distance = (x - (b.x + b.w / 2.0)).abs();
            a_distance.total_cmp(&b_distance)
        })
    }

    pub(crate) fn tab_drag(&self) -> Option<(usize, usize, bool)> {
        self.tab_drag
            .map(|drag| (drag.from, drag.target, drag.started))
    }

    /// Set active IME preedit text and cursor/selection byte range.
    pub fn set_preedit(&mut self, text: String, cursor: Option<(usize, usize)>) {
        if text.is_empty() {
            self.preedit = None;
        } else {
            self.preedit = Some(Preedit { text, cursor });
        }
    }

    /// Clear active IME composition.
    pub fn clear_preedit(&mut self) {
        self.preedit = None;
    }

    /// Request that the next draw scroll the active caret into view.
    ///
    /// Use this after edits, cursor navigation, or selecting/creating a block.
    /// It is intentionally one-shot so ordinary redraws do not undo manual
    /// wheel scrolling.
    pub fn request_reveal_caret(&mut self) {
        self.reveal_caret = true;
    }

    /// Immediately scroll the active caret into the editor viewport.
    ///
    /// Returns whether the scroll position changed. This uses the same block
    /// geometry as painting and recomputes the maximum after every edit.
    pub fn ensure_caret_visible(&mut self, renderer: &UiRenderer, model: &dyn UiModel) -> bool {
        let Some(caret) = active_caret_content_rect(model, self) else {
            return false;
        };
        let (width, height) = renderer.logical_size();
        let layout = self.layout(width, height);
        let view_height = layout.editor_viewport.h;
        if view_height <= 0.0 {
            return false;
        }
        let maximum = (document_content_height(model, self) - view_height).max(0.0);
        self.max_scroll_y = maximum;
        let margin = 4.0;
        let mut next = self.scroll_y;
        if caret.y - margin < next {
            next = caret.y - margin;
        } else if caret.bottom() + margin > next + view_height {
            next = caret.bottom() + margin - view_height;
        }
        next = next.clamp(0.0, maximum);
        if (next - self.scroll_y).abs() <= f32::EPSILON {
            return false;
        }
        self.scroll_y = next;
        true
    }

    /// Active caret rectangle from the last successfully painted frame.
    ///
    /// Coordinates are logical window coordinates and can be passed to
    /// Winit's IME cursor-area API after converting to its logical position
    /// and size types.
    pub fn caret_rect(&self) -> Option<Rect> {
        self.caret_rect
    }

    /// Draw using the renderer's current window or offscreen target.
    ///
    /// Successful draws refresh hit regions and both scroll extents. The
    /// renderer image remains available through [`UiRenderer::image`] for an
    /// offscreen target.
    pub fn draw(
        &mut self,
        renderer: &mut UiRenderer,
        model: &dyn UiModel,
        save_status: &str,
    ) -> bool {
        if std::mem::take(&mut self.reveal_caret) {
            self.ensure_caret_visible(renderer, model);
        }
        renderer.set_theme(self.theme);
        let (width, height) = renderer.logical_size();
        let layout = self.layout(width, height);
        let mut result: Option<DrawOutput> = None;
        let drawn = renderer.draw(|frame| {
            result = Some(draw_shell(frame, &layout, model, self, save_status));
        });
        if let Some(result) = result {
            self.hits = result.hits;
            self.tab_slots = result.tab_slots;
            self.max_scroll_y = result.max_scroll_y;
            self.max_sidebar_scroll_y = result.max_sidebar_scroll_y;
            self.caret_rect = result.caret_rect;
            self.overlay_hit_start = result.overlay_hit_start;
            self.scroll_y = self.scroll_y.clamp(0.0, self.max_scroll_y);
            self.sidebar_scroll_y = self.sidebar_scroll_y.clamp(0.0, self.max_sidebar_scroll_y);
            self.last_tree = layout.tree;
        }
        drawn
    }

    /// Hit regions from the last successfully painted frame.
    pub fn hit_regions(&self) -> &[HitRegion] {
        &self.hits
    }

    /// Maximum scroll of the main block viewport from the last drawn frame.
    pub fn max_scroll_y(&self) -> f32 {
        self.max_scroll_y
    }

    /// Maximum scroll of the sidebar content from the last drawn frame.
    pub fn max_sidebar_scroll_y(&self) -> f32 {
        self.max_sidebar_scroll_y
    }
}

fn is_overlay_action(action: HitTarget) -> bool {
    matches!(
        action,
        HitTarget::ToggleSettingsMenu
            | HitTarget::ToggleLanguageMenu
            | HitTarget::ToggleLineEndingMenu
            | HitTarget::ToggleIndentMenu
            | HitTarget::NewDocument
            | HitTarget::ReopenClosedDocument
            | HitTarget::ShowAllDocuments
            | HitTarget::SetLanguage(_)
            | HitTarget::SetLineEnding(_)
            | HitTarget::SetIndent(_)
    )
}

fn is_menu_toggle(action: HitTarget) -> bool {
    matches!(
        action,
        HitTarget::ToggleSettingsMenu
            | HitTarget::ToggleLanguageMenu
            | HitTarget::ToggleLineEndingMenu
            | HitTarget::ToggleIndentMenu
    )
}

fn is_settings_selection(action: HitTarget) -> bool {
    matches!(action, HitTarget::ToggleSidebar | HitTarget::ToggleTheme)
}

fn is_menu_selection(action: HitTarget) -> bool {
    matches!(
        action,
        HitTarget::NewDocument
            | HitTarget::ReopenClosedDocument
            | HitTarget::ShowAllDocuments
            | HitTarget::SetLanguage(_)
            | HitTarget::SetLineEnding(_)
            | HitTarget::SetIndent(_)
    )
}

fn is_editor_action(action: HitTarget) -> bool {
    matches!(
        action,
        HitTarget::SelectDocument(_)
            | HitTarget::SelectBlock(_)
            | HitTarget::NewBlock
            | HitTarget::EditorPosition { .. }
            | HitTarget::SelectSearchResult(_)
    )
}

impl Default for ShellState {
    fn default() -> Self {
        Self::new(ThemeMode::Dark)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{MockModel, MockText};

    #[test]
    fn constructor_sets_interactive_defaults() {
        let state = ShellState::new(ThemeMode::Light);
        assert_eq!(state.theme, ThemeMode::Light);
        assert!(state.sidebar_visible);
        assert!(state.editor_focused);
        assert!(state.caret_visible);
        assert_eq!(state.sidebar_width, DEFAULT_SIDEBAR_WIDTH);
    }

    #[test]
    fn local_actions_toggle_shell_state() {
        let mut state = ShellState::default();
        assert!(state.apply_local(HitTarget::ToggleSidebar));
        assert!(!state.sidebar_visible);
        assert!(state.apply_local(HitTarget::ToggleTheme));
        assert_eq!(state.theme, ThemeMode::Light);
        assert!(!state.apply_local(HitTarget::NewBlock));
    }

    #[test]
    fn empty_preedit_clears_composition() {
        let mut state = ShellState::default();
        state.set_preedit("拼".to_owned(), Some((3, 3)));
        assert!(state.preedit.is_some());
        state.set_preedit(String::new(), None);
        assert!(state.preedit.is_none());
    }

    #[test]
    fn selected_search_query_is_replaced_or_deleted_as_a_unit() {
        let mut state = ShellState {
            sidebar_visible: false,
            ..ShellState::default()
        };
        state.focus_search();
        assert!(state.sidebar_visible);
        assert!(state.search_insert("中文 query"));
        assert!(state.search_select_all());
        assert!(state.search_insert("替换"));
        assert_eq!(state.search_query, "替换");
        assert!(state.search_select_all());
        assert!(state.search_backspace());
        assert!(state.search_query.is_empty());

        assert!(state.search_insert("a界"));
        assert!(state.search_backspace());
        assert_eq!(state.search_query, "a");
    }

    #[test]
    fn popup_menus_are_mutually_exclusive_and_escape_dismisses_them() {
        let mut state = ShellState::default();
        assert!(state.apply_local(HitTarget::ToggleSettingsMenu));
        assert_eq!(state.open_menu, Some(OpenMenu::Settings));
        assert!(state.apply_local(HitTarget::ToggleSettingsMenu));
        assert_eq!(state.open_menu, None);
        assert!(state.apply_local(HitTarget::ToggleSettingsMenu));
        assert!(state.apply_local(HitTarget::ToggleLanguageMenu));
        assert_eq!(state.open_menu, Some(OpenMenu::Language));
        assert!(state.apply_local(HitTarget::ToggleIndentMenu));
        assert_eq!(state.open_menu, Some(OpenMenu::Indent));
        assert!(state.dismiss_overlays());
        assert_eq!(state.open_menu, None);
        assert!(!state.dismiss_overlays());
    }

    #[test]
    fn settings_rows_win_over_content_but_base_controls_only_dismiss() {
        let model = MockModel::mixed();
        let mut state = ShellState::default();
        let mut renderer = UiRenderer::offscreen(800.0, 500.0, 1.0, state.theme)
            .expect("offscreen renderer must load the platform fonts");

        assert!(state.apply_local(HitTarget::ToggleSettingsMenu));
        assert!(state.draw(&mut renderer, &model, "Saved"));
        let new_document = state
            .hit_regions()
            .iter()
            .find(|(_, action)| *action == HitTarget::NewDocument)
            .map(|(rect, _)| *rect)
            .expect("top bar must expose a new-document button");
        assert_eq!(
            state.pointer_down(
                new_document.x + new_document.w / 2.0,
                new_document.y + new_document.h / 2.0,
            ),
            None
        );
        assert_eq!(state.open_menu, None);

        assert!(state.apply_local(HitTarget::ToggleSettingsMenu));
        assert!(state.draw(&mut renderer, &model, "Saved"));
        let theme_hits = state
            .hit_regions()
            .iter()
            .filter(|(_, action)| *action == HitTarget::ToggleTheme)
            .map(|(rect, _)| *rect)
            .collect::<Vec<_>>();
        assert_eq!(theme_hits.len(), 2);

        let direct_theme = theme_hits[0];
        assert_eq!(
            state.pointer_down(
                direct_theme.x + direct_theme.w / 2.0,
                direct_theme.y + direct_theme.h / 2.0,
            ),
            None
        );
        assert_eq!(state.open_menu, None);
        assert_eq!(state.theme, ThemeMode::Dark);

        assert!(state.apply_local(HitTarget::ToggleSettingsMenu));
        assert!(state.draw(&mut renderer, &model, "Saved"));
        let settings_theme = state
            .hit_regions()
            .iter()
            .rev()
            .find(|(_, action)| *action == HitTarget::ToggleTheme)
            .map(|(rect, _)| *rect)
            .expect("settings menu must expose a theme row");
        let action = state.pointer_down(
            settings_theme.x + settings_theme.w / 2.0,
            settings_theme.y + settings_theme.h / 2.0,
        );
        assert_eq!(action, Some(HitTarget::ToggleTheme));
        assert_eq!(state.open_menu, None);
        assert!(state.apply_local(action.expect("painted menu row must be actionable")));
        assert_eq!(state.theme, ThemeMode::Light);
    }

    #[test]
    fn leaving_window_cancels_an_in_progress_tab_drag() {
        let mut state = ShellState {
            pointer: Some((30.0, 20.0)),
            tab_drag: Some(TabDrag {
                from: 0,
                target: 1,
                start_x: 10.0,
                start_y: 20.0,
                started: true,
            }),
            ..ShellState::default()
        };
        assert!(state.pointer_left());
        assert!(state.pointer.is_none());
        assert!(state.tab_drag.is_none());
        assert!(state.pointer_up(50.0, 20.0).is_none());
    }

    #[test]
    fn caret_reveal_is_one_shot_and_does_not_override_manual_wheel() {
        let content = (0..80)
            .map(|line| format!("line {line}"))
            .collect::<Vec<_>>()
            .join("\n");
        let mut model = MockModel::mixed();
        model.documents[0].blocks[0].text.clone_from(&content);
        model.documents[0].blocks[0].revision = 2;
        model.editor_text = MockText(content);
        model.editor_revision = 2;
        model.selection = crate::SelectionView::cursor(crate::TextPosition::new(79, 7));
        let mut state = ShellState::default();
        let mut renderer = UiRenderer::offscreen(800.0, 500.0, 1.0, state.theme)
            .expect("offscreen renderer must load the platform fonts");

        state.request_reveal_caret();
        assert!(state.draw(&mut renderer, &model, "Saved"));
        let revealed = state.scroll_y;
        assert!(revealed > 0.0);
        assert!(state.caret_rect().is_some());

        assert!(state.wheel(120.0));
        let manually_scrolled = state.scroll_y;
        assert!(manually_scrolled < revealed);
        assert!(state.draw(&mut renderer, &model, "Saved"));
        assert_eq!(state.scroll_y, manually_scrolled);

        state.request_reveal_caret();
        assert!(state.draw(&mut renderer, &model, "Saved"));
        assert!(state.scroll_y > manually_scrolled);
    }
}
