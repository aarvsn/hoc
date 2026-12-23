//! Settings tab: global configuration — DSUDP server, logging,
//! auto-profile bindings, paths.

use hoc_core::config::AppConfig;

use crate::service::{ServiceCmd, Shared};

/// Draw the settings tab.
pub fn show(
    ui: &mut egui::Ui,
    settings: &mut Option<AppConfig>,
    shared: &Shared,
    log_follow: &mut bool,
    send: &mut dyn FnMut(ServiceCmd),
) {
    // Populate the editing copy from the live config on first visit.
    if settings.is_none() {
        *settings = Some(shared.read(|s| s.config.clone()));
    }
    let Some(cfg) = settings.as_mut() else { return };

    ui.heading("Settings");

    egui::CollapsingHeader::new("DSUDP server")
        .default_open(true)
        .show(ui, |ui| {
            ui.checkbox(&mut cfg.udp.enabled, "Serve pad data (PS4 Remote Play and friends)");
            ui.horizontal(|ui| {
                ui.label("Port");
                ui.add(egui::DragValue::new(&mut cfg.udp.port));
            });
            ui.label(
                "The server binds 127.0.0.1 only. A port change takes effect \
                 after restarting Hoc.",
            );
        });

    egui::CollapsingHeader::new("Logging")
        .default_open(true)
        .show(ui, |ui| {
            ui.checkbox(&mut cfg.logging.verbose, "Verbose per-report diagnostics");
            ui.checkbox(log_follow, "Follow the log pane");
        });

    egui::CollapsingHeader::new("Auto-profiles (switch on foreground process)")
        .default_open(true)
        .show(ui, |ui| {
            ui.label(
                "While a listed process owns the foreground window, its profile is \
                 applied to every pad; falling back to Default when it closes.",
            );
            ui.add_space(4.0);
            egui::Grid::new("auto_profiles")
                .num_columns(3)
                .spacing([8.0, 2.0])
                .show(ui, |ui| {
                    for ap in cfg.auto_profiles.iter_mut() {
                        ui.label("Process");
                        ui.text_edit_singleline(&mut ap.process);
                        ui.text_edit_singleline(&mut ap.profile);
                        ui.end_row();
                    }
                });
            ui.horizontal(|ui| {
                if ui.button("+ binding").clicked() {
                    cfg.auto_profiles.push(hoc_core::config::AutoProfileEntry {
                        process: "game.exe".into(),
                        profile: "Default".into(),
                    });
                }
                if !cfg.auto_profiles.is_empty() && ui.button("Remove last").clicked() {
                    cfg.auto_profiles.pop();
                }
            });
        });

    ui.add_space(6.0);
    ui.separator();
    let mut save = false;
    let mut revert = false;
    ui.horizontal(|ui| {
        save = ui.button("Save and apply").clicked();
        revert = ui.button("Revert to live config").clicked();
    });
    if save {
        send(ServiceCmd::ApplyConfig { config: cfg.clone() });
    }
    if revert {
        *settings = Some(shared.read(|s| s.config.clone()));
    }

    ui.add_space(10.0);
    ui.separator();
    ui.label("Paths");
    ui.label(format!("config:    {}", shared.read(|s| s.config_path.clone())));
    ui.label(format!("profiles: {}", shared.read(|s| s.profiles_path.clone())));
    ui.label(format!("version:   Hoc {}", shared.read(|s| s.app_version.to_string())));

    ui.add_space(8.0);
    ui.separator();
    ui.label(
        "Hoc is a community rewrite of the DS4Windows lineage in Rust, \
         open source under MIT at github.com/aarvsn/hoc.",
    );
}
