//! Macro script parser and playback state machine.
//!
//! Hoc macros are whitespace-separated steps over a tiny grammar:
//!
//! ```text
//! down:<key>   press a key (VK name or single character, e.g. down:W)
//! up:<key>     release a key
//! wait:<ms>    do nothing for this many milliseconds
//! mouse:<x>:<y>     relative mouse move in pixels
//! wheel:<notches>  mouse wheel scroll (negative scrolls up)
//! ldown / lup   left mouse press/release
//! rdown / rup   right mouse press/release
//! ```
//!
//! Example — a 40 ms WASD "wiggle":
//!
//! ```text
//! down:W wait:40 up:W down:A wait:40 up:A down:S wait:40 up:S down:D wait:40 up:D
//! ```
//!
//! Playback is a pure function of elapsed time: [`Macro::parse`] produces
//! the steps, [`Macro::events_at`] emits the key/mouse events for the
//! current instant, which lets the worker thread advance it with a simple
//! clock and keeps this crate Windows-free.

use std::time::Duration;

/// One parsed macro step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    Down { key: String },
    Up { key: String },
    Wait { ms: u64 },
    Mouse { dx: i32, dy: i32 },
    Wheel { notches: i32 },
    LeftDown,
    LeftUp,
    RightDown,
    RightUp,
}

impl Step {
    /// Duration this step occupies in the timeline. Only `Wait` blocks;
    /// event steps are instantaneous.
    pub fn duration_ms(&self) -> u64 {
        match self {
            Step::Wait { ms } => *ms,
            _ => 0,
        }
    }
}

/// A parsed, ready-to-play macro.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Macro {
    pub steps: Vec<Step>,
}

/// Parse errors are strings — they end up in the log panel verbatim.
pub type MacroError = String;

impl Macro {
    /// Parse macro text. Unknown tokens produce an error naming the token.
    pub fn parse(src: &str) -> Result<Macro, MacroError> {
        let mut steps = Vec::new();
        for raw in src.split_whitespace() {
            let token = raw.trim();
            if token.is_empty() {
                continue;
            }
            let step = if let Some(rest) = token.strip_prefix("down:") {
                Step::Down { key: rest.to_string() }
            } else if let Some(rest) = token.strip_prefix("up:") {
                Step::Up { key: rest.to_string() }
            } else if let Some(rest) = token.strip_prefix("wait:") {
                let ms: u64 = rest.parse().map_err(|_| format!("invalid wait duration `{rest}`"))?;
                Step::Wait { ms }
            } else if let Some(rest) = token.strip_prefix("mouse:") {
                let mut it = rest.split(':');
                let dx: i32 = it
                    .next()
                    .and_then(|v| v.parse().ok())
                    .ok_or_else(|| format!("invalid mouse delta `{rest}`"))?;
                let dy: i32 = it
                    .next()
                    .and_then(|v| v.parse().ok())
                    .ok_or_else(|| format!("invalid mouse delta `{rest}`"))?;
                Step::Mouse { dx, dy }
            } else if let Some(rest) = token.strip_prefix("wheel:") {
                let notches: i32 = rest
                    .parse()
                    .map_err(|_| format!("invalid wheel amount `{rest}`"))?;
                Step::Wheel { notches }
            } else if token == "ldown" {
                Step::LeftDown
            } else if token == "lup" {
                Step::LeftUp
            } else if token == "rdown" {
                Step::RightDown
            } else if token == "rup" {
                Step::RightUp
            } else {
                return Err(format!("unknown macro token `{token}`"));
            };
            steps.push(step);
        }
        if steps.is_empty() {
            return Err("macro is empty".into());
        }
        Ok(Macro { steps })
    }

    /// Total playback duration.
    pub fn duration(&self) -> Duration {
        Duration::from_millis(self.steps.iter().map(|s| s.duration_ms()).sum())
    }
}

/// One event emitted by a [`MacroPlayer`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MacroEvent {
    KeyDown { key: String },
    KeyUp { key: String },
    MouseMove { dx: i32, dy: i32 },
    Wheel { notches: i32 },
    LeftDown,
    LeftUp,
    RightDown,
    RightUp,
}

