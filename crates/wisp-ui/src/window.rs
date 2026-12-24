// SPDX-License-Identifier: GPL-3.0-or-later
//
// Window attributes are adapted from Winc at commit
// d92e169e1ad59ee0512ce444d9adfd29a1ac541d,
// crates/winc-app/src/app/lifecycle/events.rs. Modifications: Wisp title and
// minimum size, with the native lifecycle kept in the executable crate.

//! Native window creation for the Winc-rendered shell.

use std::sync::Arc;
use winit::dpi::{LogicalSize, PhysicalPosition};
use winit::event_loop::ActiveEventLoop;
use winit::window::{Theme as WinitTheme, Window as WinitWindow, WindowAttributes, WindowLevel};

use crate::ThemeMode;

const MIN_VISIBLE_OVERLAP_X: i64 = 120;
const MIN_VISIBLE_OVERLAP_Y: i64 = 80;

/// Platform-neutral floating-point rectangle used to project a window between screens.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScreenRect {
    /// Horizontal origin.
    pub x: f64,
    /// Vertical origin.
    pub y: f64,
    /// Rectangle width.
    pub width: f64,
    /// Rectangle height.
    pub height: f64,
}

impl ScreenRect {
    /// Construct a screen-space rectangle.
    pub const fn new(x: f64, y: f64, width: f64, height: f64) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    #[cfg(target_os = "macos")]
    fn contains_point(self, px: f64, py: f64) -> bool {
        px >= self.x && px < self.x + self.width && py >= self.y && py < self.y + self.height
    }
}

/// Project `window` onto `target` screen while preserving its relative position
/// within `source` screen when moving across displays.
///
/// - Same screen: keeps the window's existing position and clamps it inside `target`.
/// - Different screen: preserves normalized `(rx, ry)` offsets within the movable
///   span of `source` and clamps size to fit `target`.
/// - Unknown source: centers inside `target`.
pub fn project_window_to_screen(
    window: ScreenRect,
    source: Option<ScreenRect>,
    target: ScreenRect,
) -> ScreenRect {
    let next_w = window.width.min(target.width).max(1.0);
    let next_h = window.height.min(target.height).max(1.0);
    let target_span_x = (target.width - next_w).max(0.0);
    let target_span_y = (target.height - next_h).max(0.0);

    let same_screen = source.is_some_and(|src| {
        (src.x - target.x).abs() < 0.5
            && (src.y - target.y).abs() < 0.5
            && (src.width - target.width).abs() < 0.5
            && (src.height - target.height).abs() < 0.5
    });

    if same_screen {
        let next_x = window.x.clamp(target.x, target.x + target_span_x);
        let next_y = window.y.clamp(target.y, target.y + target_span_y);
        return ScreenRect::new(
            next_x.round(),
            next_y.round(),
            next_w.round(),
            next_h.round(),
        );
    }

    let (rx, ry) = match source {
        Some(src) => {
            let src_span_x = src.width - window.width;
            let src_span_y = src.height - window.height;
            let rx = if src_span_x > 1.0 {
                ((window.x - src.x) / src_span_x).clamp(0.0, 1.0)
            } else {
                0.5
            };
            let ry = if src_span_y > 1.0 {
                ((window.y - src.y) / src_span_y).clamp(0.0, 1.0)
            } else {
                0.5
            };
            (rx, ry)
        }
        None => (0.5, 0.5),
    };

    let next_x = target.x + rx * target_span_x;
    let next_y = target.y + ry * target_span_y;
    ScreenRect::new(
        next_x.round(),
        next_y.round(),
        next_w.round(),
        next_h.round(),
    )
}

/// Configure whether the desktop process appears in the macOS Dock and Cmd+Tab switcher.
///
/// When `visible` is `false`, `NSApplicationActivationPolicy::Accessory` hides the Dock icon
/// and lets pinned windows float over fullscreen Spaces without switching desktops.
/// When `visible` is `true`, `NSApplicationActivationPolicy::Regular` shows the Dock icon.
pub fn set_dock_icon_visible(visible: bool) {
    #[cfg(target_os = "macos")]
    macos::set_dock_icon_visible(visible);
    #[cfg(not(target_os = "macos"))]
    let _ = visible;
}

