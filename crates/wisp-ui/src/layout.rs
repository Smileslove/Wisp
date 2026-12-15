// SPDX-License-Identifier: GPL-3.0-or-later
//
// Adapted from Winc at commit d92e169e1ad59ee0512ce444d9adfd29a1ac541d:
// crates/winc-app/src/layout.rs and crates/winc-app/src/theme.rs.
// Modifications: reduced Winc's workspace geometry to Wisp's two-island
// notes shell and changed the domain-specific regions to documents/blocks.

//! Logical-pixel geometry shared by painting and pointer hit testing.

use crate::actions::HitTarget;
use crate::geometry::{HitRegion, Rect};

/// Top bar height inside an island.
pub const TOP_BAR: f32 = 40.0;
/// Window-to-island inset.
pub const ISLAND_MARGIN: f32 = 6.0;
/// Gap between the sidebar and editor islands.
pub const ISLAND_GAP: f32 = 6.0;
/// Bottom edge of the top bar.
pub const TOP_BAR_END: f32 = ISLAND_MARGIN + TOP_BAR;
/// Native-style bottom status height.
pub const STATUS_HEIGHT: f32 = 26.0;
/// Default sidebar width.
pub const DEFAULT_SIDEBAR_WIDTH: f32 = 300.0;
/// Smallest useful sidebar width.
pub const MIN_SIDEBAR_WIDTH: f32 = 230.0;
/// Sidebar note-list row height.
pub const ROW_HEIGHT: f32 = 24.0;
/// Tree indentation per level.
pub const TREE_INDENT: f32 = 16.0;
/// Document tab height.
pub const TAB_HEIGHT: f32 = 26.0;
/// Gap between document tabs.
pub const TAB_GAP: f32 = 4.0;
/// Main top-bar button size.
pub const BUTTON: f32 = 28.0;
/// Small toolbar button size.
pub const BUTTON_SMALL: f32 = 24.0;
/// Row/button corner radius.
pub const RADIUS_ROW: f32 = 6.0;
/// Capsule-tab corner radius.
pub const RADIUS_TAB: f32 = 8.0;
/// Sidebar/editor island corner radius.
pub const RADIUS_ISLAND: f32 = 10.0;
/// Editor code font size.
pub const CODE_FONT: f32 = 14.0;
/// General UI font size, tuned to the supplied WinC reference's monospaced labels.
pub const UI_FONT: f32 = 14.0;
/// Secondary UI font size.
pub const UI_FONT_SMALL: f32 = UI_FONT - 1.0;
/// Default editor line-height multiplier in percent (170 = 1.7x).
pub const DEFAULT_LINE_HEIGHT_PERCENT: u32 = 170;
/// Minimum configurable editor line-height multiplier in percent (120 = 1.2x).
pub const MIN_LINE_HEIGHT_PERCENT: u32 = 120;
/// Maximum configurable editor line-height multiplier in percent (250 = 2.5x).
pub const MAX_LINE_HEIGHT_PERCENT: u32 = 250;
/// Step size for editor line-height adjustments in percent (10 = 0.1x).
pub const LINE_HEIGHT_PERCENT_STEP: u32 = 10;
/// Default editor line-height ratio.
pub const LINE_HEIGHT_RATIO: f32 = DEFAULT_LINE_HEIGHT_PERCENT as f32 / 100.0;
/// Default code line height in logical pixels.
pub const LINE_HEIGHT: f32 = CODE_FONT * LINE_HEIGHT_RATIO;
/// Vertical breathing room before a block's first editor line.
pub const BLOCK_TOP_PAD: f32 = 0.0;
/// Vertical breathing room after a block's last line.
pub const BLOCK_BOTTOM_PAD: f32 = 0.0;

/// Minimum configurable interface font size.
pub const MIN_UI_FONT_SIZE: u32 = 10;
/// Maximum configurable interface font size.
pub const MAX_UI_FONT_SIZE: u32 = 24;

