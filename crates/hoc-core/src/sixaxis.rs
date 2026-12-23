//! Gyroscope / accelerometer calibration and unit conversion.
//!
//! The DualShock 4 stores factory calibration in HID feature report `0x05`
//! (Bluetooth) or `0x02` (USB): a 41-byte blob of little-endian 16-bit
//! samples — biases for gyro pitch/yaw/roll, plus plus/minus ranges for
//! every axis. [`SixAxisCalibration::from_feature_report`] decodes it.
//!
//! The conversion math mirrors the original implementation:
//!
//! * gyro raw value → `(raw - bias) * (sensNumer / sensDenom)` in
//!   "16ths of degrees per second", divided by 16 for deg/s.
//! * accelerometer raw value → `(raw - bias) * (2 * 8192 / range)`, divided
//!   by 8192 for G.

use crate::state::Motion;

/// Accelerometer resolution per 1 G.
pub const ACC_RES_PER_G: i32 = 8192;
/// Gyroscope resolution in 1 deg/s units.
pub const GYRO_RES_IN_DEG_SEC: i32 = 16;

/// Per-axis calibration entry: bias plus sensitivity fraction.
#[derive(Debug, Clone, Copy, Default)]
struct AxisCalib {
    bias: i32,
    sens_numer: i32,
    sens_denom: i32,
}

impl AxisCalib {
    fn apply(&self, raw: i32) -> i32 {
        if self.sens_denom == 0 {
            return raw - self.bias;
        }
        (raw - self.bias) * self.sens_numer / self.sens_denom
    }
}

/// Factory calibration for one pad.
#[derive(Debug, Clone, Default)]
pub struct SixAxisCalibration {
    gyro_pitch: AxisCalib,
    gyro_yaw: AxisCalib,
    gyro_roll: AxisCalib,
    accel_x: AxisCalib,
    accel_y: AxisCalib,
    accel_z: AxisCalib,
}

impl SixAxisCalibration {
    /// Decode the 41-byte feature report (byte 0 is the report id).
    /// `use_alt_gyro_calib` mirrors the original `useAltGyroCalib` flag:
    /// USB pads store the gyro plus/minus samples in adjacent pairs while
    /// Bluetooth pads interleave them, so the two transports read the
    /// table differently.
    pub fn from_feature_report(
        data: &[u8],
        use_alt_gyro_calib: bool,
    ) -> Option<SixAxisCalibration> {
        if data.len() < 37 {
            return None;
        }
        let s16 = |i: usize| -> i32 {
            i16::from_le_bytes([data[i], data[i + 1]]) as i32
        };

        let mut cal = SixAxisCalibration {
            gyro_pitch: AxisCalib { bias: s16(1), sens_numer: 0, sens_denom: 0 },
            gyro_yaw: AxisCalib { bias: s16(3), sens_numer: 0, sens_denom: 0 },
            gyro_roll: AxisCalib { bias: s16(5), sens_numer: 0, sens_denom: 0 },
            accel_x: AxisCalib::default(),
            accel_y: AxisCalib::default(),
            accel_z: AxisCalib::default(),
        };

        let (pitch_plus, pitch_minus, yaw_plus, yaw_minus, roll_plus, roll_minus) =
            if use_alt_gyro_calib {
                (
                    s16(7), s16(9), s16(11), s16(13), s16(15), s16(17),
                )
            } else {
                (
                    s16(7), s16(13), s16(9), s16(15), s16(11), s16(17),
                )
            };

        let gyro_speed_plus = s16(19);
        let gyro_speed_minus = s16(21);
        let gyro_speed_2x = gyro_speed_plus + gyro_speed_minus;

        cal.gyro_pitch.sens_numer = gyro_speed_2x * GYRO_RES_IN_DEG_SEC;
        cal.gyro_pitch.sens_denom = pitch_plus - pitch_minus;
        cal.gyro_yaw.sens_numer = gyro_speed_2x * GYRO_RES_IN_DEG_SEC;
        cal.gyro_yaw.sens_denom = yaw_plus - yaw_minus;
        cal.gyro_roll.sens_numer = gyro_speed_2x * GYRO_RES_IN_DEG_SEC;
        cal.gyro_roll.sens_denom = roll_plus - roll_minus;

        for (axis, plus, minus) in [
            (&mut cal.accel_x, s16(23), s16(25)),
            (&mut cal.accel_y, s16(27), s16(29)),
            (&mut cal.accel_z, s16(31), s16(33)),
        ] {
            let range = plus - minus;
            axis.bias = plus - range / 2;
            axis.sens_numer = 2 * ACC_RES_PER_G;
            axis.sens_denom = range;
        }

        let valid = cal.gyro_pitch.sens_denom != 0
            && cal.gyro_yaw.sens_denom != 0
            && cal.gyro_roll.sens_denom != 0
            && cal.accel_x.sens_denom != 0
            && cal.accel_y.sens_denom != 0
            && cal.accel_z.sens_denom != 0;
        if valid { Some(cal) } else { None }
    }

