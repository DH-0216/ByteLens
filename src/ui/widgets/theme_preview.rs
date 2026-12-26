//! A small picture of the window in one theme, to choose it by.

use eframe::egui::{
    Align2, Color32, CornerRadius, Mesh, Rect, Role, Sense, Stroke, StrokeKind, TextStyle, Ui,
    WidgetInfo, pos2, vec2,
};

use crate::core::settings::Backdrop;
use crate::ui::theme;
use crate::ui::widgets::ring::arc;

/// Returns true when it is clicked. Drawn in the dark or light mode in use.
pub fn theme_preview(ui: &mut Ui, backdrop: Backdrop, selected: bool) -> bool {
    let dark = ui.visuals().dark_mode;
    let p = theme::palette(dark);
    let name = backdrop.label();
    // Three fit side by side in the smallest window.
    let (rect, response) = ui.allocate_exact_size(vec2(220.0, 174.0), Sense::click());
    response
        .widget_info(|| WidgetInfo::selected(Role::RadioButton, ui.is_enabled(), selected, name));

    let painter = ui.painter();
    let picture = rect.with_max_y(rect.top() + 148.0);
    // A made-up wallpaper, one color in each corner.
    let mut wallpaper = Mesh::default();
    for (corner, color) in [
        (picture.left_top(), Color32::from_rgb(30, 140, 255)),
        (picture.right_top(), Color32::from_rgb(170, 60, 220)),
        (picture.right_bottom(), Color32::from_rgb(255, 110, 80)),
        (picture.left_bottom(), Color32::from_rgb(20, 200, 170)),
    ] {
        wallpaper.colored_vertex(corner, color);
    }
    wallpaper.add_triangle(0, 1, 2);
    wallpaper.add_triangle(0, 2, 3);
    painter.add(wallpaper);

    // The Disk page in its real measures, scaled down: 1280 x 800 below a title bar of 30.
    const SCALE: f32 = 0.154;
    let page_top = picture.min + vec2(11.4, 15.0);
    let at = |x: f32, y: f32, width: f32, height: f32| {
        Rect::from_min_size(page_top + vec2(x, y) * SCALE, vec2(width, height) * SCALE)
    };
    let fill = |x: f32, y: f32, width: f32, height: f32, color| {
        painter.rect_filled(at(x, y, width, height), 1.5, color);
    };

    // What Windows draws behind the window, matched to captures of the real one: Mica hides the
    // wallpaper, Acrylic lets it through.
    let (gray, strength) = match (backdrop, dark) {
        (Backdrop::Solid, true) => (32, 1.0),
        (Backdrop::Solid, false) => (243, 1.0),
        (Backdrop::Mica, true) => (12, 0.96),
        (Backdrop::Mica, false) => (228, 0.92),
        (Backdrop::Acrylic, true) => (0, 0.13),
        (Backdrop::Acrylic, false) => (255, 0.45),
    };
    let window = at(0.0, -30.0, 1280.0, 830.0);
    painter.rect_filled(window, 2, Color32::from_gray(gray).gamma_multiply(strength));
    for x in [1150.0, 1196.0, 1242.0] {
        fill(x, -19.0, 12.0, 8.0, p.on_surface);
    }

    let fills = theme::fills(dark, backdrop);
    let corner = CornerRadius {
        sw: 2,
        ..CornerRadius::ZERO
    };
    painter.rect_filled(at(0.0, 0.0, 220.0, 800.0), corner, fills.sidebar);
    let corner = CornerRadius {
        se: 2,
        ..CornerRadius::ZERO
    };
    painter.rect_filled(at(220.0, 0.0, 1060.0, 800.0), corner, fills.page);
    let line = Stroke::new(0.5, p.outline_variant);
    painter.vline(
        at(220.0, 0.0, 0.0, 0.0).left(),
        at(0.0, 0.0, 0.0, 800.0).y_range(),
        line,
    );
    painter.hline(
        at(220.0, 0.0, 1060.0, 0.0).x_range(),
        at(0.0, 64.0, 0.0, 0.0).top(),
        line,
    );

    // The sidebar: name, pages and settings.
    let logo = at(18.0, 18.0, 20.0, 20.0);
    painter.circle_stroke(logo.center(), 1.6, Stroke::new(0.8, p.primary));
    fill(48.0, 22.0, 72.0, 12.0, p.on_surface);
    let item = if dark {
        p.container_high
    } else {
        p.secondary_container
    };
    fill(16.0, 64.0, 188.0, 34.0, item);
    for (y, width, color) in [
        (76.0, 28.0, p.on_secondary_container),
        (118.0, 56.0, p.on_surface_variant),
        (762.0, 54.0, p.on_surface_variant),
    ] {
        fill(27.0, y - 2.0, 14.0, 14.0, color);
        fill(50.0, y, width, 10.0, color);
    }

    // The header, and the heading below it.
    fill(244.0, 22.0, 116.0, 18.0, p.on_surface);
    fill(244.0, 92.0, 98.0, 13.0, p.on_surface);
    fill(244.0, 121.0, 355.0, 8.0, p.on_surface);

    // Two drives, one almost full.
    for (x, used, color) in [(244.0, 0.97, p.full), (676.0, 0.55, p.roomy)] {
        painter.rect_filled(at(x, 150.0, 420.0, 229.0), 2, fills.card);
        fill(x + 14.0, 164.0, 32.0, 32.0, p.container_high);
        fill(x + 54.0, 168.0, 22.0, 11.0, p.on_surface);
        fill(x + 54.0, 186.0, 200.0, 8.0, p.on_surface_variant);
        fill(x + 392.0, 172.0, 4.0, 14.0, p.on_surface_variant);

        let center = at(x + 88.0, 257.0, 0.0, 0.0).min;
        let width = 8.0 * SCALE;
        painter.add(arc(center, 44.0 * SCALE, width, 1.0, p.container_high));
        painter.add(arc(center, 44.0 * SCALE, width, used, color));
        fill(x + 60.0, 249.0, 56.0, 12.0, p.on_surface);
        fill(x + 48.0, 313.0, 80.0, 8.0, p.on_surface_variant);

        for row in 0..5 {
            let y = 213.0 + row as f32 * 32.0;
            fill(x + 190.0, y, 74.0, 6.0, p.on_surface_variant);
            fill(x + 190.0, y + 13.0, 48.0, 8.0, p.on_surface);
            if row < 4 {
                fill(x + 311.0, y, 66.0, 6.0, p.on_surface_variant);
                fill(x + 311.0, y + 13.0, 42.0, 8.0, p.on_surface);
            }
        }
    }

    // The sizes and folders to find large files with.
    painter.rect_filled(at(244.0, 391.0, 1012.0, 182.0), 2, fills.card);
    fill(260.0, 411.0, 127.0, 14.0, p.on_surface);
    fill(260.0, 434.0, 133.0, 8.0, p.on_surface_variant);
    fill(631.0, 409.0, 50.0, 32.0, p.container_high);
    for (x, color) in [
        (485.0, p.on_surface_variant),
        (562.0, p.on_surface_variant),
        (641.0, p.secondary),
        (699.0, p.on_surface_variant),
    ] {
        fill(x, 421.0, 32.0, 9.0, color);
    }
    for tile in 0..6 {
        let x = 260.0 + tile as f32 * 164.7;
        let outline = at(x, 461.0, 156.7, 96.0);
        painter.rect_stroke(outline, 1.5, line, StrokeKind::Inside);
        fill(x + 68.0, 475.0, 20.0, 20.0, p.primary);
        fill(x + 46.0, 511.0, 64.0, 9.0, p.on_surface);
        fill(x + 56.0, 532.0, 44.0, 8.0, p.on_surface_variant);
    }
    painter.rect_stroke(window, 2, line, StrokeKind::Outside);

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