/// Configure the desktop process for menu-bar / accessory residency on macOS.
///
/// Using `NSApplicationActivationPolicy::Accessory` removes the Dock icon and allows
/// floating windows to appear over fullscreen Spaces without switching desktops.
pub fn configure_accessory_app() {
    set_dock_icon_visible(false);
}

/// Apply the selected runtime application icon style (macOS Dock & Cmd+Tab icon).
pub fn set_app_icon_style(style: crate::AppIconStyle) {
    #[cfg(target_os = "macos")]
    macos::set_app_icon_style(style);
    #[cfg(not(target_os = "macos"))]
    let _ = style;
}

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

/// Wisp-owned wrapper around the native Winit window.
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
            .with_title("Wisp")
            .with_resizable(true)
            .with_visible(false);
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
        #[cfg(target_os = "macos")]
        {
            macos::configure_unified_toolbar(&window);
            macos::keep_title_bar_drags(&window);
            macos::install_direct_ime_insert_hook(&window);
        }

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

    /// Start an OS-managed window drag (used when dragging empty top-bar space).
    pub fn drag_window(&self) {
        let _ = self.inner.drag_window();
    }

    /// Toggle the native maximized / zoomed state (used for title-bar double-clicks).
    pub fn toggle_maximize(&self) {
        self.inner.set_maximized(!self.inner.is_maximized());
    }

    /// Synchronize the native window frame/titlebar appearance with the active Wisp theme.
    pub fn set_theme(&self, theme: ThemeMode) {
        let native = if theme.is_dark() {
            WinitTheme::Dark
        } else {
            WinitTheme::Light
        };
        self.inner.set_theme(Some(native));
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

    /// Set window to always on top (and fullscreen-overlay capable on macOS).
    pub fn set_always_on_top(&self, always_on_top: bool) {
        self.inner.set_window_level(if always_on_top {
            WindowLevel::AlwaysOnTop
        } else {
            WindowLevel::Normal
        });
        #[cfg(target_os = "macos")]
        macos::apply_floating_mode(&self.inner, always_on_top);
    }

    /// Show and bring the window to the front, optionally floating above fullscreen
    /// spaces and following the display that currently contains the mouse cursor.
    pub fn present_popup(&self, always_on_top: bool, follow_cursor_screen: bool) {
        self.set_always_on_top(always_on_top);
        if self.is_minimized() {
            self.set_minimized(false);
        }
        #[cfg(target_os = "macos")]
        {
            if follow_cursor_screen {
                macos::move_to_cursor_screen(&self.inner);
            }
            self.inner.set_visible(true);
            macos::activate_and_order_front(&self.inner);
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = follow_cursor_screen;
            self.inner.set_visible(true);
            self.inner.focus_window();
        }
    }

    /// Hide the window and return focus to the previously active application on macOS.
    pub fn hide_to_background(&self) {
        self.inner.set_visible(false);
        #[cfg(target_os = "macos")]
        macos::hide_application();
    }

    /// Hide the window after focus moved to another application without disturbing
    /// the newly focused app's activation state.
    pub fn hide_without_deactivating(&self) {
        self.inner.set_visible(false);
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

/// Register a wakeup callback invoked on macOS when the system IME commits
/// non-ASCII text directly via `insertText:replacementRange:` without marked
/// preedit text (for example Chinese punctuation such as `。`, `，`, `、` or
/// the macOS Emoji picker).
pub fn set_direct_ime_insert_notifier(notifier: impl Fn() + Send + Sync + 'static) {
    #[cfg(target_os = "macos")]
    macos::set_direct_ime_insert_notifier(notifier);
    #[cfg(not(target_os = "macos"))]
    let _ = notifier;
}

/// Take any pending direct IME text captured on macOS during the current
/// `keyDown:` dispatch (within 50ms), so the matching `KeyboardInput` event
/// can commit the IME text instead of the raw ASCII keystroke.
pub fn take_pending_direct_ime_insert_for_key() -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        macos::take_pending_direct_ime_insert(Some(std::time::Duration::from_millis(50)))
    }
    #[cfg(not(target_os = "macos"))]
    {
        None
    }
}

