//! Pulsing bar in place of text that is still being read.

use std::time::Duration;

use eframe::egui::{Role, Sense, TextStyle, TextWrapMode, Ui, WidgetInfo, WidgetText, vec2};

use crate::ui::theme;

/// `sample` is text like the one to come. The bar takes its exact size, so nothing moves later.
pub fn skeleton(ui: &mut Ui, sample: impl Into<WidgetText>) {
    let p = theme::palette(ui.visuals().dark_mode);
    let extend = Some(TextWrapMode::Extend);
    let text = sample
        .into()
        .into_galley(ui, extend, f32::INFINITY, TextStyle::Body);
    let (rect, response) = ui.allocate_exact_size(text.size(), Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(Role::Label, true, "Loading"));
    // One slow pulse every two seconds.
    let pulse = ui.input(|i| (i.time * std::f64::consts::PI).sin()) as f32 / 2.0 + 0.5;
    let color = p.container_high.lerp_to_gamma(p.outline_variant, pulse);
    let bar = rect.shrink2(vec2(0.0, rect.height() * 0.15));
    ui.painter().rect_filled(bar, 4, color);
    ui.ctx().request_repaint_after(Duration::from_millis(33));
}
