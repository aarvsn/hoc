//! The DSUDP wire protocol (`DSUC`/`DSUS` packets on UDP port 26760).
//!
//! This is the protocol DS4Windows speaks on `127.0.0.1:26760` so that
//! PS4 Remote Play (and other motion-aware clients like Steam's gyro
//! plumbing and PSNow) can consume full-fidelity pad state including
//! touchpad contacts and motion data.
//!
//! Packet layout (all little-endian):
//!
//! ```text
//! offset  size  field
//! 0       4     magic "DSUC" (client) / "DSUS" (server)
//! 4       2     protocol version
//! 6       2     message length (payload only)
//! 8       4     CRC-32 of the whole packet with this field zeroed
//! 12      4     server id (responses) / client id (requests)
//! 16      4     message type
//! 20      ..    payload
//! ```
//!
//! Message types: `0x100000` version req/rsp, `0x100001` port list /
//! port info, `0x100002` pad data request / pad data response.

use crate::crc32;
use crate::state::{ConnectionType, Ds4State};

/// Protocol version advertised by the server.
pub const MAX_PROTOCOL_VERSION: u16 = 1001;
/// Magic bytes for client -> server packets.
pub const DSUC_MAGIC: [u8; 4] = *b"DSUC";
/// Magic bytes for server -> client packets.
pub const DSUS_MAGIC: [u8; 4] = *b"DSUS";
/// Fixed length of a pad data response packet.
pub const PAD_DATA_RSP_LEN: usize = 100;
/// Maximum number of pads the protocol can address.
pub const NUMBER_SLOTS: usize = 4;

/// Message type constants.
pub mod message_type {
    pub const DSUC_VERSION_REQ: u32 = 0x100000;
    pub const DSUS_VERSION_RSP: u32 = 0x100000;
    pub const DSUC_LIST_PORTS: u32 = 0x100001;
    pub const DSUS_PORT_INFO: u32 = 0x100001;
    pub const DSUC_PAD_DATA_REQ: u32 = 0x100002;
    pub const DSUS_PAD_DATA_RSP: u32 = 0x100002;
}

/// Pad metadata advertised in port-info and pad-data responses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PadMeta {
    /// Slot index 0..4.
    pub pad_id: u8,
    /// 0 = disconnected, 1 = reserved, 2 = connected.
    pub pad_state: PadState,
    /// Pad model byte.
    pub model: DsModel,
    /// Transport byte.
    pub connection_type: DsConnection,
    /// Pad MAC address bytes (as reported by the HID serial).
    pub mac_address: [u8; 6],
    /// Battery byte per the protocol enum.
    pub battery: DsBattery,
    /// Whether the pad currently produces reports.
    pub is_active: bool,
}

impl PadMeta {
    /// Derive the protocol battery enum from charge percent and charging.
    pub fn battery_from_percent(pct: u8, charging: bool) -> DsBattery {
        if charging {
            if pct >= 99 { DsBattery::Charged } else { DsBattery::Charging }
        } else if pct < 10 {
            DsBattery::Dying
        } else if pct < 25 {
            DsBattery::Low
        } else if pct < 50 {
            DsBattery::Medium
        } else if pct < 75 {
            DsBattery::High
        } else {
            DsBattery::Full
        }
    }
}

/// Pad state byte.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum PadState {
    Disconnected = 0x00,
    Reserved = 0x01,
    Connected = 0x02,
}

/// Pad model byte.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum DsModel {
    None = 0x00,
    Ds3 = 0x01,
    Ds4 = 0x02,
    Generic = 0x03,
}

/// Connection byte.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum DsConnection {
    None = 0x00,
    Usb = 0x01,
    Bluetooth = 0x02,
}

impl From<ConnectionType> for DsConnection {
    fn from(c: ConnectionType) -> Self {
        match c {
            ConnectionType::Usb => DsConnection::Usb,
            ConnectionType::SonyWa => DsConnection::Usb,
            ConnectionType::Bt => DsConnection::Bluetooth,
        }
    }
}

