//! Recognized DualShock 4-compatible hardware.
//!
//! The table mirrors the `knownDevices` list from the original project,
//! trimmed to devices whose behaviour matches the DS4 v1/v2 protocol.
//! DualSense (and other next-gen hardware) reports use a different layout
//! and are explicitly marked [`KnownDevice::supported`] = `false` so the
//! service can log a "recognized but unsupported in this build" message
//! instead of silently mis-parsing.

/// Bit flags describing quirks of a particular pad, mirroring
/// `VidPidFeatureSet` in the original project.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FeatureSet(pub u32);

impl FeatureSet {
    /// Input arrives as USB-style `0x01` data even over Bluetooth.
    pub const ONLY_INPUT_DATA_0x01: FeatureSet = FeatureSet(1 << 0);
    /// Output must use the short `0x05` USB-style report over Bluetooth.
    pub const ONLY_OUTPUT_DATA_0x05: FeatureSet = FeatureSet(1 << 1);
    /// Pad never accepts output data (rumble/light bar unsupported).
    pub const NO_OUTPUT_DATA: FeatureSet = FeatureSet(1 << 2);
    /// Battery field in the input report is garbage.
    pub const NO_BATTERY_READING: FeatureSet = FeatureSet(1 << 3);
    /// Gyro calibration feature report is unsupported.
    pub const NO_GYRO_CALIB: FeatureSet = FeatureSet(1 << 4);

    pub fn contains(&self, other: FeatureSet) -> bool {
        self.0 & other.0 == other.0
    }
}

/// One recognized VID/PID pair.
#[derive(Debug, Clone, Copy)]
pub struct KnownDevice {
    pub vendor_id: u16,
    pub product_id: u16,
    pub name: &'static str,
    pub features: FeatureSet,
    /// `false` = recognized, but this build does not support the protocol.
    pub supported: bool,
}

const fn dev(vid: u16, pid: u16, name: &'static str, features: FeatureSet) -> KnownDevice {
    KnownDevice { vendor_id: vid, product_id: pid, name, features, supported: true }
}

const SONY_VID: u16 = 0x054C;
const RAZER_VID: u16 = 0x1532;
const NACON_VID: u16 = 0x146B;
const HORI_VID: u16 = 0x0F0D;

/// All known devices.
pub static KNOWN_DEVICES: &[KnownDevice] = &[
    dev(SONY_VID, 0x05C4, "DualShock 4 v.1", FeatureSet::default()),
    dev(SONY_VID, 0x09CC, "DualShock 4 v.2", FeatureSet::default()),
    dev(SONY_VID, 0x0BA0, "Sony USB Wireless Adapter (DS4)", FeatureSet::default()),
    dev(RAZER_VID, 0x1000, "Razer Raiju PS4", FeatureSet::default()),
    dev(
        RAZER_VID,
        0x1100,
        "Razer Raion Fightpad PS4",
        FeatureSet::NO_GYRO_CALIB,
    ),
    dev(NACON_VID, 0x0D01, "Nacon Revol Pro v.1", FeatureSet::NO_GYRO_CALIB),
    dev(NACON_VID, 0x0D02, "Nacon Revol Pro v.2", FeatureSet::NO_GYRO_CALIB),
    dev(
        HORI_VID,
        0x00EE,
        "Hori PS4 Mini Wired",
        // No output data, no battery, no gyro calibration.
        FeatureSet(1 << 2 | 1 << 3 | 1 << 4),
    ),
    dev(0x7545, 0x0104, "Armor 3 LU Cobra", FeatureSet::default()),
    dev(0x2E95, 0x7725, "Scuf Vantage", FeatureSet::default()),
    dev(0x11C0, 0x4001, "PS4 Fun Controller", FeatureSet::default()),
    dev(0x0C12, 0x0E20, "Brook Mars Controller (DS4 mode)", FeatureSet::default()),
    dev(
        RAZER_VID,
        0x100A,
        "Razer Raiju TE BT",
        // BT reports arrive in USB shape and output uses the short form.
        FeatureSet(1 << 0 | 1 << 1 | 1 << 3 | 1 << 4),
    ),
    dev(RAZER_VID, 0x1007, "Razer Raiju TE USB", FeatureSet::default()),
    dev(RAZER_VID, 0x1004, "Razer Raiju UE USB", FeatureSet::default()),
    dev(
        RAZER_VID,
        0x1009,
        "Razer Raiju UE BT",
        FeatureSet(1 << 0 | 1 << 1 | 1 << 3 | 1 << 4),
    ),
    dev(0x0C12, 0x57AB, "Warrior Joypad JS083", FeatureSet::NO_GYRO_CALIB),
    dev(0x0C12, 0x0E16, "Steel Play MetalTech P4", FeatureSet::default()),
    // Recognized but unsupported in this build (different report layouts).
    KnownDevice {
        vendor_id: SONY_VID,
        product_id: 0x0CE6,
        name: "DualSense",
        features: FeatureSet::default(),
        supported: false,
    },
    KnownDevice {
        vendor_id: SONY_VID,
        product_id: 0x0DF2,
        name: "DualSense Edge",
        features: FeatureSet::default(),
        supported: false,
    },
];

/// Look up a device by VID/PID.
pub fn lookup(vendor_id: u16, product_id: u16) -> Option<&'static KnownDevice> {
    KNOWN_DEVICES
        .iter()
        .find(|d| d.vendor_id == vendor_id && d.product_id == product_id)
}
