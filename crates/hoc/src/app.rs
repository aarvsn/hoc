//! The egui front end: tabbed panes over the shared service state.

use std::sync::mpsc::Sender;

use hoc_core::config::AppConfig;

use crate::service::{ServiceCmd, Shared};
use crate::ui;

/// Which pane is front-most.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Controllers,
    Profiles,
    Settings,
    Log,
}

impl Tab {
    pub fn label(&self) -> &'static str {
        match self {
            Tab::Controllers => "Controllers",
            Tab::Profiles => "Profiles",
            Tab::Settings => "Settings",
            Tab::Log => "Log",
        }
    }
}

/// The eframe application.
pub struct HocApp {
    shared: Shared,
    cmd_tx: Sender<ServiceCmd>,
    tab: Tab,
    /// Profiles editor state.
    editor: ui::profiles::ProfileEditor,
    /// Settings editor state (edited copy of the config).
    settings: Option<AppConfig>,
    /// Log pane follow toggle.
    log_follow: bool,
}

impl HocApp {
    pub fn new(shared: Shared, cmd_tx: Sender<ServiceCmd>) -> HocApp {
        HocApp {
            shared,
            cmd_tx,
            tab: Tab::Controllers,
            editor: ui::profiles::ProfileEditor::new(),
            settings: None,
            log_follow: true,
        }
    }
}

impl eframe::App for HocApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Refresh continuously while the service produces state.
        ctx.request_repaint();

        egui::TopBottomPanel::top("hoc_top").show(ctx, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.heading("Hoc");
                ui.separator();
                for tab in [Tab::Controllers, Tab::Profiles, Tab::Settings, Tab::Log] {
                    if ui.selectable_label(self.tab == tab, tab.label()).clicked() {
                        self.tab = tab;
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(self.shared.read(|s| s.vigem_status.clone()));
                    ui.separator();
                    let n = self.shared.read(|s| s.controllers.len());
                    ui.label(format!("{n} pad(s)"));
                    if ui.small_button("Quit").clicked() {
                        let _ = self.cmd_tx.send(ServiceCmd::Shutdown);
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });
            });
            ui.add_space(2.0);
        });

        egui::CentralPanel::default().show(ctx, |ui| {
            // Sender closure borrowing only the command channel, so the
            // editor fields stay mutably borrowable inside the tabs.
            let cmd_tx = &self.cmd_tx;
            let mut sender = |cmd: ServiceCmd| {
                let _ = cmd_tx.send(cmd);
            };
            match self.tab {
                Tab::Controllers => {
                    ui::controllers::show(ui, &self.shared, &mut sender)
                }
                Tab::Profiles => {
                    ui::profiles::show(ui, &mut self.editor, &self.shared, &mut sender)
                }
                Tab::Settings => {
                    ui::settings::show(
                        ui,
                        &mut self.settings,
                        &self.shared,
                        &mut self.log_follow,
                        &mut sender,
                    )
                }
                Tab::Log => ui::logpane::show(ui, &self.shared, &mut self.log_follow),
            }
        });
    }
}
