//! "Run as administrator" notice.

use eframe::egui::{Align, Button, Frame, Layout, Stroke, Ui};

use crate::ui::theme;

/// Returns true when the action button, if any, is clicked.
pub fn banner(ui: &mut Ui, text: &str, action: Option<&str>) -> bool {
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
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    action.is_some_and(|action| ui.add(Button::new(action)).clicked())
                })
                .inner
            })
            .inner
        })
        .inner
}
