//! Ring showing how much of a whole is used, with a value in the middle.

use std::f32::consts::TAU;

use eframe::egui::{
    Color32, Pos2, RichText, Role, Sense, Shape, Stroke, TextStyle, TextWrapMode, Ui, Vec2,
    WidgetInfo, WidgetText, vec2,
};

use crate::ui::theme;

/// Part of a circle with round ends, clockwise from the top.
pub fn arc(center: Pos2, radius: f32, width: f32, fraction: f32, color: Color32) -> Shape {
    const STEPS: usize = 96;
    if fraction <= 0.0 {
        return Shape::Noop;
    }
    let sweep = TAU * fraction;
    // The round ends stay inside the arc, so an almost full ring keeps its gap.
    let start = if fraction < 1.0 {
        (width / 2.0 / radius).min(sweep / 2.0)
    } else {
        0.0
    };
    let point = |step: usize| {
        let angle = start + (sweep - 2.0 * start) * step as f32 / STEPS as f32;
        center + radius * vec2(angle.sin(), -angle.cos())
    };
    let line = Shape::line((0..=STEPS).map(point).collect(), Stroke::new(width, color));
    let end = |step| Shape::circle_filled(point(step), width / 2.0, color);
    Shape::Vec(vec![line, end(0), end(STEPS)])
}

pub fn ring(ui: &mut Ui, size: f32, fraction: f32, color: Color32, value: &str, label: &str) {
    const WIDTH: f32 = 10.0;

    let p = theme::palette(ui.visuals().dark_mode);
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    // The text is painted, so screen readers need it.
    response.widget_info(|| WidgetInfo::labeled(Role::Label, true, format!("{value} {label}")));
    let center = rect.center();
    let radius = (size - WIDTH) / 2.0;
    for (fraction, color) in [(1.0, p.container_high), (fraction.clamp(0.0, 1.0), color)] {
        ui.painter()
            .add(arc(center, radius, WIDTH, fraction, color));
    }

    // Small enough for "888.8 GB" to stay clear of the ring.
    let value = RichText::new(value)
        .size((size * 0.155).min(20.0))
        .variation("wght", 700.0);
    let label = RichText::new(label).small();
    for (text, y, color) in [
        (value, -7.0, p.on_surface),
        (label, 13.0, p.on_surface_variant),
    ] {
        let text = WidgetText::from(text);
        let galley = text.into_galley(ui, Some(TextWrapMode::Extend), size, TextStyle::Body);
        let corner = center + vec2(0.0, y) - galley.size() / 2.0;
        ui.painter().galley(corner, galley, color);
    }
}
