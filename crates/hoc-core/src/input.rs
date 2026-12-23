//! DualShock 4 HID input report parsing.
//!
//! Two transports, two report shapes:
//!
//! * **USB / Sony Wireless Adapter** — 64-byte reports, report id `0x01`,
//!   no checksum. See [`parse_usb`].
//! * **Bluetooth** — 78-byte reports, report id `0x11`, a 2-byte prefix
//!   (`0x11`, filler) and a trailing CRC-32 over bytes 0..74. See
//!   [`parse_bt`].
//!
//! After the transport prefix the payload layout is identical, so both
//! parsers delegate to [`parse_payload`], which reads *raw* offsets the same
//! way the original implementation does (`inputReport[1] == LX` etc. —
//! offset 0 is the report id in that frame of reference).

use crate::crc32;
use crate::sixaxis::SixAxisCalibration;
use crate::state::{ConnectionType, Ds4Button, Ds4State, TouchPoint};

/// Length of a Bluetooth input report (`0x11`).
pub const BT_INPUT_REPORT_LEN: usize = 78;
/// Offset of the CRC-32 inside a Bluetooth input report.
pub const BT_INPUT_CRC_POS: usize = 74;
/// Length of a USB input report (`0x01`).
pub const USB_INPUT_REPORT_LEN: usize = 64;

/// Result of parsing one report.
#[derive(Debug, Clone, Copy)]
pub struct ParsedReport {
    pub state: Ds4State,
}

/// Parse the 64-byte USB (or SonyWA) `0x01` report.
///
/// `buf` is exactly what `read()` returned, including the report id at `0`.
/// `battery/charging` are filled from byte 30; `motion` is filled using the
/// calibration data when `calibration` is `Some`.
pub fn parse_usb(
    buf: &[u8; USB_INPUT_REPORT_LEN],
    calibration: Option<&SixAxisCalibration>,
) -> ParsedReport {
    let mut state = Ds4State::default();
    fill_payload(&mut state, &buf[1..], calibration);
    ParsedReport { state }
}

/// Parse the 78-byte Bluetooth `0x11` report.
///
/// Verifies the CRC-32 first. Returns `None` when the checksum does not
/// match (the caller should treat repeated failures as a disconnect signal,
/// mirroring the ten-strikes rule of the original implementation).
pub fn parse_bt(
    buf: &[u8; BT_INPUT_REPORT_LEN],
    calibration: Option<&SixAxisCalibration>,
) -> Option<ParsedReport> {
    let recv_crc = u32::from_le_bytes([
        buf[BT_INPUT_CRC_POS],
        buf[BT_INPUT_CRC_POS + 1],
        buf[BT_INPUT_CRC_POS + 2],
        buf[BT_INPUT_CRC_POS + 3],
    ]);
    if recv_crc != crc32::bt_input_crc32(buf) {
        return None;
    }
    // Payload mirrors the USB layout after the two-byte BT prefix.
    let mut state = Ds4State::default();
    fill_payload(&mut state, &buf[2..], calibration);
    Some(ParsedReport { state })
}

