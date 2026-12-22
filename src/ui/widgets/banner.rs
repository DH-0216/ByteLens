//! A highlighted notice above a page.

use eframe::egui::{Frame, Stroke, Ui};

use crate::ui::theme;

pub fn banner(ui: &mut Ui, text: &str) {
    let p = theme::palette(ui.visuals().dark_mode);
    Frame::new()
        .fill(p.tertiary.gamma_multiply(0.1))
        .stroke(Stroke::new(1.0, p.tertiary.gamma_multiply(0.5)))
        .corner_radius(12)
        .inner_margin(8)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.add_space(8.0);
                ui.label(text);
                // The notice spans the page.
                ui.allocate_space(ui.available_size_before_wrap());
            });
        });
}
