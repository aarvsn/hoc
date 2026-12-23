//! Hoc — a DualShock 4 remapper and virtual Xbox 360 controller server
//! for Windows, rebuilt in Rust from the DS4Windows lineage and rebranded
//! for [aarvsn/hoc](https://github.com/aarvsn/hoc).
//!
//! This binary wires the crates together:
//!
//! * `hoc-core` — protocol, mapping, profiles, DSUDP.
//! * `hoc-win`  — ViGEmBus client FFI, SendInput, foreground process.
//! * this crate — the controller service (worker threads), the DSUDP
//!   server thread and the egui front end.
//!
//! Windows-only by design: a `compile_error!` guards non-Windows builds.

#[cfg(not(target_os = "windows"))]
compile_error!("Hoc is a Windows-only application. It drives the ViGEmBus driver, Win32 HID and SendInput.");

#[cfg(target_os = "windows")]
mod app;
#[cfg(target_os = "windows")]
mod service;
#[cfg(target_os = "windows")]
mod udp_server;
#[cfg(target_os = "windows")]
mod worker;

#[cfg(target_os = "windows")]
mod ui;

#[cfg(target_os = "windows")]
fn main() -> eframe::Result<()> {
    // Shared state between the service and the GUI.
    let shared = service::Shared::new();

    // Load config (creates defaults on first run) and the stock profile.
    if let Err(e) = hoc_core::config::load_or_create() {
        shared.log(&format!("config error: {e}"));
    }
    let stock_profile = hoc_core::profile::Profile::default();
    if let Err(e) = hoc_core::config::ensure_profiles_dir(&stock_profile) {
        shared.log(&format!("profiles error: {e}"));
    }
    let mut profiles = hoc_core::config::list_profiles().unwrap_or_else(|_| vec!["Default".into()]);
    if !profiles.contains(&"Default".to_string()) {
        profiles.insert(0, "Default".into());
    }

    // Spin up the controller service (manager thread, workers, DSUDP).
    let service = service::ControllerService::start(shared.clone(), profiles);

    // Run the GUI on the main thread (the Win32 message pump requirement).
    let app = app::HocApp::new(shared, service.cmd_tx().clone());
    // Keep the service handle alive until the GUI exits.
    let _service_kept = service;

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1020.0, 700.0])
            .with_min_inner_size([760.0, 520.0])
            .with_title(concat!("Hoc ", env!("CARGO_PKG_VERSION"))),
        ..Default::default()
    };
    eframe::run_native(
        "Hoc",
        options,
        Box::new(move |_cc| Box::new(app) as Box<dyn eframe::App>),
    )
}
