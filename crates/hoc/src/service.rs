//! The controller service: one manager thread that owns the HID bus and
//! the ViGEm client, and one worker thread per connected pad.
//!
//! ```text
//! GUI (egui, main thread)                 manager thread
//!   │ ServiceCmd (mpsc) ─────────────────────► reconcile devices,
//!   │ shared: Arc<Mutex<SharedState>>          spawn/remove workers,
//!   ▼                                          apply commands, autosave config
//!   worker threads (one per pad)
//!     read HID → parse → map → ViGEm X360 report
//!     ← rumble/lightbar feedback → write HID output
//!     push DSUDP frames → udp server thread
//! ```

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex, RwLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use hidapi::HidApi;

use hoc_core::config::{AppConfig, AutoProfileEntry};
use hoc_core::known_devices::{self, FeatureSet};
use hoc_core::profile::Profile;
use hoc_core::state::{ConnectionType, Ds4State};

use crate::udp_server::{self, UdpBroadcaster};
use crate::worker::{self, SendDevice, WorkerCtx};

/// Maximum concurrently served pads (the DSUDP protocol addresses 4).
pub const MAX_CONTROLLERS: usize = 4;

/// Usages accepted for the DualShock 4 HID collection (Generic Desktop
/// page, Gamepad/Joystick usage), mirroring the original `EnumerateDS4`.
const USAGE_GAMEPAD: u16 = 0x05;
const USAGE_JOYSTICK: u16 = 0x04;

// ---------------------------------------------------------------------------
// Shared state
// ---------------------------------------------------------------------------

/// A controller as the GUI and UDP server see it.
#[derive(Debug, Clone)]
pub struct ControllerSnapshot {
    pub slot: u8,
    pub device_name: String,
    pub connection: ConnectionType,
    pub serial: String,
    pub mac: String,
    pub battery: u8,
    pub charging: bool,
    pub xinput_index: Option<u32>,
    pub profile_name: String,
    pub state: Ds4State,
    pub rumble: (u8, u8),
    pub lightbar: [u8; 3],
}

/// Everything the GUI reads, updated by the service threads.
pub struct SharedState {
    pub controllers: Vec<ControllerSnapshot>,
    pub profiles: Vec<String>,
    pub vigem_status: String,
    pub udp_status: String,
    pub udp_enabled: bool,
    pub udp_port: u16,
    pub verbose: bool,
    pub log: VecDeque<String>,
    pub config: AppConfig,
    pub config_path: String,
    pub profiles_path: String,
    pub app_version: &'static str,
    /// Profile-load requests pushed by `load-profile` special actions.
    pub profile_requests: Vec<(u8, String)>,
}

/// Cloneable handle to the shared state.
#[derive(Clone)]
pub struct Shared {
    inner: Arc<Mutex<SharedState>>,
}

impl Shared {
    pub fn new() -> Shared {
        let config = hoc_core::config::load_or_create().unwrap_or_default();
        Shared {
            inner: Arc::new(Mutex::new(SharedState {
                controllers: Vec::new(),
                profiles: vec!["Default".into()],
                vigem_status: "connecting…".into(),
                udp_status: "idle".into(),
                udp_enabled: config.udp.enabled,
                udp_port: config.udp.port,
                verbose: config.logging.verbose,
                log: VecDeque::new(),
                config,
                config_path: hoc_core::config::config_file().display().to_string(),
                profiles_path: hoc_core::config::profiles_dir().display().to_string(),
                app_version: env!("CARGO_PKG_VERSION"),
                profile_requests: Vec::new(),
            })),
        }
    }

    /// Append a line to the log panel (keeps the last 400 lines).
    pub fn log(&self, msg: &str) {
        self.with(|s| {
            s.log.push_back(format!("{}  {}", local_time(), msg));
            while s.log.len() > 400 {
                s.log.pop_front();
            }
        });
    }

    /// Append a line only in verbose mode.
    pub fn log_verbose(&self, msg: &str) {
        if self.read(|s| s.verbose) {
            self.log(msg);
        }
    }

    /// Mutate the shared state.
    pub fn with<R>(&self, f: impl FnOnce(&mut SharedState) -> R) -> R {
        let mut guard = self.inner.lock().expect("shared state poisoned");
        f(&mut guard)
    }

