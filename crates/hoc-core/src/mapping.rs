//! The mapping engine: turns a [`Ds4State`] plus a [`Profile`] into a
//! virtual Xbox 360 report ready for ViGEm.
//!
//! Three kinds of input can be mapped:
//!
//! * The 18 physical buttons ([`Ds4Button`]).
//! * Three virtual touchpad inputs: left zone, right zone, two-finger.
//! * (Axis-to-button bindings and gyro virtual buttons are on the roadmap.)
//!
//! The XInput button bit values, stick scaling and default DS4→X360 layout
//! mirror the original `Xbox360OutDevice` / `ControlService` code.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::profile::Profile;
use crate::state::{Ds4Button, Ds4State};

// ---------------------------------------------------------------------------
// XInput side
// ---------------------------------------------------------------------------

/// XUSB (Xbox 360) button bit values.
pub mod xinput {
    pub const DPAD_UP: u16 = 0x0001;
    pub const DPAD_DOWN: u16 = 0x0002;
    pub const DPAD_LEFT: u16 = 0x0004;
    pub const DPAD_RIGHT: u16 = 0x0008;
    pub const START: u16 = 0x0010;
    pub const BACK: u16 = 0x0020;
    pub const LEFT_THUMB: u16 = 0x0040;
    pub const RIGHT_THUMB: u16 = 0x0080;
    pub const LEFT_SHOULDER: u16 = 0x0100;
    pub const RIGHT_SHOULDER: u16 = 0x0200;
    pub const GUIDE: u16 = 0x0400;
    pub const A: u16 = 0x1000;
    pub const B: u16 = 0x2000;
    pub const X: u16 = 0x4000;
    pub const Y: u16 = 0x8000;
}

/// Mappable XInput outputs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum XButton {
    A,
    B,
    X,
    Y,
    Lb,
    Rb,
    Back,
    Start,
    Guide,
    L3,
    R3,
    DpadUp,
    DpadDown,
    DpadLeft,
    DpadRight,
    /// Input passes through to nothing (dead key).
    None,
}

impl XButton {
    /// Everything a combo box offers.
    pub const ALL: [XButton; 16] = [
        XButton::A,
        XButton::B,
        XButton::X,
        XButton::Y,
        XButton::Lb,
        XButton::Rb,
        XButton::Back,
        XButton::Start,
        XButton::Guide,
        XButton::L3,
        XButton::R3,
        XButton::DpadUp,
        XButton::DpadDown,
        XButton::DpadLeft,
        XButton::DpadRight,
        XButton::None,
    ];

    pub fn label(&self) -> &'static str {
        match self {
            XButton::A => "A",
            XButton::B => "B",
            XButton::X => "X",
            XButton::Y => "Y",
            XButton::Lb => "LB",
            XButton::Rb => "RB",
            XButton::Back => "Back",
            XButton::Start => "Start",
            XButton::Guide => "Guide",
            XButton::L3 => "L3",
            XButton::R3 => "R3",
            XButton::DpadUp => "Dpad Up",
            XButton::DpadDown => "Dpad Down",
            XButton::DpadLeft => "Dpad Left",
            XButton::DpadRight => "Dpad Right",
            XButton::None => "None",
        }
    }

    pub fn from_label(s: &str) -> Option<XButton> {
        XButton::ALL.iter().copied().find(|b| b.label().eq_ignore_ascii_case(s))
    }

    /// The XUSB report bit, `0` for [`XButton::None`].
    pub fn bit(&self) -> u16 {
        match self {
            XButton::A => xinput::A,
            XButton::B => xinput::B,
            XButton::X => xinput::X,
            XButton::Y => xinput::Y,
            XButton::Lb => xinput::LEFT_SHOULDER,
            XButton::Rb => xinput::RIGHT_SHOULDER,
            XButton::Back => xinput::BACK,
            XButton::Start => xinput::START,
            XButton::Guide => xinput::GUIDE,
            XButton::L3 => xinput::LEFT_THUMB,
            XButton::R3 => xinput::RIGHT_THUMB,
            XButton::DpadUp => xinput::DPAD_UP,
            XButton::DpadDown => xinput::DPAD_DOWN,
            XButton::DpadLeft => xinput::DPAD_LEFT,
            XButton::DpadRight => xinput::DPAD_RIGHT,
            XButton::None => 0,
        }
    }
}

// ---------------------------------------------------------------------------
// Inputs (physical + virtual)
// ---------------------------------------------------------------------------

/// Anything that can be remapped onto an XInput output.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MappableInput {
    Button(Ds4Button),
    TouchLeft,
    TouchRight,
    TouchMulti,
}

/// Touchpad resolution constants (from the original `DS4Touchpad`).
pub const TOUCHPAD_X_MAX: u16 = 1919;
/// 40% split point for left/right touch zones.
const TOUCH_SPLIT: u16 = TOUCHPAD_X_MAX * 2 / 5;

