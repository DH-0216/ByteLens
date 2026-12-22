//! Settings page.

use eframe::egui::{self, Align, Layout, RichText, Ui};

use crate::core::settings::{Shared, ThemeChoice, Unit};
use crate::feature::Feature;
use crate::ui::theme;
use crate::ui::widgets::icon::Icon;
use crate::ui::widgets::stat_card::card;

pub struct Settings {
    shared: Shared,
    new_folder: String,
    rejected: Option<&'static str>,
}

impl Settings {
    pub fn new(shared: Shared) -> Self {
        Self {
            shared,
            new_folder: String::new(),
            rejected: None,
        }
    }
}

/// A title and explanation on the left, the control on the right.
fn row(ui: &mut Ui, title: &str, about: &str, control: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.label(RichText::new(title).size(15.0).variation("wght", 600.0));
            ui.small(about);
        });
        ui.with_layout(Layout::right_to_left(Align::Center), control);
    });
}

impl Feature for Settings {
    fn name(&self) -> &'static str {
        "Settings"
    }

    fn icon(&self) -> Icon {
        Icon::Settings
    }

    fn title(&self) -> &'static str {
        "Settings"
    }

    fn ui(&mut self, ui: &mut egui::Ui) {
        let settings = &mut *self.shared.borrow_mut();
        let mut save = false;
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.set_max_width(820.0);
            ui.spacing_mut().interact_size.y = 32.0;

            card(ui).show(ui, |ui| {
                let about = "Dark, light, or follow your Windows preference.";
                row(ui, "Theme", about, |ui| {
                    // Laid out right to left, so listed in reverse.
                    for (choice, label) in [
                        (ThemeChoice::System, "System"),
                        (ThemeChoice::Light, "Light"),
                        (ThemeChoice::Dark, "Dark"),
                    ] {
                        if ui
                            .selectable_value(&mut settings.theme, choice, label)
                            .changed()
                        {
                            theme::choose(ui.ctx(), choice);
                            save = true;
                        }
                    }
                });
            });
            ui.add_space(16.0);

            card(ui).show(ui, |ui| {
                let about = "The Disk page lists files of this size and above.";
                row(ui, "Default minimum file size", about, |ui| {
                    egui::ComboBox::from_id_salt("default unit")
                        .width(48.0)
                        .selected_text(settings.unit.label())
                        .show_ui(ui, |ui| {
                            for unit in [Unit::Mb, Unit::Gb] {
                                let choice =
                                    ui.selectable_value(&mut settings.unit, unit, unit.label());
                                save |= choice.changed();
                            }
                        });
                    let value = egui::DragValue::new(&mut settings.min_size).range(0..=1_000_000);
                    let response = ui.add(value);
                    // Once per drag, not on every step of it.
                    save |= response.drag_stopped() || (response.changed() && !response.dragged());
                });
                ui.separator();

                row(
                    ui,
                    "Folders to ignore",
                    "Disk scans skip these folders and everything inside them.",
                    |_| {},
                );
                ui.horizontal(|ui| {
                    let label = ui.label("Folder path");
                    let edit = egui::TextEdit::singleline(&mut self.new_folder)
                        .desired_width(420.0)
                        .font(egui::TextStyle::Monospace);
                    let response = ui.add(edit).labelled_by(label.id);
                    let entered =
                        response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if ui.button("Add folder").clicked() || entered {
                        match settings.ignore(&self.new_folder) {
                            Ok(()) => {
                                self.new_folder.clear();
                                self.rejected = None;
                                save = true;
                            }
                            Err(reason) => self.rejected = Some(reason),
                        }
                    }
                });
                if let Some(reason) = self.rejected {
                    ui.colored_label(ui.visuals().error_fg_color, reason);
                }

                let mut remove = None;
                for (index, folder) in settings.ignored.iter().enumerate() {
                    ui.horizontal(|ui| {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.button("Remove").clicked() {
                                remove = Some(index);
                            }
                            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                                ui.add(
                                    egui::Label::new(RichText::new(folder).monospace()).truncate(),
                                );
                            });
                        });
                    });
                }
                if let Some(index) = remove {
                    settings.ignored.remove(index);
                    save = true;
                }
            });
            ui.add_space(16.0);

            ui.label("ByteLens is read-only. It never deletes, moves or changes your files.");
            if save {
                settings.save();
            }
            if let Some(error) = &settings.error {
                ui.colored_label(ui.visuals().error_fg_color, error);
            }
        });
    }
}