/// Fill a state from the report payload: index 0 is the byte the original
/// code calls `inputReport[1]` (LX), i.e. the report id is *not* included.
fn fill_payload(state: &mut Ds4State, p: &[u8], calibration: Option<&SixAxisCalibration>) {
    // Sticks and triggers.
    state.lx = p[0];
    state.ly = p[1];
    state.rx = p[2];
    state.ry = p[3];
    state.l2 = p[7];
    state.r2 = p[8];

    // Byte 4: face buttons + dpad nibble.
    let b1 = p[4];
    if b1 & (1 << 7) != 0 {
        state.set_button(Ds4Button::Triangle, true);
    }
    if b1 & (1 << 6) != 0 {
        state.set_button(Ds4Button::Circle, true);
    }
    if b1 & (1 << 5) != 0 {
        state.set_button(Ds4Button::Square, true);
    }
    if b1 & (1 << 4) != 0 {
        state.set_button(Ds4Button::Cross, true);
    }
    // Dpad: 4-bit clock representation, 0 = centered.
    match b1 & 0x0F {
        1 => {
            state.set_button(Ds4Button::DpadUp, true);
        }
        2 => {
            state.set_button(Ds4Button::DpadUp, true);
            state.set_button(Ds4Button::DpadRight, true);
        }
        3 => {
            state.set_button(Ds4Button::DpadRight, true);
        }
        4 => {
            state.set_button(Ds4Button::DpadDown, true);
            state.set_button(Ds4Button::DpadRight, true);
        }
        5 => {
            state.set_button(Ds4Button::DpadDown, true);
        }
        6 => {
            state.set_button(Ds4Button::DpadDown, true);
            state.set_button(Ds4Button::DpadLeft, true);
        }
        7 => {
            state.set_button(Ds4Button::DpadLeft, true);
        }
        8 => {
            state.set_button(Ds4Button::DpadUp, true);
            state.set_button(Ds4Button::DpadLeft, true);
        }
        _ => {} // 0 and 0x9..0xF: centered / garbage
    }

    // Byte 5: shoulders, sticks-click, options/share, digital triggers.
    let b2 = p[5];
    if b2 & (1 << 7) != 0 {
        state.set_button(Ds4Button::R3, true);
    }
    if b2 & (1 << 6) != 0 {
        state.set_button(Ds4Button::L3, true);
    }
    if b2 & (1 << 5) != 0 {
        state.set_button(Ds4Button::Options, true);
    }
    if b2 & (1 << 4) != 0 {
        state.set_button(Ds4Button::Share, true);
    }
    if b2 & (1 << 3) != 0 {
        state.set_button(Ds4Button::R2, true);
    }
    if b2 & (1 << 2) != 0 {
        state.set_button(Ds4Button::L2, true);
    }
    if b2 & (1 << 1) != 0 {
        state.set_button(Ds4Button::R1, true);
    }
    if b2 & (1 << 0) != 0 {
        state.set_button(Ds4Button::L1, true);
    }

    // Byte 6: PS button, touch-click, frame counter.
    let b3 = p[6];
    if b3 & 0x01 != 0 {
        state.set_button(Ds4Button::Ps, true);
    }
    if b3 & 0x04 != 0 {
        state.set_button(Ds4Button::TouchButton, true);
    }
    state.frame_counter = b3 >> 2;

    // Battery / charging at byte 29 (inputReport[30] minus the report id).
    let power = p[29];
    state.charging = power & 0x10 != 0;
    let max = if state.charging { 0xEC_u32 } else { 0xB0_u32 };
    let pct = ((power & 0x0F) as u32 * 100) / max;
    state.battery = pct.min(100) as u8;

    // Timestamp: 16-bit, wrapped by the pad; consumed by motion math.
    state.ds4_timestamp = ((p[10] as u16) << 8) | p[9] as u16;

    // Touch contacts (inputReport[35..43] minus the report id).
    state.touch0 = TouchPoint {
        id: p[34] & 0x7F,
        active: p[34] & 0x80 == 0 && p[34] != 0,
        x: ((p[36] as u16 & 0x0F) << 8) | p[35] as u16,
        y: ((p[37] as u16) << 4) | ((p[36] as u16 & 0xF0) >> 4),
    };
    state.touch1 = TouchPoint {
        id: p[38] & 0x7F,
        active: p[38] & 0x80 == 0 && p[38] != 0,
        x: ((p[40] as u16 & 0x0F) << 8) | p[39] as u16,
        y: ((p[41] as u16) << 4) | ((p[40] as u16 & 0xF0) >> 4),
    };

    // Gyro at inputReport[13..19), accel at [19..25) → payload [12..18), [18..24).
    if let Some(cal) = calibration {
        let gyro = [
            p[12], p[13], p[14], p[15], p[16], p[17],
        ];
        let accel = [
            p[18], p[19], p[20], p[21], p[22], p[23],
        ];
        state.motion = Some(cal.process(&gyro, &accel));
    }
}

