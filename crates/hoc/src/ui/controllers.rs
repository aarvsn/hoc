//! Controllers tab: one live card per connected pad — status, input
//! tester, light bar control and rumble test.

use egui::RichText;

use hoc_core::state::{ConnectionType, Ds4Button};

use crate::service::{ControllerSnapshot, ServiceCmd, Shared};

/// Draw the controllers tab.
pub fn show(ui: &mut egui::Ui, shared: &Shared, send: &mut dyn FnMut(ServiceCmd)) {
    let snapshots: Vec<ControllerSnapshot> = shared.read(|s| s.controllers.clone());

    if snapshots.is_empty() {
        ui.vertical_centered(|ui| {
            ui.add_space(ui.available_height() * 0.3);
            ui.label(
                RichText::new(
                    "No DualShock 4 controllers connected.\n\n\
                     Connect a pad over USB or Bluetooth and press its PS button.",
                )
                .weak()
                .size(16.0),
            );
        });
        return;
    }

    ui.heading("Connected controllers");
    ui.add_space(6.0);

    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for c in &snapshots {
                controller_card(ui, c, send);
                ui.add_space(10.0);
            }
        });
}

fn controller_card(ui: &mut egui::Ui, c: &ControllerSnapshot, send: &mut dyn FnMut(ServiceCmd)) {
    egui::CollapsingHeader::new(
        RichText::new(format!(
            "Controller {} — {}",
            c.slot + 1,
            c.device_name
        ))
        .strong(),
    )
    .default_open(true)
    .show(ui, |ui| {
        ui.add_space(2.0);
        status_line(ui, c);
        ui.add_space(4.0);
        ui.columns(2, |cols| {
            input_tester(&mut cols[0], c);
            controls(&mut cols[1], c, send);
        });
    });
}

fn status_line(ui: &mut egui::Ui, c: &ControllerSnapshot) {
    ui.horizontal(|ui| {
        let conn = match c.connection {
            ConnectionType::Usb => "USB",
            ConnectionType::Bt => "Bluetooth",
            ConnectionType::SonyWa => "Sony wireless adapter",
        };
        ui.label(conn);
        ui.separator();
        ui.label(format!("MAC {mac}", mac = c.mac));
        ui.separator();
        if !c.serial.is_empty() {
            ui.label(format!("serial {}", c.serial));
            ui.separator();
        }
        let pct = c.battery as f32 / 100.0;
        ui.label(format!("{}%", c.battery));
        let color = if c.charging {
            egui::Color32::from_rgb(64, 128, 255)
        } else if c.battery < 20 {
            egui::Color32::RED
        } else {
            egui::Color32::from_rgb(64, 160, 64)
        };
        ui.add(egui::ProgressBar::new(pct).desired_width(80.0).fill(color));
        if c.charging {
            ui.label("charging");
        }
        ui.separator();
        match c.xinput_index {
            Some(i) => ui.label(format!("XInput slot {i}")),
            None => ui.label("XInput slot n/a"),
        };
        ui.separator();
        ui.label(format!("profile `{}`", c.profile_name));
    });
}

fn input_tester(ui: &mut egui::Ui, c: &ControllerSnapshot) {
    ui.heading("Live input");
    let s = &c.state;

    // Sticks as X/Y readouts with small gauges.
    egui::Grid::new("sticks").num_columns(4).spacing([10.0, 4.0]).show(ui, |ui| {
        ui.label("Left stick");
        ui.label(format!("X {:3}", s.lx as i16));
        ui.label(format!("Y {:3}", s.ly as i16));
        ui.label(format!("L2 {:3}", s.l2));
        ui.end_row();
        ui.label("Right stick");
        ui.label(format!("X {:3}", s.rx as i16));
        ui.label(format!("Y {:3}", s.ry as i16));
        ui.label(format!("R2 {:3}", s.r2));
        ui.end_row();
        if let Some(m) = &s.motion {
            ui.label("Gyro deg/s");
            ui.label(format!("P {:+.1}", m.ang_vel_pitch));
            ui.label(format!("Y {:+.1}", m.ang_vel_yaw));
            ui.label(format!("R {:+.1}", m.ang_vel_roll));
            ui.end_row();
            ui.label("Accel G");
            ui.label(format!("X {:+.2}", m.accel_x_g));
            ui.label(format!("Y {:+.2}", m.accel_y_g));
            ui.label(format!("Z {:+.2}", m.accel_z_g));
            ui.end_row();
        }
        ui.label("Touch");
        if s.touch0.active {
            ui.label(format!("1: {}×{}", s.touch0.x, s.touch0.y));
        } else {
            ui.label("1: —");
        }
        if s.touch1.active {
            ui.label(format!("2: {}×{}", s.touch1.x, s.touch1.y));
        } else {
            ui.label("2: —");
        }
        ui.end_row();
    });
    ui.add_space(4.0);

    // Buttons as a lit grid.
    ui.label("Buttons");
    let mut pressed = 0;
    egui::Grid::new("buttons").num_columns(6).spacing([6.0, 6.0]).show(ui, |ui| {
        let mut col = 0;
        for b in Ds4Button::ALL {
            let on = s.button(b);
            if on {
                pressed += 1;
            }
            let label = RichText::new(b.label()).monospace().size(12.0).background_color(
                if on {
                    egui::Color32::from_rgb(90, 160, 255)
                } else {
                    egui::Color32::from_gray(40)
                },
            );
            ui.label(label);
            col += 1;
            if col % 6 == 0 {
                ui.end_row();
            }
        }
    });
    if pressed == 0 {
        ui.label("(nothing pressed)");
    }
}

fn controls(ui: &mut egui::Ui, c: &ControllerSnapshot, send: &mut dyn FnMut(ServiceCmd)) {
    ui.heading("Pad controls");

    // Light bar override.
    let mut color = [c.lightbar[0] as f32 / 255.0, c.lightbar[1] as f32 / 255.0, c.lightbar[2] as f32 / 255.0];
    ui.label("Light bar override");
    if ui
        .color_edit_button_rgb(&mut color)
        .changed()
    {
        let bytes = [
            (color[0] * 255.0).round() as u8,
            (color[1] * 255.0).round() as u8,
            (color[2] * 255.0).round() as u8,
        ];
        send(ServiceCmd::SetLightbar { slot: c.slot, color: Some(bytes) });
    }
    if ui.button("Clear override (profile decides)").clicked() {
        send(ServiceCmd::SetLightbar { slot: c.slot, color: None });
    }

    ui.add_space(6.0);
    ui.label("Rumble test");
    ui.horizontal(|ui| {
        if ui.button("Light 1s").clicked() {
            send(ServiceCmd::RumbleTest { slot: c.slot, large: 0, small: 200, ms: 1000 });
        }
        if ui.button("Heavy 1s").clicked() {
            send(ServiceCmd::RumbleTest { slot: c.slot, large: 200, small: 0, ms: 1000 });
        }
        if ui.button("Both 1s").clicked() {
            send(ServiceCmd::RumbleTest { slot: c.slot, large: 180, small: 180, ms: 1000 });
        }
    });
    ui.label(format!(
        "game rumble now: light {}, heavy {}",
        c.rumble.1, c.rumble.0
    ));
}
