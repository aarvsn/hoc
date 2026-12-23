//! Log pane: the service log, newest at the bottom, with follow mode.

use crate::service::Shared;

/// Draw the log tab.
pub fn show(ui: &mut egui::Ui, shared: &Shared, log_follow: &mut bool) {
    ui.horizontal(|ui| {
        ui.checkbox(log_follow, "Follow (scroll to bottom)");
        let n = shared.read(|s| s.log.len());
        ui.label(format!("{n} lines"));
    });
    ui.separator();

    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .stick_to_bottom(*log_follow)
        .show(ui, |ui| {
            shared.read(|s| {
                for line in s.log.iter() {
                    ui.label(line.clone());
                }
            });
        });
}
