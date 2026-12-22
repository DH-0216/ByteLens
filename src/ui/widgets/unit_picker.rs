//! The MB / GB dropdown.

use eframe::egui::{ComboBox, Ui};

use crate::core::settings::Unit;

/// Returns true when the unit changed.
pub fn unit_picker(ui: &mut Ui, id: &str, unit: &mut Unit) -> bool {
    let mut changed = false;
    ComboBox::from_id_salt(id)
        .width(48.0)
        .selected_text(unit.label())
        .show_ui(ui, |ui| {
            for choice in [Unit::Mb, Unit::Gb] {
                changed |= ui.selectable_value(unit, choice, choice.label()).changed();
            }
        });
    changed
}
