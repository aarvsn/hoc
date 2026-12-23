//! Controller profiles — the TOML files that describe how one pad behaves.
//!
//! A profile lives in `profiles/<name>.toml` inside the Hoc config
//! directory. Everything that shapes the virtual Xbox 360 output — stick
//! dead zones, button remaps, trigger caps, light bar, rumble scaling,
//! touchpad-as-mouse, gyro-as-mouse and special actions — is stored here.
//!
//! ```
//! use hoc_core::profile::Profile;
//! let toml_src = r#"
//! name = "FPS"
//! [lightbar]
//! mode = "battery"
//! [touchpad]
//! as_mouse = true
//! "#;
//! let p: Profile = toml::from_str(toml_src).unwrap();
//! assert_eq!(p.name, "FPS");
//! assert!(p.touchpad.as_mouse);
//! ```

use serde::{Deserialize, Serialize};

use crate::mapping::ButtonMap;
use crate::state::Ds4Button;

/// Rumble/light-bar/servo settings shared by the whole profile.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    /// Display name (matches the file stem by convention).
    pub name: String,
    /// Stick processing (dead zones, response).
    pub sticks: StickSettings,
    /// Trigger processing.
    pub triggers: TriggerSettings,
    /// Button remaps: DS4 input -> XInput output.
    pub mapping: ButtonMap,
    /// Light bar behaviour.
    pub lightbar: LightbarSettings,
    /// Rumble behaviour.
    pub rumble: RumbleSettings,
    /// Touchpad behaviour.
    pub touchpad: TouchpadSettings,
    /// Gyroscope behaviour.
    pub gyro: GyroSettings,
    /// Special actions bound to button combos.
    pub actions: Vec<crate::actions::SpecialAction>,
}

impl Default for Profile {
    fn default() -> Self {
        Profile {
            name: "Default".into(),
            sticks: StickSettings::default(),
            triggers: TriggerSettings::default(),
            mapping: ButtonMap::default(),
            lightbar: LightbarSettings::default(),
            rumble: RumbleSettings::default(),
            touchpad: TouchpadSettings::default(),
            gyro: GyroSettings::default(),
            actions: Vec::new(),
        }
    }
}

/// Left/right stick processing.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(default)]
pub struct StickSettings {
    /// Radial dead zone for the left stick, in raw 0..127 units.
    pub left_deadzone: u8,
    /// Radial dead zone for the right stick, in raw 0..127 units.
    pub right_deadzone: u8,
}

impl Default for StickSettings {
    fn default() -> Self {
        StickSettings { left_deadzone: 10, right_deadzone: 10 }
    }
}

/// Trigger processing.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(default)]
pub struct TriggerSettings {
    /// Scale L2 analog output by 0..=100 percent.
    pub l2_scale: u8,
    /// Scale R2 analog output by 0..=100 percent.
    pub r2_scale: u8,
}

impl Default for TriggerSettings {
    fn default() -> Self {
        TriggerSettings { l2_scale: 100, r2_scale: 100 }
    }
}

/// Light bar behaviour.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(default)]
pub struct LightbarSettings {
    pub mode: LightbarMode,
    /// Static colour, 0..255 RGB. Used by [`LightbarMode::Static`].
    pub color: [u8; 3],
    /// Flash "on" duration in 2.5 ms units (0 = no flashing).
    pub flash_on: u8,
    /// Flash "off" duration in 2.5 ms units.
    pub flash_off: u8,
}

/// Light bar mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LightbarMode {
    /// Fixed colour from `color`.
    Static,
    /// Colour follows battery charge: red < 20%, orange < 50%, green after.
    /// Charging pads show blue.
    Battery,
    /// Light bar off (pad LEDs still glow dimly on some revisions).
    Off,
}

impl Default for LightbarSettings {
    fn default() -> Self {
        LightbarSettings {
            mode: LightbarMode::Battery,
            color: [0, 64, 255],
            flash_on: 0,
            flash_off: 0,
        }
    }
}

/// Rumble behaviour.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(default)]
pub struct RumbleSettings {
    /// Forward rumble from the virtual controller at all.
    pub enabled: bool,
    /// Right/light motor output, 0..=100 percent.
    pub right_scale: u8,
    /// Left/heavy motor output, 0..=100 percent.
    pub left_scale: u8,
}

