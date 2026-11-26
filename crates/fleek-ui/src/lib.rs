//! # Fleek UI
//!
//! GUI layer for Fleek - handles window management, rendering, and user interaction.
//!
//! ## Architecture
//!
//! - `window.rs` - Window creation and event handling (Winit)
//! - `renderer.rs` - Text rendering with Swash
//! - `input.rs` - Keyboard input and hotkey handling
//! - `layout.rs` - UI layout components
//! - `theme.rs` - Theme application and styling

pub mod input;
pub mod layout;
pub mod renderer;
pub mod theme;
pub mod window;

pub use layout::Layout;
pub use renderer::Renderer;
pub use theme::Theme;
pub use window::Window;
