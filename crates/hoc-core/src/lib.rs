//! `hoc-core` — platform-independent core of the Hoc controller remapper.
//!
//! This crate contains everything that does not need to talk to Windows:
//!
//! * [`state`] — the canonical [`state::Ds4State`] snapshot of one input report.
//! * [`input`] — DualShock 4 HID input report parsers (USB `0x01` / Bluetooth `0x11`).
//! * [`output`] — DualShock 4 HID output report builders (rumble + light bar).
//! * [`crc32`] — CRC-32 helpers, including the Bluetooth seed variant the pads use.
//! * [`sixaxis`] — gyroscope / accelerometer calibration and conversion math.
//! * [`known_devices`] — table of recognized VID/PID combinations.
//! * [`profile`] / [`config`] — TOML profile and global app settings.
//! * [`mapping`] — the mapping engine that turns a [`state::Ds4State`] into a
//!   virtual Xbox 360 controller report.
//! * [`macros`] — macro script parser and player state machine.
//! * [`actions`] — special actions (press key, launch program, load profile, macro).
//! * [`udp_proto`] — the DSUDP (DS4Windows / PS4 Remote Play) wire protocol.
//!
//! Hoc is a Rust rebrand and reimplementation of the DS4Windows project,
//! reimagined for Windows.

pub mod actions;
pub mod config;
pub mod crc32;
pub mod input;
pub mod known_devices;
pub mod macros;
pub mod mapping;
pub mod output;
pub mod profile;
pub mod sixaxis;
pub mod state;
pub mod udp_proto;

/// Standard DSUDP server port used by DS4Windows and PS4 Remote Play clients.
pub const DSUDP_DEFAULT_PORT: u16 = 26760;

/// The current application name (rebrand of DS4Windows).
pub const APP_NAME: &str = "Hoc";