impl MappableInput {
    /// Every mappable input in display order.
    pub fn all() -> Vec<MappableInput> {
        let mut v: Vec<MappableInput> = Ds4Button::ALL.iter().map(|b| MappableInput::Button(*b)).collect();
        v.push(MappableInput::TouchLeft);
        v.push(MappableInput::TouchRight);
        v.push(MappableInput::TouchMulti);
        v
    }

    pub fn label(&self) -> &'static str {
        match self {
            MappableInput::Button(b) => b.label(),
            MappableInput::TouchLeft => "Touch Left",
            MappableInput::TouchRight => "Touch Right",
            MappableInput::TouchMulti => "Touch Multi",
        }
    }

    /// Whether this input is currently held.
    pub fn active(&self, s: &Ds4State) -> bool {
        match self {
            MappableInput::Button(b) => s.button(*b),
            MappableInput::TouchLeft => s.touch0.active && s.touch0.x < TOUCH_SPLIT,
            MappableInput::TouchRight => s.touch0.active && s.touch0.x >= TOUCH_SPLIT,
            MappableInput::TouchMulti => s.touch0.active && s.touch1.active,
        }
    }
}

/// Override table: input label -> output label.
///
/// Stored as string maps for transparent, hand-editable TOML:
///
/// ```toml
/// [mapping]
/// Cross = "B"
/// Circle = "A"
/// ```
///
/// Inputs missing from the table fall back to the DS4 default layout.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ButtonMap {
    /// Input label -> XInput output label.
    pub entries: BTreeMap<String, String>,
}

impl ButtonMap {
    /// Output for an input honouring overrides then defaults.
    pub fn output_for(&self, input: MappableInput) -> XButton {
        let label = input.label();
        if let Some(out_label) = self.entries.get(label) {
            if let Some(x) = XButton::from_label(out_label) {
                return x;
            }
        }
        default_output(input)
    }

    /// Set or clear an override.
    pub fn set(&mut self, input: MappableInput, out: XButton) {
        if out == default_output(input) {
            self.entries.remove(input.label());
        } else {
            self.entries.insert(input.label().to_string(), out.label().to_string());
        }
    }
}

/// The stock DS4 -> Xbox 360 layout (from the original `ConvertandSendReport`).
pub fn default_output(input: MappableInput) -> XButton {
    match input {
        MappableInput::Button(Ds4Button::Triangle) => XButton::Y,
        MappableInput::Button(Ds4Button::Circle) => XButton::B,
        MappableInput::Button(Ds4Button::Cross) => XButton::A,
        MappableInput::Button(Ds4Button::Square) => XButton::X,
        MappableInput::Button(Ds4Button::L1) => XButton::Lb,
        MappableInput::Button(Ds4Button::R1) => XButton::Rb,
        MappableInput::Button(Ds4Button::L3) => XButton::L3,
        MappableInput::Button(Ds4Button::R3) => XButton::R3,
        MappableInput::Button(Ds4Button::Share) => XButton::Back,
        MappableInput::Button(Ds4Button::Options) => XButton::Start,
        MappableInput::Button(Ds4Button::Ps) => XButton::Guide,
        MappableInput::Button(Ds4Button::DpadUp) => XButton::DpadUp,
        MappableInput::Button(Ds4Button::DpadDown) => XButton::DpadDown,
        MappableInput::Button(Ds4Button::DpadLeft) => XButton::DpadLeft,
        MappableInput::Button(Ds4Button::DpadRight) => XButton::DpadRight,
        _ => XButton::None,
    }
}

// ---------------------------------------------------------------------------
// Report building
// ---------------------------------------------------------------------------

/// A virtual XUSB report for one pad.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct XInputReport {
    pub buttons: u16,
    pub left_trigger: u8,
    pub right_trigger: u8,
    pub thumb_lx: i16,
    pub thumb_ly: i16,
    pub thumb_rx: i16,
    pub thumb_ry: i16,
}

impl XInputReport {
    /// Apply a profile to a state, filling this report.
    ///
    /// Mirrors `Xbox360OutDevice.ConvertandSendReport`.
    pub fn apply(&mut self, state: &Ds4State, profile: &Profile) {
        // Buttons: physical + virtual touch inputs, remapped.
        self.buttons = 0;
        for input in MappableInput::all() {
            if input.active(state) {
                self.buttons |= input_output_bit(profile, input);
            }
        }

        // Triggers: analog pass-through with per-trigger scale.
        self.left_trigger = scale_trigger(state.l2, profile.triggers.l2_scale);
        self.right_trigger = scale_trigger(state.r2, profile.triggers.r2_scale);

        // Sticks: radial dead zone then DS4 -> XInput axis conversion.
        let (lx, ly) = radial_deadzone(state.lx, state.ly, profile.sticks.left_deadzone);
        self.thumb_lx = axis_from_unit(lx, false);
        self.thumb_ly = axis_from_unit(ly, true);
        let (rx, ry) = radial_deadzone(state.rx, state.ry, profile.sticks.right_deadzone);
        self.thumb_rx = axis_from_unit(rx, false);
        self.thumb_ry = axis_from_unit(ry, true);
    }

