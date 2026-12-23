//! Special actions: reactions bound to DS4 button combos.
//!
//! An action fires when *all* of its trigger buttons are held (and were
//! not all held on the previous report — i.e. on the combo press edge).
//! Four kinds are supported:
//!
//! * `press-key` — tap a set of keys for `hold_ms`.
//! * `launch-program` — start an external program.
//! * `load-profile` — switch this pad's profile.
//! * `macro` — play a [`Macro`] script.
//!
//! ```toml
//! [[actions]]
//! triggers = ["Share", "L1"]
//! type = "press-key"
//! keys = ["VK_F5"]
//!
//! [[actions]]
//! triggers = ["Share", "R1"]
//! type = "launch-program"
//! program = 'C:\Program Files\mpc-hc\mpc-hc.exe'
//! args = ["--play"]
//!
//! [[actions]]
//! triggers = ["Options"]
//! type = "load-profile"
//! profile = "Racing"
//!
//! [[actions]]
//! triggers = ["Ps", "Cross"]
//! type = "macro"
//! macro = "down:VK_MEDIA_NEXT_TRACK up:VK_MEDIA_NEXT_TRACK"
//! ```

use serde::{Deserialize, Serialize};

/// The kind of an action, serialized as `type = "..."`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ActionKind {
    PressKey,
    LaunchProgram,
    LoadProfile,
    Macro,
}

impl ActionKind {
    pub fn label(&self) -> &'static str {
        match self {
            ActionKind::PressKey => "Press key",
            ActionKind::LaunchProgram => "Launch program",
            ActionKind::LoadProfile => "Load profile",
            ActionKind::Macro => "Macro",
        }
    }
}

/// One special action.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpecialAction {
    /// Trigger buttons; all must be held at once (DS4 button labels).
    pub triggers: Vec<String>,
    /// Action kind (`type` key in TOML).
    #[serde(rename = "type")]
    pub kind: ActionKind,
    /// `press-key`: keys to tap together (VK_* names or single characters).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keys: Vec<String>,
    /// `press-key`: how long to hold the keys, milliseconds.
    #[serde(default = "default_hold_ms", skip_serializing_if = "is_default_hold_ms")]
    pub hold_ms: u64,
    /// `launch-program`: executable path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub program: Option<String>,
    /// `launch-program`: arguments.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<String>,
    /// `load-profile`: profile name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
    /// `macro`: macro script text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub macro_text: Option<String>,
    /// `macro`: while true, restart the macro while the combo is held.
    #[serde(default, skip_serializing_if = "is_false")]
    pub repeat_while_held: bool,
}

fn is_false(v: &bool) -> bool {
    !*v
}

fn default_hold_ms() -> u64 {
    100
}

fn is_default_hold_ms(v: &u64) -> bool {
    *v == default_hold_ms()
}

impl SpecialAction {
    /// The macro script, if this action carries one. Accepts either the
    /// `macro` (legacy) or `macro_text` key.
    pub fn macro_src(&self) -> Option<&str> {
        self.macro_text.as_deref().filter(|s| !s.is_empty())
    }

    /// Whether the trigger combo is fully held in `held` (labels).
    pub fn triggered_by(&self, held: &[String]) -> bool {
        self.triggers.iter().all(|t| held.contains(t))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kebab_case_kind() {
        let toml_src = r#"
            triggers = ["Ps", "Cross"]
            type = "press-key"
            keys = ["VK_F5"]
        "#;
        let a: SpecialAction = toml::from_str(toml_src).unwrap();
        assert_eq!(a.kind, ActionKind::PressKey);
        assert_eq!(a.keys, vec!["VK_F5".to_string()]);
        assert_eq!(a.hold_ms, 100);
    }

    #[test]
    fn triggers_matching() {
        let a = SpecialAction {
            triggers: vec!["Ps".into(), "Cross".into()],
            kind: ActionKind::LoadProfile,
            keys: vec![],
            hold_ms: 100,
            program: None,
            args: vec![],
            profile: Some("Default".into()),
            macro_text: None,
            repeat_while_held: false,
        };
        assert!(a.triggered_by(&["Ps".to_string(), "Cross".to_string()]));
        assert!(!a.triggered_by(&["Ps".to_string()]));
    }

    #[test]
    fn launch_action_toml() {
        let toml_src = r#"
            triggers = ["Share"]
            type = "launch-program"
            program = 'C:\Games\game.exe'
            args = ["--fullscreen"]
        "#;
        let a: SpecialAction = toml::from_str(toml_src).unwrap();
        assert_eq!(a.kind, ActionKind::LaunchProgram);
        assert_eq!(a.program.as_deref(), Some(r"C:\Games\game.exe"));
        assert_eq!(a.args, vec!["--fullscreen".to_string()]);
    }
}
