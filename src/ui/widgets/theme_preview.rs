//! A small picture of the window in one theme, to choose it by.

use eframe::egui::{
    Align2, Color32, Mesh, Rect, Role, Sense, Stroke, StrokeKind, TextStyle, Ui, WidgetInfo, pos2,
    vec2,
};

use crate::core::settings::Backdrop;
use crate::ui::theme;

/// Returns true when it is clicked. Drawn in the dark or light mode in use.
pub fn theme_preview(ui: &mut Ui, backdrop: Backdrop, selected: bool) -> bool {
    let dark = ui.visuals().dark_mode;
    let p = theme::palette(dark);
    let name = backdrop.label();
    let (rect, response) = ui.allocate_exact_size(vec2(152.0, 122.0), Sense::click());
    response
        .widget_info(|| WidgetInfo::selected(Role::RadioButton, ui.is_enabled(), selected, name));

    let painter = ui.painter();
    let picture = rect.with_max_y(rect.top() + 96.0);
    let window = picture.shrink2(vec2(16.0, 12.0));
    // A made-up wallpaper, one color in each corner.
    let mut wallpaper = Mesh::default();
    for (corner, color) in [
        (picture.left_top(), Color32::from_rgb(30, 120, 230)),
        (picture.right_top(), Color32::from_rgb(150, 70, 210)),
        (picture.right_bottom(), Color32::from_rgb(240, 120, 90)),
        (picture.left_bottom(), Color32::from_rgb(20, 175, 155)),
    ] {
        wallpaper.colored_vertex(corner, color);
    }
    wallpaper.add_triangle(0, 1, 2);
    wallpaper.add_triangle(0, 2, 3);
    painter.add(wallpaper);

    // What Windows draws behind the window: Mica hides the wallpaper, Acrylic lets it through.
    let glass = if dark {
        Color32::from_gray(26)
    } else {
        Color32::from_gray(240)
    };
    let glass = match backdrop {
        Backdrop::Acrylic => glass.gamma_multiply(0.2),
        Backdrop::Mica => glass.gamma_multiply(0.93),
        Backdrop::Solid => Color32::TRANSPARENT,
    };
    painter.rect_filled(window, 0, glass);

    let fills = theme::fills(dark, backdrop);
    let (sidebar, page) = window.split_left_right_at_x(window.left() + 28.0);
    painter.rect_filled(sidebar, 0, fills.sidebar);
    painter.rect_filled(page, 0, fills.page);
    let bar = |x: f32, y: f32, width: f32, height: f32, color| {
        let corner = window.min + vec2(x, y);
        painter.rect_filled(Rect::from_min_size(corner, vec2(width, height)), 2, color);
    };
    bar(5.0, 7.0, 18.0, 6.0, p.secondary_container);
    bar(5.0, 18.0, 13.0, 3.0, p.on_surface_variant);
    bar(35.0, 7.0, 30.0, 4.0, p.on_surface);
    for x in [35.0, 77.0] {
        bar(x, 18.0, 36.0, 46.0, fills.card);
        bar(x + 5.0, 24.0, 20.0, 3.0, p.on_surface_variant);
        bar(x + 5.0, 31.0, 14.0, 3.0, p.on_surface_variant);
        bar(x + 5.0, 52.0, 26.0, 7.0, p.primary);
    }
    painter.rect_stroke(
        window,
        0,
        Stroke::new(1.0, p.outline_variant),
        StrokeKind::Outside,
    );

    let border = if selected || response.has_focus() {
        Stroke::new(2.0, p.secondary)
    } else if response.hovered() {
        Stroke::new(1.0, p.secondary)
    } else {
        Stroke::new(1.0, p.outline_variant)
    };
    painter.rect_stroke(picture, 0, border, StrokeKind::Outside);
    let color = if selected { p.secondary } else { p.on_surface };
    let font = TextStyle::Button.resolve(ui.style());
    let below = pos2(rect.center().x, rect.bottom());
    painter.text(below, Align2::CENTER_BOTTOM, name, font, color);
    response.clicked()
}