    /// All-neutral report (used on disconnect so games see a release).
    pub fn neutral() -> XInputReport {
        XInputReport {
            buttons: 0,
            left_trigger: 0,
            right_trigger: 0,
            thumb_lx: 0,
            thumb_ly: 0,
            thumb_rx: 0,
            thumb_ry: 0,
        }
    }
}

fn input_output_bit(profile: &Profile, input: MappableInput) -> u16 {
    profile.mapping.output_for(input).bit()
}

/// Trigger analog scale: `raw * scale / 100`.
fn scale_trigger(raw: u8, scale: u8) -> u8 {
    let scaled = (raw as u32 * scale as u32) / 100;
    scaled.min(255) as u8
}

/// Radial dead zone.
///
/// `x`/`y` are 0..255 raw axes, `dz` the dead zone radius in raw units
/// (0..127). Returns the normalized pair in -1..=1 (Y still in DS4 sense,
/// up = negative) after pulling the live region to full range.
pub fn radial_deadzone(x: u8, y: u8, dz: u8) -> (f32, f32) {
    let fx = x as f32 - 128.0;
    let fy = y as f32 - 128.0;
    let mag = (fx * fx + fy * fy).sqrt();
    let dzf = (dz as f32).min(127.0);
    let max_r = 127.0 - dzf;
    if mag <= dzf || mag == 0.0 || max_r <= 0.0 {
        return (0.0, 0.0);
    }
    let scale = ((mag - dzf) / max_r).min(1.0);
    let nx = (fx / mag) * scale;
    let ny = (fy / mag) * scale;
    (nx, ny)
}

/// Convert a -1..=1 axis to an XInput i16 with Y flip when requested.
pub fn axis_from_unit(v: f32, flip: bool) -> i16 {
    let mut t = v.clamp(-1.0, 1.0);
    if flip {
        t = -t;
    }
    // Map negative values onto the full -32768..=0 half and positive
    // values onto 0..=32767, keeping the centre exactly at zero.
    let out = if t < 0.0 { t * 32768.0 } else { t * 32767.0 };
    out.round() as i16
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn axis_endpoints() {
        // raw 0 (full up) with flip -> max positive
        assert_eq!(axis_from_unit(-1.0, true), 32767);
        assert_eq!(axis_from_unit(-1.0, false), -32768);
        assert_eq!(axis_from_unit(1.0, false), 32767);
        assert_eq!(axis_from_unit(0.0, false), 0);
    }

    #[test]
    fn deadzone_center_and_edge() {
        // Center inside dead zone.
        let (x, y) = radial_deadzone(128, 128, 10);
        assert_eq!((x, y), (0.0, 0.0));
        // Full right deflection survives and normalizes to 1.
        let (x, _) = radial_deadzone(255, 128, 10);
        assert!((x - 1.0).abs() < 1e-6);
        // Just inside the dead zone.
        let (x, y) = radial_deadzone(132, 128, 10);
        assert_eq!((x, y), (0.0, 0.0));
    }

    #[test]
    fn default_layout() {
        let mut s = Ds4State::default();
        let p = Profile::default();
        let mut r = XInputReport::default();
        // Press Cross only.
        s.set_button(Ds4Button::Cross, true);
        r.apply(&s, &p);
        assert_eq!(r.buttons & xinput::A, xinput::A);
        assert_eq!(r.buttons & !xinput::A, 0);
    }

    #[test]
    fn remap_overrides() {
        let mut s = Ds4State::default();
        let mut p = Profile::default();
        p.mapping.set(MappableInput::Button(Ds4Button::Cross), XButton::B);
        s.set_button(Ds4Button::Cross, true);
        let mut r = XInputReport::default();
        r.apply(&s, &p);
        assert_eq!(r.buttons, xinput::B);
        // Setting back to default removes the override.
        p.mapping.set(MappableInput::Button(Ds4Button::Cross), XButton::A);
        assert!(p.mapping.entries.is_empty());
    }

    #[test]
    fn triggers_scale() {
        assert_eq!(scale_trigger(255, 100), 255);
        assert_eq!(scale_trigger(200, 50), 100);
        assert_eq!(scale_trigger(255, 0), 0);
    }

    #[test]
    fn touch_zones() {
        let mut s = Ds4State::default();
        s.touch0.active = true;
        s.touch0.x = 100; // < 40% of 1919 (767)
        let input = MappableInput::TouchLeft;
        assert!(input.active(&s));
        let right = MappableInput::TouchRight;
        assert!(!right.active(&s));
        s.touch1.active = true;
        assert!(MappableInput::TouchMulti.active(&s));
    }

    #[test]
    fn button_map_toml() {
        let mut map = ButtonMap::default();
        map.set(MappableInput::Button(Ds4Button::Cross), XButton::None);
        let s = toml::to_string(&map).unwrap();
        assert!(s.contains("Cross"));
        let back: ButtonMap = toml::from_str(&s).unwrap();
        assert_eq!(back.output_for(MappableInput::Button(Ds4Button::Cross)), XButton::None);
        assert_eq!(back.output_for(MappableInput::Button(Ds4Button::Triangle)), XButton::Y);
    }
}
