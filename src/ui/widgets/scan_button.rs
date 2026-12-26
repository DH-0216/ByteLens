//! Round button with a glowing ring that fades out like the sweep of a radar.

use std::f32::consts::TAU;

use eframe::egui::{
    Color32, CursorIcon, Mesh, Pos2, Rect, Response, RichText, Role, Sense, Shape, TextStyle,
    TextWrapMode, Ui, WidgetInfo, WidgetText, vec2,
};

use crate::ui::theme;

/// How far the glow reaches on both sides of the ring.
pub const GLOW: f32 = 12.0;

/// Fills `rect`, which must be a square. The sweep goes around once under the mouse.
pub fn scan_button(ui: &mut Ui, rect: Rect) -> Response {
    let p = theme::palette(ui.visuals().dark_mode);
    let response = ui.interact(rect, ui.scope_id().with("scan"), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), "Scan"));
    let active = response.hovered() || response.has_focus();
    let ctx = ui.ctx();
    let lit = ctx.animate_bool_with_time(response.id, active, 0.7);
    // Slows down toward the end.
    let turn = 1.0 - (1.0 - lit).powi(3);

    let (center, radius) = (rect.center(), rect.width() / 2.0 - GLOW);
    let painter = ui.painter();
    let fill = p.primary.gamma_multiply(0.08 + 0.08 * turn);
    painter.circle_filled(center, radius, fill);
    let glow = 0.3 + 0.25 * turn;
    painter.add(sweep(center, radius, turn, glow, p.primary));

    let text = RichText::new("Scan").size(15.0).variation("wght", 600.0);
    let text = WidgetText::from(text);
    let galley = text.into_galley(ui, Some(TextWrapMode::Extend), radius, TextStyle::Button);
    let corner = center - galley.size() / 2.0;
    ui.painter().galley(corner, galley, p.on_surface);
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// A ring with its glow, brightest just before `turn` and fading behind it.
fn sweep(center: Pos2, radius: f32, turn: f32, glow: f32, color: Color32) -> Shape {
    const STEPS: u32 = 128;
    // Distance from the ring and strength, from the inside out.
    let bands = [
        (-GLOW, 0.0),
        (-GLOW / 2.0, glow * 0.25),
        (-2.0, glow),
        (-1.2, 1.0),
        (1.2, 1.0),
        (2.0, glow),
        (GLOW / 2.0, glow * 0.25),
        (GLOW, 0.0),
    ];
    let width = bands.len() as u32;
    let mut mesh = Mesh::default();
    for step in 0..=STEPS {
        let part = step as f32 / STEPS as f32;
        // The last bit fades in again, so the ring has no hard edge.
        let light = (part / 0.92).min((1.0 - part) / 0.08);
        let light = 0.15 + 0.85 * light * light;
        let angle = TAU * (part + turn);
        for (offset, strength) in bands {
            let at = center + (radius + offset) * vec2(angle.sin(), -angle.cos());
            mesh.colored_vertex(at, color.gamma_multiply(light * strength));
        }
        if step < STEPS {
            for band in 0..width - 1 {
                let a = step * width + band;
                mesh.add_triangle(a, a + 1, a + width);
                mesh.add_triangle(a + 1, a + width, a + width + 1);
            }
        }
    }
    mesh.into()
}
