//! Profiles tab: list, create, duplicate, delete, and edit profiles.

use hoc_core::actions::{ActionKind, SpecialAction};
use hoc_core::mapping::{MappableInput, XButton};
use hoc_core::profile::{LightbarMode, Profile};

use crate::service::{ServiceCmd, Shared};

/// Editor state for the profiles tab.
pub struct ProfileEditor {
    /// Currently selected profile name.
    pub selected: String,
    /// Working copy being edited (saved on demand).
    pub draft: Profile,
    /// Dirty marker for the label.
    pub dirty: bool,
    /// Text buffer for a new profile name.
    pub new_name: String,
}

impl Default for ProfileEditor {
    fn default() -> Self {
        Self::new()
    }
}

impl ProfileEditor {
    pub fn new() -> Self {
        let draft = hoc_core::config::load_profile("Default").unwrap_or_default();
        ProfileEditor {
            selected: "Default".into(),
            draft,
            dirty: false,
            new_name: String::new(),
        }
    }
}

/// Draw the profiles tab.
pub fn show(
    ui: &mut egui::Ui,
    editor: &mut ProfileEditor,
    shared: &Shared,
    send: &mut dyn FnMut(ServiceCmd),
) {
    let profiles: Vec<String> = shared.read(|s| s.profiles.clone());

    ui.heading("Profiles");

    ui.horizontal(|ui| {
        ui.label("Active profile set:");
        let slots: Vec<(u8, String)> = shared
            .read(|s| s.controllers.iter().map(|c| (c.slot, c.profile_name.clone())).collect());
        if slots.is_empty() {
            ui.label("(no controllers)");
        } else {
            ui.label(
                slots
                    .iter()
                    .map(|(s, p)| format!("pad {s}: {p}"))
                    .collect::<Vec<_>>()
                    .join(", "),
            );
        }
    });
    ui.add_space(6.0);

    ui.columns(2, |cols| {
        // Left: the profile library.
        cols[0].vertical(|ui| {
            ui.label("Library");
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    for name in &profiles {
                        let selected = *name == editor.selected;
                        let label = if selected {
                            format!("{name}   <- selected")
                        } else {
                            name.clone()
                        };
                        if ui.selectable_label(selected, label).clicked() {
                            load_into(editor, name);
                        }
                    }
                });
            ui.add_space(4.0);
            ui.text_edit_singleline(&mut editor.new_name);
            ui.horizontal(|ui| {
                let can_create = !editor.new_name.trim().is_empty();
                if ui.add_enabled(can_create, egui::Button::new("New")).clicked() {
                    let name = editor.new_name.trim().to_string();
                    editor.draft = Profile {
                        name: name.clone(),
                        ..Default::default()
                    };
                    editor.selected = name;
                    editor.new_name.clear();
                    editor.dirty = true;
                    save(editor, shared, send);
                }
                if ui.button("Duplicate").clicked() {
                    let name = format!("{} copy", editor.draft.name);
                    editor.draft = Profile {
                        name: name.clone(),
                        ..editor.draft.clone()
                    };
                    editor.selected = name;
                    editor.dirty = true;
                    save(editor, shared, send);
                }
                let can_delete = editor.selected != "Default" && profiles.contains(&editor.selected);
                if ui.add_enabled(can_delete, egui::Button::new("Delete")).clicked() {
                    let path = hoc_core::config::profiles_dir()
                        .join(format!("{}.toml", editor.selected));
                    let _ = std::fs::remove_file(path);
                    editor.selected = "Default".into();
                    load_into(editor, "Default");
                    send(ServiceCmd::ReloadProfiles);
                }
            });
        });

        // Right: the editor.
        cols[1].vertical(|ui| {
            let title = format!(
                "Editing `{}`{}",
                editor.selected,
                if editor.dirty { "  (unsaved)" } else { "" }
            );
            ui.strong(title);
            if ui.add_enabled(editor.dirty, egui::Button::new("Save profile")).clicked() {
                save(editor, shared, send);
            }
            ui.add_space(4.0);
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    editor_form(ui, editor);
                });
        });
    });
}

