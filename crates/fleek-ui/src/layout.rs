// SPDX-License-Identifier: Apache-2.0
//
// Adapted from Winc at commit d92e169e1ad59ee0512ce444d9adfd29a1ac541d:
// crates/winc-app/src/layout.rs and crates/winc-app/src/theme.rs.
// Modifications: reduced Winc's workspace geometry to Fleek's two-island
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
/// Sidebar workspace heading height.
pub const SIDEBAR_HEADER: f32 = 32.0;
/// Sidebar footer height.
pub const SIDEBAR_FOOTER: f32 = 34.0;
/// Default sidebar width.
pub const DEFAULT_SIDEBAR_WIDTH: f32 = 300.0;
/// Smallest useful sidebar width.
pub const MIN_SIDEBAR_WIDTH: f32 = 230.0;
/// Sidebar and tree row height.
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
/// Winc's 13px-to-20px line-height ratio.
pub const LINE_HEIGHT_RATIO: f32 = 20.0 / 13.0;
/// Code line height, rounded to a whole logical pixel.
pub const LINE_HEIGHT: f32 = CODE_FONT * LINE_HEIGHT_RATIO;
/// Height of a block's language separator.
pub const BLOCK_HEADER: f32 = 28.0;
/// Vertical breathing room after a block's last line.
pub const BLOCK_BOTTOM_PAD: f32 = 12.0;
/// Left padding in the editor text column.
pub const TEXT_PAD: f32 = 10.0;
/// Width reserved for line numbers.
pub const GUTTER_WIDTH: f32 = 48.0;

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
    /// Sidebar workspace heading.
    pub sidebar_header: Rect,
    /// Hierarchical document/block tree.
    pub tree: Rect,
    /// Functional theme footer.
    pub sidebar_footer: Rect,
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
    /// Compute shell geometry in logical pixels.
    pub fn new(width: f32, height: f32, sidebar_visible: bool, sidebar_width: f32) -> Self {
        let width = width.max(0.0);
        let height = height.max(0.0);
        let window = Rect::new(0.0, 0.0, width, height);
        let status_y = (height - STATUS_HEIGHT).max(0.0);
        let status = Rect::new(0.0, status_y, width, height - status_y);
        let body_height = status_y;

        let max_sidebar = (width - 320.0).max(MIN_SIDEBAR_WIDTH);
        let sidebar_width = sidebar_width
            .max(MIN_SIDEBAR_WIDTH)
            .min(max_sidebar)
            .round();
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
        let sidebar_header = if sidebar_visible {
            Rect::new(sidebar.x, TOP_BAR_END, sidebar.w, SIDEBAR_HEADER)
        } else {
            Rect::default()
        };
        let sidebar_footer = if sidebar_visible {
            Rect::new(
                sidebar.x,
                (body_height - SIDEBAR_FOOTER).max(sidebar_header.bottom()),
                sidebar.w,
                SIDEBAR_FOOTER.min((body_height - sidebar_header.bottom()).max(0.0)),
            )
        } else {
            Rect::default()
        };
        let tree = if sidebar_visible {
            Rect::new(
                sidebar.x,
                sidebar_header.bottom(),
                sidebar.w,
                (sidebar_footer.y - sidebar_header.bottom()).max(0.0),
            )
        } else {
            Rect::default()
        };

        let main_x = (visible_width + ISLAND_GAP / 2.0).max(ISLAND_MARGIN);
        let main_width = (width - ISLAND_MARGIN - main_x).max(0.0);
        let top_bar = Rect::new(main_x, ISLAND_MARGIN, main_width, TOP_BAR);
        let editor = Rect::new(
            main_x,
            TOP_BAR_END,
            main_width,
            (body_height - TOP_BAR_END).max(0.0),
        );
        let editor_viewport = editor.inset(0.0, 0.0);

        let button_x = if TRAFFIC_LIGHTS_END > 0.0 {
            TRAFFIC_LIGHTS_END + TRAFFIC_LIGHTS_GAP - (BUTTON - 16.0) / 2.0
        } else {
            ISLAND_MARGIN + 8.0
        };
        let button_y = ISLAND_MARGIN + (TOP_BAR - BUTTON) / 2.0;
        let sidebar_button = Rect::new(button_x, button_y, BUTTON, BUTTON);

        let tabs_x = (main_x + 7.0).max(sidebar_button.right() + TAB_GAP);
        let tabs = Rect::new(
            tabs_x,
            ISLAND_MARGIN,
            (top_bar.right() - 8.0 - tabs_x).max(0.0),
            TOP_BAR,
        );

        Self {
            width,
            height,
            window,
            sidebar_visible,
            sidebar_width,
            sidebar,
            sidebar_header,
            tree,
            sidebar_footer,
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
        let y = self.top_bar.y + (TOP_BAR - TAB_HEIGHT) / 2.0;
        Rect::new(
            self.tabs.x + index as f32 * (width + TAB_GAP),
            y,
            width,
            TAB_HEIGHT,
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
