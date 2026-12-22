//! Table cells with fixed column widths. Rows are virtualized by the caller.

use eframe::egui::{Align, Layout, Ui, vec2};

/// One left-aligned cell of exactly `width`, so columns line up across rows.
pub fn cell(ui: &mut Ui, width: f32, height: f32, add: impl FnOnce(&mut Ui)) {
    ui.allocate_ui_with_layout(
        vec2(width, height),
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.set_min_size(vec2(width, height));
            ui.set_clip_rect(ui.max_rect().intersect(ui.clip_rect()));
            add(ui);
        },
    );
}
