//! An on/off switch.

use eframe::egui::{Role, Sense, Stroke, StrokeKind, Ui, WidgetInfo, lerp, pos2, vec2};

use crate::ui::theme;

/// `label` is read out by screen readers. Returns true when the value changed.
pub fn switch(ui: &mut Ui, on: &mut bool, label: &str) -> bool {
    let (rect, mut response) = ui.allocate_exact_size(vec2(44.0, 24.0), Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    response.widget_info(|| WidgetInfo::selected(Role::Switch, ui.is_enabled(), *on, label));

    let p = theme::palette(ui.visuals().dark_mode);
    let (fill, border, knob) = if *on {
        (p.secondary, p.secondary, p.background)
    } else {
        (p.container_high, p.on_surface_variant, p.on_surface_variant)
    };
    let radius = rect.height() / 2.0;
    let painter = ui.painter();
    painter.rect(
        rect,
        radius,
        fill,
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    let slide = ui.ctx().animate_bool_responsive(response.id, *on);
    let x = lerp(rect.left() + radius..=rect.right() - radius, slide);
    painter.circle_filled(pos2(x, rect.center().y), radius - 5.0, knob);
    if response.hovered() || response.has_focus() {
        let ring = Stroke::new(if response.has_focus() { 2.0 } else { 1.0 }, p.secondary);
        painter.rect_stroke(rect.expand(3.0), radius + 3.0, ring, StrokeKind::Inside);
    }
    response.changed()
}
