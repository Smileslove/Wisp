//! Keyboard input handling and hotkey management

use winit::event::ElementState;
use winit::event::KeyEvent;
use winit::keyboard::{KeyCode, PhysicalKey, ModifiersState};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InputEvent {
    KeyPress(KeyCode),
    KeyRelease(KeyCode),
    HotkeyTriggered,
}

pub struct InputHandler {
    modifiers: ModifiersState,
    hotkey_code: KeyCode,
    hotkey_mods: ModifiersState,
}

impl InputHandler {
    pub fn new() -> Self {
        Self {
            modifiers: ModifiersState::empty(),
            hotkey_code: if cfg!(target_os = "macos") {
                KeyCode::KeyD // Cmd+Shift+D
            } else {
                KeyCode::KeyD // Ctrl+Shift+D
            },
            hotkey_mods: ModifiersState::SHIFT
                | (if cfg!(target_os = "macos") {
                    ModifiersState::SUPER
                } else {
                    ModifiersState::CONTROL
                }),
        }
    }

    /// Update modifiers state from ModifiersChanged event
    pub fn update_modifiers(&mut self, modifiers: ModifiersState) {
        self.modifiers = modifiers;
    }

    /// Process a key event
    pub fn handle_key_event(&mut self, event: &KeyEvent) -> Option<InputEvent> {
        match event.state {
            ElementState::Pressed => {
                // Check for hotkey
                if self._is_hotkey(event) {
                    return Some(InputEvent::HotkeyTriggered);
                }

                if let PhysicalKey::Code(code) = event.physical_key {
                    return Some(InputEvent::KeyPress(code));
                }
            }
            ElementState::Released => {
                if let PhysicalKey::Code(code) = event.physical_key {
                    return Some(InputEvent::KeyRelease(code));
                }
            }
        }

        None
    }

    fn _is_hotkey(&self, event: &KeyEvent) -> bool {
        if let PhysicalKey::Code(code) = event.physical_key {
            code == self.hotkey_code && self.modifiers == self.hotkey_mods
        } else {
            false
        }
    }
}

impl Default for InputHandler {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_input_handler_creation() {
        let handler = InputHandler::new();
        assert_eq!(handler.modifiers, ModifiersState::empty());
    }
}