impl Default for RumbleSettings {
    fn default() -> Self {
        RumbleSettings { enabled: true, right_scale: 100, left_scale: 100 }
    }
}

/// Touchpad behaviour.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(default)]
pub struct TouchpadSettings {
    /// One finger steers the mouse cursor; touch click = left mouse button.
    pub as_mouse: bool,
    /// Pixels per full touchpad width for cursor movement (higher = faster).
    pub sensitivity: f32,
    /// Two-finger tap sends a right mouse click.
    pub two_finger_tap_right_click: bool,
}

impl Default for TouchpadSettings {
    fn default() -> Self {
        TouchpadSettings {
            as_mouse: true,
            sensitivity: 1.5,
            two_finger_tap_right_click: true,
        }
    }
}

/// Gyroscope behaviour.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct GyroSettings {
    /// Turning the pad steers the mouse cursor.
    pub as_mouse: bool,
    /// Multiplier applied to yaw/pitch, 1.0 = 1 px per deg/s per report.
    pub sensitivity: f32,
    /// Invert vertical axis.
    pub invert_y: bool,
    /// Only steer while this button is held (label; `None` = always on).
    pub active_button: Option<String>,
}

impl Default for GyroSettings {
    fn default() -> Self {
        GyroSettings { as_mouse: false, sensitivity: 1.0, invert_y: false, active_button: None }
    }
}

impl Profile {
    /// Parse a profile from TOML text.
    pub fn from_toml_str(src: &str) -> Result<Profile, toml::de::Error> {
        toml::from_str(src)
    }

    /// Serialize back to pretty TOML.
    pub fn to_toml_string(&self) -> Result<String, toml::ser::Error> {
        toml::to_string_pretty(self)
    }

    /// Sanitize a name for use as a file stem.
    pub fn safe_name(name: &str) -> String {
        let cleaned: String = name
            .chars()
            .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' || c == ' ' { c } else { '_' })
            .collect();
        let trimmed = cleaned.trim();
        if trimmed.is_empty() || !trimmed.chars().any(|c| c.is_alphanumeric()) {
            "Unnamed".into()
        } else {
            trimmed.into()
        }
    }

    /// Resolve the gyro activation button, if configured.
    pub fn gyro_active_button(&self) -> Option<Ds4Button> {
        self.gyro
            .active_button
            .as_deref()
            .and_then(Ds4Button::from_label)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_profile_roundtrip() {
        let p = Profile::default();
        let s = p.to_toml_string().unwrap();
        let back: Profile = Profile::from_toml_str(&s).unwrap();
        assert_eq!(back.name, p.name);
        assert_eq!(back.sticks.left_deadzone, p.sticks.left_deadzone);
        assert_eq!(back.lightbar.mode, p.lightbar.mode);
    }

    #[test]
    fn partial_toml_uses_defaults() {
        let src = r#"
            name = "Game"
            [gyro]
            as_mouse = true
            sensitivity = 2.5
        "#;
        let p: Profile = toml::from_str(src).unwrap();
        assert_eq!(p.name, "Game");
        assert!(p.gyro.as_mouse);
        assert_eq!(p.gyro.sensitivity, 2.5);
        // untouched sections fell back to defaults
        assert!(p.touchpad.as_mouse);
        assert_eq!(p.triggers.l2_scale, 100);
    }

    #[test]
    fn actions_parse() {
        let src = r#"
            name = " Macros"
            [[actions]]
            triggers = ["Cross", "Triangle"]
            type = "press-key"
            keys = ["VK_LSHIFT", "VK_F"]
            hold_ms = 150

            [[actions]]
            triggers = ["Options"]
            type = "load-profile"
            profile = "Default"

            [[actions]]
            triggers = ["Ps"]
            type = "macro"
            macro_text = "down:W wait:40 up:W"
        "#;
        let p: Profile = toml::from_str(src).unwrap();
        assert_eq!(p.actions.len(), 3);
        assert_eq!(p.actions[0].triggers, vec!["Cross".to_string(), "Triangle".to_string()]);
        assert_eq!(p.actions[1].triggers, vec!["Options".to_string()]);
        assert_eq!(p.actions[2].macro_src(), Some("down:W wait:40 up:W"));
    }

    #[test]
    fn safe_name() {
        assert_eq!(Profile::safe_name("My: FPS <best>"), "My_ FPS _best_");
        assert_eq!(Profile::safe_name("///"), "Unnamed");
    }
}
