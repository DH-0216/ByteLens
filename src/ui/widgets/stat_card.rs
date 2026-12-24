//! Summary cards.

use eframe::egui::{Color32, Frame, Label, RichText, Stroke, Ui};

use crate::ui::theme;

pub fn stat_card(ui: &mut Ui, label: &str, value: &str, note: &str, color: Option<Color32>) {
    let p = theme::palette(ui.visuals().dark_mode);
    card(ui).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(RichText::new(label).small().color(p.on_surface_variant));
        let value = RichText::new(value).monospace().size(22.0);
        let value = value
            .variation("wght", 600.0)
            .color(color.unwrap_or(p.on_surface));
        // Long text is cut off rather than making one card taller than the rest.
        ui.add(Label::new(value).truncate());
        let note = RichText::new(note).small().color(p.on_surface_variant);
        ui.add(Label::new(note).truncate());
    });
}

/// The bordered 12px-radius surface shared by cards, toolbars and tables.
pub fn card(ui: &Ui) -> Frame {
    let p = theme::palette(ui.visuals().dark_mode);
    Frame::new()
        .fill(ui.visuals().faint_bg_color)
        .stroke(Stroke::new(1.0, p.outline_variant))
        .corner_radius(12)
        .inner_margin(16)
}
