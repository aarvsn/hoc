//! Canonical DualShock 4 input state, one instance per report.
//!
//! Mirrors the fields of `DS4State` from the original DS4Windows C# project,
//! with bitflag representation instead of booleans so the struct stays small
//! enough to copy around at 100+ Hz.

use serde::{Deserialize, Serialize};

/// A single touchpad contact.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TouchPoint {
    pub id: u8,
    pub active: bool,
    pub x: u16,
    pub y: u16,
}

/// Rigid body motion: calibrated gyroscope (deg/s) and accelerometer (G).
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Motion {
    pub ang_vel_pitch: f64,
    pub ang_vel_yaw: f64,
    pub ang_vel_roll: f64,
    pub accel_x_g: f64,
    pub accel_y_g: f64,
    pub accel_z_g: f64,
}

/// Transport the pad is attached through.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ConnectionType {
    /// Wired USB connection, 64-byte input reports (`0x01`).
    Usb,
    /// Bluetooth connection, 78-byte input reports (`0x11`, CRC protected).
    Bt,
    /// Sony USB Wireless Adapter. Transported over USB framing.
    #[serde(rename = "sonywa")]
    SonyWa,
}

/// Physical face buttons, dpad, shoulders and system buttons of the DS4.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Ds4Button {
    Square,
    Cross,
    Circle,
    Triangle,
    DpadUp,
    DpadDown,
    DpadLeft,
    DpadRight,
    L1,
    R1,
    L2,
    R2,
    L3,
    R3,
    Share,
    Options,
    Ps,
    TouchButton,
}

impl Ds4Button {
    /// All buttons in a stable, human-friendly order.
    pub const ALL: [Ds4Button; 18] = [
        Ds4Button::Square,
        Ds4Button::Cross,
        Ds4Button::Circle,
        Ds4Button::Triangle,
        Ds4Button::DpadUp,
        Ds4Button::DpadDown,
        Ds4Button::DpadLeft,
        Ds4Button::DpadRight,
        Ds4Button::L1,
        Ds4Button::R1,
        Ds4Button::L2,
        Ds4Button::R2,
        Ds4Button::L3,
        Ds4Button::R3,
        Ds4Button::Share,
        Ds4Button::Options,
        Ds4Button::Ps,
        Ds4Button::TouchButton,
    ];

    /// Short human-readable label used by the GUI and config files.
    pub fn label(&self) -> &'static str {
        match self {
            Ds4Button::Square => "Square",
            Ds4Button::Cross => "Cross",
            Ds4Button::Circle => "Circle",
            Ds4Button::Triangle => "Triangle",
            Ds4Button::DpadUp => "Dpad Up",
            Ds4Button::DpadDown => "Dpad Down",
            Ds4Button::DpadLeft => "Dpad Left",
            Ds4Button::DpadRight => "Dpad Right",
            Ds4Button::L1 => "L1",
            Ds4Button::R1 => "R1",
            Ds4Button::L2 => "L2",
            Ds4Button::R2 => "R2",
            Ds4Button::L3 => "L3",
            Ds4Button::R3 => "R3",
            Ds4Button::Share => "Share",
            Ds4Button::Options => "Options",
            Ds4Button::Ps => "PS",
            Ds4Button::TouchButton => "Touch Click",
        }
    }

    /// Parse from the exact human-readable label (inverse of [`Self::label`]).
    pub fn from_label(s: &str) -> Option<Ds4Button> {
        Ds4Button::ALL.iter().copied().find(|b| b.label().eq_ignore_ascii_case(s))
    }
}

/// One complete DS4 input report, post-parse.
///
/// Axis values keep the raw 0..255 HID range; consumers scale them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Ds4State {
    /// Left stick X, 0..255, 128 centered.
    pub lx: u8,
    /// Left stick Y, 0..255, 128 centered.
    pub ly: u8,
    /// Right stick X, 0..255, 128 centered.
    pub rx: u8,
    /// Right stick Y, 0..255, 128 centered.
    pub ry: u8,
    /// Left trigger pressure, 0..255.
    pub l2: u8,
    /// Right trigger pressure, 0..255.
    pub r2: u8,
    /// Face / dpad / shoulder / system button bitmap. Includes the digital
    /// trigger bits (L2/R2), PS and touch-click — see [`Ds4Button`].
    pub buttons: u32,

    /// First touchpad contact.
    pub touch0: TouchPoint,
    /// Second touchpad contact.
    pub touch1: TouchPoint,
    /// Touchpad packet counter, incremented by the pad.
    pub touch_packet_counter: u8,

    /// Calibrated motion, `None` when calibration data was unavailable.
    pub motion: Option<Motion>,
    /// Monotonic motion timestamp, microseconds.
    pub total_micro_sec: u64,
    /// Report timestamp from the pad, 16-bit units.
    pub ds4_timestamp: u16,

    /// Battery charge 0..100 percent.
    pub battery: u8,
    /// `true` while the pad is charging over USB.
    pub charging: bool,
    /// Number of input reports processed since connection.
    pub packet_counter: u32,
    /// Controller frame counter (bits 2..7 of input byte 7).
    pub frame_counter: u8,
}

impl Ds4State {
    /// Query one face/dpad/shoulder button.
    pub fn button(&self, b: Ds4Button) -> bool {
        self.buttons & (1 << (b.bit_index())) != 0
    }

    /// Clear or set one button (used by mapping and test harnesses).
    pub fn set_button(&mut self, b: Ds4Button, on: bool) {
        if on {
            self.buttons |= 1 << b.bit_index();
        } else {
            self.buttons &= !(1 << b.bit_index());
        }
    }
}

/// Internal bit positions for [`Ds4State::buttons`].
trait BitIndex {
    fn bit_index(&self) -> u32;
}

impl BitIndex for Ds4Button {
    fn bit_index(&self) -> u32 {
        match self {
            Ds4Button::Square => 0,
            Ds4Button::Cross => 1,
            Ds4Button::Circle => 2,
            Ds4Button::Triangle => 3,
            Ds4Button::DpadUp => 4,
            Ds4Button::DpadDown => 5,
            Ds4Button::DpadLeft => 6,
            Ds4Button::DpadRight => 7,
            Ds4Button::L1 => 8,
            Ds4Button::R1 => 9,
            Ds4Button::L3 => 10,
            Ds4Button::R3 => 11,
            Ds4Button::Options => 12,
            Ds4Button::Share => 13,
            Ds4Button::L2 => 14,
            Ds4Button::R2 => 15,
            Ds4Button::Ps => 16,
            Ds4Button::TouchButton => 17,
        }
    }
}
