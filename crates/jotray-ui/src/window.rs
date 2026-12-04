// SPDX-License-Identifier: Apache-2.0
//
// Window attributes are adapted from Winc at commit
// d92e169e1ad59ee0512ce444d9adfd29a1ac541d,
// crates/winc-app/src/app/lifecycle/events.rs. Modifications: Jotray title and
// minimum size, with the native lifecycle kept in the executable crate.

//! Native window creation for the Winc-rendered shell.

use std::sync::Arc;
use winit::dpi::{LogicalSize, PhysicalPosition};
use winit::event_loop::ActiveEventLoop;
use winit::window::{Window as WinitWindow, WindowAttributes, WindowLevel};

const MIN_VISIBLE_OVERLAP_X: i64 = 120;
const MIN_VISIBLE_OVERLAP_Y: i64 = 80;

/// Return whether a window rectangle has enough overlap with at least one
/// monitor to remain reachable by the user.
pub fn position_is_visible_on_monitors(
    pos: (i32, i32),
    size: (u32, u32),
    monitors: &[(i32, i32, u32, u32)],
) -> bool {
    if monitors.is_empty() {
        return true;
    }
    let wx1 = i64::from(pos.0);
    let wy1 = i64::from(pos.1);
    let wx2 = wx1.saturating_add(i64::from(size.0.max(1)));
    let wy2 = wy1.saturating_add(i64::from(size.1.max(1)));
    monitors.iter().any(|&(mx, my, mw, mh)| {
        let mx1 = i64::from(mx);
        let my1 = i64::from(my);
        let mx2 = mx1.saturating_add(i64::from(mw));
        let my2 = my1.saturating_add(i64::from(mh));
        let overlap_w = wx2.min(mx2) - wx1.max(mx1);
        let overlap_h = wy2.min(my2) - wy1.max(my1);
        let min_w = MIN_VISIBLE_OVERLAP_X.min(i64::from(size.0.max(1)));
        let min_h = MIN_VISIBLE_OVERLAP_Y.min(i64::from(size.1.max(1)));
        overlap_w >= min_w && overlap_h >= min_h
    })
}

/// Jotray-owned wrapper around the native Winit window.
pub struct Window {
    inner: Arc<WinitWindow>,
}

impl Window {
    /// Create a resizable native window with a 640×420 logical minimum.
    ///
    /// macOS uses a transparent, full-size content title bar so Winc's top
    /// islands occupy the native title-bar row while the traffic lights remain
    /// system-owned.
    pub fn new(event_loop: &ActiveEventLoop, width: u32, height: u32) -> Result<Self, String> {
        Self::new_at(event_loop, width, height, None)
    }

    /// Create a resizable native window and optionally restore a saved
    /// physical outer position when it still overlaps an active monitor.
    pub fn new_at(
        event_loop: &ActiveEventLoop,
        width: u32,
        height: u32,
        position: Option<(i32, i32)>,
    ) -> Result<Self, String> {
        let width = width.max(640);
        let height = height.max(420);
        let attributes = WindowAttributes::default()
            .with_inner_size(LogicalSize::new(width, height))
            .with_min_inner_size(LogicalSize::new(640_u32, 420_u32))
            .with_title("Jotray")
            .with_resizable(true);
        #[cfg(target_os = "macos")]
        let attributes = {
            use winit::platform::macos::WindowAttributesExtMacOS;
            attributes
                .with_titlebar_transparent(true)
                .with_title_hidden(true)
                .with_fullsize_content_view(true)
        };

        let window = event_loop
            .create_window(attributes)
            .map_err(|e| e.to_string())?;

        if let Some((x, y)) = position {
            let monitors: Vec<(i32, i32, u32, u32)> = event_loop
                .available_monitors()
                .map(|monitor| {
                    let pos = monitor.position();
                    let size = monitor.size();
                    (pos.x, pos.y, size.width, size.height)
                })
                .collect();
            let physical_size = window.outer_size();
            if position_is_visible_on_monitors(
                (x, y),
                (physical_size.width, physical_size.height),
                &monitors,
            ) {
                window.set_outer_position(PhysicalPosition::new(x, y));
            }
        }

        Ok(Self {
            inner: Arc::new(window),
        })
    }

    /// Show or hide the native window.
    pub fn set_visible(&self, visible: bool) {
        self.inner.set_visible(visible);
    }

    /// Minimize or restore the native window.
    pub fn set_minimized(&self, minimized: bool) {
        self.inner.set_minimized(minimized);
    }

    /// Return whether the native window is currently minimized.
    pub fn is_minimized(&self) -> bool {
        self.inner.is_minimized().unwrap_or(false)
    }

    /// Return the current physical outer position when available.
    pub fn outer_position(&self) -> Option<(i32, i32)> {
        self.inner.outer_position().ok().map(|pos| (pos.x, pos.y))
    }

    /// Get inner Winit window.
    pub fn inner(&self) -> &WinitWindow {
        &self.inner
    }

    /// Share the native window handle with the CPU surface.
    pub fn shared(&self) -> Arc<WinitWindow> {
        Arc::clone(&self.inner)
    }

    /// Set window to always on top.
    ///
    pub fn set_always_on_top(&self, always_on_top: bool) {
        self.inner.set_window_level(if always_on_top {
            WindowLevel::AlwaysOnTop
        } else {
            WindowLevel::Normal
        });
    }

    /// Request focus and bring the window to the front when permitted.
    pub fn request_focus(&self) {
        self.inner.focus_window();
    }

    /// Get the physical inner size.
    pub fn size(&self) -> (u32, u32) {
        let size = self.inner.inner_size();
        (size.width, size.height)
    }

    /// Request a logical inner size.
    pub fn set_size(&self, width: u32, height: u32) {
        let size = LogicalSize::new(width, height);
        let _ = self.inner.request_inner_size(size);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_position_requires_visible_monitor_overlap() {
        let monitors = [(0, 0, 1920, 1080)];
        assert!(position_is_visible_on_monitors(
            (100, 100),
            (900, 700),
            &monitors
        ));
        assert!(position_is_visible_on_monitors(
            (-700, 100),
            (900, 700),
            &monitors
        ));
        assert!(!position_is_visible_on_monitors(
            (-850, 100),
            (900, 700),
            &monitors
        ));
        assert!(!position_is_visible_on_monitors(
            (2500, 100),
            (900, 700),
            &monitors
        ));
        assert!(!position_is_visible_on_monitors(
            (100, 1050),
            (900, 700),
            &monitors
        ));
        assert!(position_is_visible_on_monitors((100, 100), (900, 700), &[]));
    }
}