/// Best-effort detection of the transport from the first report read.
///
/// USB pads answer with 64-byte `0x01` reports; Bluetooth pads with
/// 78-byte `0x11` reports. When the shape does not match either, `None` is
/// returned and the report should be dropped.
pub fn connection_from_first_report(report_id: u8, len: usize) -> Option<ConnectionType> {
    if report_id == 0x01 && len >= USB_INPUT_REPORT_LEN {
        Some(ConnectionType::Usb)
    } else if report_id == 0x11 && len >= BT_INPUT_REPORT_LEN {
        Some(ConnectionType::Bt)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::Ds4Button;

    /// Build a USB report: report id 0x01 followed by 63 payload bytes,
    /// payload index N corresponds to inputReport[N+1] in the C# frame.
    fn usb_report(payload: [u8; 63]) -> [u8; USB_INPUT_REPORT_LEN] {
        let mut r = [0u8; USB_INPUT_REPORT_LEN];
        r[0] = 0x01;
        r[1..].copy_from_slice(&payload);
        r
    }

    #[test]
    fn parse_centered_usb_report() {
        let mut payload = [0u8; 63];
        payload[0] = 128; // LX
        payload[1] = 128; // LY
        payload[2] = 128; // RX
        payload[3] = 128; // RY
        payload[29] = 0x5F; // battery nibble 15, charging bit set
        let r = usb_report(payload);
        let parsed = parse_usb(&r, None);
        let s = parsed.state;
        assert_eq!(s.lx, 128);
        assert_eq!(s.ly, 128);
        assert_eq!(s.rx, 128);
        assert_eq!(s.ry, 128);
        assert_eq!(s.l2, 0);
        assert_eq!(s.r2, 0);
        assert!(s.charging);
        // 15 * 100 / 0xEC = 6
        assert_eq!(s.battery, 6);
        assert_eq!(s.buttons, 0);
    }

    #[test]
    fn parse_buttons_and_dpad() {
        let mut payload = [0u8; 63];
        payload[4] = 0b1001_0001; // Triangle + Cross + dpad up (0x1)
        payload[5] = 0b0000_0011; // R1 + L1
        payload[6] = 0b0000_0101; // PS + touch button
        payload[7] = 200; // L2
        payload[8] = 210; // R2
        let r = usb_report(payload);
        let s = parse_usb(&r, None).state;
        assert!(s.button(Ds4Button::Triangle));
        assert!(s.button(Ds4Button::Cross));
        assert!(!s.button(Ds4Button::Circle));
        assert!(!s.button(Ds4Button::Square));
        assert!(s.button(Ds4Button::DpadUp));
        assert!(!s.button(Ds4Button::DpadDown));
        assert!(s.button(Ds4Button::R1));
        assert!(s.button(Ds4Button::L1));
        assert!(s.button(Ds4Button::Ps));
        assert!(s.button(Ds4Button::TouchButton));
        assert_eq!(s.frame_counter, 1);
        assert_eq!(s.l2, 200);
        assert_eq!(s.r2, 210);
    }

    #[test]
    fn parse_touch_and_timestamp() {
        let mut payload = [0u8; 63];
        payload[9] = 0x34; // timestamp low
        payload[10] = 0x12; // timestamp high
        // touch0: [35..38] in inputReport → payload 34..37
        payload[34] = 0x03; // id 3, active (bit7 clear)
        payload[35] = 0x48; // X low
        payload[36] = 0x01; // X high nibble + Y high nibble
        payload[37] = 0x20; // Y low
        let r = usb_report(payload);
        let s = parse_usb(&r, None).state;
        assert_eq!(s.ds4_timestamp, 0x1234);
        assert!(s.touch0.active);
        assert_eq!(s.touch0.id, 3);
        assert_eq!(s.touch0.x, 0x148);
        assert_eq!(s.touch0.y, 0x20 << 4);
        assert!(!s.touch1.active);
    }

    #[test]
    fn bt_report_crc_roundtrip() {
        // Build a BT report: [0x11, prefix, 76 payload bytes, crc32(4)]
        let mut payload = [0u8; 76];
        payload[0] = 128;
        payload[1] = 128;
        payload[29] = 0x0B; // battery 11 (not charging): 11*100/0xB0 = 6
        let mut pkt = [0u8; BT_INPUT_REPORT_LEN];
        pkt[0] = 0x11;
        pkt[2..].copy_from_slice(&payload);
        let crc = crc32::bt_input_crc32(&pkt);
        pkt[74..78].copy_from_slice(&crc.to_le_bytes());

        let s = parse_bt(&pkt, None).unwrap().state;
        assert_eq!(s.lx, 128);
        assert_eq!(s.battery, 6);

        // Corrupt one payload byte → rejected.
        let mut bad = pkt;
        bad[10] ^= 0xFF;
        assert!(parse_bt(&bad, None).is_none());
    }

    #[test]
    fn transport_detection() {
        assert_eq!(connection_from_first_report(0x01, 64), Some(ConnectionType::Usb));
        assert_eq!(connection_from_first_report(0x11, 78), Some(ConnectionType::Bt));
        assert_eq!(connection_from_first_report(0x31, 78), None);
        assert_eq!(connection_from_first_report(0x01, 32), None);
    }
}
