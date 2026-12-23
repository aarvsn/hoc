//! `hoc-win` — Windows-only integration layer for Hoc.
//!
//! Everything that talks to the operating system lives here:
//!
//! * [`vigem`] — dynamic FFI binding to `ViGEmClient.dll` (the ViGEmBus
//!   user-space client) to create virtual Xbox 360 controllers and feed
//!   them reports, including rumble feedback callbacks.
//! * [`kbmouse`] — raw Win32 `SendInput` / cursor helpers used by
//!   touchpad-as-mouse, gyro-as-mouse, macros and press-key actions.
//! * [`foreground`] — foreground process name lookup used by auto-profiles.
//!
//! HID device access itself is provided by the `hidapi` crate and wrapped
//! by the app crate's service, which uses `hidapi`'s device list plus the
//! known-device table from `hoc-core`.
//!
//! Hoc is Windows-only: on any other target this crate compiles to nothing
//! (and the GUI crate refuses to build).

#![cfg(windows)]

pub mod foreground;
pub mod kbmouse;
pub mod vigem;

use std::ffi::c_void;

/// Opaque ViGEm client handle (`PVIGEM_CLIENT`).
pub type VigemClientHandle = *mut c_void;
/// Opaque ViGEm target handle (`PVIGEM_TARGET`).
pub type VigemTargetHandle = *mut c_void;

/// ViGEm error codes (`VIGEM_ERROR`). Only the values Hoc branches on are
/// listed; everything non-zero is reported as an opaque code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VigemError {
    None,
    BusNotFound,
    BusVersionMismatch,
    TargetAlreadyConnected,
    TargetNotConnected,
    Other(u32),
}

impl VigemError {
    /// Decode the raw `VIGEM_ERROR` u32 from the C API.
    pub fn from_raw(raw: u32) -> VigemError {
        // VIGEM_ERROR values from vigemClient.h:
        // 0x20000001 BUS_NOT_FOUND, 0x20000002 BUS_VERSION_MISMATCH,
        // 0x20000003 TARGET_ALREADY_CONNECTED ... (unofficial codes vary)
        match raw {
            0 => VigemError::None,
            x if x == 0x2000_0001 => VigemError::BusNotFound,
            x if x == 0x2000_0002 => VigemError::BusVersionMismatch,
            x if x == 0x2000_0003 => VigemError::TargetAlreadyConnected,
            x if x == 0x2000_0004 => VigemError::TargetNotConnected,
            x => VigemError::Other(x),
        }
    }

    pub fn is_ok(&self) -> bool {
        matches!(self, VigemError::None)
    }
}
