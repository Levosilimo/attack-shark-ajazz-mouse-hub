//! Button functions. The original software keeps an internal "function id"
//! per button and translates it to three firmware bytes through a lookup
//! table (0x41d498 in the shipped binary). Both are reproduced here.

use serde::{Deserialize, Serialize};

/// Function id for "keyboard key / combination" (bytes come from the binding).
pub const FUNC_SHORTCUT: u8 = 0x10;
/// Function id for "run macro" (macro slot = button index + 1).
pub const FUNC_MACRO: u8 = 0x11;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ButtonAction {
    /// Any fixed function from [`ACTION_CATALOG`].
    Function { id: u8 },
    /// Keyboard key with HID modifier bitmask (1 Ctrl, 2 Shift, 4 Alt, 8 Win).
    Shortcut { modifiers: u8, key: u8 },
    /// Plays the macro stored for this button.
    Macro,
    /// Slot not bound to any action (`00 00 00`).
    Unassigned,
}

impl ButtonAction {
    pub fn from_func_id(id: u8) -> Self {
        match id {
            FUNC_SHORTCUT => Self::Shortcut { modifiers: 0, key: 0 },
            FUNC_MACRO => Self::Macro,
            id => Self::Function { id },
        }
    }

    pub fn func_id(&self) -> u8 {
        match self {
            Self::Function { id } => *id,
            Self::Shortcut { .. } => FUNC_SHORTCUT,
            Self::Macro => FUNC_MACRO,
            Self::Unassigned => 0,
        }
    }

    /// Inverse of [`Self::firmware_bytes`] (used when reading back from the
    /// device). Predefined shortcuts such as Ctrl+C decode to their function.
    pub fn from_firmware(fw: [u8; 3]) -> Self {
        if fw == [0, 0, 0] {
            return Self::Unassigned;
        }
        if let Some((id, _)) = FIRMWARE_TABLE.iter().find(|(id, b)| *b == fw && *id != FUNC_SHORTCUT) {
            return Self::from_func_id(*id);
        }
        match fw[0] {
            0x11 => Self::Shortcut { modifiers: fw[1], key: fw[2] },
            0x12 => Self::Macro,
            b0 => FIRMWARE_TABLE
                .iter()
                .find(|(_, b)| b[0] == b0)
                .map(|(id, _)| Self::from_func_id(*id))
                .unwrap_or(Self::Function { id: 0 }),
        }
    }

    /// Three bytes written for this button in the key-map report (0x08).
    pub fn firmware_bytes(&self, slot: usize) -> [u8; 3] {
        if matches!(self, Self::Unassigned) {
            return [0, 0, 0];
        }
        let mut b = lookup(self.func_id());
        match self {
            Self::Shortcut { modifiers, key } => {
                b[1] = *modifiers;
                b[2] = *key;
            }
            Self::Macro => {
                b[1] = 0;
                b[2] = slot as u8 + 1;
            }
            Self::Function { .. } | Self::Unassigned => {}
        }
        b
    }
}

/// Firmware translation table: function id -> 3 bytes.
/// Transcribed verbatim from the shipped binary (63 entries).
pub const FIRMWARE_TABLE: [(u8, [u8; 3]); 63] = [
    (0x00, [0x01, 0, 0]),
    (0x01, [0x02, 0, 0]),
    (0x02, [0x03, 0, 0]),
    (0x03, [0x04, 0, 0]),
    (0x04, [0x06, 0, 0]),
    (0x05, [0x05, 0, 0]),
    (0x09, [0x07, 0, 0]),
    (0x0A, [0x08, 0, 0]),
    (0x0B, [0x09, 0, 0]),
    (0x0C, [0x0A, 0, 0]),
    (0x0D, [0x0B, 0, 0]),
    (0x0E, [0x0C, 0, 0]),
    (0x06, [0x0D, 0, 0]),
    (0x07, [0x0E, 0, 0]),
    (0x08, [0x0F, 0, 0]),
    (0x10, [0x11, 0, 0]),
    (0x11, [0x12, 0, 0]),
    (0x13, [0x13, 0, 0]),
    (0x73, [0x14, 0, 0]),
    (0x15, [0x2B, 0, 0]),
    (0x16, [0x10, 0, 0x03]),
    (0x17, [0x29, 0, 0x03]),
    (0x36, [0x34, 0, 0]),
    (0x37, [0x35, 0, 0]),
    (0x38, [0x36, 0, 0]),
    (0x34, [0x3C, 0, 0]),
    (0x40, [0x15, 0, 0]),
    (0x43, [0x16, 0, 0]),
    (0x44, [0x17, 0, 0]),
    (0x41, [0x18, 0, 0]),
    (0x42, [0x19, 0, 0]),
    (0x47, [0x1A, 0, 0]),
    (0x45, [0x1B, 0, 0]),
    (0x46, [0x1C, 0, 0]),
    (0x58, [0x1D, 0, 0]),
    (0x57, [0x1E, 0, 0]),
    (0x51, [0x11, 0x03, 0x12]),
    (0x52, [0x20, 0, 0]),
    (0x53, [0x21, 0, 0]),
    (0x54, [0x22, 0, 0]),
    (0x59, [0x23, 0, 0]),
    (0x55, [0x24, 0, 0]),
    (0x50, [0x25, 0, 0]),
    (0x56, [0x26, 0, 0]),
    (0x20, [0x11, 0x01, 0x1B]),
    (0x21, [0x11, 0x01, 0x06]),
    (0x22, [0x11, 0x01, 0x19]),
    (0x23, [0x11, 0x01, 0x12]),
    (0x2F, [0x11, 0x01, 0x11]),
    (0x24, [0x11, 0x01, 0x16]),
    (0x29, [0x11, 0x01, 0x13]),
    (0x25, [0x11, 0x01, 0x09]),
    (0x26, [0x11, 0x01, 0x1C]),
    (0x27, [0x11, 0x01, 0x1D]),
    (0x30, [0x11, 0x01, 0x2E]),
    (0x31, [0x11, 0x01, 0x2D]),
    (0x28, [0x11, 0x01, 0x04]),
    (0x2B, [0x11, 0x04, 0x2B]),
    (0x2C, [0x11, 0x08, 0x07]),
    (0x2A, [0x11, 0x04, 0x3D]),
    (0x2D, [0x11, 0x08, 0x15]),
    (0x2E, [0x11, 0x08, 0x0F]),
    (0x32, [0x11, 0x0A, 0x16]),
];