    /// Inspect the shared state.
    pub fn read<R>(&self, f: impl FnOnce(&SharedState) -> R) -> R {
        let guard = self.inner.lock().expect("shared state poisoned");
        f(&guard)
    }
}

/// `[HH:MM:SS]` local-time prefix from `SystemTime`, no chrono dependency.
fn local_time() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let tod = secs % 86_400;
    let h = tod / 3600;
    let m = (tod % 3600) / 60;
    let s = tod % 60;
    format!("[{h:02}:{m:02}:{s:02}]")
}

// ---------------------------------------------------------------------------
// Commands and overrides
// ---------------------------------------------------------------------------

/// Commands from the GUI to the service manager.
#[derive(Debug, Clone)]
pub enum ServiceCmd {
    /// Set a light bar colour override (`None` clears it).
    SetLightbar { slot: u8, color: Option<[u8; 3]> },
    /// Fire a rumble test on the pad itself.
    RumbleTest { slot: u8, large: u8, small: u8, ms: u64 },
    /// Switch the profile of one pad (`None` = all pads).
    SetProfile { slot: Option<u8>, name: String },
    /// Rescan the profiles directory.
    ReloadProfiles,
    /// Apply and persist a new global config.
    ApplyConfig { config: AppConfig },
    /// Stop the service (also ends the process).
    Shutdown,
}

/// GUI-driven, per-controller runtime overrides.
pub struct ControllerOverrides {
    pub lightbar: Mutex<Option<[u8; 3]>>,
    pub rumble_until: Mutex<Option<(u8, u8, Instant)>>,
}

impl ControllerOverrides {
    pub fn new() -> Arc<ControllerOverrides> {
        Arc::new(ControllerOverrides {
            lightbar: Mutex::new(None),
            rumble_until: Mutex::new(None),
        })
    }
}

// ---------------------------------------------------------------------------
// The service
// ---------------------------------------------------------------------------

/// Handle to the running controller service.
pub struct ControllerService {
    cmd_tx: Sender<ServiceCmd>,
    _manager: JoinHandle<()>,
}

impl ControllerService {
    /// Start the manager thread. Failures are reported into the log panel
    /// rather than failing startup — the GUI still works without pads.
    pub fn start(shared: Shared, profiles: Vec<String>) -> ControllerService {
        let (cmd_tx, cmd_rx) = std::sync::mpsc::channel::<ServiceCmd>();
        shared.with(|s| s.profiles = profiles);
        let manager = std::thread::Builder::new()
            .name("hoc-manager".into())
            .spawn(move || manager_loop(shared, cmd_rx))
            .expect("failed to spawn manager thread");
        ControllerService { cmd_tx, _manager: manager }
    }

    /// Sender for GUI commands.
    pub fn cmd_tx(&self) -> &Sender<ServiceCmd> {
        &self.cmd_tx
    }
}

/// Bookkeeping for one live worker.
struct WorkerEntry {
    slot: u8,
    path: String,
    profile: Arc<RwLock<Profile>>,
    overrides: Arc<ControllerOverrides>,
    join: JoinHandle<()>,
    /// Raw X360 target handle, used to detach it from the bus after the
    /// worker thread exits.
    target_handle: hoc_win::VigemTargetHandle,
}

