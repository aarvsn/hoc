//! CRC-32 (IEEE 802.3, reflected, polynomial `0xEDB88320`) helpers.
//!
//! Three flavours are needed to talk to DualShock 4 pads and DSUDP clients:
//!
//! * [`crc32`] — the standard checksum (same result as `zlib.crc32`).
//!   Used for every DSUDP packet.
//! * [`crc32_update`] — a seeded, non-inverted update used to chain data.
//! * [`bt_input_crc32`] — the Bluetooth *input* report checksum: the pad
//!   computes a CRC over the first 74 bytes of the 78-byte `0x11` report with
//!   the non-standard initial value `HAM_SEED` (this mirrors the constant
//!   `HamSeed = 2351727372` in the original C# implementation).
//! * [`bt_output_crc32`] — the Bluetooth *output* report checksum: a CRC
//!   started from the state after consuming the single byte `0xA3`, over
//!   the whole report, with the result inverted at the end.

/// Reflected polynomial used by every CRC in this module.
const POLY: u32 = 0xEDB88320;

/// Seed used by DualShock 4 pads when checksumming Bluetooth input reports.
pub const HAM_SEED: u32 = 2351727372;

fn table() -> [u32; 256] {
    let mut tbl = [0u32; 256];
    for (i, slot) in tbl.iter_mut().enumerate() {
        let mut c = i as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { POLY ^ (c >> 1) } else { c >> 1 };
        }
        *slot = c;
    }
    tbl
}

fn process(mut crc: u32, data: &[u8]) -> u32 {
    // Table generation on the fly would be slow in a hot loop; build once.
    use std::sync::OnceLock;
    static TABLE: OnceLock<[u32; 256]> = OnceLock::new();
    let tbl = TABLE.get_or_init(table);
    for &b in data {
        crc = (crc >> 8) ^ tbl[((crc ^ b as u32) & 0xFF) as usize];
    }
    crc
}

/// Standard CRC-32 (IEEE) checksum of `data`, equivalent to `zlib.crc32`.
pub fn crc32(data: &[u8]) -> u32 {
    !process(0xFFFF_FFFF, data)
}

/// Seeded CRC-32 update: continues a checksum from `seed`, without the
/// leading `0xFFFF_FFFF` init and without the final inversion.
pub fn crc32_update(seed: u32, data: &[u8]) -> u32 {
    process(seed, data)
}

/// CRC of a Bluetooth *input* report. `report` is the full 78-byte `0x11`
/// packet; the pad hashes the first 74 bytes starting from [`HAM_SEED`]
/// and transmits the inverted result in the last four bytes.
pub fn bt_input_crc32(report: &[u8]) -> u32 {
    assert!(report.len() >= 78, "BT input report must be at least 78 bytes");
    !process(HAM_SEED, &report[..74])
}

/// CRC of a Bluetooth *output* report. `report` is the buffer that will be
/// written, with the trailing four CRC bytes already zeroed. Mirrors the
/// original: seed the state with the single byte `0xA3`, continue over the
/// whole report, invert at the end.
pub fn bt_output_crc32(report: &[u8]) -> u32 {
    let seed = process(0xFFFF_FFFF, &[0xA3]);
    !process(seed, report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn standard_check_value() {
        // Classic CRC-32 check value: crc32("123456789") == 0xCBF43926.
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn empty_input_is_zero() {
        assert_eq!(crc32(b""), 0);
    }

    #[test]
    fn bt_output_crc_is_seed_chained() {
        // bt_output_crc32 must equal crc32(&[0xA3, ...report]) because the
        // 0xA3 pre-pass is just an ordinary continuation of the polynomial.
        let report = [0u8; 78];
        let mut chained = vec![0xA3u8];
        chained.extend_from_slice(&report);
        assert_eq!(bt_output_crc32(&report), crc32(&chained));
    }
}
