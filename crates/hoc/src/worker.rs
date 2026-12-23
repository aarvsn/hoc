//! One controller worker: owns the HID device handle and the virtual
//! Xbox 360 target for one physical pad.
//!
//! The loop reads input reports, runs the mapping engine, pushes the
//! XInput report to ViGEm, translates rumble feedback and light bar
//! settings into DS4 output reports, drives touchpad/gyro mouse modes,
//! fires special actions and macros, and feeds the DSUDP server.

use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use hoc_core::actions::{ActionKind, SpecialAction};
use hoc_core::input::{self, BT_INPUT_REPORT_LEN, USB_INPUT_REPORT_LEN};
use hoc_core::known_devices::FeatureSet;
use hoc_core::macros::{Macro, MacroEvent, MacroPlayer};
use hoc_core::mapping::XInputReport;
use hoc_core::output::Ds4Output;
use hoc_core::profile::{LightbarMode, Profile};
use hoc_core::sixaxis::{MotionClock, SixAxisCalibration};
use hoc_core::state::{ConnectionType, Ds4Button, Ds4State};
use hoc_core::udp_proto::{DsConnection, DsModel, PadMeta, PadState};

use hoc_win::kbmouse::{self, MouseButton};

use crate::service::{ControllerOverrides, ControllerSnapshot, Shared};
use crate::udp_server::{PadData, UdpBroadcaster};

/// hidapi's `HidDevice` is not `Send` on every platform in every version;
/// moving it into the dedicated worker thread is the intended usage, so a
/// newtype with an explicit `Send` is sound here.
pub struct SendDevice(pub hidapi::HidDevice);
unsafe impl Send for SendDevice {}

/// Bundle of everything the worker owns.
pub struct WorkerCtx {
    pub slot: u8,
    pub device: SendDevice,
    pub device_name: String,
    pub serial: String,
    pub features: FeatureSet,
    pub target: hoc_win::vigem::X360Target,
    pub shared: Shared,
    pub udp: Arc<UdpBroadcaster>,
    pub profile: Arc<RwLock<Profile>>,
    pub overrides: Arc<ControllerOverrides>,
}

/// Read timeout for input reports; a pad sending nothing for this long is
/// considered disconnected.
const READ_TIMEOUT_MS: i32 = 1000;
/// Consecutive CRC failures tolerated before declaring a BT pad dead.
const CRC_STRIKES: u32 = 10;
/// Heartbeat: rewrite the output report at least this often.
const OUTPUT_HEARTBEAT: Duration = Duration::from_secs(4);
/// Delay before asking ViGEm for the XInput user index (mirrors the
/// original's USER_INDEX_WAIT).
const USER_INDEX_WAIT: Duration = Duration::from_millis(250);