fn manager_loop(shared: Shared, cmd_rx: Receiver<ServiceCmd>) {
    // --- ViGEm client -------------------------------------------------------
    let vigem = match hoc_win::vigem::Vigem::connect() {
        Ok(v) => {
            shared.with(|s| s.vigem_status = "ViGEmBus connected".into());
            Arc::new(v)
        }
        Err(e) => {
            shared.log(&e);
            shared.with(|s| s.vigem_status = "ViGEmBus unavailable".into());
            None
        }
    };

    // --- HID bus -------------------------------------------------------------
    let mut hid = match HidApi::new() {
        Ok(h) => Some(h),
        Err(e) => {
            shared.log(&format!("HID init failed: {e}"));
            None
        }
    };

    // --- UDP server ------------------------------------------------------------
    let udp_enabled = Arc::new(AtomicBool::new(shared.read(|s| s.udp_enabled)));
    let udp_port = shared.read(|s| s.udp_port);
    let udp = udp_server::spawn(shared.clone(), Arc::clone(&udp_enabled), udp_port);

    let mut workers: Vec<WorkerEntry> = Vec::new();
    let mut auto_profile_active: Option<String> = None;

    shared.log("Hoc service started");

    loop {
        // --- commands -------------------------------------------------------
        match cmd_rx.recv_timeout(Duration::from_secs(1)) {
            Ok(cmd) => match cmd {
                ServiceCmd::Shutdown => break,
                ServiceCmd::SetLightbar { slot, color } => {
                    if let Some(entry) = workers.iter().find(|w| w.slot == slot) {
                        *entry.overrides.lightbar.lock().unwrap() = color;
                    }
                }
                ServiceCmd::RumbleTest { slot, large, small, ms } => {
                    if let Some(entry) = workers.iter().find(|w| w.slot == slot) {
                        *entry.overrides.rumble_until.lock().unwrap() =
                            Some((large, small, Instant::now() + Duration::from_millis(ms)));
                    }
                }
                ServiceCmd::SetProfile { slot, name } => {
                    apply_profile(&shared, &workers, slot, &name);
                }
                ServiceCmd::ReloadProfiles => {
                    let names = hoc_core::config::list_profiles().unwrap_or_default();
                    shared.with(|s| s.profiles = names);
                    shared.log("profiles reloaded");
                }
                ServiceCmd::ApplyConfig { config } => {
                    udp_enabled.store(config.udp.enabled, Ordering::Relaxed);
                    if config.udp.port != udp.port() {
                        shared.log("UDP port changes take effect after restarting Hoc");
                    }
                    shared.with(|s| {
                        s.udp_enabled = config.udp.enabled;
                        s.verbose = config.logging.verbose;
                        s.config = config.clone();
                    });
                    if let Err(e) = hoc_core::config::save(&config) {
                        shared.log(&format!("saving config failed: {e}"));
                    }
                    shared.log("config applied");
                }
            },
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        }

        // --- profile-load requests from special actions ----------------------
        let requests: Vec<(u8, String)> =
            shared.with(|s| std::mem::take(&mut s.profile_requests));
        for (slot, name) in requests {
            apply_profile(&shared, &workers, Some(slot), &name);
        }

        // --- auto-profiles: foreground process watcher -------------------------
        if let Some(fg) = hoc_win::foreground::foreground_process_name() {
            let hit: Option<AutoProfileEntry> = shared
                .read(|s| s.config.auto_profiles.clone())
                .into_iter()
                .find(|ap| ap.process.to_lowercase() == fg);
            let next = hit.map(|ap| ap.profile);
            if next != auto_profile_active {
                if let Some(name) = &next {
                    apply_profile(&shared, &workers, None, name);
                } else {
                    // Foreground switched away: fall back to Default.
                    apply_profile(&shared, &workers, None, "Default");
                }
                auto_profile_active = next;
            }
        }

        // --- reap finished workers ---------------------------------------------
        let mut finished = Vec::new();
        for (i, w) in workers.iter().enumerate() {
            if w.join.is_finished() {
                finished.push(i);
            }
        }
        for i in finished.into_iter().rev() {
            let entry = workers.swap_remove(i);
            let _ = entry.join.join();
            if let Some(v) = vigem.as_ref() {
                v.remove_target_handle(entry.target_handle);
            }
            shared.with(|s| s.controllers.retain(|c| c.slot != entry.slot));
            shared.log(&format!("controller slot {} disconnected", entry.slot));
        }

        // --- enumerate HID, spawn workers for new pads ---------------------------
        let Some(h) = hid.as_mut() else { continue };
        if h.refresh_devices().is_err() {
            continue;
        }
        // Collect (path, opened device, vid, pid, serial) for new nodes only.
        let mut spawns: Vec<(String, SendDevice, u16, u16, String)> = Vec::new();
        for info in h.device_list() {
            let vid = info.vendor_id();
            let pid = info.product_id();
            let Some(known) = known_devices::lookup(vid, pid) else { continue };
            if !known.supported {
                // Recognized hardware with an unsupported protocol build.
                shared.log_verbose(&format!(
                    "{} recognized but unsupported in this build",
                    known.name
                ));
                continue;
            }
            let usage_page = info.usage_page();
            let usage = info.usage();
            if usage_page != 0x01 || (usage != USAGE_GAMEPAD && usage != USAGE_JOYSTICK) {
                continue;
            }
            let path = info.path().to_string_lossy().into_owned();
            if workers.iter().any(|w| w.path == path) {
                continue;
            }
            if spawns.iter().any(|(p, ..)| *p == path) {
                continue;
            }
            if workers.len() + spawns.len() >= MAX_CONTROLLERS {
                break;
            }
            let Ok(device) = h.open_path(info.path()) else {
                continue;
            };
            let serial = info.serial_number().map(|s| s.to_string()).unwrap_or_default();
            spawns.push((path, SendDevice(device), vid, pid, serial));
        }

        for (path, device, vid, pid, serial) in spawns {
            spawn_worker(
                &shared,
                vigem.as_ref(),
                &udp,
                &mut workers,
                path,
                device,
                vid,
                pid,
                serial,
            );
        }
    }

    // --- shutdown ------------------------------------------------------------
    for entry in workers.drain(..) {
        let _ = entry.join.join();
        if let Some(v) = vigem.as_ref() {
            v.remove_target_handle(entry.target_handle);
        }
    }
    udp.shutdown();
    shared.log("Hoc service stopped");
}

