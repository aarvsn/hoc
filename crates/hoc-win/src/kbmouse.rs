//! Raw Win32 `SendInput` / cursor helpers used by touchpad-as-mouse,
//! gyro-as-mouse, macros and press-key actions.
//!
//! These are direct `extern "system"` declarations (no `windows` crate
//! dependency) — the layouts below are the stable Win32 ABI.

#![allow(non_camel_case_types)]
#![allow(non_snake_case)]

use std::ffi::c_void;

// ---------------------------------------------------------------------------
// Win32 types and structures
// ---------------------------------------------------------------------------

pub type BOOL = i32;
pub type HANDLE = *mut c_void;
pub type ULONG_PTR = usize;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct POINT {
    pub x: i32,
    pub y: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct MOUSEINPUT {
    pub dx: i32,
    pub dy: i32,
    pub mouseData: u32,
    pub dwFlags: u32,
    pub time: u32,
    pub dwExtraInfo: ULONG_PTR,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct KEYBDINPUT {
    pub wVk: u16,
    pub wScan: u16,
    pub dwFlags: u32,
    pub time: u32,
    pub dwExtraInfo: ULONG_PTR,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct HARDWAREINPUT {
    pub uMsg: u32,
    pub wParamL: u16,
    pub wParamH: u16,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub union INPUT_U {
    pub mi: MOUSEINPUT,
    pub ki: KEYBDINPUT,
    pub hi: HARDWAREINPUT,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct INPUT {
    pub r#type: u32,
    pub u: INPUT_U,
}

// ---------------------------------------------------------------------------
// Event flags
// ---------------------------------------------------------------------------

pub const INPUT_MOUSE: u32 = 0;
pub const INPUT_KEYBOARD: u32 = 1;

pub const MOUSEEVENTF_MOVE: u32 = 0x0001;
pub const MOUSEEVENTF_LEFTDOWN: u32 = 0x0002;
pub const MOUSEEVENTF_LEFTUP: u32 = 0x0004;
pub const MOUSEEVENTF_RIGHTDOWN: u32 = 0x0008;
pub const MOUSEEVENTF_RIGHTUP: u32 = 0x0010;
pub const MOUSEEVENTF_MIDDLEDOWN: u32 = 0x0020;
pub const MOUSEEVENTF_MIDDLEUP: u32 = 0x0040;
pub const MOUSEEVENTF_WHEEL: u32 = 0x0800;

pub const KEYEVENTF_KEYUP: u32 = 0x0002;

/// One wheel notch as Windows expects it (120 per notch).
pub const WHEEL_DELTA: u32 = 120;

// ---------------------------------------------------------------------------
// Virtual key codes (the subset macros and key actions accept)
// ---------------------------------------------------------------------------

/// Common virtual-key names accepted by macros, actions and profiles.
/// Values from WinUser.h.
pub fn vk_from_name(name: &str) -> Option<u16> {
    let upper = name.to_ascii_uppercase();
    // Accept both bare names and VK_ prefixed names.
    let s: &str = upper.strip_prefix("VK_").unwrap_or(&upper);
    Some(match s {
        // Letters and digits: single-character form "A".."Z", "0".."9".
        c if c.len() == 1 && c.as_bytes()[0].is_ascii_alphanumeric() => {
            c.as_bytes()[0] as u16
        }
        // Function keys F1..F24.
        f if f.len() >= 2 && f.starts_with('F') => {
            let n: u16 = f[1..].parse().ok()?;
            if (1..=24).contains(&n) {
                0x6F + n
            } else {
                return None;
            }
        }
        // Modifiers.
        "LSHIFT" => 0xA0,
        "RSHIFT" => 0xA1,
        "LCTRL" => 0xA2,
        "RCTRL" => 0xA3,
        "LALT" => 0xA4,
        "RALT" => 0xA5,
        "SHIFT" => 0x10,
        "CONTROL" => 0x11,
        "MENU" => 0x12,
        // Navigation and editing.
        "ESCAPE" | "ESC" => 0x1B,
        "SPACE" => 0x20,
        "RETURN" | "ENTER" => 0x0D,
        "BACK" | "BACKSPACE" => 0x08,
        "TAB" => 0x09,
        "CAPITAL" | "CAPSLOCK" => 0x14,
        "NUMLOCK" => 0x90,
        "SCROLL" => 0x91,
        "INSERT" => 0x2D,
        "DELETE" | "DEL" => 0x2E,
        "HOME" => 0x24,
        "END" => 0x23,
        "PRIOR" | "PAGEUP" | "PGUP" => 0x21,
        "NEXT" | "PAGEDOWN" | "PGDN" => 0x22,
        "UP" => 0x26,
        "DOWN" => 0x28,
        "LEFT" => 0x25,
        "RIGHT" => 0x27,
        "SNAPSHOT" | "PRTSC" => 0x2C,
        "PAUSE" => 0x13,
        // Media keys.
        "MEDIA_PLAY_PAUSE" => 0xB3,
        "MEDIA_STOP" => 0xB2,
        "MEDIA_NEXT_TRACK" => 0xB0,
        "MEDIA_PREV_TRACK" => 0xB1,
        "VOLUME_MUTE" => 0xAD,
        "VOLUME_DOWN" => 0xAE,
        "VOLUME_UP" => 0xAF,
        // Numpad.
        "NUMPAD0" => 0x60,
        "NUMPAD1" => 0x61,
        "NUMPAD2" => 0x62,
        "NUMPAD3" => 0x63,
        "NUMPAD4" => 0x64,
        "NUMPAD5" => 0x65,
        "NUMPAD6" => 0x66,
        "NUMPAD7" => 0x67,
        "NUMPAD8" => 0x68,
        "NUMPAD9" => 0x69,
        _ => return None,
    })
}

// ---------------------------------------------------------------------------
// extern declarations
// ---------------------------------------------------------------------------

#[link(name = "user32")]
extern "system" {
    fn SendInput(cInputs: u32, pInputs: *const INPUT, cbSize: i32) -> u32;
    fn GetCursorPos(lpPoint: *mut POINT) -> BOOL;
}

// ---------------------------------------------------------------------------
// Safe wrappers
// ---------------------------------------------------------------------------

/// Move the mouse cursor by relative pixels.
pub fn mouse_move(dx: i32, dy: i32) {
    let input = INPUT {
        r#type: INPUT_MOUSE,
        u: INPUT_U {
            mi: MOUSEINPUT {
                dx,
                dy,
                mouseData: 0,
                dwFlags: MOUSEEVENTF_MOVE,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    send_inputs(&[input]);
}

/// Scroll the wheel; positive scrolls down, negative scrolls up.
pub fn mouse_wheel(notches: i32) {
    let amount = (notches as i32).saturating_mul(WHEEL_DELTA as i32);
    let input = INPUT {
        r#type: INPUT_MOUSE,
        u: INPUT_U {
            mi: MOUSEINPUT {
                dx: 0,
                dy: 0,
                mouseData: amount as u32,
                dwFlags: MOUSEEVENTF_WHEEL,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    send_inputs(&[input]);
}

/// Left / right / middle press or release.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseButton {
    Left,
    Right,
    Middle,
}

/// Send a mouse button press (`down == true`) or release.
pub fn mouse_button(button: MouseButton, down: bool) {
    let flags = match (button, down) {
        (MouseButton::Left, true) => MOUSEEVENTF_LEFTDOWN,
        (MouseButton::Left, false) => MOUSEEVENTF_LEFTUP,
        (MouseButton::Right, true) => MOUSEEVENTF_RIGHTDOWN,
        (MouseButton::Right, false) => MOUSEEVENTF_RIGHTUP,
        (MouseButton::Middle, true) => MOUSEEVENTF_MIDDLEDOWN,
        (MouseButton::Middle, false) => MOUSEEVENTF_MIDDLEUP,
    };
    let input = INPUT {
        r#type: INPUT_MOUSE,
        u: INPUT_U {
            mi: MOUSEINPUT {
                dx: 0,
                dy: 0,
                mouseData: 0,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    send_inputs(&[input]);
}

/// Press or release a virtual key.
pub fn key_event(vk: u16, down: bool) {
    let input = INPUT {
        r#type: INPUT_KEYBOARD,
        u: INPUT_U {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: 0,
                dwFlags: if down { 0 } else { KEYEVENTF_KEYUP },
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    send_inputs(&[input]);
}

/// Press a set of keys together, hold for `hold_ms`, release in reverse.
///
/// Blocks the calling (controller worker) thread for `hold_ms` — the same
/// trade-off the original implementation makes for press-key actions.
pub fn tap_keys(vks: &[u16], hold_ms: u64) {
    if vks.is_empty() {
        return;
    }
    for &vk in vks {
        key_event(vk, true);
    }
    std::thread::sleep(std::time::Duration::from_millis(hold_ms));
    for &vk in vks.iter().rev() {
        key_event(vk, false);
    }
}

/// Current cursor position (screen pixels).
pub fn cursor_pos() -> Option<(i32, i32)> {
    let mut p = POINT { x: 0, y: 0 };
    let ok = unsafe { GetCursorPos(&mut p) };
    if ok != 0 {
        Some((p.x, p.y))
    } else {
        None
    }
}

fn send_inputs(inputs: &[INPUT]) {
    if inputs.is_empty() {
        return;
    }
    unsafe {
        SendInput(
            inputs.len() as u32,
            inputs.as_ptr(),
            std::mem::size_of::<INPUT>() as i32,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vk_names() {
        assert_eq!(vk_from_name("A"), Some(0x41));
        assert_eq!(vk_from_name("a"), Some(0x41));
        assert_eq!(vk_from_name("5"), Some(0x35));
        assert_eq!(vk_from_name("F5"), Some(0x74));
        assert_eq!(vk_from_name("VK_F5"), Some(0x74));
        assert_eq!(vk_from_name("VK_LSHIFT"), Some(0xA0));
        assert_eq!(vk_from_name("VK_MEDIA_NEXT_TRACK"), Some(0xB0));
        assert_eq!(vk_from_name("ENTER"), Some(0x0D));
        assert_eq!(vk_from_name("pageup"), Some(0x21));
        assert_eq!(vk_from_name("nope"), None);
        assert_eq!(vk_from_name("F99"), None);
        assert_eq!(vk_from_name("FOO"), None);
    }
}