/// Font and control geometry derived from the configured interface size.
///
/// A size of 14 reproduces the original WinC-derived geometry exactly. Larger
/// controls grow by the font-size delta, keeping the shell compact while
/// leaving enough vertical room for the selected face.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShellMetrics {
    /// Clamped interface font size in logical pixels.
    pub ui_font_size: f32,
    /// Secondary interface font size in logical pixels.
    pub ui_font_small: f32,
    /// Ratio between the configured size and the default 14-pixel size.
    pub scale_factor: f32,
    /// Top bar height.
    pub top_bar_height: f32,
    /// Bottom status bar height.
    pub status_height: f32,
    /// Standard sidebar row height.
    pub row_height: f32,
    /// Capsule tab height.
    pub tab_height: f32,
    /// Gap between document tabs.
    pub tab_gap: f32,
    /// Main square toolbar-button size.
    pub button_size: f32,
    /// Compact square toolbar-button size.
    pub small_button_size: f32,
    /// Popup-menu row height.
    pub menu_row_height: f32,
}

impl ShellMetrics {
    /// Derive shell metrics from an interface size, clamped to 10–24 pixels.
    pub fn new(ui_font_size: u32) -> Self {
        let ui_font_size = ui_font_size.clamp(MIN_UI_FONT_SIZE, MAX_UI_FONT_SIZE) as f32;
        let delta = ui_font_size - UI_FONT;
        let grow = |base: f32| (base + delta).max(ui_font_size + 4.0);
        Self {
            ui_font_size,
            ui_font_small: (ui_font_size - 1.0).max(9.0),
            scale_factor: ui_font_size / UI_FONT,
            top_bar_height: grow(TOP_BAR),
            status_height: grow(STATUS_HEIGHT),
            row_height: grow(ROW_HEIGHT),
            tab_height: grow(TAB_HEIGHT),
            tab_gap: TAB_GAP * (ui_font_size / UI_FONT),
            button_size: grow(BUTTON),
            small_button_size: grow(BUTTON_SMALL),
            menu_row_height: grow(26.0),
        }
    }

    /// Scale a default-14-pixel spacing or dimension proportionally.
    pub fn scale(self, value: f32) -> f32 {
        value * self.scale_factor
    }
}

impl Default for ShellMetrics {
    fn default() -> Self {
        Self::new(UI_FONT as u32)
    }
}

/// Default right edge of macOS traffic lights in logical pixels.
#[cfg(target_os = "macos")]
pub const TRAFFIC_LIGHTS_END: f32 = ISLAND_MARGIN + 14.0 + 23.0 * 2.0 + 14.0;
/// Non-macOS windows do not reserve traffic lights.
#[cfg(not(target_os = "macos"))]
pub const TRAFFIC_LIGHTS_END: f32 = 0.0;

/// Space between the traffic lights and the first visible icon.
pub const TRAFFIC_LIGHTS_GAP: f32 = 16.0;

/// Winc-style two-island shell geometry.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Layout {
    /// Font and control metrics used to construct this layout.
    pub metrics: ShellMetrics,
    /// Logical window width.
    pub width: f32,
    /// Logical window height.
    pub height: f32,
    /// Entire logical window.
    pub window: Rect,
    /// Whether the complete sidebar is visible.
    pub sidebar_visible: bool,
    /// Requested sidebar column width.
    pub sidebar_width: f32,
    /// Sidebar island; empty when hidden.
    pub sidebar: Rect,
    /// Sidebar viewport shared by the flat note list and search results.
    pub tree: Rect,
    /// Sidebar toggle button, fixed beside the traffic lights.
    pub sidebar_button: Rect,
    /// Editor-island top bar.
    pub top_bar: Rect,
    /// Top-bar region available to document tabs.
    pub tabs: Rect,
    /// Editor region below the top bar.
    pub editor: Rect,
    /// Clipped viewport for scrolling note blocks.
    pub editor_viewport: Rect,
    /// Window-bottom status bar.
    pub status: Rect,
}