/// Take any remaining pending direct IME text captured on macOS outside a
/// `keyDown:` event (such as the Emoji picker or dictation).
pub fn take_pending_direct_ime_insert() -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        macos::take_pending_direct_ime_insert(None)
    }
    #[cfg(not(target_os = "macos"))]
    {
        None
    }
}

/// Returns `true` when text delivered to macOS `insertText:replacementRange:`
/// without active marked preedit should be captured as a direct IME commit.
///
/// Ordinary ASCII keystrokes are excluded so `winit`'s `KeyboardInput` path
/// continues to own shortcuts, auto-pairing, and raw key handling.
#[cfg(any(target_os = "macos", test))]
fn should_capture_direct_ime_insert(text: &str) -> bool {
    !text.is_empty() && !text.is_ascii() && !text.chars().all(char::is_control)
}

#[cfg(target_os = "macos")]
mod macos {
    use super::{project_window_to_screen, should_capture_direct_ime_insert, ScreenRect};
    use objc2::ffi::{class_addMethod, class_getInstanceMethod, method_setImplementation};
    use objc2::rc::Retained;
    use objc2::runtime::{AnyClass, AnyObject, Bool, Imp, Sel};
    use objc2::{msg_send, sel, Encode, MainThreadMarker};
    use objc2_app_kit::{
        NSApplication, NSApplicationActivationPolicy, NSEvent, NSFloatingWindowLevel, NSImage,
        NSNormalWindowLevel, NSScreen, NSTitlebarSeparatorStyle, NSToolbar, NSView, NSWindow,
        NSWindowCollectionBehavior, NSWindowToolbarStyle,
    };
    use objc2_foundation::{
        ns_string, NSAttributedString, NSData, NSPoint, NSRange, NSRect, NSSize, NSString,
    };
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use std::ffi::{c_void, CString};
    use std::sync::atomic::{AtomicPtr, Ordering};
    use std::sync::{Mutex, Once};
    use std::time::{Duration, Instant};
    use winit::window::Window as WinitWindow;