pub fn run(ctx: WorkerCtx) {
    let WorkerCtx {
        slot,
        device: SendDevice(device),
        device_name,
        serial,
        features,
        target,
        shared,
        udp,
        profile,
        overrides,
    } = ctx;

    // --- first read: determine transport ---------------------------------------
    let mut buf = [0u8; 513];
    let conn = loop {
        let n = match device.read_timeout(&mut buf, 3000) {
            Ok(n) => n,
            Err(_) => {
                shared.log(&format!("slot {slot}: no input within 3s, giving up"));
                return;
            }
        };
        if n == 0 {
            continue;
        }
        let id = buf[0];
        // Pads with the OnlyInputData0x01 quirk send USB-shaped reports
        // over Bluetooth as well; the report id decides.
        if id == 0x01 && n >= USB_INPUT_REPORT_LEN {
            break ConnectionType::Usb;
        }
        if id == 0x11 && n >= BT_INPUT_REPORT_LEN {
            break ConnectionType::Bt;
        }
        // Not a recognizable report: keep reading.
    };

    // --- gyro calibration --------------------------------------------------------
    let calibration: Option<SixAxisCalibration> =
        if features.contains(FeatureSet::NO_GYRO_CALIB) {
            None
        } else {
            read_calibration(&device, &conn)
        };
    let has_motion = calibration.is_some();

    // --- MAC address ------------------------------------------------------------------
    let mac_bytes = derive_mac(&serial);
    let mac_text = format!(
        "{:02X}:{:02X}:{:02X}:{:02X}:{:02X}:{:02X}",
        mac_bytes[0], mac_bytes[1], mac_bytes[2], mac_bytes[3], mac_bytes[4], mac_bytes[5]
    );

    // --- XInput user index -----------------------------------------------------------
    std::thread::sleep(USER_INDEX_WAIT);
    let xinput_index = target.user_index();

    // --- announce ----------------------------------------------------------------------
    let conn_label = match conn {
        ConnectionType::Usb => "USB",
        ConnectionType::Bt => "Bluetooth",
        ConnectionType::SonyWa => "Sony WA",
    };
    shared.with(|s| {
        s.controllers.push(ControllerSnapshot {
            slot,
            device_name: device_name.clone(),
            connection: conn,
            serial: serial.clone(),
            mac: mac_text.clone(),
            battery: 0,
            charging: false,
            xinput_index,
            profile_name: profile.read().unwrap().name.clone(),
            state: Ds4State::default(),
            rumble: (0, 0),
            lightbar: [0, 0, 0],
        });
        s.controllers.sort_by_key(|c| c.slot);
    });
    shared.log(&format!(
        "slot {slot}: {device_name} via {conn_label}, serial {}",
        if serial.is_empty() { "<none>" } else { serial.as_str() }
    ));

    // --- state -----------------------------------------------------------------------------
    let mut clock = MotionClock::new();
    let mut packet_counter: u32 = 0;
    let mut crc_strikes = 0;
    let mut last_output = Ds4Output::default();
    let mut last_output_write = Instant::now();
    let mut last_touch: Option<(u16, u16)> = None;
    let mut touch_left_down = false;
    let mut two_finger_since: Option<Instant> = None;
    let mut active_macros: Vec<(usize, MacroPlayer)> = Vec::new();
    let mut last_held: Vec<String> = Vec::new();
    let mut xreport = XInputReport::neutral();
    let mut last_instant = Instant::now();

    loop {
        // --- read -----------------------------------------------------------------------
        let n = match device.read_timeout(&mut buf, READ_TIMEOUT_MS) {
            Ok(n) => n,
            Err(e) => {
                shared.log(&format!("slot {slot}: read error ({e}), disconnecting"));
                break;
            }
        };
        if n == 0 {
            shared.log(&format!("slot {slot}: read timeout, disconnecting"));
            break;
        }
        let raw = &buf[..n];
        let Some(mut state) = parse_report(
            raw,
            conn,
            calibration.as_ref(),
            &mut clock,
            &mut packet_counter,
        ) else {
            // Bluetooth CRC failure: count strikes, then give up like the
            // original implementation.
            crc_strikes += 1;
            packet_counter += 1;
            if crc_strikes >= CRC_STRIKES {
                shared.log(&format!(
                    "slot {slot}: CRC-32 failed {CRC_STRIKES} times, disconnecting"
                ));
                break;
            }
            continue;
        };
        crc_strikes = 0;

        if features.contains(FeatureSet::NO_BATTERY_READING) {
            state.battery = 99;
            state.charging = false;
        }

        let now = Instant::now();
        let elapsed = now.duration_since(last_instant);
        last_instant = now;

        // --- mapping ------------------------------------------------------------------
        let profile_snapshot = profile.read().unwrap().clone();
        xreport.apply(&state, &profile_snapshot);
        let xusb = hoc_win::vigem::XUsbReport {
            buttons: xreport.buttons,
            left_trigger: xreport.left_trigger,
            right_trigger: xreport.right_trigger,
            thumb_lx: xreport.thumb_lx,
            thumb_ly: xreport.thumb_ly,
            thumb_rx: xreport.thumb_rx,
            thumb_ry: xreport.thumb_ry,
        };
        if let Err(e) = target.update_report(&xusb) {
            shared.log(&format!("slot {slot}: {e}"));
        }

        // --- touchpad / gyro mouse modes ----------------------------------------------
        if profile_snapshot.touchpad.as_mouse {
            handle_touchpad_mouse(
                &state,
                &mut last_touch,
                &mut touch_left_down,
                &mut two_finger_since,
                &profile_snapshot,
            );
        }
        if profile_snapshot.gyro.as_mouse {
            handle_gyro_mouse(&state, elapsed, &profile_snapshot);
        }

        // --- special actions -----------------------------------------------------------
        handle_actions(
            &state,
            &profile_snapshot,
            slot,
            &shared,
            &mut last_held,
            &mut active_macros,
        );

        // --- macro playback ------------------------------------------------------------
        for (_, player) in active_macros.iter_mut() {
            for ev in player.tick(elapsed) {
                apply_macro_event(&ev);
            }
        }
        active_macros.retain(|(idx, player)| {
            if player.finished() {
                shared.log_verbose(&format!("slot {slot}: macro {idx} finished"));
                false
            } else {
                true
            }
        });

        // --- haptics out: rumble feedback + light bar ----------------------------------
        let out = current_output(
            &profile_snapshot,
            &overrides,
            &state,
            target.feedback().0,
            target.feedback().1,
        );

        // --- write output report when changed or on heartbeat --------------------------
        if out != last_output || last_output_write.elapsed() >= OUTPUT_HEARTBEAT {
            if !features.contains(FeatureSet::NO_OUTPUT_DATA) {
                let result = match conn {
                    ConnectionType::Bt if !features.contains(FeatureSet::ONLY_OUTPUT_DATA_0x05) => {
                        device.write(&out.to_bt_report(0x00))
                    }
                    _ => device.write(&out.to_usb_report()),
                };
                if let Err(e) = result {
                    shared.log_verbose(&format!("slot {slot}: output write failed: {e}"));
                }
            }
            last_output = out;
            last_output_write = Instant::now();
        }

        // --- UDP push --------------------------------------------------------------------
        let snapshot_state = if has_motion { state } else { Ds4State { motion: None, ..state } };
        udp.push(PadData {
            slot,
            meta: pad_meta(slot, conn, &mac_bytes, &state),
            state: snapshot_state,
        });

        // --- GUI snapshot -----------------------------------------------------------------
        let rumble = (out.left_motor, out.right_motor);
        let lightbar = [out.red, out.green, out.blue];
        shared.with(|s| {
            if let Some(c) = s.controllers.iter_mut().find(|c| c.slot == slot) {
                c.state = if has_motion { state } else { Ds4State { motion: None, ..state } };
                c.battery = state.battery;
                c.charging = state.charging;
                c.rumble = rumble;
                c.lightbar = lightbar;
                c.connection = conn;
                c.xinput_index = xinput_index;
            }
        });
    }

    // Neutralize the virtual controller so games see released buttons.
    let _ = target.update_report(&hoc_win::vigem::XUsbReport::default());
    shared.log_verbose(&format!("slot {slot}: worker exit"));
}