impl Layout {
    /// Clamp a requested sidebar width using the same font-aware limits as painting.
    pub fn clamped_sidebar_width(width: f32, sidebar_width: f32, ui_font_size: u32) -> f32 {
        let metrics = ShellMetrics::new(ui_font_size);
        let width = width.max(0.0);
        let width_growth = (metrics.ui_font_size - UI_FONT).max(0.0) * 4.0;
        let min_sidebar_width = MIN_SIDEBAR_WIDTH + width_growth;
        let max_sidebar = (width - 320.0 - width_growth).max(min_sidebar_width);
        let hard_max_sidebar = (width - ISLAND_MARGIN).max(0.0);
        sidebar_width
            .max(min_sidebar_width)
            .min(max_sidebar)
            .min(hard_max_sidebar)
            .round()
    }

    /// Compute shell geometry in logical pixels.
    pub fn new(width: f32, height: f32, sidebar_visible: bool, sidebar_width: f32) -> Self {
        Self::with_ui_font_size(
            width,
            height,
            sidebar_visible,
            sidebar_width,
            UI_FONT as u32,
        )
    }

    /// Compute shell geometry using the requested interface font size.
    pub fn with_ui_font_size(
        width: f32,
        height: f32,
        sidebar_visible: bool,
        sidebar_width: f32,
        ui_font_size: u32,
    ) -> Self {
        let metrics = ShellMetrics::new(ui_font_size);
        let width = width.max(0.0);
        let height = height.max(0.0);
        let window = Rect::new(0.0, 0.0, width, height);
        let status_y = (height - metrics.status_height).max(0.0);
        let status = Rect::new(0.0, status_y, width, height - status_y);
        let body_height = status_y;
        let top_bar_end = ISLAND_MARGIN + metrics.top_bar_height;

        let sidebar_width = Self::clamped_sidebar_width(width, sidebar_width, ui_font_size);
        let visible_width = if sidebar_visible { sidebar_width } else { 0.0 };

        let sidebar = if sidebar_visible {
            Rect::new(
                ISLAND_MARGIN,
                ISLAND_MARGIN,
                (sidebar_width - ISLAND_MARGIN - ISLAND_GAP / 2.0).max(0.0),
                (body_height - ISLAND_MARGIN).max(0.0),
            )
        } else {
            Rect::default()
        };
        let tree = if sidebar_visible {
            Rect::new(
                sidebar.x,
                top_bar_end,
                sidebar.w,
                (body_height - top_bar_end).max(0.0),
            )
        } else {
            Rect::default()
        };

        let main_x = (visible_width + ISLAND_GAP / 2.0).max(ISLAND_MARGIN);
        let main_width = (width - ISLAND_MARGIN - main_x).max(0.0);
        let top_bar = Rect::new(main_x, ISLAND_MARGIN, main_width, metrics.top_bar_height);
        let editor = Rect::new(
            main_x,
            top_bar_end,
            main_width,
            (body_height - top_bar_end).max(0.0),
        );
        let editor_viewport = editor.inset(0.0, 0.0);

        let button_x = if TRAFFIC_LIGHTS_END > 0.0 {
            TRAFFIC_LIGHTS_END + TRAFFIC_LIGHTS_GAP - (metrics.button_size - 16.0) / 2.0
        } else {
            ISLAND_MARGIN + 8.0
        };
        let button_y = ISLAND_MARGIN + (metrics.top_bar_height - metrics.button_size) / 2.0;
        let sidebar_button =
            Rect::new(button_x, button_y, metrics.button_size, metrics.button_size);

        let tabs_x = (main_x + metrics.scale(7.0))
            .max(sidebar_button.right() + metrics.tab_gap)
            .min(top_bar.right());
        let tabs = Rect::new(
            tabs_x,
            ISLAND_MARGIN,
            (top_bar.right() - metrics.scale(8.0) - tabs_x).max(0.0),
            metrics.top_bar_height,
        );

        Self {
            metrics,
            width,
            height,
            window,
            sidebar_visible,
            sidebar_width,
            sidebar,
            tree,
            sidebar_button,
            top_bar,
            tabs,
            editor,
            editor_viewport,
            status,
        }
    }

    /// Main editor island, including its top bar.
    pub fn main_island(&self) -> Rect {
        Rect::new(
            self.top_bar.x,
            self.top_bar.y,
            self.top_bar.w,
            (self.status.y - self.top_bar.y).max(0.0),
        )
    }