fn load_into(editor: &mut ProfileEditor, name: &str) {
    editor.selected = name.to_string();
    editor.draft = hoc_core::config::load_profile(name).unwrap_or_default();
    editor.dirty = false;
}

fn save(editor: &mut ProfileEditor, shared: &Shared, send: &mut dyn FnMut(ServiceCmd)) {
    match hoc_core::config::save_profile(&editor.draft) {
        Ok(_) => {
            editor.dirty = false;
            shared.log(&format!("profile `{}` saved", editor.draft.name));
            send(ServiceCmd::ReloadProfiles);
            send(ServiceCmd::SetProfile {
                slot: None,
                name: editor.draft.name.clone(),
            });
        }
        Err(e) => shared.log(&format!("profile save failed: {e}")),
    }
}

/// The profile editor form.
fn editor_form(ui: &mut egui::Ui, editor: &mut ProfileEditor) {
    // Split the editor into disjoint borrows: the draft and the dirty flag.
    let ProfileEditor { draft: d, dirty, .. } = editor;

    egui::CollapsingHeader::new("Identity")
        .default_open(false)
        .show(ui, |ui| {
            egui::Grid::new("identity").num_columns(2).show(ui, |ui| {
                ui.label("Name");
                if ui.text_edit_singleline(&mut d.name).changed() {
                    *dirty = true;
                }
                ui.end_row();
            });
        });

    egui::CollapsingHeader::new("Sticks & triggers")
        .default_open(true)
        .show(ui, |ui| {
            egui::Grid::new("sticks").num_columns(2).show(ui, |ui| {
                ui.label("Left dead zone (raw units)");
                if ui.add(egui::Slider::new(&mut d.sticks.left_deadzone, 0..=127)).changed() {
                    *dirty = true;
                }
                ui.end_row();
                ui.label("Right dead zone (raw units)");
                if ui.add(egui::Slider::new(&mut d.sticks.right_deadzone, 0..=127)).changed() {
                    *dirty = true;
                }
                ui.end_row();
                ui.label("L2 scale %");
                if ui.add(egui::Slider::new(&mut d.triggers.l2_scale, 0..=100)).changed() {
                    *dirty = true;
                }
                ui.end_row();
                ui.label("R2 scale %");
                if ui.add(egui::Slider::new(&mut d.triggers.r2_scale, 0..=100)).changed() {
                    *dirty = true;
                }
                ui.end_row();
            });
        });

    egui::CollapsingHeader::new("Button mapping")
        .default_open(true)
        .show(ui, |ui| {
            ui.label("DS4 input to XInput output");
            egui::ScrollArea::vertical()
                .max_height(260.0)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    egui::Grid::new("mapping")
                        .num_columns(2)
                        .spacing([8.0, 2.0])
                        .show(ui, |ui| {
                            for input in MappableInput::all() {
                                ui.label(input.label());
                                let mut current = d.mapping.output_for(input);
                                egui::ComboBox::from_id_source(format!("map_{}", input.label()))
                                    .selected_text(current.label())
                                    .width(120.0)
                                    .show_ui(ui, |ui| {
                                        for x in XButton::ALL {
                                            ui.selectable_value(&mut current, x, x.label());
                                        }
                                    });
                                if current != d.mapping.output_for(input) {
                                    d.mapping.set(input, current);
                                    *dirty = true;
                                }
                                ui.end_row();
                            }
                        });
                });
        });

    egui::CollapsingHeader::new("Light bar")
        .default_open(true)
        .show(ui, |ui| {
            egui::Grid::new("lightbar").num_columns(2).show(ui, |ui| {
                ui.label("Mode");
                let mode_label = match d.lightbar.mode {
                    LightbarMode::Static => "Static colour",
                    LightbarMode::Battery => "By battery",
                    LightbarMode::Off => "Off",
                };
                egui::ComboBox::from_id_source("lightbar_mode")
                    .selected_text(mode_label)
                    .width(140.0)
                    .show_ui(ui, |ui| {
                        let modes = [
                            (LightbarMode::Static, "Static colour"),
                            (LightbarMode::Battery, "By battery"),
                            (LightbarMode::Off, "Off"),
                        ];
                        for (m, label) in modes {
                            if ui.selectable_label(false, label).clicked() {
                                d.lightbar.mode = m;
                                *dirty = true;
                            }
                        }
                    });
                ui.end_row();
                ui.label("Static colour");
                let mut rgb = [
                    d.lightbar.color[0] as f32 / 255.0,
                    d.lightbar.color[1] as f32 / 255.0,
                    d.lightbar.color[2] as f32 / 255.0,
                ];
                if ui.color_edit_button_rgb(&mut rgb).changed() {
                    d.lightbar.color = [
                        (rgb[0] * 255.0).round() as u8,
                        (rgb[1] * 255.0).round() as u8,
                        (rgb[2] * 255.0).round() as u8,
                    ];
                    *dirty = true;
                }
                ui.end_row();
                ui.label("Flash on (2.5ms units)");
                if ui.add(egui::DragValue::new(&mut d.lightbar.flash_on)).changed() {
                    *dirty = true;
                }
                ui.end_row();
                ui.label("Flash off (2.5ms units)");
                if ui.add(egui::DragValue::new(&mut d.lightbar.flash_off)).changed() {
                    *dirty = true;
                }
                ui.end_row();
            });
        });

    egui::CollapsingHeader::new("Rumble")
        .default_open(true)
        .show(ui, |ui| {
            if ui.checkbox(&mut d.rumble.enabled, "Forward game rumble").changed() {
                *dirty = true;
            }
            if ui.add(egui::Slider::new(&mut d.rumble.left_scale, 0..=100).text("heavy %")).changed() {
                *dirty = true;
            }
            if ui.add(egui::Slider::new(&mut d.rumble.right_scale, 0..=100).text("light %")).changed() {
                *dirty = true;
            }
        });

    egui::CollapsingHeader::new("Touchpad")
        .default_open(true)
        .show(ui, |ui| {
            if ui.checkbox(&mut d.touchpad.as_mouse, "Touchpad steers the mouse").changed() {
                *dirty = true;
            }
            if d.touchpad.as_mouse {
                if ui
                    .add(egui::Slider::new(&mut d.touchpad.sensitivity, 0.1..=5.0).text("sensitivity"))
                    .changed()
                {
                    *dirty = true;
                }
                if ui
                    .checkbox(&mut d.touchpad.two_finger_tap_right_click, "Two-finger tap = right click")
                    .changed()
                {
                    *dirty = true;
                }
            }
        });

    egui::CollapsingHeader::new("Gyro")
        .default_open(true)
        .show(ui, |ui| {
            if ui.checkbox(&mut d.gyro.as_mouse, "Gyro steers the mouse").changed() {
                *dirty = true;
            }
            if d.gyro.as_mouse {
                if ui
                    .add(
                        egui::Slider::new(&mut d.gyro.sensitivity, 0.5..=40.0)
                            .text("pixels per degree"),
                    )
                    .changed()
                {
                    *dirty = true;
                }
                if ui.checkbox(&mut d.gyro.invert_y, "Invert vertical").changed() {
                    *dirty = true;
                }
                ui.horizontal(|ui| {
                    ui.label("Active while holding");
                    let mut label = d.gyro.active_button.clone().unwrap_or_default();
                    if ui.text_edit_singleline(&mut label).changed() {
                        d.gyro.active_button = if label.trim().is_empty() {
                            None
                        } else {
                            Some(label.trim().to_string())
                        };
                        *dirty = true;
                    }
                });
                ui.small("(empty = always on; use a button label like Touch Click, L1, Cross)");
            }
        });

    egui::CollapsingHeader::new("Special actions")
        .default_open(true)
        .show(ui, |ui| {
            actions_editor(ui, d, dirty);
        });
}

