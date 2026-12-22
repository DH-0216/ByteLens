//! The size limit inputs: a number with up/down arrows, and the MB / GB dropdown.

use eframe::egui::{
    self, ComboBox, CursorIcon, DragValue, Rect, Response, Sense, Ui, WidgetInfo, vec2,
};

use crate::core::settings::Unit;
use crate::ui::widgets::icon::{self, Icon};

/// Returns true when the unit changed.
pub fn unit_picker(ui: &mut Ui, id: &str, unit: &mut Unit) -> bool {
    let mut changed = false;
    ComboBox::from_id_salt(id)
        .width(48.0)
        .icon(icon::dropdown)
        .selected_text(unit.label())
        .show_ui(ui, |ui| {
            for choice in [Unit::Mb, Unit::Gb] {
                changed |= ui.selectable_value(unit, choice, choice.label()).changed();
            }
        })
        .response
        .on_hover_cursor(CursorIcon::PointingHand);
    changed
}

/// A number field with stacked up/down arrows. Returns true when the value is ready to save.
pub fn size_input(ui: &mut Ui, value: &mut u64, label: Option<egui::Id>) -> bool {
    const MAX: u64 = 1_000_000;
    let mut save = false;
    // A right-to-left row places the first widget rightmost, and the arrows go on the right.
    let arrows_first = ui.layout().prefer_right_to_left();
    let field = |ui: &mut Ui, value: &mut u64, save: &mut bool| {
        let before = *value;
        let mut response = ui
            .add(DragValue::new(value).range(0..=MAX))
            .on_hover_cursor(CursorIcon::Text);
        // egui cannot turn off sliding on a DragValue, so undo it: click to type, or use the arrows.
        if response.dragged() {
            *value = before;
            ui.set_cursor_icon(CursorIcon::Text);
        }
        if let Some(label) = label {
            response = response.labelled_by(label);
        }
        *save |= response.changed() && !response.dragged();
    };
    let arrows = |ui: &mut Ui, value: &mut u64, save: &mut bool| {
        // One fixed block split in two; a nested vertical layout would take the whole row.
        let (column, _) = ui.allocate_exact_size(vec2(20.0, 32.0), Sense::hover());
        let (top, bottom) = column.split_top_bottom_at_fraction(0.5);
        if arrow(ui, top, true).clicked() && *value < MAX {
            *value += 1;
            *save = true;
        }
        if arrow(ui, bottom, false).clicked() && *value > 0 {
            *value -= 1;
            *save = true;
        }
    };
    // Tight gap, so the arrows read as part of the field.
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        if arrows_first {
            arrows(ui, value, &mut save);
            field(ui, value, &mut save);
        } else {
            field(ui, value, &mut save);
            arrows(ui, value, &mut save);
        }
    });
    save
}

/// Half-height button with a chevron, so two stack to the height of the field.
fn arrow(ui: &mut Ui, rect: Rect, up: bool) -> Response {
    let id = ui.scope_id().with(("size arrow", up));
    let response = ui
        .interact(rect, id, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let name = if up { "Increase size" } else { "Decrease size" };
    response.widget_info(|| WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), name));
    let visuals = ui.style().interact(&response);
    ui.painter()
        .rect_filled(rect.shrink(0.5), 3.0, visuals.weak_bg_fill);
    let chevron = if up {
        Icon::ChevronUp
    } else {
        Icon::ChevronDown
    };
    let color = visuals.fg_stroke.color;
    icon::paint(ui.painter(), rect.center(), 12.0, chevron, color);
    response
}

#[cfg(test)]
mod tests {
    use eframe::egui::{Align, Layout};

    use super::*;

    /// The arrows once took the whole row on the Settings page, pushing the field over the title.
    #[test]
    fn size_input_stays_compact_in_either_direction() {
        let ctx = egui::Context::default();
        // Loads the icon font the arrows are drawn with.
        crate::ui::theme::apply(&ctx);
        for layout in [
            Layout::left_to_right(Align::Center),
            Layout::right_to_left(Align::Center),
        ] {
            let mut output = ctx.run_ui(Default::default(), |ui| {
                ui.allocate_ui_with_layout(vec2(800.0, 40.0), layout, |ui| {
                    let before = ui.available_width();
                    size_input(ui, &mut 1, None);
                    let used = before - ui.available_width();
                    assert!(used < 120.0, "size input used {used} points");
                });
            });
            output.textures_delta.clear();
        }
    }
}