    /// Top-bar rectangle for a capsule tab.
    pub fn tab_rect(&self, index: usize, width: f32) -> Rect {
        let y = self.top_bar.y + (self.metrics.top_bar_height - self.metrics.tab_height) / 2.0;
        Rect::new(
            self.tabs.x + index as f32 * (width + self.metrics.tab_gap),
            y,
            width,
            self.metrics.tab_height,
        )
    }
}

/// Return the first semantic target containing `(x, y)`.
///
/// Later paint entries take precedence so text-position regions can sit above
/// their containing block regions.
pub fn hit(regions: &[HitRegion], x: f32, y: f32) -> Option<HitTarget> {
    regions
        .iter()
        .rev()
        .find(|(rect, _)| rect.contains(x, y))
        .map(|(_, target)| *target)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visible_sidebar_matches_winc_island_geometry() {
        let layout = Layout::new(1200.0, 800.0, true, 300.0);
        assert_eq!(layout.sidebar, Rect::new(6.0, 6.0, 291.0, 768.0));
        assert_eq!(layout.top_bar, Rect::new(303.0, 6.0, 891.0, 40.0));
        assert_eq!(layout.editor.y, 46.0);
        assert_eq!(layout.tree.y, layout.top_bar.bottom());
        assert_eq!(layout.tree.bottom(), layout.sidebar.bottom());
        assert_eq!(layout.status, Rect::new(0.0, 774.0, 1200.0, 26.0));
        assert_eq!(layout.sidebar.right() + ISLAND_GAP, layout.top_bar.x);
    }

    #[test]
    fn hidden_sidebar_is_removed_instead_of_becoming_a_rail() {
        let layout = Layout::new(1200.0, 800.0, false, 300.0);
        assert_eq!(layout.sidebar, Rect::default());
        assert_eq!(layout.tree, Rect::default());
        assert_eq!(layout.top_bar.x, ISLAND_MARGIN);
        assert_eq!(layout.main_island().right(), 1194.0);
    }

    #[test]
    fn sidebar_width_obeys_winc_minimum() {
        let layout = Layout::new(900.0, 600.0, true, 80.0);
        assert_eq!(layout.sidebar_width, MIN_SIDEBAR_WIDTH);
    }

    #[test]
    fn default_metrics_preserve_winc_geometry() {
        assert_eq!(ShellMetrics::new(14), ShellMetrics::default());
        assert_eq!(ShellMetrics::new(14).top_bar_height, TOP_BAR);
        assert_eq!(ShellMetrics::new(14).status_height, STATUS_HEIGHT);
        assert_eq!(ShellMetrics::new(14).row_height, ROW_HEIGHT);
        assert_eq!(ShellMetrics::new(14).tab_height, TAB_HEIGHT);
    }

    #[test]
    fn maximum_font_grows_controls_and_keeps_narrow_rectangles_valid() {
        let layout = Layout::with_ui_font_size(180.0, 240.0, true, 300.0, 99);
        assert_eq!(layout.metrics.ui_font_size, MAX_UI_FONT_SIZE as f32);
        assert!(layout.top_bar.h > TOP_BAR);
        assert!(layout.status.h > STATUS_HEIGHT);
        assert!(layout.editor.w >= 0.0 && layout.editor.h >= 0.0);
        assert!(layout.tabs.w >= 0.0 && layout.tabs.h >= 0.0);
        assert!(layout.sidebar.right() <= layout.window.right());
        assert!(layout.top_bar.x <= layout.window.right());
        assert!(layout.tabs.x <= layout.top_bar.right());
        assert!(layout.sidebar_button.x >= TRAFFIC_LIGHTS_END);
        assert!(layout.sidebar_button.bottom() <= layout.top_bar.bottom());
    }

    #[test]
    fn later_hit_region_wins() {
        let outer = (Rect::new(0.0, 0.0, 20.0, 20.0), HitTarget::NewBlock);
        let inner = (
            Rect::new(2.0, 2.0, 5.0, 5.0),
            HitTarget::EditorPosition {
                block_index: 2,
                line: 3,
                column: 4,
            },
        );
        assert_eq!(hit(&[outer, inner], 3.0, 3.0), Some(inner.1));
    }
}