    type InsertTextImp = unsafe extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject, NSRange);

    static INSTALL_INSERT_HOOK: Once = Once::new();
    static ORIG_INSERT_TEXT: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
    static PENDING_DIRECT_INSERT: Mutex<Option<(Instant, String)>> = Mutex::new(None);
    static DIRECT_INSERT_NOTIFIER: Mutex<Option<Box<dyn Fn() + Send + Sync>>> = Mutex::new(None);

    pub(super) fn set_direct_ime_insert_notifier(notifier: impl Fn() + Send + Sync + 'static) {
        if let Ok(mut slot) = DIRECT_INSERT_NOTIFIER.lock() {
            *slot = Some(Box::new(notifier));
        }
    }

    pub(super) fn take_pending_direct_ime_insert(max_age: Option<Duration>) -> Option<String> {
        let mut slot = PENDING_DIRECT_INSERT.lock().ok()?;
        let (timestamp, _) = slot.as_ref()?;
        if let Some(limit) = max_age {
            if timestamp.elapsed() > limit {
                return None;
            }
        }
        slot.take().map(|(_, text)| text)
    }

    fn record_direct_ime_insert(text: String) {
        if let Ok(mut slot) = PENDING_DIRECT_INSERT.lock() {
            let now = Instant::now();
            match slot.as_mut() {
                Some((ts, existing)) => {
                    *ts = now;
                    existing.push_str(&text);
                }
                None => {
                    *slot = Some((now, text));
                }
            }
        }
        if let Ok(notifier) = DIRECT_INSERT_NOTIFIER.lock() {
            if let Some(callback) = notifier.as_ref() {
                callback();
            }
        }
    }

    /// Work around winit 0.30's macOS `insertText:replacementRange:` guard that
    /// drops direct commits whenever `hasMarkedText` is `NO` (e.g. Chinese
    /// punctuation like `。`, `，`, `、`, `《》`, `……`, or the Emoji picker).
    pub(super) fn install_direct_ime_insert_hook(window: &WinitWindow) {
        let Some(view) = ns_view_for(window) else {
            return;
        };
        let class = view.class() as *const AnyClass as *mut AnyClass;
        INSTALL_INSERT_HOOK.call_once(|| {
            // SAFETY: `WinitView` implements `NSTextInputClient`'s
            // `insertText:replacementRange:` with signature `(id, NSRange) -> void`.
            unsafe {
                let method = class_getInstanceMethod(class, sel!(insertText:replacementRange:));
                if method.is_null() {
                    return;
                }
                let new_imp = std::mem::transmute::<InsertTextImp, Imp>(swizzled_insert_text);
                if let Some(orig_imp) = method_setImplementation(method, new_imp) {
                    ORIG_INSERT_TEXT.store(orig_imp as *mut c_void, Ordering::Release);
                }
            }
        });
    }

    unsafe extern "C-unwind" fn swizzled_insert_text(
        this: *mut AnyObject,
        cmd: Sel,
        string_obj: *mut AnyObject,
        replacement_range: NSRange,
    ) {
        // SAFETY: `this` is a valid `WinitView` instance on the main thread.
        let has_marked: Bool = unsafe { msg_send![this, hasMarkedText] };
        if !has_marked.as_bool() && !string_obj.is_null() {
            let extracted = unsafe { extract_ns_text(string_obj) };
            if let Some(text) = extracted.filter(|t| should_capture_direct_ime_insert(t)) {
                record_direct_ime_insert(text);
            }
        }
        let orig = ORIG_INSERT_TEXT.load(Ordering::Acquire);
        if !orig.is_null() {
            // SAFETY: `orig` is the original `insertText:replacementRange:` IMP.
            let orig_fn: InsertTextImp = unsafe { std::mem::transmute(orig) };
            unsafe { orig_fn(this, cmd, string_obj, replacement_range) };
        }
    }

    unsafe fn extract_ns_text(string_obj: *mut AnyObject) -> Option<String> {
        use objc2::ClassType;
        let is_attr: Bool =
            unsafe { msg_send![string_obj, isKindOfClass: NSAttributedString::class()] };
        if is_attr.as_bool() {
            let attr = unsafe { &*(string_obj as *const NSAttributedString) };
            Some(attr.string().to_string())
        } else {
            let is_str: Bool = unsafe { msg_send![string_obj, isKindOfClass: NSString::class()] };
            if is_str.as_bool() {
                let ns = unsafe { &*(string_obj as *const NSString) };
                Some(ns.to_string())
            } else {
                None
            }
        }
    }

    pub(super) fn set_dock_icon_visible(visible: bool) {
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        let app = NSApplication::sharedApplication(mtm);
        let policy = if visible {
            NSApplicationActivationPolicy::Regular
        } else {
            NSApplicationActivationPolicy::Accessory
        };
        app.setActivationPolicy(policy);
        if visible {
            #[allow(deprecated)]
            app.activateIgnoringOtherApps(true);
        }
    }

    pub(super) fn set_app_icon_style(style: crate::AppIconStyle) {
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        let png = crate::app_icon::render_app_icon_png(style, 256);
        let data = NSData::with_bytes(&png);
        if let Some(image) = NSImage::initWithData(mtm.alloc(), &data) {
            let app = NSApplication::sharedApplication(mtm);
            // SAFETY: `image` is a valid retained `NSImage` on the main thread.
            unsafe {
                app.setApplicationIconImage(Some(&image));
            }
        }
    }

    fn ns_view_for(window: &WinitWindow) -> Option<&NSView> {
        let handle = window.window_handle().ok()?;
        let RawWindowHandle::AppKit(appkit) = handle.as_raw() else {
            return None;
        };
        // SAFETY: `ns_view` is a live `NSView` pointer owned by the active `WinitWindow`
        // on the main thread for the duration of this call.
        Some(unsafe { &*(appkit.ns_view.as_ptr() as *const NSView) })
    }

    fn ns_window_for(window: &WinitWindow) -> Option<Retained<NSWindow>> {
        ns_view_for(window)?.window()
    }

    /// Attach an empty native Unified `NSToolbar` so macOS centers the traffic
    /// lights cleanly at `y ≈ 26pt, x ≈ 20pt` inside Wisp's 40pt island top bar.
    pub(super) fn configure_unified_toolbar(window: &WinitWindow) {
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        let Some(ns_window) = ns_window_for(window) else {
            return;
        };
        let toolbar = NSToolbar::initWithIdentifier(mtm.alloc(), ns_string!("wisp.titlebar"));
        ns_window.setToolbar(Some(&toolbar));
        ns_window.setToolbarStyle(NSWindowToolbarStyle::Unified);
        ns_window.setTitlebarSeparatorStyle(NSTitlebarSeparatorStyle::None);
    }

    /// Prevent AppKit's transparent titlebar from hijacking tab drags in the top bar.
    ///
    /// Adapted from WinC (`crates/winc-app/src/macos/window.rs`): overriding
    /// `mouseDownCanMoveWindow` to return `NO` lets winit receive drag events on
    /// tabs, while empty titlebar space initiates window movement via `drag_window`.
    pub(super) fn keep_title_bar_drags(window: &WinitWindow) {
        let Some(view) = ns_view_for(window) else {
            return;
        };
        let class: &AnyClass = view.class();
        type CanMoveWindow = extern "C-unwind" fn(*mut AnyObject, Sel) -> Bool;
        extern "C-unwind" fn cannot_move_window(_this: *mut AnyObject, _cmd: Sel) -> Bool {
            Bool::NO
        }
        let Ok(types) = CString::new(format!("{}@:", Bool::ENCODING)) else {
            return;
        };
        // SAFETY: `CanMoveWindow` matches the Objective-C type encoding (`BOOL` return,
        // `self`, `_cmd`). `class_addMethod` is a no-op if the class already defines it.
        unsafe {
            let imp = std::mem::transmute::<CanMoveWindow, Imp>(cannot_move_window);
            let _ = class_addMethod(
                class as *const AnyClass as *mut AnyClass,
                sel!(mouseDownCanMoveWindow),
                imp,
                types.as_ptr(),
            );
        }
    }

    fn to_screen_rect(rect: NSRect) -> ScreenRect {
        ScreenRect::new(
            rect.origin.x,
            rect.origin.y,
            rect.size.width,
            rect.size.height,
        )
    }

    fn to_ns_rect(rect: ScreenRect) -> NSRect {
        NSRect::new(
            NSPoint::new(rect.x, rect.y),
            NSSize::new(rect.width, rect.height),
        )
    }

    pub(super) fn apply_floating_mode(window: &WinitWindow, always_on_top: bool) {
        let Some(ns_window) = ns_window_for(window) else {
            return;
        };
        // Use floating level only when pinned; when unpinned, use normal window
        // level so clicking another app on the same screen naturally covers Wisp
        // while clicking an app on another monitor leaves Wisp visible.
        ns_window.setLevel(if always_on_top {
            NSFloatingWindowLevel
        } else {
            NSNormalWindowLevel
        });
        // Stay on the current Space instead of joining all Spaces, so switching
        // desktops or fullscreen apps never unexpectedly brings Wisp along;
        // `MoveToActiveSpace` moves Wisp to the active Space only when the user
        // explicitly summons it (e.g. via the global hotkey or menu bar).
        ns_window.setCollectionBehavior(
            NSWindowCollectionBehavior::MoveToActiveSpace
                | NSWindowCollectionBehavior::FullScreenAuxiliary
                | NSWindowCollectionBehavior::IgnoresCycle,
        );
        ns_window.setHidesOnDeactivate(false);
    }

    pub(super) fn move_to_cursor_screen(window: &WinitWindow) {
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        let Some(ns_window) = ns_window_for(window) else {
            return;
        };
        let mouse = NSEvent::mouseLocation();
        let screens = NSScreen::screens(mtm);
        let mut target_screen = None;
        for screen in &screens {
            let frame = to_screen_rect(screen.frame());
            if frame.contains_point(mouse.x, mouse.y) {
                target_screen = Some(screen);
                break;
            }
        }
        let Some(target_screen) = target_screen else {
            return;
        };
        let target_visible = to_screen_rect(target_screen.visibleFrame());
        let current_frame = to_screen_rect(ns_window.frame());
        let source_visible = ns_window
            .screen()
            .map(|screen| to_screen_rect(screen.visibleFrame()))
            .or_else(|| {
                let cx = current_frame.x + current_frame.width / 2.0;
                let cy = current_frame.y + current_frame.height / 2.0;
                screens.iter().find_map(|screen| {
                    let frame = to_screen_rect(screen.frame());
                    frame
                        .contains_point(cx, cy)
                        .then(|| to_screen_rect(screen.visibleFrame()))
                })
            });

        let projected = project_window_to_screen(current_frame, source_visible, target_visible);
        if (projected.x - current_frame.x).abs() >= 1.0
            || (projected.y - current_frame.y).abs() >= 1.0
            || (projected.width - current_frame.width).abs() >= 1.0
            || (projected.height - current_frame.height).abs() >= 1.0
        {
            ns_window.setFrame_display(to_ns_rect(projected), false);
        }
    }

    pub(super) fn activate_and_order_front(window: &WinitWindow) {
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        let app = NSApplication::sharedApplication(mtm);
        #[allow(deprecated)]
        app.activateIgnoringOtherApps(true);
        if let Some(ns_window) = ns_window_for(window) {
            ns_window.orderFrontRegardless();
            ns_window.makeKeyAndOrderFront(None);
        }
    }

    pub(super) fn hide_application() {
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        let app = NSApplication::sharedApplication(mtm);
        app.hide(None);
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

    #[test]
    fn project_window_preserves_relative_ratio_across_different_screens() {
        let src = ScreenRect::new(0.0, 0.0, 2000.0, 1000.0);
        let dst = ScreenRect::new(2000.0, 100.0, 1400.0, 900.0);
        // Window at 25% horizontally, 50% vertically within movable span of src.
        // src movable span: x = 1000, y = 400 -> win at (250, 200), size (1000, 600).
        let win = ScreenRect::new(250.0, 200.0, 1000.0, 600.0);
        let projected = project_window_to_screen(win, Some(src), dst);
        // dst movable span: x = 400 -> 2000 + 0.25 * 400 = 2100; y = 300 -> 100 + 0.5 * 300 = 250.
        assert_eq!(projected, ScreenRect::new(2100.0, 250.0, 1000.0, 600.0));
    }

    #[test]
    fn project_window_keeps_same_screen_position_and_clamps_oversized_window() {
        let screen = ScreenRect::new(0.0, 0.0, 1440.0, 900.0);
        let win = ScreenRect::new(120.0, 80.0, 800.0, 600.0);
        assert_eq!(project_window_to_screen(win, Some(screen), screen), win);

        let small = ScreenRect::new(1440.0, 0.0, 700.0, 500.0);
        let clamped = project_window_to_screen(win, Some(screen), small);
        assert_eq!(clamped, ScreenRect::new(1440.0, 0.0, 700.0, 500.0));
    }

    #[test]
    fn direct_ime_insert_filter_captures_chinese_punctuation_and_skips_ascii() {
        for text in [
            "。", "，", "、", "；", "：", "？", "！", "……", "——", "《", "》", "“", "😀",
        ] {
            assert!(
                should_capture_direct_ime_insert(text),
                "should capture {text}"
            );
        }
        for text in ["", ".", ",", "a", " ", "(", "\n", "\t", "\u{001b}"] {
            assert!(
                !should_capture_direct_ime_insert(text),
                "should skip {text:?}"
            );
        }
    }
}