/// Apply a profile name to one or all workers.
fn apply_profile(shared: &Shared, workers: &[WorkerEntry], slot: Option<u8>, name: &str) {
    let profile = match hoc_core::config::load_profile(name) {
        Ok(p) => p,
        Err(e) => {
            shared.log(&format!("profile `{name}` failed: {e}"));
            return;
        }
    };
    let mut applied = 0;
    for entry in workers
        .iter()
        .filter(|w| slot.map_or(true, |s| w.slot == s))
    {
        *entry.profile.write().unwrap() = profile.clone();
        shared.with(|s| {
            if let Some(c) = s.controllers.iter_mut().find(|c| c.slot == entry.slot) {
                c.profile_name = profile.name.clone();
            }
        });
        applied += 1;
    }
    if applied > 0 {
        shared.log(&format!("profile `{}` applied to {applied} pad(s)", profile.name));
    }
}

#[allow(clippy::too_many_arguments)]
fn spawn_worker(
    shared: &Shared,
    vigem: Option<&Arc<hoc_win::vigem::Vigem>>,
    udp: &Arc<UdpBroadcaster>,
    workers: &mut Vec<WorkerEntry>,
    path: String,
    device: SendDevice,
    vid: u16,
    pid: u16,
    serial: String,
) {
    let Some(vigem) = vigem else {
        shared.log("cannot start controller: ViGEmBus unavailable");
        return;
    };
    let Some(slot) = (0..MAX_CONTROLLERS as u8).find(|s| {
        !workers.iter().any(|w| w.slot == *s)
    }) else {
        return;
    };

    let known = known_devices::lookup(vid, pid);
    let device_name = known.map(|k| k.name).unwrap_or("DS4").to_string();
    let features = known.map(|k| k.features).unwrap_or_default();

    let mut target = vigem.new_x360_target();
    if let Err(e) = vigem.target_add(&mut target) {
        shared.log(&format!("could not create virtual controller: {e}"));
        return;
    }
    if let Err(e) = target.register_notification() {
        shared.log(&format!("rumble feedback unavailable: {e}"));
    }
    let target_handle = target.raw_handle();

    let profile = Arc::new(RwLock::new(
        hoc_core::config::load_profile("Default").unwrap_or_default(),
    ));
    let overrides = ControllerOverrides::new();

    shared.log(&format!("controller slot {slot}: {device_name} starting"));

    let ctx = WorkerCtx {
        slot,
        device,
        device_name,
        serial,
        features,
        target,
        shared: shared.clone(),
        udp: Arc::clone(udp),
        profile: Arc::clone(&profile),
        overrides: Arc::clone(&overrides),
    };

    let join = match std::thread::Builder::new()
        .name(format!("hoc-pad-{slot}"))
        .spawn(move || worker::run(ctx))
    {
        Ok(j) => j,
        Err(e) => {
            shared.log(&format!("spawn worker failed: {e}"));
            vigem.remove_target_handle(target_handle);
            return;
        }
    };

    workers.push(WorkerEntry {
        slot,
        path,
        profile,
        overrides,
        join,
        target_handle,
    });
}