/// Editing of special actions.
fn actions_editor(ui: &mut egui::Ui, d: &mut Profile, dirty: &mut bool) {
    for (i, a) in d.actions.iter_mut().enumerate() {
        egui::CollapsingHeader::new(format!("Action {} — {}", i + 1, a.kind.label()))
            .show(ui, |ui| {
                // Triggers as a comma-separated label list.
                let mut trig = a.triggers.join(", ");
                ui.horizontal(|ui| {
                    ui.label("Triggers");
                    if ui.text_edit_singleline(&mut trig).changed() {
                        a.triggers = trig
                            .split(',')
                            .map(|t| t.trim().to_string())
                            .filter(|t| !t.is_empty())
                            .collect();
                        *dirty = true;
                    }
                });
                match a.kind {
                    ActionKind::PressKey => {
                        let mut keys = a.keys.join(", ");
                        ui.horizontal(|ui| {
                            ui.label("Keys");
                            if ui.text_edit_singleline(&mut keys).changed() {
                                a.keys = keys
                                    .split(',')
                                    .map(|k| k.trim().to_string())
                                    .filter(|k| !k.is_empty())
                                    .collect();
                                *dirty = true;
                            }
                        });
                        let mut hold = a.hold_ms;
                        if ui.add(egui::DragValue::new(&mut hold)).changed() {
                            a.hold_ms = hold;
                            *dirty = true;
                        }
                        ui.small("(key names: VK_LSHIFT, VK_F5, W, ENTER, ...)");
                    }
                    ActionKind::LaunchProgram => {
                        let mut program = a.program.clone().unwrap_or_default();
                        ui.horizontal(|ui| {
                            ui.label("Program");
                            if ui.text_edit_singleline(&mut program).changed() {
                                a.program = if program.trim().is_empty() {
                                    None
                                } else {
                                    Some(program.trim().to_string())
                                };
                                *dirty = true;
                            }
                        });
                        let mut args = a.args.join(", ");
                        ui.horizontal(|ui| {
                            ui.label("Arguments");
                            if ui.text_edit_singleline(&mut args).changed() {
                                a.args = args
                                    .split(',')
                                    .map(|t| t.trim().to_string())
                                    .filter(|t| !t.is_empty())
                                    .collect();
                                *dirty = true;
                            }
                        });
                    }
                    ActionKind::LoadProfile => {
                        let mut profile = a.profile.clone().unwrap_or_default();
                        ui.horizontal(|ui| {
                            ui.label("Profile");
                            if ui.text_edit_singleline(&mut profile).changed() {
                                a.profile = if profile.trim().is_empty() {
                                    None
                                } else {
                                    Some(profile.trim().to_string())
                                };
                                *dirty = true;
                            }
                        });
                    }
                    ActionKind::Macro => {
                        let mut script = a.macro_text.clone().unwrap_or_default();
                        ui.label("Macro script");
                        if ui
                            .add(
                                egui::TextEdit::multiline(&mut script)
                                    .desired_rows(3)
                                    .desired_width(320.0),
                            )
                            .changed()
                        {
                            a.macro_text = if script.trim().is_empty() {
                                None
                            } else {
                                Some(script)
                            };
                            *dirty = true;
                        }
                        ui.small("tokens: down:W up:W wait:100 mouse:12:-7 wheel:-2 ldown lup rdown rup");
                    }
                }
            });
    }
    ui.horizontal(|ui| {
        let mut add = |ui: &mut egui::Ui, kind: ActionKind| {
            if ui.button(format!("+ {}", kind.label().to_lowercase())).clicked() {
                d.actions.push(SpecialAction {
                    triggers: vec![],
                    kind,
                    keys: vec![],
                    hold_ms: 100,
                    program: None,
                    args: vec![],
                    profile: None,
                    macro_text: None,
                    repeat_while_held: false,
                });
                *dirty = true;
            }
        };
        add(ui, ActionKind::PressKey);
        add(ui, ActionKind::LaunchProgram);
        add(ui, ActionKind::LoadProfile);
        add(ui, ActionKind::Macro);
        if !d.actions.is_empty() && ui.button("Remove last").clicked() {
            d.actions.pop();
            *dirty = true;
        }
    });
    if d.actions.is_empty() {
        ui.label("(no special actions — add one with the buttons above)");
    }
}
