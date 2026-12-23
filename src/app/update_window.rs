//! The window that offers a new version, over the rest of the app.

use eframe::egui::{
    self, Align, Button, Context, Frame, Label, Layout, Modal, RichText, ScrollArea, Ui,
};

use super::tray;
use crate::core::format::format_bytes;
use crate::core::update::{Note, Status, Updater};
use crate::ui::theme;
use crate::ui::widgets::icon::{self, Icon};
use crate::ui::widgets::size_bar::size_bar;

pub fn show(ctx: &Context, updater: &mut Updater) {
    let Some(release) = updater.release.as_ref().filter(|_| updater.open) else {
        return;
    };
    let p = theme::palette(ctx.global_style().visuals.dark_mode);
    let frame = Frame::popup(&ctx.global_style())
        .corner_radius(12)
        .inner_margin(24);
    let mut action = None;

    let modal = Modal::new(egui::Id::unique("update"))
        .frame(frame)
        .show(ctx, |ui| {
            ui.set_width(440.0);
            let title = format!("ByteLens {} is available", release.version);
            ui.horizontal(|ui| {
                ui.label(RichText::new(title).size(20.0).variation("wght", 600.0));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if icon::button(ui, Icon::X, 16.0, 28.0, "Close").clicked() {
                        ui.close();
                    }
                });
            });
            let about = format!(
                "You have version {}. The download is {}.",
                env!("CARGO_PKG_VERSION"),
                format_bytes(release.size)
            );
            ui.label(RichText::new(about).color(p.on_surface_variant));

            ui.add(egui::Separator::default().spacing(24.0));
            ScrollArea::vertical().max_height(280.0).show(ui, |ui| {
                ui.set_width(ui.available_width());
                notes(ui, &release.notes);
            });
            ui.add(egui::Separator::default().spacing(24.0));

            match &updater.status {
                Status::Downloading(bytes) => {
                    let (done, all) = (format_bytes(*bytes), format_bytes(release.size));
                    ui.label(format!("Downloading {done} of {all}"));
                    let fraction = *bytes as f32 / release.size as f32;
                    size_bar(ui, ui.available_width(), fraction, p.primary);
                    ui.add_space(8.0);
                }
                Status::Ready(_) => {
                    ui.label("Ready to install. ByteLens will close, update and open again.");
                    ui.add_space(8.0);
                }
                Status::Failed(error) => {
                    ui.colored_label(p.error, error);
                    ui.add_space(8.0);
                }
                _ => {}
            }

            let size = egui::vec2(ui.available_width(), 32.0);
            ui.allocate_ui_with_layout(size, Layout::right_to_left(Align::Center), |ui| {
                let mut primary = |ui: &mut Ui, text, chosen| {
                    let text = RichText::new(text).color(p.background);
                    if ui.add(Button::new(text).fill(p.primary)).clicked() {
                        action = Some(chosen);
                    }
                };
                let later = match updater.status {
                    Status::Downloading(_) => {
                        if ui.button("Cancel").clicked() {
                            action = Some(Action::Cancel);
                        }
                        return;
                    }
                    Status::Ready(_) => {
                        primary(ui, "Restart to update", Action::Install);
                        "Restart later"
                    }
                    Status::Failed(_) => {
                        primary(ui, "Try again", Action::Download);
                        "Remind me later"
                    }
                    _ => {
                        primary(ui, "Download update", Action::Download);
                        "Remind me later"
                    }
                };
                if ui.button(later).clicked() {
                    ui.close();
                }
            });
        });

    // Also Escape and a click outside. A download carries on, and opens the window when done.
    if modal.should_close() {
        updater.open = false;
    }
    match action {
        Some(Action::Download) => updater.download(ctx),
        Some(Action::Cancel) => updater.cancel(),
        Some(Action::Install) if updater.install() => tray::quit(ctx),
        _ => {}
    }
}

enum Action {
    Download,
    Cancel,
    Install,
}

fn notes(ui: &mut Ui, notes: &[Note]) {
    for (index, note) in notes.iter().enumerate() {
        match note {
            Note::Heading(text) => {
                if index > 0 {
                    ui.add_space(12.0);
                }
                ui.label(RichText::new(text).size(16.0).variation("wght", 600.0));
            }
            Note::Bullet(text) => {
                ui.horizontal_top(|ui| {
                    ui.label("•");
                    ui.add(Label::new(text).wrap());
                });
            }
            Note::Text(text) => {
                ui.label(text);
            }
        }
    }
}