// ---------------------------------------------------------------------------
// helpers
// ---------------------------------------------------------------------------

/// Parse one input report into a state (transport-aware).
fn parse_report(
    raw: &[u8],
    conn: ConnectionType,
    calibration: Option<&SixAxisCalibration>,
    clock: &mut MotionClock,
    packet_counter: &mut u32,
) -> Option<Ds4State> {
    *packet_counter += 1;
    let mut state = match conn {
        ConnectionType::Bt => {
            let pkt: [u8; BT_INPUT_REPORT_LEN] = raw.get(..BT_INPUT_REPORT_LEN)?.try_into().ok()?;
            let parsed = input::parse_bt(&pkt, calibration)?;
            parsed.state
        }
        _ => {
            let pkt: [u8; USB_INPUT_REPORT_LEN] = raw.get(..USB_INPUT_REPORT_LEN)?.try_into().ok()?;
            input::parse_usb(&pkt, calibration).state
        }
    };
    state.packet_counter = *packet_counter;
    if calibration.is_some() {
        state.total_micro_sec = clock.step(state.ds4_timestamp);
    }
    Some(state)
}

/// Read the factory gyro calibration feature report.
fn read_calibration(device: &hidapi::HidDevice, conn: &ConnectionType) -> Option<SixAxisCalibration> {
    let report_id: u8 = if matches!(conn, ConnectionType::Bt) { 0x05 } else { 0x02 };
    let mut buf = [0u8; 41];
    for _try in 0..3 {
        buf[0] = report_id;
        if let Ok(len) = device.get_feature_report(&mut buf) {
            if len >= 37 {
                // USB calibration stores the +/- table in adjacent pairs,
                // hence the flag mirroring the original `useAltGyroCalib`.
                if let Some(cal) =
                    SixAxisCalibration::from_feature_report(&buf, *conn == ConnectionType::Usb)
                {
                    return Some(cal);
                }
            }
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    None
}

/// Stable MAC bytes from the HID serial string ("aa:bb:cc:dd:ee:ff").
fn derive_mac(serial: &str) -> [u8; 6] {
    let clean: String = serial.chars().filter(|c| c.is_ascii_hexdigit()).collect();
    if clean.len() >= 12 {
        let bytes: Vec<u8> = (0..6)
            .filter_map(|i| u8::from_str_radix(&clean[i * 2..i * 2 + 2], 16).ok())
            .collect();
        if bytes.len() == 6 {
            let arr: [u8; 6] = bytes.try_into().unwrap();
            return arr;
        }
    }
    // Pseudo-MAC derived from the serial text (locally administered, unicast).
    let mut hash = 0xcbf2_9ce4_u64;
    for b in serial.as_bytes() {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(0x1000_0000_01b3);
    }
    [
        0x02,
        (hash >> 40) as u8,
        (hash >> 32) as u8,
        (hash >> 24) as u8,
        (hash >> 16) as u8,
        (hash >> 8) as u8,
    ]
}

/// Combine rumble feedback, profile scaling and overrides into the DS4
/// output report contents.
fn current_output(
    profile: &Profile,
    overrides: &ControllerOverrides,
    state: &Ds4State,
    large_fb: u8,
    small_fb: u8,
) -> Ds4Output {
    // Rumble: game feedback max'd with any active test rumble.
    let (mut large, mut small) = (large_fb, small_fb);
    if let Some((l, s, until)) = *overrides.rumble_until.lock().unwrap() {
        if Instant::now() < until {
            large = large.max(l);
            small = small.max(s);
        }
    }
    if !profile.rumble.enabled {
        large = 0;
        small = 0;
    } else {
        large = ((large as u16 * profile.rumble.left_scale as u16) / 100) as u8;
        small = ((small as u16 * profile.rumble.right_scale as u16) / 100) as u8;
    }

    // Light bar: override > profile mode.
    let color: [u8; 3] = match *overrides.lightbar.lock().unwrap() {
        Some(c) => c,
        None => match profile.lightbar.mode {
            LightbarMode::Static => profile.lightbar.color,
            LightbarMode::Off => [0, 0, 0],
            LightbarMode::Battery => battery_color(state.battery, state.charging),
        },
    };

    Ds4Output {
        right_motor: small,
        left_motor: large,
        red: color[0],
        green: color[1],
        blue: color[2],
        flash_on: profile.lightbar.flash_on,
        flash_off: profile.lightbar.flash_off,
    }
}

/// Light bar colour for battery mode.
fn battery_color(pct: u8, charging: bool) -> [u8; 3] {
    if charging {
        return [0, 64, 255];
    }
    if pct < 20 {
        [255, 0, 0]
    } else if pct < 50 {
        [255, 96, 0]
    } else {
        [0, 255, 0]
    }
}

/// Touchpad-as-mouse steering.
fn handle_touchpad_mouse(
    state: &Ds4State,
    last_touch: &mut Option<(u16, u16)>,
    touch_left_down: &mut bool,
    two_finger_since: &mut Option<Instant>,
    profile: &Profile,
) {
    // Finger movement → cursor movement.
    if state.touch0.active {
        if let Some((lx, ly)) = *last_touch {
            let dx = state.touch0.x as f32 - lx as f32;
            let dy = state.touch0.y as f32 - ly as f32;
            // Pad resolution is 1920×943; sensitivity scales it into
            // roughly one screen width per full swipe.
            let k = profile.touchpad.sensitivity;
            kbmouse::mouse_move((dx * k) as i32, (dy * k) as i32);
        }
        *last_touch = Some((state.touch0.x, state.touch0.y));
    } else {
        *last_touch = None;
    }

    // Touch click → left button.
    let click = state.button(Ds4Button::TouchButton);
    if click && !*touch_left_down {
        kbmouse::mouse_button(MouseButton::Left, true);
        *touch_left_down = true;
    } else if !click && *touch_left_down {
        kbmouse::mouse_button(MouseButton::Left, false);
        *touch_left_down = false;
    }

    // Two-finger tap → right click (fires when the fingers lift quickly).
    if profile.touchpad.two_finger_tap_right_click {
        if state.touch0.active && state.touch1.active {
            if two_finger_since.is_none() {
                *two_finger_since = Some(Instant::now());
            }
        } else if let Some(since) = *two_finger_since {
            if since.elapsed() < Duration::from_millis(250) {
                kbmouse::mouse_button(MouseButton::Right, true);
                kbmouse::mouse_button(MouseButton::Right, false);
            }
            *two_finger_since = None;
        }
    }
}

/// Gyro-as-mouse steering.
fn handle_gyro_mouse(state: &Ds4State, elapsed: Duration, profile: &Profile) {
    let Some(m) = state.motion else { return };
    // Gating button: steer only while held (always-on when unconfigured).
    if let Some(gate) = profile.gyro_active_button() {
        if !state.button(gate) {
            return;
        }
    }
    let dt = elapsed.as_secs_f32();
    let sens = profile.gyro.sensitivity;
    // Yaw turns the cursor horizontally, pitch vertically.
    let dx = (m.ang_vel_yaw as f32 * dt * sens) as i32;
    let mut dy = (m.ang_vel_pitch as f32 * dt * sens) as i32;
    if profile.gyro.invert_y {
        dy = -dy;
    }
    if dx != 0 || dy != 0 {
        kbmouse::mouse_move(dx, dy);
    }
}

/// Special action edge detection and dispatch.
fn handle_actions(
    state: &Ds4State,
    profile: &Profile,
    slot: u8,
    shared: &Shared,
    last_held: &mut Vec<String>,
    active_macros: &mut Vec<(usize, MacroPlayer)>,
) {
    // Currently held labels.
    let held: Vec<String> = Ds4Button::ALL
        .iter()
        .filter(|b| state.button(**b))
        .map(|b| b.label().to_string())
        .collect();

    for (idx, action) in profile.actions.iter().enumerate() {
        let combo_now = action.triggered_by(&held);
        let combo_before = action.triggered_by(last_held);
        if combo_now && !combo_before {
            dispatch_action(action, slot, shared, active_macros, idx);
        }
    }
    *last_held = held;
}

/// Execute one special action.
fn dispatch_action(
    action: &SpecialAction,
    slot: u8,
    shared: &Shared,
    active_macros: &mut Vec<(usize, MacroPlayer)>,
    action_index: usize,
) {
    match action.kind {
        ActionKind::PressKey => {
            let vks: Vec<u16> =
                action.keys.iter().filter_map(|k| kbmouse::vk_from_name(k)).collect();
            if vks.is_empty() {
                shared.log(&format!("slot {slot}: action has no valid keys"));
                return;
            }
            shared.log_verbose(&format!(
                "slot {slot}: press-key {:?} for {}ms",
                action.keys, action.hold_ms
            ));
            kbmouse::tap_keys(&vks, action.hold_ms);
        }
        ActionKind::LaunchProgram => {
            let Some(program) = &action.program else {
                shared.log(&format!("slot {slot}: launch action has no program"));
                return;
            };
            shared.log(&format!("slot {slot}: launching {program}"));
            let mut cmd = std::process::Command::new(program);
            cmd.args(&action.args);
            if let Err(e) = cmd.spawn() {
                shared.log(&format!("slot {slot}: launch failed: {e}"));
            }
        }
        ActionKind::LoadProfile => {
            let Some(name) = &action.profile else {
                shared.log(&format!("slot {slot}: load-profile action has no profile"));
                return;
            };
            shared.log(&format!("slot {slot}: requesting profile `{name}`"));
            shared.with(|s| s.profile_requests.push((slot, name.clone())));
        }
        ActionKind::Macro => {
            let Some(src) = action.macro_src() else {
                shared.log(&format!("slot {slot}: macro action has no script"));
                return;
            };
            match Macro::parse(src) {
                Ok(m) => {
                    shared.log_verbose(&format!(
                        "slot {slot}: macro starting ({} ms)",
                        m.duration().as_millis()
                    ));
                    // One instance per action: replace any running copy.
                    active_macros.retain(|(idx, _)| *idx != action_index);
                    active_macros.push((action_index, MacroPlayer::new(m)));
                }
                Err(e) => {
                    shared.log(&format!("slot {slot}: macro error: {e}"));
                }
            }
        }
    }
}

/// Turn macro events into input.
fn apply_macro_event(ev: &MacroEvent) {
    match ev {
        MacroEvent::KeyDown { key } => {
            if let Some(vk) = kbmouse::vk_from_name(key) {
                kbmouse::key_event(vk, true);
            }
        }
        MacroEvent::KeyUp { key } => {
            if let Some(vk) = kbmouse::vk_from_name(key) {
                kbmouse::key_event(vk, false);
            }
        }
        MacroEvent::MouseMove { dx, dy } => kbmouse::mouse_move(*dx, *dy),
        MacroEvent::Wheel { notches } => kbmouse::mouse_wheel(*notches),
        MacroEvent::LeftDown => kbmouse::mouse_button(MouseButton::Left, true),
        MacroEvent::LeftUp => kbmouse::mouse_button(MouseButton::Left, false),
        MacroEvent::RightDown => kbmouse::mouse_button(MouseButton::Right, true),
        MacroEvent::RightUp => kbmouse::mouse_button(MouseButton::Right, false),
    }
}

/// Pad metadata for DSUDP frames.
fn pad_meta(slot: u8, conn: ConnectionType, mac: &[u8; 6], state: &Ds4State) -> PadMeta {
    PadMeta {
        pad_id: slot,
        pad_state: PadState::Connected,
        model: DsModel::Ds4,
        connection_type: DsConnection::from(conn),
        mac_address: *mac,
        battery: PadMeta::battery_from_percent(state.battery, state.charging),
        is_active: true,
    }
}
