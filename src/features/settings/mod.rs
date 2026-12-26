//! Settings page.

use eframe::egui::{self, Align, Layout, RichText, Ui};

use crate::core::glass;
use crate::core::settings::{Backdrop, Shared, ThemeChoice};
use crate::core::startup;
use crate::core::update::{self, Status};
use crate::feature::Feature;
use crate::ui::theme;
use crate::ui::widgets::icon::Icon;
use crate::ui::widgets::stat_card::card;
use crate::ui::widgets::switch::switch;
use crate::ui::widgets::theme_preview::theme_preview;
use crate::ui::widgets::unit_picker::{size_input, unit_picker};

pub struct Settings {
    shared: Shared,
    updater: update::Shared,
    new_folder: String,
    rejected: Option<&'static str>,
    startup: bool,
    startup_blocked: Option<&'static str>,
    startup_error: Option<String>,
    glass: bool,
}

impl Settings {
    pub fn new(shared: Shared, updater: update::Shared) -> Self {
        startup::upgrade();
        Self {
            shared,
            updater,
            new_folder: String::new(),
            rejected: None,
            startup: startup::is_on(),
            startup_blocked: startup::blocked(),
            startup_error: None,
            glass: glass::supported(),
        }
    }
}

/// A heading with a card of rows below it.
fn section(ui: &mut Ui, title: &str, rows: impl FnOnce(&mut Ui)) {
    ui.label(RichText::new(title).size(18.0).variation("wght", 600.0));
    card(ui).show(ui, |ui| {
        ui.set_width(ui.available_width());
        rows(ui);
    });
    ui.add_space(16.0);
}

/// A title and explanation on the left, the control on the right. Returns the title's id.
fn row(ui: &mut Ui, title: &str, about: &str, control: impl FnOnce(&mut Ui)) -> egui::Id {
    let p = theme::palette(ui.visuals().dark_mode);
    ui.horizontal(|ui| {
        let title = ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            let title = ui.label(RichText::new(title).variation("wght", 600.0));
            ui.label(RichText::new(about).small().color(p.on_surface_variant));
            title.id
        });
        ui.with_layout(Layout::right_to_left(Align::Center), control);
        title.inner
    })
    .inner
}

/// The line between two rows, with the same space on both sides.
fn divider(ui: &mut Ui) {
    ui.add(egui::Separator::default().spacing(16.0));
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
            ui.spacing_mut().interact_size.y = 32.0;

            section(ui, "General", |ui| {
                let about = "Dark, light, or follow your Windows preference.";
                row(ui, "Mode", about, |ui| {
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
                divider(ui);

                let about = if self.glass {
                    "Mica takes a soft tint from your wallpaper. Acrylic is frosted glass that \
                     shows what is behind the window."
                } else {
                    "Mica and Acrylic need Windows 11 version 22H2 or newer."
                };
                row(ui, "Theme", about, |_| {});
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 16.0;
                    for backdrop in Backdrop::ALL {
                        let enabled = self.glass || backdrop == Backdrop::Solid;
                        let selected = settings.backdrop == backdrop;
                        ui.add_enabled_ui(enabled, |ui| {
                            if theme_preview(ui, backdrop, selected) {
                                settings.backdrop = backdrop;
                                save = true;
                            }
                        });
                    }
                });
                divider(ui);

                let title = "Start with Windows";
                let about = self.startup_blocked.unwrap_or(
                    "Opens ByteLens as administrator when you sign in, without asking each time.",
                );
                // One left on by an older version can still be turned off.
                let enabled = self.startup_blocked.is_none() || self.startup;
                row(ui, title, about, |ui| {
                    let toggle = |ui: &mut Ui| switch(ui, &mut self.startup, title);
                    if ui.add_enabled_ui(enabled, toggle).inner {
                        self.startup_error = startup::set(self.startup)
                            .err()
                            .map(|e| format!("Could not change the startup setting: {e}"));
                        self.startup = startup::is_on();
                    }
                });
                if let Some(error) = &self.startup_error {
                    ui.colored_label(ui.visuals().error_fg_color, error);
                }
                divider(ui);

                let title = "Keep running in the tray";
                let about = "Closing the window hides it. To quit, right-click the tray icon.";
                row(ui, title, about, |ui| {
                    save |= switch(ui, &mut settings.tray, title);
                });
            });

            section(ui, "Disk scans", |ui| {
                let about = "The Disk page lists files of this size and above.";
                row(ui, "Default minimum file size", about, |ui| {
                    save |= unit_picker(ui, "default unit", &mut settings.unit);
                    save |= size_input(ui, &mut settings.min_size, None);
                });
                divider(ui);

                let about = "Disk scans skip these folders and everything inside them.";
                let title = row(ui, "Folders to ignore", about, |_| {});
                // Right to left, so the button lines up with the controls above and the field
                // takes the rest.
                let size = egui::vec2(ui.available_width(), 32.0);
                ui.allocate_ui_with_layout(size, Layout::right_to_left(Align::Center), |ui| {
                    let add = ui.button("Add folder").clicked();
                    let edit = egui::TextEdit::singleline(&mut self.new_folder)
                        .desired_width(f32::INFINITY)
                        .hint_text("Full path, such as C:\\Windows\\WinSxS")
                        .font(egui::TextStyle::Monospace);
                    let response = ui.add(edit).labelled_by(title);
                    let entered =
                        response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if add || entered {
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

            section(ui, "Updates", |ui| {
                let mut updater = self.updater.borrow_mut();
                let about = match &updater.status {
                    Status::Checking => "Looking for a new version.".into(),
                    Status::UpToDate => "You have the latest version.".into(),
                    Status::Available => format!("Version {} is available.", updater.version()),
                    Status::Downloading(_) => {
                        format!("Downloading version {}.", updater.version())
                    }
                    Status::Ready(_) => {
                        format!("Version {} is ready to install.", updater.version())
                    }
                    Status::Failed(error) => error.clone(),
                };
                let title = concat!("ByteLens ", env!("CARGO_PKG_VERSION"));
                row(ui, title, &about, |ui| {
                    if updater.release.is_some() {
                        if ui.button("View update").clicked() {
                            updater.open = true;
                        }
                    } else {
                        let idle = !matches!(updater.status, Status::Checking);
                        let button = egui::Button::new("Check for updates");
                        if ui.add_enabled(idle, button).clicked() {
                            updater.check(ui.ctx());
                        }
                    }
                });
            });

            if save {
                settings.save();
            }
            if let Some(error) = &settings.error {
                ui.colored_label(ui.visuals().error_fg_color, error);
            }
        });
    }
}