/// Battery byte.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum DsBattery {
    None = 0x00,
    Dying = 0x01,
    Low = 0x02,
    Medium = 0x03,
    High = 0x04,
    Full = 0x05,
    Charging = 0xEE,
    Charged = 0xEF,
}

impl DsBattery {
    fn byte(self) -> u8 {
        self as u8
    }
}

// ---------------------------------------------------------------------------
// Decoding client requests
// ---------------------------------------------------------------------------

/// One decoded client request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClientRequest {
    VersionReq,
    ListPorts { pad_ids: Vec<u8> },
    PadDataReq { reg_flags: u8, pad_id: u8, mac: [u8; 6] },
}

/// Decode one datagram. Returns `None` for anything malformed (bad magic,
/// bad CRC, oversized claims) — mirrors the original's silent drops.
pub fn decode_request(buf: &[u8]) -> Option<ClientRequest> {
    if buf.len() < 20 || buf.len() > 1024 {
        return None;
    }
    if buf[0..4] != DSUC_MAGIC {
        return None;
    }
    let proto = u16::from_le_bytes([buf[4], buf[5]]);
    if proto > MAX_PROTOCOL_VERSION {
        return None;
    }
    let payload_len = u16::from_le_bytes([buf[6], buf[7]]) as usize;
    let total = payload_len + 16;
    if total < 4 + 2 + 2 + 4 + 4 + 4 {
        return None;
    }
    if total > buf.len() {
        return None;
    }
    let packet = &buf[..total];

    // CRC over the packet with the field zeroed.
    let mut crc_buf = packet.to_vec();
    crc_buf[8..12].fill(0);
    let recv_crc = u32::from_le_bytes([packet[8], packet[9], packet[10], packet[11]]);
    if recv_crc != crc32::crc32(&crc_buf) {
        return None;
    }

    let msg_type = u32::from_le_bytes([packet[16], packet[17], packet[18], packet[19]]);
    match msg_type {
        message_type::DSUC_VERSION_REQ => Some(ClientRequest::VersionReq),
        message_type::DSUC_LIST_PORTS => {
            // payload: i32 request count, then pad id bytes
            if packet.len() < 24 {
                return None;
            }
            let n = i32::from_le_bytes([
                packet[20], packet[21], packet[22], packet[23],
            ]) as usize;
            if n > NUMBER_SLOTS {
                return None;
            }
            if packet.len() < 24 + n {
                return None;
            }
            let ids = packet[24..24 + n].to_vec();
            if ids.iter().any(|&id| id as usize >= NUMBER_SLOTS) {
                return None;
            }
            Some(ClientRequest::ListPorts { pad_ids: ids })
        }
        message_type::DSUC_PAD_DATA_REQ => {
            // payload: reg flags, pad id, 6 MAC bytes = 8 bytes -> 28 total.
            if packet.len() < 28 {
                return None;
            }
            let reg_flags = packet[20];
            let pad_id = packet[21];
            let mut mac = [0u8; 6];
            mac.copy_from_slice(&packet[22..28]);
            Some(ClientRequest::PadDataReq { reg_flags, pad_id, mac })
        }
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Encoding server responses
// ---------------------------------------------------------------------------

/// Assemble a DSUS packet: 16-byte header + payload, CRC patched in.
///
/// The payload starts with the message type, matching the documented
/// layout (`offset 16 = message type, offset 20 = message body`).
fn assemble(server_id: u32, payload: &[u8]) -> Vec<u8> {
    let mut pkt = Vec::with_capacity(16 + payload.len());
    pkt.extend_from_slice(&DSUS_MAGIC);
    pkt.extend_from_slice(&MAX_PROTOCOL_VERSION.to_le_bytes());
    pkt.extend_from_slice(&(payload.len() as u16).to_le_bytes());
    pkt.extend_from_slice(&[0, 0, 0, 0]); // CRC placeholder
    pkt.extend_from_slice(&server_id.to_le_bytes());
    pkt.extend_from_slice(payload);
    let crc = crc32::crc32(&pkt);
    pkt[8..12].copy_from_slice(&crc.to_le_bytes());
    pkt
}

/// Build the version response.
pub fn encode_version_rsp(server_id: u32) -> Vec<u8> {
    let mut payload = Vec::with_capacity(8);
    payload.extend_from_slice(&message_type::DSUS_VERSION_RSP.to_le_bytes());
    payload.extend_from_slice(&MAX_PROTOCOL_VERSION.to_le_bytes());
    payload.extend_from_slice(&[0, 0]);
    assemble(server_id, &payload)
}

/// Build the port-info response for one slot.
pub fn encode_port_info(server_id: u32, meta: &PadMeta) -> Vec<u8> {
    let mut payload = Vec::with_capacity(16);
    payload.extend_from_slice(&message_type::DSUS_PORT_INFO.to_le_bytes());
    payload.push(meta.pad_id);
    payload.push(meta.pad_state as u8);
    payload.push(meta.model as u8);
    payload.push(meta.connection_type as u8);
    payload.extend_from_slice(&meta.mac_address);
    payload.push(meta.battery.byte());
    payload.push(0);
    assemble(server_id, &payload)
}

/// Build the pad-data response for one report.
///
/// The 100-byte packet mirrors the original `PadDataRspPacket` layout —
/// buttons, sticks (Y inverted by convention), per-button analog pressure
/// bytes, both touch contacts, motion timestamp/accel/gyro — with the
/// packet counter from the state.
pub fn encode_pad_data_rsp(server_id: u32, meta: &PadMeta, s: &Ds4State) -> Vec<u8> {
    let mut p = Vec::with_capacity(PAD_DATA_RSP_LEN);
    // Header.
    p.extend_from_slice(&DSUS_MAGIC);
    p.extend_from_slice(&MAX_PROTOCOL_VERSION.to_le_bytes());
    p.extend_from_slice(&((PAD_DATA_RSP_LEN - 16) as u16).to_le_bytes());
    p.extend_from_slice(&[0, 0, 0, 0]); // CRC
    p.extend_from_slice(&server_id.to_le_bytes());
    p.extend_from_slice(&message_type::DSUS_PAD_DATA_RSP.to_le_bytes());
    // Pad meta.
    p.push(meta.pad_id);
    p.push(meta.pad_state as u8);
    p.push(meta.model as u8);
    p.push(meta.connection_type as u8);
    p.extend_from_slice(&meta.mac_address);
    p.push(meta.battery.byte());
    p.push(u8::from(meta.is_active));
    // Packet counter.
    p.extend_from_slice(&s.packet_counter.to_le_bytes());
    // Buttons 1: dpad/options/L3/R3/share.
    let mut b1 = 0u8;
    if s.button(crate::state::Ds4Button::DpadLeft) { b1 |= 0x80; }
    if s.button(crate::state::Ds4Button::DpadDown) { b1 |= 0x40; }
    if s.button(crate::state::Ds4Button::DpadRight) { b1 |= 0x20; }
    if s.button(crate::state::Ds4Button::DpadUp) { b1 |= 0x10; }
    if s.button(crate::state::Ds4Button::Options) { b1 |= 0x08; }
    if s.button(crate::state::Ds4Button::R3) { b1 |= 0x04; }
    if s.button(crate::state::Ds4Button::L3) { b1 |= 0x02; }
    if s.button(crate::state::Ds4Button::Share) { b1 |= 0x01; }
    p.push(b1);
    // Buttons 2: faces + shoulders + digital triggers.
    let mut b2 = 0u8;
    if s.button(crate::state::Ds4Button::Square) { b2 |= 0x80; }
    if s.button(crate::state::Ds4Button::Cross) { b2 |= 0x40; }
    if s.button(crate::state::Ds4Button::Circle) { b2 |= 0x20; }
    if s.button(crate::state::Ds4Button::Triangle) { b2 |= 0x10; }
    if s.button(crate::state::Ds4Button::R1) { b2 |= 0x08; }
    if s.button(crate::state::Ds4Button::L1) { b2 |= 0x04; }
    if s.button(crate::state::Ds4Button::R2) { b2 |= 0x02; }
    if s.button(crate::state::Ds4Button::L2) { b2 |= 0x01; }
    p.push(b2);
    // PS + touch click as separate bytes.
    p.push(u8::from(s.button(crate::state::Ds4Button::Ps)));
    p.push(u8::from(s.button(crate::state::Ds4Button::TouchButton)));
    // Sticks, Y inverted by convention.
    p.push(s.lx);
    p.push(255 - s.ly);
    p.push(s.rx);
    p.push(255 - s.ry);
    // Analog pressure bytes.
    for btn in [
        crate::state::Ds4Button::DpadLeft,
        crate::state::Ds4Button::DpadDown,
        crate::state::Ds4Button::DpadRight,
        crate::state::Ds4Button::DpadUp,
        crate::state::Ds4Button::Square,
        crate::state::Ds4Button::Cross,
        crate::state::Ds4Button::Circle,
        crate::state::Ds4Button::Triangle,
        crate::state::Ds4Button::R1,
        crate::state::Ds4Button::L1,
    ] {
        p.push(if s.button(btn) { 0xFF } else { 0x00 });
    }
    // Triggers analog.
    p.push(s.r2);
    p.push(s.l2);
    // Touch contacts (no filler byte: touch 1 starts directly at 56).
    for t in [s.touch0, s.touch1] {
        p.push(u8::from(t.active));
        p.push(t.id);
        p.extend_from_slice(&t.x.to_le_bytes());
        p.extend_from_slice(&t.y.to_le_bytes());
    }
    // Motion.
    if let Some(m) = s.motion {
        p.extend_from_slice(&s.total_micro_sec.to_le_bytes());
        for v in [m.accel_x_g as f32, m.accel_y_g as f32, -(m.accel_z_g as f32)] {
            p.extend_from_slice(&v.to_le_bytes());
        }
        for v in [
            m.ang_vel_pitch as f32,
            m.ang_vel_yaw as f32,
            m.ang_vel_roll as f32,
        ] {
            p.extend_from_slice(&v.to_le_bytes());
        }
    } else {
        p.extend_from_slice(&[0u8; 8 + 12 + 12]);
    }
    // Pad to 100 bytes (should already be exactly 100).
    while p.len() < PAD_DATA_RSP_LEN {
        p.push(0);
    }
    p.truncate(PAD_DATA_RSP_LEN);
    // CRC last.
    let crc = crc32::crc32(&p);
    p[8..12].copy_from_slice(&crc.to_le_bytes());
    p
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::Ds4Button;

    fn sample_state() -> Ds4State {
        let mut s = Ds4State::default();
        s.lx = 128;
        s.ly = 0;
        s.rx = 255;
        s.ry = 128;
        s.l2 = 10;
        s.r2 = 240;
        s.set_button(Ds4Button::Cross, true);
        s.set_button(Ds4Button::L1, true);
        s.set_button(Ds4Button::Ps, true);
        s.touch0 = crate::state::TouchPoint { id: 3, active: true, x: 500, y: 300 };
        s.packet_counter = 42;
        s
    }

    fn sample_meta() -> PadMeta {
        PadMeta {
            pad_id: 0,
            pad_state: PadState::Connected,
            model: DsModel::Ds4,
            connection_type: DsConnection::Bluetooth,
            mac_address: [0xA0, 1, 2, 3, 4, 5],
            battery: DsBattery::High,
            is_active: true,
        }
    }

    #[test]
    fn version_rsp_layout() {
        let pkt = encode_version_rsp(0x1122_3344);
        assert_eq!(pkt.len(), 16 + 8);
        assert_eq!(&pkt[0..4], b"DSUS");
        assert_eq!(u16::from_le_bytes([pkt[4], pkt[5]]), 1001);
        assert_eq!(u16::from_le_bytes([pkt[6], pkt[7]]), 8);
        // CRC zeroed while computing: verify by recomputation.
        let mut copy = pkt.clone();
        copy[8..12].fill(0);
        assert_eq!(u32::from_le_bytes([pkt[8], pkt[9], pkt[10], pkt[11]]), crc32::crc32(&copy));
    }

    #[test]
    fn pad_data_rsp_length_and_fields() {
        let pkt = encode_pad_data_rsp(7, &sample_meta(), &sample_state());
        assert_eq!(pkt.len(), 100);
        // pad id at 20, is_active at 31, counter at 32..36
        assert_eq!(pkt[20], 0);
        assert_eq!(pkt[31], 1);
        assert_eq!(u32::from_le_bytes([pkt[32], pkt[33], pkt[34], pkt[35]]), 42);
        // sticks at 40..44: lx, 255-ly, rx, 255-ry
        assert_eq!(pkt[40], 128);
        assert_eq!(pkt[41], 255 - 0);
        assert_eq!(pkt[42], 255);
        assert_eq!(pkt[43], 255 - 128);
        // triggers analog at 54, 55: r2 then l2
        assert_eq!(pkt[54], 240);
        assert_eq!(pkt[55], 10);
        // CRC valid
        let mut copy = pkt.clone();
        copy[8..12].fill(0);
        assert_eq!(u32::from_le_bytes([pkt[8], pkt[9], pkt[10], pkt[11]]), crc32::crc32(&copy));
    }

    #[test]
    fn garbage_is_rejected() {
        assert!(decode_request(b"").is_none());
        assert!(decode_request(b"DSUCxxxx").is_none());
        let mut pkt = Vec::new();
        pkt.extend_from_slice(b"DSUC");
        pkt.extend_from_slice(&1001u16.to_le_bytes());
        pkt.extend_from_slice(&4u16.to_le_bytes());
        pkt.extend_from_slice(&[0; 4]);
        pkt.extend_from_slice(&1u32.to_le_bytes());
        pkt.extend_from_slice(&message_type::DSUC_VERSION_REQ.to_le_bytes());
        pkt.extend_from_slice(&[0; 4]);
        // bad CRC (zeros) must fail
        assert!(decode_request(&pkt).is_none());
    }

    #[test]
    fn version_req_roundtrip() {
        let mut pkt = Vec::new();
        pkt.extend_from_slice(b"DSUC");
        pkt.extend_from_slice(&1001u16.to_le_bytes());
        pkt.extend_from_slice(&4u16.to_le_bytes());
        pkt.extend_from_slice(&[0; 4]);
        pkt.extend_from_slice(&1u32.to_le_bytes());
        pkt.extend_from_slice(&message_type::DSUC_VERSION_REQ.to_le_bytes());
        let crc = crc32::crc32(&pkt);
        pkt[8..12].copy_from_slice(&crc.to_le_bytes());
        assert!(matches!(decode_request(&pkt), Some(ClientRequest::VersionReq)));
    }

    #[test]
    fn battery_mapping() {
        assert_eq!(PadMeta::battery_from_percent(5, false), DsBattery::Dying);
        assert_eq!(PadMeta::battery_from_percent(20, false), DsBattery::Low);
        assert_eq!(PadMeta::battery_from_percent(40, false), DsBattery::Medium);
        assert_eq!(PadMeta::battery_from_percent(60, false), DsBattery::High);
        assert_eq!(PadMeta::battery_from_percent(90, false), DsBattery::Full);
        assert_eq!(PadMeta::battery_from_percent(90, true), DsBattery::Charging);
        assert_eq!(PadMeta::battery_from_percent(100, true), DsBattery::Charged);
    }
}
