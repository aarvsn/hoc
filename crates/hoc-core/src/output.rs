//! DualShock 4 HID output report builders: rumble motors + light bar.
//!
//! * **USB** — 32-byte report `0x05`:
//!   `[0]=0x05, [1]=flags, [2]=0x04, [4]=right/light motor, [5]=left/heavy
//!   motor, [6..9]=RGB, [9..11]=flash on/off durations`.
//! * **Bluetooth** — 78-byte report `0x11` with the same payload shifted by
//!   two bytes plus a trailing CRC-32. Byte 1 carries the poll rate:
//!   `0xC0 | poll`.
//!
//! `flags` is the output feature byte: rumble `0x01`, light bar `0x02`,
//! flash `0x04` — the original default is `0x07`.

use crate::crc32;

/// USB output report id.
pub const USB_OUTPUT_REPORT_ID: u8 = 0x05;
/// USB output report length (max output report size of a DS4).
pub const USB_OUTPUT_REPORT_LEN: usize = 32;
/// Bluetooth output report id.
pub const BT_OUTPUT_REPORT_ID: u8 = 0x11;
/// Bluetooth output report length.
pub const BT_OUTPUT_REPORT_LEN: usize = 78;
/// Default output features: rumble + light bar + flash enabled.
pub const OUTPUT_FEATURES_DEFAULT: u8 = 0x07;

/// Rumble + light bar command destined for the pad.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ds4Output {
    /// Fast/light motor strength (0..255). Right side on the pad.
    pub right_motor: u8,
    /// Slow/heavy motor strength (0..255). Left side on the pad.
    pub left_motor: u8,
    /// Light bar red.
    pub red: u8,
    /// Light bar green.
    pub green: u8,
    /// Light bar blue.
    pub blue: u8,
    /// Flash "on" duration, 2.5 ms units. 0 disables flashing.
    pub flash_on: u8,
    /// Flash "off" duration, 2.5 ms units.
    pub flash_off: u8,
}

impl Default for Ds4Output {
    fn default() -> Self {
        // DS4Windows' defaults: dim white light bar, no rumble.
        Ds4Output {
            right_motor: 0,
            left_motor: 0,
            red: 0,
            green: 0,
            blue: 0,
            flash_on: 0,
            flash_off: 0,
        }
    }
}

impl Ds4Output {
    /// Build the 32-byte USB `0x05` report.
    pub fn to_usb_report(&self) -> [u8; USB_OUTPUT_REPORT_LEN] {
        let mut r = [0u8; USB_OUTPUT_REPORT_LEN];
        r[0] = USB_OUTPUT_REPORT_ID;
        r[1] = OUTPUT_FEATURES_DEFAULT;
        r[2] = 0x04;
        r[4] = self.right_motor;
        r[5] = self.left_motor;
        r[6] = self.red;
        r[7] = self.green;
        r[8] = self.blue;
        r[9] = self.flash_on;
        r[10] = self.flash_off;
        r
    }

    /// Build the 78-byte Bluetooth `0x11` report with CRC.
    pub fn to_bt_report(&self, bt_poll_rate: u8) -> [u8; BT_OUTPUT_REPORT_LEN] {
        let mut r = [0u8; BT_OUTPUT_REPORT_LEN];
        r[0] = BT_OUTPUT_REPORT_ID;
        r[1] = 0xC0 | (bt_poll_rate & 0x3F);
        r[3] = OUTPUT_FEATURES_DEFAULT;
        r[4] = 0x04;
        r[6] = self.right_motor;
        r[7] = self.left_motor;
        r[8] = self.red;
        r[9] = self.green;
        r[10] = self.blue;
        r[11] = self.flash_on;
        r[12] = self.flash_off;
        let crc = crc32::bt_output_crc32(&r);
        r[74..78].copy_from_slice(&crc.to_le_bytes());
        r
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usb_report_layout() {
        let out = Ds4Output {
            right_motor: 0x11,
            left_motor: 0x22,
            red: 0x33,
            green: 0x44,
            blue: 0x55,
            flash_on: 0x66,
            flash_off: 0x77,
        };
        let r = out.to_usb_report();
        assert_eq!(r[0], 0x05);
        assert_eq!(r[1], 0x07);
        assert_eq!(r[2], 0x04);
        assert_eq!(r[4], 0x11);
        assert_eq!(r[5], 0x22);
        assert_eq!(r[6..9], [0x33, 0x44, 0x55]);
        assert_eq!(r[9], 0x66);
        assert_eq!(r[10], 0x77);
        assert_eq!(r[11..32].iter().filter(|&&b| b != 0).count(), 0);
    }

    #[test]
    fn bt_report_has_valid_crc() {
        let out = Ds4Output {
            right_motor: 40,
            left_motor: 80,
            red: 0,
            green: 64,
            blue: 255,
            flash_on: 0,
            flash_off: 0,
        };
        let r = out.to_bt_report(0x00);
        assert_eq!(r[0], 0x11);
        assert_eq!(r[1], 0xC0);
        assert_eq!(r[3], 0x07);
        assert_eq!(r[6], 40);
        assert_eq!(r[7], 80);
        // Round-trip the CRC using a copy with the CRC field re-zeroed.
        let recv = u32::from_le_bytes([r[74], r[75], r[76], r[77]]);
        let mut copy = r;
        copy[74..78].fill(0);
        assert_eq!(recv, crc32::bt_output_crc32(&copy));
    }
}