/// Same semantics as the original loop: last match wins, no match -> zeros.
pub fn lookup(id: u8) -> [u8; 3] {
    FIRMWARE_TABLE.iter().rev().find(|(f, _)| *f == id).map(|(_, b)| *b).unwrap_or([0; 3])
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct ActionInfo {
    pub id: u8,
    /// Stable i18n key used by the UI.
    pub key: &'static str,
    pub category: &'static str,
    /// false = present in the firmware table but not reachable from the
    /// original menu; meaning inferred, use with care.
    pub confirmed: bool,
}

const fn a(id: u8, key: &'static str, category: &'static str) -> ActionInfo {
    ActionInfo { id, key, category, confirmed: true }
}
const fn u(id: u8, key: &'static str, category: &'static str) -> ActionInfo {
    ActionInfo { id, key, category, confirmed: false }
}

/// Menu entries of the original app (`ms_1_menu.xml`) with their ids
/// (recovered from the menu handler at 0x412860).
pub const ACTION_CATALOG: &[ActionInfo] = &[
    a(0x01, "left_click", "mouse"),
    a(0x02, "right_click", "mouse"),
    a(0x03, "wheel_click", "mouse"),
    a(0x04, "forward", "mouse"),
    a(0x05, "backward", "mouse"),
    a(0x09, "double_click", "mouse"),
    a(0x0A, "fire_button", "mouse"),
    a(0x16, "easy_aim", "mouse"),
    a(0x0B, "scroll_up", "mouse"),
    a(0x0C, "scroll_down", "mouse"),
    a(0x0D, "tilt_left", "mouse"),
    a(0x0E, "tilt_right", "mouse"),
    a(0x00, "button_off", "mouse"),
    a(0x06, "dpi_cycle", "dpi"),
    a(0x07, "dpi_up", "dpi"),
    a(0x08, "dpi_down", "dpi"),
    a(0x17, "led_loop", "dpi"),
    a(0x10, "shortcut", "keyboard"),
    a(0x11, "macro", "keyboard"),
    a(0x40, "media_player", "media"),
    a(0x41, "play_pause", "media"),
    a(0x42, "media_stop", "media"),
    a(0x43, "previous_track", "media"),
    a(0x44, "next_track", "media"),
    a(0x45, "volume_up", "media"),
    a(0x46, "volume_down", "media"),
    a(0x47, "mute", "media"),
    a(0x50, "browser_home", "browser"),
    a(0x51, "browser_favorites", "browser"),
    a(0x52, "browser_forward", "browser"),
    a(0x53, "browser_backward", "browser"),
    a(0x54, "browser_stop", "browser"),
    a(0x55, "browser_refresh", "browser"),
    a(0x56, "browser_search", "browser"),
    a(0x57, "email", "system"),
    a(0x58, "calculator", "system"),
    a(0x59, "my_computer", "system"),
    a(0x20, "cut", "edit"),
    a(0x21, "copy", "edit"),
    a(0x22, "paste", "edit"),
    a(0x23, "open", "edit"),
    a(0x24, "save", "edit"),
    a(0x25, "find", "edit"),
    a(0x26, "redo", "edit"),
    u(0x27, "undo", "edit"),
    a(0x28, "select_all", "edit"),
    a(0x29, "print", "edit"),
    u(0x2F, "new", "edit"),
    u(0x30, "zoom_in", "edit"),
    u(0x31, "zoom_out", "edit"),
    a(0x2A, "close_window", "system"),
    a(0x2B, "swap_windows", "system"),
    a(0x2C, "show_desktop", "system"),
    a(0x2D, "run_command", "system"),
    a(0x2E, "lock_pc", "system"),
    a(0x32, "screen_capture", "system"),
    u(0x36, "profile_cycle", "advanced"),
    u(0x37, "profile_up", "advanced"),
    u(0x38, "profile_down", "advanced"),
    u(0x34, "factory_0x34", "advanced"),
    u(0x13, "factory_0x13", "advanced"),
    u(0x15, "factory_0x15", "advanced"),
    u(0x73, "factory_0x73", "advanced"),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcut_overrides_bytes() {
        let a = ButtonAction::Shortcut { modifiers: 0x01, key: 0x06 };
        assert_eq!(a.firmware_bytes(3), [0x11, 0x01, 0x06]);
    }

    #[test]
    fn macro_uses_slot_number() {
        assert_eq!(ButtonAction::Macro.firmware_bytes(4), [0x12, 0x00, 0x05]);
    }

    #[test]
    fn unknown_id_is_zero() {
        assert_eq!(lookup(0xEE), [0, 0, 0]);
    }

    #[test]
    fn unassigned_roundtrips_zeros() {
        assert_eq!(ButtonAction::from_firmware([0, 0, 0]), ButtonAction::Unassigned);
        assert_eq!(ButtonAction::Unassigned.firmware_bytes(7), [0, 0, 0]);
    }
}