    /// Convert one gyro + accel sample pair into [`Motion`] (deg/s and G).
    ///
    /// `gyro`/`accel` are the 6 raw little-endian byte pairs from the input
    /// report. The motion timestamp is tracked separately by
    /// [`MotionClock`].
    pub fn process(&self, gyro: &[u8; 6], accel: &[u8; 6]) -> Motion {
        let g = |i: usize| i16::from_le_bytes([gyro[i], gyro[i + 1]]) as i32;
        let a = |i: usize| i16::from_le_bytes([accel[i], accel[i + 1]]) as i32;

        let pitch = self.gyro_pitch.apply(g(0));
        let yaw = self.gyro_yaw.apply(g(2));
        let roll = self.gyro_roll.apply(g(4));
        let ax = self.accel_x.apply(a(0));
        let ay = self.accel_y.apply(a(2));
        let az = self.accel_z.apply(a(4));

        Motion {
            ang_vel_pitch: pitch as f64 / GYRO_RES_IN_DEG_SEC as f64,
            ang_vel_yaw: yaw as f64 / GYRO_RES_IN_DEG_SEC as f64,
            ang_vel_roll: roll as f64 / GYRO_RES_IN_DEG_SEC as f64,
            accel_x_g: ax as f64 / ACC_RES_PER_G as f64,
            accel_y_g: ay as f64 / ACC_RES_PER_G as f64,
            accel_z_g: az as f64 / ACC_RES_PER_G as f64,
        }
    }
}

/// Tracks the pad's 16-bit report timestamp and converts it into a
/// monotonic microsecond counter (16/3 µs per unit, wrapping at 65536).
#[derive(Debug, Clone, Default)]
pub struct MotionClock {
    prev: Option<u16>,
    total_micro_sec: u64,
}

impl MotionClock {
    pub fn new() -> Self {
        Self::default()
    }

    /// Feed the current pad timestamp; returns the accumulated microseconds.
    pub fn step(&mut self, ds4_timestamp: u16) -> u64 {
        let delta_units: u32 = match self.prev {
            None => ds4_timestamp as u32,
            Some(prev) => {
                if prev > ds4_timestamp {
                    // Wrapped: 65535 - prev + stamp + 1
                    (0xFFFF - prev as u32) + ds4_timestamp as u32 + 1
                } else {
                    ds4_timestamp as u32 - prev as u32
                }
            }
        };
        self.prev = Some(ds4_timestamp);
        // 16/3 µs per unit, matching the original implementation.
        let micros = delta_units * 16 / 3;
        self.total_micro_sec += micros as u64;
        self.total_micro_sec
    }

    /// Reset (used when the pad reconnects or resyncs).
    pub fn reset(&mut self) {
        self.prev = None;
        self.total_micro_sec = 0;
    }

    /// Current accumulator.
    pub fn total_micro_sec(&self) -> u64 {
        self.total_micro_sec
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn feature_report_decode() {
        // 41 bytes, id 0x05, all-zero table minus a couple of fields to
        // make denominators non-zero.
        let mut data = [0u8; 41];
        data[0] = 0x05;
        // gyro plus/minus pairs that produce non-zero denominators:
        // pitch plus=100 (0x0064) at 7, minus=0 at 13 etc.
        data[7] = 100;
        data[9] = 80;
        data[11] = 60;
        data[13] = 40;
        data[15] = 20;
        data[17] = 10;
        // gyro speed plus/minus
        data[19] = 16;
        data[21] = 16;
        // accel ranges
        data[23] = 0x00;
        data[24] = 0x20; // plus = 8192
        data[25] = 0x00;
        data[26] = 0xE0; // minus = -8192
        data[27] = 0x00;
        data[28] = 0x20;
        data[29] = 0x00;
        data[30] = 0xE0;
        data[31] = 0x00;
        data[32] = 0x20;
        data[33] = 0x00;
        data[34] = 0xE0;

        let cal = SixAxisCalibration::from_feature_report(&data, false).unwrap();
        // gyro sens denom = 100 - 40 = 60; numer = 32 * 16 = 512
        assert_eq!(cal.gyro_pitch.sens_denom, 60);
        assert_eq!(cal.gyro_pitch.sens_numer, 512);
        // accel range = 8192 - (-8192) = 16384, numer = 2*8192 = 16384 → 1:1
        assert_eq!(cal.accel_x.sens_denom, 16384);
        assert_eq!(cal.accel_x.bias, 0);
    }

    #[test]
    fn short_report_rejected() {
        assert!(SixAxisCalibration::from_feature_report(&[0u8; 20], false).is_none());
    }
}