impl From<&Step> for MacroEvent {
    fn from(s: &Step) -> MacroEvent {
        match s {
            Step::Down { key } => MacroEvent::KeyDown { key: key.clone() },
            Step::Up { key } => MacroEvent::KeyUp { key: key.clone() },
            Step::Wait { .. } => unreachable!("wait steps are skipped by the player"),
            Step::Mouse { dx, dy } => MacroEvent::MouseMove { dx: *dx, dy: *dy },
            Step::Wheel { notches } => MacroEvent::Wheel { notches: *notches },
            Step::LeftDown => MacroEvent::LeftDown,
            Step::LeftUp => MacroEvent::LeftUp,
            Step::RightDown => MacroEvent::RightDown,
            Step::RightUp => MacroEvent::RightUp,
        }
    }
}

/// A macro playback clock. Feed it elapsed time, get the events that became
/// due since the previous call.
#[derive(Debug, Clone)]
pub struct MacroPlayer {
    macro_: Macro,
    /// Microsecond position within the timeline.
    pos_us: u64,
    /// Index of the next step to emit.
    next_step: usize,
    /// True once every step has been emitted.
    done: bool,
}

impl MacroPlayer {
    pub fn new(m: Macro) -> Self {
        MacroPlayer { macro_: m, pos_us: 0, next_step: 0, done: false }
    }

    pub fn finished(&self) -> bool {
        self.done
    }

    /// Advance the clock by `elapsed` and return the events that came due.
    pub fn tick(&mut self, elapsed: Duration) -> Vec<MacroEvent> {
        if self.done {
            return Vec::new();
        }
        self.pos_us += elapsed.as_micros() as u64;
        let mut events = Vec::new();
        loop {
            let Some(step) = self.macro_.steps.get(self.next_step) else {
                self.done = true;
                return events;
            };
            // Boundary (in µs) of the timeline through the end of this step.
            let step_end_us = step_us_boundary(&self.macro_.steps[..=self.next_step]);
            if self.pos_us >= step_end_us {
                if let Step::Wait { .. } = step {
                    // Waits consume time but emit nothing.
                } else {
                    events.push(MacroEvent::from(step));
                }
                self.next_step += 1;
            } else {
                return events;
            }
        }
    }
}

/// Compute the microsecond boundary after `steps` (sum of durations).
fn step_us_boundary(steps: &[Step]) -> u64 {
    let ms: u64 = steps.iter().map(|s| s.duration_ms()).sum();
    ms * 1000
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_and_duration() {
        let m = Macro::parse("down:W wait:40 up:W ldown lup").unwrap();
        assert_eq!(m.steps.len(), 5);
        assert_eq!(m.duration(), Duration::from_millis(40));
    }

    #[test]
    fn unknown_token_is_error() {
        assert!(Macro::parse("boom").is_err());
        assert!(Macro::parse("").is_err());
    }

    #[test]
    fn player_emits_in_order() {
        let m = Macro::parse("down:W wait:100 up:W").unwrap();
        let mut p = MacroPlayer::new(m);

        let ev = p.tick(Duration::from_millis(1));
        assert_eq!(ev, vec![MacroEvent::KeyDown { key: "W".into() }]);
        assert!(!p.finished());

        // Nothing new while waiting.
        let ev = p.tick(Duration::from_millis(50));
        assert_eq!(ev, vec![]);

        let ev = p.tick(Duration::from_millis(100));
        assert_eq!(ev, vec![MacroEvent::KeyUp { key: "W".into() }]);
        assert!(p.finished());
    }

    #[test]
    fn mouse_and_wheel_tokens() {
        let m = Macro::parse("mouse:12:-7 wheel:-3").unwrap();
        assert_eq!(m.steps[0], Step::Mouse { dx: 12, dy: -7 });
        assert_eq!(m.steps[1], Step::Wheel { notches: -3 });
    }
}
