//! Small bar showing relative size.

use eframe::egui::{Color32, Sense, Ui, vec2};

use crate::ui::theme;

/// `fraction` is this item against the largest one.
pub fn size_bar(ui: &mut Ui, width: f32, fraction: f32, color: Color32) {
    let track = theme::palette(ui.visuals().dark_mode).container_high;
    let (rect, _) = ui.allocate_exact_size(vec2(width, 6.0), Sense::hover());
    ui.painter().rect_filled(rect, 3, track);
    let mut filled = rect;
    filled.set_width((width * fraction.clamp(0.0, 1.0)).max(6.0));
    ui.painter().rect_filled(filled, 3, color);
}
