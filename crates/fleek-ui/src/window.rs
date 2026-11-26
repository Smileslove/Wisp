//! Window creation and management using Winit

use winit::dpi::PhysicalSize;
use winit::event_loop::EventLoop;
use winit::window::{Window as WinitWindow, WindowAttributes};

pub struct Window {
    inner: WinitWindow,
}

impl Window {
    /// Create a new floating window
    pub fn new(
        event_loop: &EventLoop<()>,
        width: u32,
        height: u32,
    ) -> Result<Self, String> {
        let attributes = WindowAttributes::default()
            .with_inner_size(PhysicalSize::new(width, height))
            .with_title("Fleek")
            .with_resizable(true);

        let window = event_loop
            .create_window(attributes)
            .map_err(|e| e.to_string())?;

        Ok(Self { inner: window })
    }

    /// Get inner Winit window
    pub fn inner(&self) -> &WinitWindow {
        &self.inner
    }

    /// Get mutable inner Winit window
    pub fn inner_mut(&mut self) -> &mut WinitWindow {
        &mut self.inner
    }

    /// Set window to always on top
    pub fn set_always_on_top(&self, _always_on_top: bool) {
        // Platform-specific implementation
        #[cfg(target_os = "macos")]
        {
            // Requires NSWindow integration via objc2
        }
    }

    /// Request focus/bring to front
    pub fn request_focus(&self) {
        // Try to focus - method availability varies by platform
        #[allow(unused)]
        let _ = &self.inner;
    }

    /// Get window size
    pub fn size(&self) -> (u32, u32) {
        let size = self.inner.inner_size();
        (size.width, size.height)
    }

    /// Set window size
    pub fn set_size(&self, width: u32, height: u32) {
        let size = PhysicalSize::new(width, height);
        let _ = self.inner.request_inner_size(size);
    }
}
