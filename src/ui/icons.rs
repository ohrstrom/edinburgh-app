//! Line icons, painted: symbols of a font differ in size and weight from the text beside them.

use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, pos2, vec2};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Play,
    Stop,
    Search,
    Sun,
    Moon,
    Display,
    Down,
    Right,
    Star,
    StarFilled,
}

/// In the middle of `rect`, `size` points wide.
pub fn paint(painter: &Painter, rect: Rect, icon: Icon, size: f32, color: Color32) {
    let stroke = Stroke::new(1.5, color);
    let center = rect.center();
    // the icons are drawn on a square from -1 to 1
    let at = |x: f32, y: f32| center + vec2(x, y) * size / 2.0;
    let length = |part: f32| part * size / 2.0;
    let line = |points: &[(f32, f32)]| {
        let points = points.iter().map(|(x, y)| at(*x, *y)).collect();
        painter.add(Shape::line(points, stroke));
    };
    match icon {
        Icon::Play => {
            let points = vec![at(-0.6, -0.85), at(0.85, 0.0), at(-0.6, 0.85)];
            painter.add(Shape::convex_polygon(points, color, Stroke::NONE));
        }
        Icon::Stop => {
            let square = Rect::from_center_size(center, egui::Vec2::splat(length(1.4)));
            painter.rect_filled(square, 0, color);
        }
        Icon::Search => {
            painter.circle_stroke(at(-0.2, -0.2), length(0.65), stroke);
            line(&[(0.28, 0.28), (0.9, 0.9)]);
        }
        Icon::Sun => {
            painter.circle_stroke(center, length(0.42), stroke);
            for n in 0..8 {
                let (y, x) = (n as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
                line(&[(0.72 * x, 0.72 * y), (x, y)]);
            }
        }
        Icon::Moon => {
            painter.add(Shape::closed_line(moon(at), stroke));
        }
        Icon::Display => {
            let screen = Rect::from_min_max(at(-0.95, -0.8), at(0.95, 0.45));
            painter.rect_stroke(screen, 0, stroke, StrokeKind::Middle);
            line(&[(0.0, 0.45), (0.0, 0.85)]);
            line(&[(-0.5, 0.85), (0.5, 0.85)]);
        }
        Icon::Down => line(&[(-0.6, -0.3), (0.0, 0.3), (0.6, -0.3)]),
        Icon::Right => line(&[(-0.3, -0.6), (0.3, 0.0), (-0.3, 0.6)]),
        Icon::Star => {
            painter.add(Shape::closed_line(star(at), stroke));
        }
        Icon::StarFilled => {
            // not convex: one triangle per point, and the middle
            let points = star(at);
            let inner: Vec<_> = points.iter().skip(1).step_by(2).copied().collect();
            for n in 0..5 {
                let triangle = vec![points[(2 * n + 9) % 10], points[2 * n], points[2 * n + 1]];
                painter.add(Shape::convex_polygon(triangle, color, Stroke::NONE));
            }
            painter.add(Shape::convex_polygon(inner, color, Stroke::NONE));
        }
    }
}

/// Alternating outer and inner points, from the top.
fn star(at: impl Fn(f32, f32) -> Pos2) -> Vec<Pos2> {
    (0..10)
        .map(|n| {
            let radius = if n % 2 == 0 { 1.0 } else { 0.45 };
            let (x, y) = (n as f32 * std::f32::consts::PI / 5.0).sin_cos();
            at(radius * x, -radius * y)
        })
        .collect()
}

/// A circle without the part covered by another one.
fn moon(at: impl Fn(f32, f32) -> Pos2) -> Vec<Pos2> {
    const STEPS: usize = 16;
    let arc = |center: (f32, f32), radius: f32, from: f32, to: f32| {
        // without the last point, which is the first one of the other arc
        (0..STEPS).map(move |n| {
            let angle = egui::lerp(from..=to, n as f32 / STEPS as f32).to_radians();
            pos2(
                center.0 + radius * angle.cos(),
                center.1 + radius * angle.sin(),
            )
        })
    };
    // both pass through the two tips
    let outer = arc((0.0, 0.0), 0.9, 0.0, 270.0);
    let inner = arc((0.45, -0.45), 0.6364, -135.0, -315.0);
    outer.chain(inner).map(|p| at(p.x, p.y)).collect()
}
