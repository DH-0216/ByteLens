//! Line icons drawn on a 16x16 grid with one stroke width.

use eframe::egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, pos2, vec2};

#[derive(Clone, Copy)]
pub enum Icon {
    Logo,
    Disk,
    Network,
    Settings,
    Sun,
    Moon,
    ChevronRight,
    ChevronDown,
    History,
}

pub fn paint(painter: &Painter, center: Pos2, size: f32, icon: Icon, color: Color32) {
    let scale = size / 16.0;
    let at = |x: f32, y: f32| center + vec2(x - 8.0, y - 8.0) * scale;
    let stroke = Stroke::new(1.5 * scale, color);
    let line = |points: &[(f32, f32)]| {
        let points = points.iter().map(|&(x, y)| at(x, y)).collect();
        painter.add(Shape::line(points, stroke));
    };
    let ring = |x: f32, y: f32, r: f32| {
        painter.circle_stroke(at(x, y), r * scale, stroke);
    };
    let dot = |x: f32, y: f32| {
        painter.circle_filled(at(x, y), 1.1 * scale, color);
    };

    match icon {
        Icon::ChevronRight => line(&[(6.0, 4.0), (10.0, 8.0), (6.0, 12.0)]),
        Icon::ChevronDown => line(&[(4.0, 6.0), (8.0, 10.0), (12.0, 6.0)]),
        Icon::History => {
            // A clock face.
            ring(8.0, 8.0, 6.5);
            line(&[(8.0, 4.5), (8.0, 8.0), (10.5, 9.5)]);
        }
        Icon::Logo => {
            ring(7.0, 7.0, 5.5);
            line(&[(11.0, 11.0), (15.0, 15.0)]);
            dot(5.5, 5.5);
            dot(8.5, 8.5);
        }
        Icon::Disk => {
            let body = Rect::from_min_max(at(1.5, 3.5), at(14.5, 12.5));
            painter.rect_stroke(body, 2.0 * scale, stroke, StrokeKind::Middle);
            line(&[(1.5, 8.0), (14.5, 8.0)]);
            dot(11.5, 10.3);
        }
        Icon::Network => {
            line(&[(1.5, 9.0), (6.0, 5.0), (9.0, 8.0), (14.5, 2.5)]);
            for (x, top) in [(3.0, 12.0), (6.5, 10.0), (10.0, 11.0), (13.5, 7.5)] {
                line(&[(x, top), (x, 14.5)]);
            }
        }
        Icon::Settings => {
            ring(8.0, 8.0, 2.0);
            ring(8.0, 8.0, 5.0);
            spokes(8, 5.0, 7.0, &line);
        }
        Icon::Sun => {
            ring(8.0, 8.0, 3.0);
            spokes(8, 5.5, 7.5, &line);
        }
        Icon::Moon => {
            // Two arcs meeting at both tips of the crescent.
            let outer = (0..=16).map(|i| arc(8.0, 8.0, 6.0, 2.4 + 265.2 * i as f32 / 16.0));
            let inner = (0..=10).map(|i| arc(11.5, 4.5, 4.5, 213.6 - 157.2 * i as f32 / 10.0));
            let points: Vec<_> = outer.chain(inner).collect();
            line(&points);
        }
    }
}

fn arc(cx: f32, cy: f32, r: f32, degrees: f32) -> (f32, f32) {
    let (sin, cos) = degrees.to_radians().sin_cos();
    (cx + r * cos, cy + r * sin)
}

fn spokes(count: u32, from: f32, to: f32, line: &impl Fn(&[(f32, f32)])) {
    for i in 0..count {
        let degrees = 360.0 * i as f32 / count as f32;
        line(&[arc(8.0, 8.0, from, degrees), arc(8.0, 8.0, to, degrees)]);
    }
}

/// Where a leading icon sits inside a sidebar row.
pub fn leading(rect: Rect) -> Pos2 {
    pos2(rect.left() + 18.0, rect.center().y)
}
