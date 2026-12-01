// SPDX-License-Identifier: Apache-2.0
//
// Window attributes are adapted from Winc at commit
// d92e169e1ad59ee0512ce444d9adfd29a1ac541d,
// crates/winc-app/src/app/lifecycle/events.rs. Modifications: Jotray title and
// minimum size, with the native lifecycle kept in the executable crate.

//! Native window creation for the Winc-rendered shell.

use std::sync::Arc;
use winit::dpi::LogicalSize;
use winit::event_loop::ActiveEventLoop;
use winit::window::{Window as WinitWindow, WindowAttributes, WindowLevel};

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

        Ok(Self {
            inner: Arc::new(window),
        })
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
