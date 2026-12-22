//! Icons come from the Lucide font. The app logo is the one drawn by hand, to match the .exe icon.

use eframe::egui::{
    self, Align2, Button, Color32, FontFamily, FontId, Painter, Pos2, Rect, Response, Stroke, Ui,
    WidgetInfo, pos2, style::WidgetVisuals, vec2,
};
pub use lucide_icons::Icon;

use crate::ui::theme;

/// Name of the font family that `theme` loads the Lucide font into.
pub const FONT: &str = "lucide";

pub fn font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(FONT.into()))
}

pub fn paint(painter: &Painter, center: Pos2, size: f32, icon: Icon, color: Color32) {
    painter.text(
        center,
        Align2::CENTER_CENTER,
        icon.unicode(),
        font(size),
        color,
    );
}

/// A button that is only its icon: no box, amber while hovered or focused.
pub fn button(ui: &mut Ui, icon: Icon, size: f32, area: f32, label: &str) -> Response {
    let response = ui.add(Button::new("").frame(false).min_size(vec2(area, area)));
    let color = if response.hovered() || response.has_focus() {
        theme::palette(ui.visuals().dark_mode).secondary
    } else {
        ui.visuals().widgets.inactive.fg_stroke.color
    };
    paint(ui.painter(), response.rect.center(), size, icon, color);
    // Icon-only, so screen readers need the label.
    response.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, label));
    response.on_hover_text(label)
}

/// The arrow of a dropdown.
pub fn dropdown(ui: &Ui, rect: Rect, visuals: &WidgetVisuals, open: bool) {
    let arrow = if open {
        Icon::ChevronUp
    } else {
        Icon::ChevronDown
    };
    paint(
        ui.painter(),
        rect.center(),
        14.0,
        arrow,
        visuals.fg_stroke.color,
    );
}

/// The ByteLens mark: a magnifier over two bytes, on a 16x16 grid.
pub fn logo(painter: &Painter, center: Pos2, size: f32, color: Color32) {
    let scale = size / 16.0;
    let at = |x: f32, y: f32| center + vec2(x - 8.0, y - 8.0) * scale;
    let stroke = Stroke::new(1.5 * scale, color);
    painter.circle_stroke(at(7.0, 7.0), 5.5 * scale, stroke);
    painter.line_segment([at(11.0, 11.0), at(15.0, 15.0)], stroke);
    for (x, y) in [(5.5, 5.5), (8.5, 8.5)] {
        painter.circle_filled(at(x, y), 1.1 * scale, color);
    }
}

/// Where a leading icon sits inside a sidebar row.
pub fn leading(rect: Rect) -> Pos2 {
    pos2(rect.left() + 18.0, rect.center().y)
}
